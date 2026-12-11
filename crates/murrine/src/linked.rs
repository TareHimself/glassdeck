use anyhow::{Result, ensure};

use crate::abi::{self, Atom, CoreReq, Dependency};

/// A job chain for `Kbase::submit_linked`. Atom 0 can't be waited for: to kbase it means no
/// dependency.
#[derive(Clone, Copy, Debug)]
pub struct Work {
    pub chain: u64,
    pub atom_number: u8,
    pub needs: CoreReq,
}

/// The atoms that run `work` in order, each waiting for the one before it, and then, as atom
/// `fence_atom`, the fence at `fence`, which waits for the last.
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
pub(crate) fn linked_atoms(work: &[Work], fence_atom: u8, fence: u64) -> Result<Vec<Atom>> {
    let mut atoms: Vec<Atom> = work
        .iter()
        .map(|work| Atom {
            jc: work.chain,
            atom_number: work.atom_number,
            core_req: work.needs as u32,
            ..Atom::default()
        })
        .collect();
    ensure!(!atoms.is_empty(), "there's no work to make a fence for");
    ensure!(work.iter().all(|work| work.atom_number != 0), "atom 0 can't be waited for");
    atoms.push(Atom {
        jc: fence,
        atom_number: fence_atom,
        core_req: abi::CORE_REQ_FENCE_TRIGGER,
        ..Atom::default()
    });
    for i in 1..atoms.len() {
        let before = atoms[i - 1].atom_number;
        atoms[i].pre_dep[0] = Dependency { atom_id: before, kind: abi::DEPENDENCY_DATA };
    }
    Ok(atoms)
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

    /// Each pass's jobs, numbered from `first` as the renderers number them, then linked.
    fn submit(first: u8, passes: &[&[(u64, CoreReq)]]) -> Result<Vec<Submitted>> {
        let mut work = Vec::new();
        for pass in passes {
            let atom = u8::try_from(work.len()).ok().and_then(|used| first.checked_add(used)).filter(|&atom| atom < u8::MAX);
            let atom = atom.context("there are too many jobs")?;
            work.extend(pass.iter().zip(atom..).map(|(&(chain, needs), atom_number)| Work { chain, atom_number, needs }));
        }
        let fence_atom = u8::try_from(work.len()).ok().and_then(|jobs| first.checked_add(jobs)).context("there are too many jobs")?;
        Ok(linked_atoms(&work, fence_atom, FENCE)?.iter().map(submitted).collect())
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
}
