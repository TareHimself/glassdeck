//! A layer in a test. Its keys are drawn too, though nobody sees them, because a mistake in drawing one
//! turns the layer off on the keyboard.

use std::collections::BTreeMap;
use std::time::Instant;

use anyhow::{Result, bail};
use glassdeck_key_layers::LayerId;
use glassdeck_key_layers::details::SubLayerName;
use glassdeck_key_layers::sub_layers::{OwnKeys, SubLayersNow};
use glassdeck_mcp::{Filled, FilledKey};
use glassdeck_package::Kind;

use super::{Change, Tested};
use crate::picture::layer_scripts::Hosts;
use crate::picture::{LayeredKeys, Package, Studio, alone};

pub struct TestedLayer {
    id: LayerId,
    keys: LayeredKeys,
    /// Topmost first, each with whether it's on by default
    sub_layers: Vec<(SubLayerName, bool)>,
    told: Option<SubLayersNow>,
}

impl TestedLayer {
    pub fn start(package: &Package, studio: &Studio) -> Result<Self> {
        let Kind::Layer(details) = &package.kind else { bail!("{} isn't a layer", package.id) };
        let sub_layers = details.sub_layers().iter().map(|sub_layer| (sub_layer.name.clone(), sub_layer.on_by_default)).collect();
        let keys = LayeredKeys::start(&alone(package, studio.library)?, Hosts::LeftOut, studio)?;
        Ok(Self { id: LayerId(package.id.to_string()), keys, sub_layers, told: None })
    }

    /// Without a script, those on by default are on. A layer that failed has none on.
    fn now(&self) -> SubLayersNow {
        let scripts = self.keys.scripts();
        if scripts.off().contains(&self.id) {
            return SubLayersNow::default();
        }
        let by_default = || SubLayersNow { on: self.sub_layers.iter().filter(|(_, on)| *on).map(|(name, _)| name.clone()).collect(), ..SubLayersNow::default() };
        let mut now = scripts.now().get(&self.id).cloned().unwrap_or_else(by_default);
        // One that was emptied is as one that never had keys
        now.filled.retain(|_, keys| !keys.is_empty());
        now
    }
}

impl Tested for TestedLayer {
    fn hear(&mut self, message: u16, payload: &[u8]) -> Result<()> {
        self.keys.hear(&self.id, message, payload)
    }

    fn run(&mut self, now: Instant) -> Result<()> {
        self.keys.run(now)
    }

    fn host_stopped(&mut self) -> Result<()> {
        self.keys.turn_off(&self.id)
    }

    fn take_change(&mut self) -> Option<Change> {
        let now = self.now();
        if self.told.as_ref() == Some(&now) {
            return None;
        }
        let before = self.told.replace(now.clone()).unwrap_or_default();
        let changed = self.sub_layers.iter().filter(|(name, _)| before.filled.get(name) != now.filled.get(name));
        let filled = changed.map(|(name, _)| (name.to_string(), now.filled.get(name).map(told).unwrap_or_default())).collect();
        let on = self.sub_layers.iter().filter(|(name, _)| now.on.contains(name)).map(|(name, _)| name.to_string()).collect();
        Some(Change { on, filled })
    }
}

fn told(keys: &OwnKeys) -> Filled {
    let key = |(key, own): (&_, &glassdeck_key_layers::sub_layers::OwnKey)| (ToString::to_string(key), FilledKey { id: own.id.clone(), options: (*own.options).clone() });
    keys.iter().map(key).collect::<BTreeMap<_, _>>()
}
