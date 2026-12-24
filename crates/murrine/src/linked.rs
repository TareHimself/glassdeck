use std::num::NonZeroU8;
use std::ops::RangeInclusive;

use anyhow::{Result, ensure};

use crate::abi::{self, Atom, CoreReq, Dependency, Event, EventCode};

/// A job chain, and what its jobs need.
#[derive(Clone, Copy, Debug)]
pub struct Work {
    pub chain: u64,
    pub needs: CoreReq,
}

/// Work for `Kbase::submit_linked`, which runs it in order, each atom waiting for the one before,
/// then a fence atom. The atoms are numbered from the first on, which can't be 0: to kbase that
/// means no atom.
#[derive(Clone, Debug)]
pub struct LinkedWork {
    first: NonZeroU8,
    work: Vec<Work>,
}

impl Default for LinkedWork {
    fn default() -> Self {
        Self::from_atom(NonZeroU8::MIN)
    }
}

impl LinkedWork {
    pub fn from_atom(first: NonZeroU8) -> Self {
        Self { first, work: Vec::new() }
    }

    /// Fails once there's no atom number left for it and the fence.
    pub fn push(&mut self, work: Work) -> Result<()> {
        ensure!(self.fence_atom() < u8::MAX, "there are too many jobs for kbase's atom numbers");
        self.work.push(work);
        Ok(())
    }

    pub fn extend(&mut self, work: impl IntoIterator<Item = Work>) -> Result<()> {
        work.into_iter().try_for_each(|work| self.push(work))
    }

    /// Its work's atoms, then the fence's.
    #[cfg_attr(not(target_os = "linux"), allow(dead_code, reason = "only the keyboard has a GPU to submit it to"))]
    pub(crate) fn atom_numbers(&self) -> RangeInclusive<u8> {
        self.first.get()..=self.fence_atom()
    }

    fn fence_atom(&self) -> u8 {
        // `push` stops it going past 255.
        self.first.get() + self.work.len() as u8
    }

    /// What kbase gets, with the fence atom pointing at `fence`.
    #[cfg_attr(not(target_os = "linux"), allow(dead_code, reason = "only the keyboard has a GPU to submit it to"))]
    pub(crate) fn atoms(&self, fence: u64) -> Result<Vec<Atom>> {
        ensure!(!self.work.is_empty(), "there's no work to make a fence for");
        let jobs = self.work.iter().map(|work| (work.chain, work.needs as u32));
        let mut atoms: Vec<Atom> = jobs
            .chain([(fence, abi::CORE_REQ_FENCE_TRIGGER)])
            .zip(self.atom_numbers())
            .map(|((jc, core_req), atom_number)| Atom { jc, atom_number, core_req, ..Atom::default() })
            .collect();
        for i in 1..atoms.len() {
            let before = atoms[i - 1].atom_number;
            atoms[i].pre_dep[0] = Dependency { atom_id: before, kind: abi::DEPENDENCY_DATA };
        }
        Ok(atoms)
    }
}

/// The events of every atom of some submitted `LinkedWork`, in atom order.
#[derive(Debug)]
pub struct Ended {
    atoms: RangeInclusive<u8>,
    events: Vec<Event>,
}

impl Ended {
    #[cfg_attr(not(target_os = "linux"), allow(dead_code, reason = "only the keyboard has a GPU to submit it to"))]
    pub(crate) fn new(atoms: RangeInclusive<u8>, mut events: Vec<Event>) -> Self {
        events.sort_by_key(|event| event.atom_number);
        Self { atoms, events }
    }

    /// Checks that each atom has one event, and ended as `DONE`.
    pub fn check(&self) -> Result<()> {
        let count = self.atoms.clone().count();
        ensure!(self.events.len() == count, "there are {} events for {count} atoms", self.events.len());
        for (event, atom) in self.events.iter().zip(self.atoms.clone()) {
            ensure!(event.atom_number == atom, "kbase sent an event for atom {} instead of atom {atom}", event.atom_number);
            ensure!(event.code == EventCode::DONE, "GPU atom {atom} ended as {:?}", event.code);
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use anyhow::Context;

    use super::*;
    use crate::abi::CoreReq::{Compute, Fragment, Geometry};

    const FENCE: u64 = 0xfe_0000;
    const COMPUTE: u32 = 0b010;
    const GEOMETRY: u32 = 0b110;
    const FRAGMENT: u32 = 0b001;
    const FENCE_TRIGGER: u32 = 0x202;
    const NONE: (u8, u8) = (0, 0);

    /// What kbase gets for an atom: its number, job chain, what it needs, and its two dependencies,
    /// each an atom and a kind.
    type Submitted = (u8, u64, u32, [(u8, u8); 2]);

    /// Each pass's jobs, linked from atom `first` on.
    fn submit(first: u8, passes: &[&[(u64, CoreReq)]]) -> Result<Vec<Submitted>> {
        let mut work = LinkedWork::from_atom(NonZeroU8::new(first).context("atom 0 can't be waited for")?);
        for pass in passes {
            work.extend(pass.iter().map(|&(chain, needs)| Work { chain, needs }))?;
        }
        Ok(work.atoms(FENCE)?.iter().map(submitted).collect())
    }

    fn submitted(atom: &Atom) -> Submitted {
        assert_eq!((atom.seq_nr, atom.udata, atom.extres_list, atom.nr_extres, atom.jit_id), (0, [0; 2], 0, 0, [0; 2]));
        assert_eq!((atom.prio, atom.device_nr, atom.jobslot, atom.renderpass_id, atom.padding), (0, 0, 0, 0, [0; 7]));
        (atom.atom_number, atom.jc, atom.core_req, atom.pre_dep.map(|dependency| (dependency.atom_id, dependency.kind)))
    }

    #[test]
    fn a_canvas_runs_its_passes_then_the_screen_with_a_fence_last() {
        let pilot_pass = [(0x1000, Compute), (0x1100, Geometry), (0x1200, Fragment)];
        let plain_pass = [(0x2100, Geometry), (0x2200, Fragment)];
        let screen = [(0x3100, Geometry), (0x3200, Fragment)];
        assert_eq!(
            submit(1, &[&pilot_pass, &plain_pass, &screen]).unwrap(),
            [
                (1, 0x1000, COMPUTE, [NONE, NONE]),
                (2, 0x1100, GEOMETRY, [(1, 1), NONE]),
                (3, 0x1200, FRAGMENT, [(2, 1), NONE]),
                (4, 0x2100, GEOMETRY, [(3, 1), NONE]),
                (5, 0x2200, FRAGMENT, [(4, 1), NONE]),
                (6, 0x3100, GEOMETRY, [(5, 1), NONE]),
                (7, 0x3200, FRAGMENT, [(6, 1), NONE]),
                (8, FENCE, FENCE_TRIGGER, [(7, 1), NONE]),
            ]
        );
    }

    #[test]
    fn a_key_effect_clears_a_part_with_no_presses_with_only_fragments() {
        let pressed = [(0x1000, Compute), (0x1100, Geometry), (0x1200, Fragment)];
        let empty = [(0x2200, Fragment)];
        let pressed_again = [(0x3000, Compute), (0x3100, Geometry), (0x3200, Fragment)];
        assert_eq!(
            submit(1, &[&pressed, &empty, &pressed_again]).unwrap(),
            [
                (1, 0x1000, COMPUTE, [NONE, NONE]),
                (2, 0x1100, GEOMETRY, [(1, 1), NONE]),
                (3, 0x1200, FRAGMENT, [(2, 1), NONE]),
                (4, 0x2200, FRAGMENT, [(3, 1), NONE]),
                (5, 0x3000, COMPUTE, [(4, 1), NONE]),
                (6, 0x3100, GEOMETRY, [(5, 1), NONE]),
                (7, 0x3200, FRAGMENT, [(6, 1), NONE]),
                (8, FENCE, FENCE_TRIGGER, [(7, 1), NONE]),
            ]
        );
    }

    #[test]
    fn widgets_draw_their_layers_then_the_display() {
        let layer = [(0x1100, Geometry), (0x1200, Fragment)];
        let cleared = [(0x2200, Fragment)];
        let display = [(0x3100, Geometry), (0x3200, Fragment)];
        assert_eq!(
            submit(1, &[&layer, &cleared, &display]).unwrap(),
            [
                (1, 0x1100, GEOMETRY, [NONE, NONE]),
                (2, 0x1200, FRAGMENT, [(1, 1), NONE]),
                (3, 0x2200, FRAGMENT, [(2, 1), NONE]),
                (4, 0x3100, GEOMETRY, [(3, 1), NONE]),
                (5, 0x3200, FRAGMENT, [(4, 1), NONE]),
                (6, FENCE, FENCE_TRIGGER, [(5, 1), NONE]),
            ]
        );
    }

    #[test]
    fn an_image_background_is_one_pass() {
        assert_eq!(
            submit(1, &[&[(0x1100, Geometry), (0x1200, Fragment)]]).unwrap(),
            [
                (1, 0x1100, GEOMETRY, [NONE, NONE]),
                (2, 0x1200, FRAGMENT, [(1, 1), NONE]),
                (3, FENCE, FENCE_TRIGGER, [(2, 1), NONE]),
            ]
        );
    }

    #[test]
    fn the_checks_on_the_keyboard_number_from_their_own_atoms() {
        let pass = [(0x1100, Geometry), (0x1200, Fragment)];
        assert_eq!(
            submit(180, &[&pass, &pass]).unwrap(),
            [
                (180, 0x1100, GEOMETRY, [NONE, NONE]),
                (181, 0x1200, FRAGMENT, [(180, 1), NONE]),
                (182, 0x1100, GEOMETRY, [(181, 1), NONE]),
                (183, 0x1200, FRAGMENT, [(182, 1), NONE]),
                (184, FENCE, FENCE_TRIGGER, [(183, 1), NONE]),
            ]
        );
        assert_eq!(
            submit(5, &[&[(0x2200, Fragment)]]).unwrap(),
            [(5, 0x2200, FRAGMENT, [NONE, NONE]), (6, FENCE, FENCE_TRIGGER, [(5, 1), NONE])]
        );
    }

    #[test]
    fn the_fence_can_be_the_last_atom_but_no_job_can_come_after_it() {
        let single: &[(u64, CoreReq)] = &[(0x1200, Fragment)];
        let submitted = submit(1, &[single; 254]).unwrap();
        assert_eq!(submitted.len(), 255);
        assert_eq!(submitted[253..], [(254, 0x1200, FRAGMENT, [(253, 1), NONE]), (255, FENCE, FENCE_TRIGGER, [(254, 1), NONE])]);
        assert!(submit(1, &[single; 255]).is_err());

        let pilot_pass: &[(u64, CoreReq)] = &[(0x1000, Compute), (0x1100, Geometry), (0x1200, Fragment)];
        let submitted = submit(249, &[pilot_pass; 2]).unwrap();
        assert_eq!(submitted.len(), 7);
        assert_eq!(submitted[5..], [(254, 0x1200, FRAGMENT, [(253, 1), NONE]), (255, FENCE, FENCE_TRIGGER, [(254, 1), NONE])]);
    }

    #[test]
    fn there_must_be_work_to_fence() {
        assert!(submit(1, &[]).is_err());
    }

    #[test]
    fn a_pass_whose_jobs_would_run_past_the_last_atom_is_refused() {
        let pilot_pass: &[(u64, CoreReq)] = &[(0x1000, Compute), (0x1100, Geometry), (0x1200, Fragment)];
        assert!(submit(250, &[pilot_pass; 2]).is_err());
    }

    #[test]
    fn linked_work_starts_at_atom_1_unless_told_otherwise() {
        assert_eq!(LinkedWork::default().atom_numbers(), 1..=1);
    }

    fn event(atom_number: u8, code: u32) -> Event {
        Event { code: EventCode(code), atom_number, padding: [0; 3], udata: [0; 2] }
    }

    #[test]
    fn events_can_come_in_any_order() {
        let ended = Ended::new(4..=6, vec![event(6, 1), event(4, 1), event(5, 1)]);
        ended.check().unwrap();
    }

    #[test]
    fn the_first_atom_that_failed_is_named() {
        let ended = Ended::new(1..=3, vec![event(3, 0x4002), event(2, 0x58), event(1, 1)]);
        assert_eq!(ended.check().unwrap_err().to_string(), "GPU atom 2 ended as DATA_INVALID_FAULT (0x58)");
    }

    #[test]
    fn an_event_for_another_atom_is_refused() {
        let ended = Ended::new(1..=2, vec![event(1, 1), event(7, 1)]);
        assert_eq!(ended.check().unwrap_err().to_string(), "kbase sent an event for atom 7 instead of atom 2");
        assert!(Ended::new(1..=2, vec![event(1, 1)]).check().is_err());
    }
}
