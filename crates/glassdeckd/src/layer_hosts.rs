//! Runs the `host.luau` of the layers that the keyboard says are running, each by its run: the keyboard's
//! number for one start of a layer.

use std::collections::BTreeMap;
use std::time::{Instant, SystemTime};

use anyhow::Result;
use glassdeck_host::HostSide;
use glassdeck_key_layers::doc::KeyLayersDoc;
use glassdeck_luau::messages::Sent;
use glassdeck_package::{QualifiedId, Unpromised};
use glassdeck_proto::RunningLayer;

#[derive(Default)]
pub struct LayerHosts {
    /// What the keyboard last said, with the layers that aren't applied here
    reported: Vec<RunningLayer>,
    /// The runs that were started. None for one whose `host.luau` failed, or that has none
    runs: BTreeMap<u32, Option<LayerSide>>,
    /// When the copy was made that each layer last started from
    versions: BTreeMap<QualifiedId, SystemTime>,
}

pub struct LayerSide {
    pub package: QualifiedId,
    pub side: HostSide,
    /// Set if a crash blocks its package
    pub unpromised: Option<Unpromised>,
}

/// What `follow` leaves to do.
#[derive(Debug, Default, PartialEq)]
pub struct Followed {
    pub ended: Vec<u32>,
    pub to_start: Vec<RunningLayer>,
}

impl LayerHosts {
    pub fn report(&mut self, running: Vec<RunningLayer>) {
        self.reported = running;
    }

    /// Stops the sides whose run is over or whose layer isn't in `applied`, and says which are left to start.
    pub fn follow(&mut self, applied: &KeyLayersDoc) -> Followed {
        let wanted = self.reported.iter().filter(|running| applied.layers.contains_key(&running.layer));
        let to_start = wanted.clone().filter(|running| !self.runs.contains_key(&running.run)).cloned().collect();
        let ended: Vec<u32> = self.runs.keys().filter(|run| !wanted.clone().any(|running| running.run == **run)).copied().collect();
        self.runs.retain(|run, _| !ended.contains(run));
        Followed { ended, to_start }
    }

    /// Whether `layer` last started from another version than this one, which it starts from now.
    pub fn starts_another_version(&mut self, layer: &QualifiedId, modified: SystemTime) -> bool {
        self.versions.insert(layer.clone(), modified).is_some_and(|before| before != modified)
    }

    pub fn started(&mut self, run: u32, side: Option<LayerSide>) {
        self.runs.insert(run, side);
    }

    /// Runs `step` on every side. One that fails stops, and is given back with why.
    pub fn run_each(&mut self, step: impl Fn(&HostSide) -> Result<()>) -> Vec<(u32, LayerSide, anyhow::Error)> {
        let step_one = |(run, slot): (&u32, &mut Option<LayerSide>)| {
            let error = step(&slot.as_ref()?.side).err()?;
            Some((*run, slot.take()?, error))
        };
        self.runs.iter_mut().filter_map(step_one).collect()
    }

    /// What the sides sent their layers, each for its run.
    pub fn take_messages(&self) -> Vec<(u32, Sent)> {
        self.sides().flat_map(|(run, layer)| layer.side.take_messages().into_iter().map(move |sent| (run, sent))).collect()
    }

    pub fn next_timer(&self) -> Option<Instant> {
        self.sides().filter_map(|(_, layer)| layer.side.next_timer()).min()
    }

    fn sides(&self) -> impl Iterator<Item = (u32, &LayerSide)> {
        self.runs.iter().filter_map(|(run, layer)| Some((*run, layer.as_ref()?)))
    }
}
