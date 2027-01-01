//! The machine's default speakers: their volume and mute, and what they're playing.

use anyhow::{Result, ensure};

use crate::os;

/// From 0 to 1.
pub fn volume() -> Result<f64> {
    os::audio::volume()
}

pub fn check_volume(level: f64) -> Result<()> {
    ensure!((0.0..=1.0).contains(&level), "the volume must be between 0 and 1, not {level}");
    Ok(())
}

pub fn set_volume(level: f64) -> Result<()> {
    check_volume(level)?;
    os::audio::set_volume(level)
}

pub fn muted() -> Result<bool> {
    os::audio::muted()
}

pub fn set_muted(muted: bool) -> Result<()> {
    os::audio::set_muted(muted)
}

/// Hears what the speakers play, mixed to mono, until `heard` returns false. It's called every few
/// milliseconds with what arrived since, which is empty in silence, and the sample rate.
pub fn listen(heard: &mut dyn FnMut(&[f32], u32) -> bool) -> Result<()> {
    os::audio::listen(heard)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_volume_outside_0_to_1_is_refused_before_the_machine_is_asked() {
        for wrong in [-0.1, 1.5, f64::NAN] {
            assert!(set_volume(wrong).unwrap_err().to_string().contains("between 0 and 1"), "{wrong}");
        }
    }
}
