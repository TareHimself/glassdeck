//! The video functions where there is no video support yet: each one fails and says so.

use std::path::Path;

use anyhow::{Result, bail};
use glassdeck_package::{FrameRate, ProbedVideo};

use super::{Cut, EncodeSettings};

fn unsupported<T>() -> Result<T> {
    bail!("videos aren't supported on {} yet", std::env::consts::OS)
}

pub(super) fn probe(_path: &Path) -> Result<ProbedVideo> {
    unsupported()
}

pub(super) fn duration(_path: &Path) -> Result<Option<f64>> {
    unsupported()
}

pub(super) fn frame_at(_path: &Path, _seconds: f64) -> Result<(u32, u32, Vec<u8>)> {
    unsupported()
}

pub(super) fn transcode(_src: &Path, _dst: &Path, _settings: EncodeSettings, _cut: Cut, _progress: &dyn Fn(f32)) -> Result<FrameRate> {
    unsupported()
}

pub(super) fn copy_picture(_src: &Path, _dst: &Path) -> Result<()> {
    unsupported()
}
