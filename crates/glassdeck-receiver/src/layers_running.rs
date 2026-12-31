//! Which layers' own scripts have stopped, for the host: told when it changes, and on every connect.

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex, MutexGuard};

use glassdeck_key_layers::LayerId;
use glassdeck_proto::{LineText, Message, StoppedLayer};

use crate::upstream::Upstream;

pub struct LayersRunning {
    stopped: Mutex<Vec<StoppedLayer>>,
    upstream: Arc<Upstream>,
}

impl LayersRunning {
    pub fn new(upstream: Arc<Upstream>) -> Self {
        Self { stopped: Mutex::default(), upstream }
    }

    /// `stopped`: why each layer that failed is off.
    pub fn tell(&self, stopped: &BTreeMap<LayerId, String>) {
        let stopped: Vec<StoppedLayer> = stopped.iter().map(|(layer, error)| StoppedLayer { layer: layer.0.clone(), error: LineText::new(error.clone()) }).collect();
        if *self.lock() == stopped {
            return;
        }
        *self.lock() = stopped;
        // With no host connected, it's told on the next connect.
        if let Err(e) = self.upstream.send(&self.message()) {
            println!("Key layers: the host isn't told yet: {e:#}");
        }
    }

    pub fn message(&self) -> Message {
        Message::LayersRunning { stopped: self.lock().clone() }
    }

    fn lock(&self) -> MutexGuard<'_, Vec<StoppedLayer>> {
        self.stopped.lock().expect("layers running poisoned")
    }
}
