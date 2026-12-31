//! One layer alone on the whole key area, with the messages an AI sends its script.

use std::time::Instant;

use anyhow::Result;
use glassdeck_key_layers::LayerId;

use super::layered_keys::LayeredKeys;
use super::layer_scripts::Hosts;
use super::messages::Schedule;
use super::presses::KeyChange;
use super::request::Package;
use super::setup::alone;
use super::stack::Sheet;
use super::{Moment, Part, Studio};

pub struct OneLayer {
    id: LayerId,
    keys: LayeredKeys,
    schedule: Schedule,
}

impl OneLayer {
    /// The messages come in place of its `host.luau`, which runs only without them.
    pub fn start(package: &Package, schedule: Schedule, studio: &Studio) -> Result<Self> {
        let hosts = if schedule.is_empty() { Hosts::Run } else { Hosts::LeftOut };
        let keys = LayeredKeys::start(&alone(package, studio.library)?, hosts, studio)?;
        Ok(Self { id: LayerId(package.id.to_string()), keys, schedule })
    }

    pub fn sheet(&self) -> Sheet {
        let mut sheet = Sheet::panel();
        sheet.lay_all(&self.keys.layers());
        sheet
    }

    fn hear_due(&mut self, at: std::time::Duration) -> Result<()> {
        while let Some(due) = self.schedule.next_due(at) {
            self.keys.hear(&self.id, due.number, &due.payload)?;
        }
        Ok(())
    }
}

impl Part for OneLayer {
    fn key(&mut self, change: KeyChange, now: Instant) -> Result<()> {
        self.hear_due(change.at)?;
        self.keys.key(change, now)
    }

    fn step(&mut self, moment: Moment) -> Result<()> {
        self.hear_due(moment.at)?;
        self.keys.step(moment)
    }
}
