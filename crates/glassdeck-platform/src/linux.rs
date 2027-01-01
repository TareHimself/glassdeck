//! Linux: the keyboard, and Linux PCs. Everything here comes from /sys.

use std::fs;
use std::path::{Path, PathBuf};

use crate::{Battery, Gpu, Sensor, parse};

pub use crate::unsupported::{audio, media, preferences, secrets};

pub struct GpuReader;

impl GpuReader {
    pub fn new() -> Self {
        Self
    }

    /// The load and clock the GPU's devfreq governor measures, for every program using the GPU, and its
    /// name from Arm's kbase driver where that runs it. Its memory is the machine's own, so there's no
    /// GPU memory apart.
    pub fn read(&mut self) -> anyhow::Result<Option<Gpu>> {
        let Some(device) = entries("/sys/class/devfreq").into_iter().find(|path| path.file_name().is_some_and(|name| name.to_string_lossy().contains("gpu"))) else {
            return Ok(None);
        };
        Ok(Some(Gpu {
            name: read(&device.join("device/gpuinfo")).as_deref().and_then(parse::kbase_gpu_name),
            percent: read(&device.join("load")).as_deref().and_then(parse::devfreq_load),
            clock_mhz: read(&device.join("cur_freq")).as_deref().and_then(parse::hz_as_mhz),
            memory_used: None,
            memory_total: None,
        }))
    }
}

pub fn battery() -> Option<Battery> {
    entries("/sys/class/power_supply")
        .into_iter()
        .filter(|supply| read(&supply.join("type")).is_some_and(|kind| kind.trim() == "Battery"))
        .find_map(|supply| parse::linux_battery(&read(&supply.join("capacity"))?, &read(&supply.join("status")).unwrap_or_default()))
}

pub fn temperatures() -> Vec<Sensor> {
    entries("/sys/class/thermal")
        .into_iter()
        .filter_map(|zone| parse::thermal_zone(&read(&zone.join("type")).unwrap_or_default(), &read(&zone.join("temp"))?))
        .collect()
}

fn entries(dir: &str) -> Vec<PathBuf> {
    let mut paths: Vec<PathBuf> = fs::read_dir(dir).map(|entries| entries.flatten().map(|entry| entry.path()).collect()).unwrap_or_default();
    paths.sort();
    paths
}

fn read(path: &Path) -> Option<String> {
    fs::read_to_string(path).ok()
}

pub fn focused_app() -> anyhow::Result<Option<String>> {
    anyhow::bail!("only your PC has a focused app")
}

pub fn watch_focused_app(_: Box<crate::OnFocus>) -> anyhow::Result<()> {
    anyhow::bail!("only your PC has a focused app")
}
