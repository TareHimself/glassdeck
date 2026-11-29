//! Stops using our own GPU driver for widgets once the receiver keeps crashing with it. A crash is a
//! receiver that stopped while using it and started again as the same build in the same boot, so
//! neither unplugging the keyboard nor installing a receiver is one.

use std::fs::{self, File};
use std::io::{ErrorKind, Write};
use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};

pub const MAX_CRASHES: u32 = 3;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Crashes {
    build: String,
    count: u32,
}

impl Crashes {
    pub fn none(build: &str) -> Self {
        Self { build: build.into(), count: 0 }
    }

    /// `running` is the build that last started with our driver in this boot.
    fn at_start(build: &str, saved: Option<&Self>, running: Option<&str>) -> Self {
        let before = saved.filter(|saved| saved.build == build).map_or(0, |saved| saved.count);
        Self { build: build.into(), count: before.saturating_add(u32::from(running == Some(build))) }
    }

    pub fn count(&self) -> u32 {
        self.count
    }

    pub fn allow_ours(&self) -> bool {
        self.count < MAX_CRASHES
    }
}

pub struct Records {
    /// Names the build that's using our driver. Must be somewhere a reboot clears.
    pub running: PathBuf,
    /// Must be somewhere a reboot keeps.
    pub crashes: PathBuf,
}

impl Records {
    pub fn crashes_at_start(&self, build: &str) -> Result<Crashes> {
        Ok(Crashes::at_start(build, self.saved()?.as_ref(), read(&self.running)?.as_deref()))
    }

    /// Must come before our driver is used. The crashes are saved first, so stopping partway can count
    /// one twice but never miss it.
    pub fn record_start(&self, crashes: &Crashes) -> Result<()> {
        self.save(crashes)?;
        if crashes.allow_ours() {
            return write(&self.running, crashes.build.as_bytes());
        }
        match fs::remove_file(&self.running) {
            Err(e) if e.kind() != ErrorKind::NotFound => Err(e).with_context(|| format!("deleting {}", self.running.display())),
            _ => Ok(()),
        }
    }

    pub fn save(&self, crashes: &Crashes) -> Result<()> {
        if self.saved()?.as_ref() == Some(crashes) {
            return Ok(());
        }
        write(&self.crashes, &serde_json::to_vec(crashes)?)
    }

    fn saved(&self) -> Result<Option<Crashes>> {
        let text = read(&self.crashes)?;
        text.map(|text| serde_json::from_str(&text)).transpose().with_context(|| format!("reading {}", self.crashes.display()))
    }
}

fn read(path: &Path) -> Result<Option<String>> {
    match fs::read_to_string(path) {
        Ok(text) => Ok(Some(text)),
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e).with_context(|| format!("reading {}", path.display())),
    }
}

fn write(path: &Path, bytes: &[u8]) -> Result<()> {
    if let Some(folder) = path.parent() {
        fs::create_dir_all(folder).with_context(|| format!("creating {}", folder.display()))?;
    }
    let staging = path.with_extension("tmp");
    let mut file = File::create(&staging).with_context(|| format!("creating {}", staging.display()))?;
    file.write_all(bytes).and_then(|()| file.sync_all()).with_context(|| format!("writing {}", staging.display()))?;
    drop(file);
    fs::rename(&staging, path).with_context(|| format!("moving {} into place", path.display()))
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Keyboard {
        folder: PathBuf,
        records: Records,
    }

    impl Keyboard {
        fn new(name: &str) -> Self {
            let folder = std::env::temp_dir().join(format!("glassdeck-driver-crashes-{name}-{}", std::process::id()));
            let records = Records { running: folder.join("run/running"), crashes: folder.join("state/crashes.json") };
            Self { folder, records }
        }

        /// Whether a receiver that starts now uses our driver.
        fn start(&self, build: &str) -> bool {
            let crashes = self.records.crashes_at_start(build).unwrap();
            self.records.record_start(&crashes).unwrap();
            crashes.allow_ours()
        }

        fn reboot(&self) {
            let _ = fs::remove_dir_all(self.folder.join("run"));
        }
    }

    impl Drop for Keyboard {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.folder);
        }
    }

    #[test]
    fn repeated_crashes_stop_our_driver_even_after_a_reboot() {
        let keyboard = Keyboard::new("repeated");
        assert!(keyboard.start("a"));
        for _ in 1..MAX_CRASHES {
            assert!(keyboard.start("a"));
        }
        assert!(!keyboard.start("a"));
        assert!(!keyboard.start("a"));
        keyboard.reboot();
        assert!(!keyboard.start("a"));
        assert_eq!(keyboard.records.crashes_at_start("a").unwrap().count(), MAX_CRASHES, "ARM's driver adds none");
    }

    #[test]
    fn unplugging_the_keyboard_is_not_a_crash() {
        let keyboard = Keyboard::new("unplugged");
        for _ in 0..MAX_CRASHES * 3 {
            assert!(keyboard.start("a"));
            keyboard.reboot();
        }
        assert_eq!(keyboard.records.crashes_at_start("a").unwrap(), Crashes::none("a"));
    }

    #[test]
    fn crashes_before_a_reboot_still_count() {
        let keyboard = Keyboard::new("across");
        assert!(keyboard.start("a"));
        assert!(keyboard.start("a"));
        keyboard.reboot();
        assert!(keyboard.start("a"));
        assert!(keyboard.start("a"));
        assert!(!keyboard.start("a"));
    }

    #[test]
    fn installing_a_receiver_is_not_a_crash_and_allows_our_driver_again() {
        let keyboard = Keyboard::new("installed");
        for _ in 0..=MAX_CRASHES {
            keyboard.start("a");
        }
        assert!(!keyboard.start("a"));
        assert!(keyboard.start("b"));
        assert!(keyboard.start("c"));
        assert_eq!(keyboard.records.saved().unwrap(), Some(Crashes::none("c")));
    }

    #[test]
    fn forgiven_crashes_no_longer_count() {
        let keyboard = Keyboard::new("forgiven");
        for _ in 0..MAX_CRASHES {
            assert!(keyboard.start("a"));
        }
        keyboard.records.save(&Crashes::none("a")).unwrap();
        for _ in 1..MAX_CRASHES {
            assert!(keyboard.start("a"));
        }
        assert!(!keyboard.start("a"));
    }

    #[test]
    fn unreadable_crashes_are_an_error() {
        let keyboard = Keyboard::new("unreadable");
        assert!(keyboard.start("a"));
        fs::write(&keyboard.records.crashes, "").unwrap();
        assert!(keyboard.records.crashes_at_start("a").is_err());
    }
}
