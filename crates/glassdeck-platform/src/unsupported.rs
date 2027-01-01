//! Media controls, speakers, regional settings and secrets where this crate can't reach them yet:
//! Linux (the keyboard has none of them; it hears the PC's locale over the Link) and any other OS.
//! Each says so instead of pretending.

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

pub mod secrets {
    use crate::secrets::{Secret, SecretError, SecretName, SecretStore};

    type Result<T> = std::result::Result<T, SecretError>;

    pub struct Store;

    fn unsupported<T>() -> Result<T> {
        Err(SecretError::Unsupported)
    }

    impl SecretStore for Store {
        fn read(&self, _name: &SecretName) -> Result<Option<Secret>> {
            unsupported()
        }

        fn write(&self, _name: &SecretName, _secret: &Secret) -> Result<()> {
            unsupported()
        }

        fn delete(&self, _name: &SecretName) -> Result<()> {
            unsupported()
        }

        /// None could be written, so there are none.
        fn paths(&self, _package: &str) -> Result<Vec<String>> {
            Ok(Vec::new())
        }

        fn delete_package(&self, _package: &str) -> Result<()> {
            unsupported()
        }
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn every_call_says_secrets_arent_supported() {
            let name = SecretName::new("widget.local.user.weather", "token").unwrap();
            let errors = [
                Store.read(&name).unwrap_err(),
                Store.write(&name, &Secret::new("x".into()).unwrap()).unwrap_err(),
                Store.delete(&name).unwrap_err(),
                Store.delete_package("widget.local.user.weather").unwrap_err(),
            ];
            assert!(errors.iter().all(|e| e.to_string().starts_with("secrets aren't supported on")), "{errors:?}");
        }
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
