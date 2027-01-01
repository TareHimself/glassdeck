//! The layers' own scripts and their host halves, run as the keyboard and glassdeckd run them.

use std::collections::{BTreeMap, BTreeSet};
use std::rc::Rc;
use std::time::Instant;

use anyhow::Result;
use glassdeck_key_layers::LayerId;
use glassdeck_key_layers::sub_layers::SubLayersNow;
use glassdeck_mcp::LogKind;
use glassdeck_package::{Deck, is_blank_script};
use glassdeck_widget::Installed;
use glassdeck_widget::keys::ShownKey;
use glassdeck_widget::layer_script::{LayerScript, RunningLayer};

use super::Studio;
use super::host::RunningHost;
use super::log::Log;
use super::running_keys::RunningKeys;
use crate::effect_preview::LAYOUT;
use crate::script_log;

/// Whether the layers' `host.luau` runs too.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Hosts {
    Run,
    LeftOut,
}

/// A layer's package that has a script.
pub struct ScriptedLayer {
    pub deck: Rc<Deck>,
    pub installed: Installed,
}

struct Running {
    keys: RunningKeys<RunningLayer>,
    host: Option<RunningHost>,
}

impl Running {
    fn start(layer: ScriptedLayer, hosts: Hosts, studio: &Studio) -> Result<Self> {
        let print = studio.log.printer(layer.installed.package.id().as_str());
        let keys = RunningKeys::of(LayerScript::start(layer.installed, LAYOUT, print), &studio.log);
        let has_host = hosts == Hosts::Run && !keys.has_stopped() && layer.deck.host_script()?.is_some_and(|script| !is_blank_script(&script));
        Ok(Self { keys, host: has_host.then(|| RunningHost::start(&layer.deck, studio)) })
    }

    fn run(&mut self, now: Instant) {
        for sent in self.host.as_mut().map(RunningHost::step).unwrap_or_default() {
            self.hear(sent.message, &sent.payload);
        }
        self.keys.tick(now);
    }

    fn hear(&mut self, message: u16, payload: &[u8]) {
        self.keys.script.deliver_message(message, payload);
        self.keys.note_error();
    }
}

pub struct LayerScripts {
    running: BTreeMap<LayerId, Running>,
    /// What the running ones have made of their layers
    now: BTreeMap<LayerId, SubLayersNow>,
    /// The layers whose script or host half failed
    off: BTreeSet<LayerId>,
    log: Log,
}

impl LayerScripts {
    pub fn start(layers: BTreeMap<LayerId, ScriptedLayer>, hosts: Hosts, studio: &Studio) -> Result<Self> {
        let running = layers.into_iter().map(|(id, layer)| Ok((id, Running::start(layer, hosts, studio)?))).collect::<Result<_>>()?;
        Ok(Self { running, now: BTreeMap::new(), off: BTreeSet::new(), log: studio.log.clone() })
    }

    pub fn now(&self) -> &BTreeMap<LayerId, SubLayersNow> {
        &self.now
    }

    pub fn off(&self) -> &BTreeSet<LayerId> {
        &self.off
    }

    pub fn hear(&mut self, layer: &LayerId, message: u16, payload: &[u8]) {
        if let Some(running) = self.running.get_mut(layer) {
            running.hear(message, payload);
        }
    }

    /// Runs the host halves and the scripts' timers.
    pub fn run(&mut self, now: Instant) {
        self.running.values_mut().for_each(|running| running.run(now));
    }

    /// Takes over what the scripts did to their sub-layers, and says whether that changed anything. A layer
    /// that failed goes off.
    pub fn follow(&mut self) -> bool {
        let failed: Vec<LayerId> = self.running.iter().filter(|(_, running)| running.keys.has_stopped() || running.host.as_ref().is_some_and(RunningHost::has_stopped)).map(|(id, _)| id.clone()).collect();
        for id in &failed {
            self.turn_off(id);
        }
        let mut changed = !failed.is_empty();
        for (id, running) in &mut self.running {
            if let Some(sub_layers) = running.keys.script.take_sub_layers() {
                self.now.insert(id.clone(), sub_layers);
                changed = true;
            }
        }
        changed
    }

    pub fn turn_off(&mut self, layer: &LayerId) {
        if let Some(running) = self.running.remove(layer) {
            if let Some(error) = running.keys.script.unload().error {
                script_log::stopped(&layer.0, &error);
                self.log.add(&layer.0, LogKind::Error, error.to_string());
            }
            self.now.remove(layer);
            self.off.insert(layer.clone());
        }
    }

    /// Each layer's own keys that show now, by its id.
    pub fn show(&mut self, shown: &mut BTreeMap<String, Vec<ShownKey>>) {
        for (id, running) in &mut self.running {
            running.keys.show(shown.remove(&id.0).unwrap_or_default());
        }
    }

    pub fn draw(&mut self) {
        self.running.values_mut().for_each(|running| running.keys.draw());
    }

    pub fn keys(&self, id: &str) -> Option<&RunningKeys<RunningLayer>> {
        self.running.iter().find(|(layer, _)| layer.0 == id).map(|(_, running)| &running.keys)
    }

    pub fn press(&mut self, id: &str, slot: usize, down: bool) {
        if let Some((_, running)) = self.running.iter_mut().find(|(layer, _)| layer.0 == id) {
            running.keys.press(slot, down);
        }
    }
}
