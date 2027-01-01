//! Any other OS, such as macOS, until it gets a file of its own: it reports no GPU, battery or temperatures.

use crate::{Battery, Gpu, Sensor};

pub use crate::unsupported::{audio, media, preferences, secrets};

pub struct GpuReader;

impl GpuReader {
    pub fn new() -> Self {
        Self
    }

    pub fn read(&mut self) -> anyhow::Result<Option<Gpu>> {
        Ok(None)
    }
}

pub fn battery() -> Option<Battery> {
    None
}

pub fn temperatures() -> Vec<Sensor> {
    Vec::new()
}

pub fn focused_app() -> anyhow::Result<Option<String>> {
    anyhow::bail!("only your PC has a focused app")
}

pub fn watch_focused_app(_: Box<crate::OnFocus>) -> anyhow::Result<()> {
    anyhow::bail!("only your PC has a focused app")
}
