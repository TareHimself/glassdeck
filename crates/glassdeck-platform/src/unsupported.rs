//! Media controls, speakers and regional settings where this crate can't read them yet: Linux (the
//! keyboard has none of them; it hears the PC's locale over the Link) and any other OS. Each says so
//! instead of pretending.

pub mod media {
    use std::sync::mpsc::Receiver;

    use anyhow::{Result, bail};

    use crate::media::{MediaAction, Snapshot};

    pub fn watch(_snapshot: &Snapshot, _actions: &Receiver<MediaAction>, _wanted: &dyn Fn() -> bool) -> Result<()> {
        bail!("media controls aren't available on this machine")
    }
}

pub mod preferences {
    use anyhow::{Result, bail};

    use crate::preferences::Locale;

    pub fn locale() -> Result<Locale> {
        bail!("the regional settings aren't available on this machine")
    }
}

pub mod audio {
    use anyhow::{Result, bail};

    const UNAVAILABLE: &str = "the speakers aren't available on this machine";

    pub fn volume() -> Result<f64> {
        bail!(UNAVAILABLE)
    }

    pub fn set_volume(_level: f64) -> Result<()> {
        bail!(UNAVAILABLE)
    }

    pub fn muted() -> Result<bool> {
        bail!(UNAVAILABLE)
    }

    pub fn set_muted(_muted: bool) -> Result<()> {
        bail!(UNAVAILABLE)
    }

    pub fn listen(_heard: &mut dyn FnMut(&[f32], u32) -> bool) -> Result<()> {
        bail!(UNAVAILABLE)
    }
}
