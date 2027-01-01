//! Which layers' own scripts run and which have stopped, for the host: told when it changes, and on every connect.

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex, MutexGuard};

use glassdeck_key_layers::LayerId;
use glassdeck_proto::{LineText, Message, RunningLayer, StoppedLayer};

use crate::upstream::Upstream;

pub struct LayersRunning {
    told: Mutex<Told>,
    upstream: Arc<Upstream>,
}

#[derive(Clone, Default, PartialEq)]
struct Told {
    running: Vec<RunningLayer>,
    stopped: Vec<StoppedLayer>,
}

impl LayersRunning {
    pub fn new(upstream: Arc<Upstream>) -> Self {
        Self { told: Mutex::default(), upstream }
    }

    /// `runs`: the run of each layer whose script runs. `stopped`: why each layer that failed is off.
    pub fn tell(&self, runs: &BTreeMap<LayerId, u32>, stopped: &BTreeMap<LayerId, String>) {
        let running = runs.iter().map(|(layer, run)| RunningLayer { layer: layer.0.clone(), run: *run }).collect();
        let stopped = stopped.iter().map(|(layer, error)| StoppedLayer { layer: layer.0.clone(), error: LineText::new(error.clone()) }).collect();
        let now = Told { running, stopped };
        if *self.lock() == now {
            return;
        }
        *self.lock() = now;
        // With no host connected, it's told on the next connect.
        if let Err(e) = self.upstream.send(&self.message()) {
            println!("Key layers: couldn't tell the PC yet: {e:#}");
        }
    }

    pub fn message(&self) -> Message {
        let Told { running, stopped } = self.lock().clone();
        Message::LayersRunning { running, stopped }
    }

    fn lock(&self) -> MutexGuard<'_, Told> {
        self.told.lock().expect("layers running poisoned")
    }
}
