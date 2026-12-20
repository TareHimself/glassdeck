//! Actuation points the user moved, kept in `key_actuations.json` in the app's folder. The key
//! scanner holds them in RAM only, so the app sends them again whenever it has lost them.

use std::collections::BTreeMap;
use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard, PoisonError};

use anyhow::{Context, Result, anyhow};
use glassdeck_paths::write_atomically;
use glassdeck_scanner_proto::usb::{ActuationOverride, KeyTravel, OverrideDepth};

const FILE: &str = "key_actuations.json";

/// Each moved key, by its place in keymap order.
pub type Moved = BTreeMap<u8, OverrideDepth>;

pub struct KeyActuations {
    file: PathBuf,
    current: Mutex<Result<Moved, String>>,
}

impl KeyActuations {
    /// `folder` is the app's own.
    pub fn open(folder: &Path) -> Self {
        let file = folder.join(FILE);
        let current = Mutex::new(read(&file).map_err(|e| format!("{e:#}")));
        Self { file, current }
    }

    pub fn get(&self) -> Result<Moved, String> {
        self.lock().clone()
    }

    /// Moves `key` to `to`, or back to the keymap's point with `None`, and saves that.
    pub fn save(&self, key: u8, to: Option<OverrideDepth>) -> Result<(), String> {
        let mut current = self.lock();
        let mut moved = current.clone()?;
        match to {
            Some(depth) => moved.insert(key, depth),
            None => moved.remove(&key),
        };
        write(&self.file, &moved).map_err(|e| format!("{e:#}"))?;
        *current = Ok(moved);
        Ok(())
    }

    fn lock(&self) -> MutexGuard<'_, Result<Moved, String>> {
        self.current.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// What the key scanner must be told so its actuation points match `moved`: keys it lost or holds
/// at another point, and keys it still moves that were put back.
pub fn out_of_step(moved: &Moved, keys: &[KeyTravel]) -> Vec<ActuationOverride> {
    keys.iter()
        .enumerate()
        .filter_map(|(at, key)| {
            let at = u8::try_from(at).ok()?;
            let to = moved.get(&at).copied();
            let in_step = match to {
                Some(depth) => key.overridden && key.actuation == depth.get(),
                None => !key.overridden,
            };
            (!in_step).then_some(ActuationOverride { key: at, to })
        })
        .collect()
}

fn read(file: &Path) -> Result<Moved> {
    let text = match fs::read(file) {
        Ok(text) => text,
        Err(e) if e.kind() == ErrorKind::NotFound => return Ok(Moved::new()),
        Err(e) => return Err(e).with_context(|| format!("reading {}", file.display())),
    };
    let saved: BTreeMap<u8, u16> = serde_json::from_slice(&text).with_context(|| format!("reading the actuation points in {}", file.display()))?;
    saved
        .into_iter()
        .map(|(key, depth)| {
            let depth = OverrideDepth::new(depth).ok_or_else(|| anyhow!("{} moves key {key} to {depth}, below {}", file.display(), OverrideDepth::MIN))?;
            Ok((key, depth))
        })
        .collect()
}

fn write(file: &Path, moved: &Moved) -> Result<()> {
    let saved: BTreeMap<u8, u16> = moved.iter().map(|(&key, depth)| (key, depth.get())).collect();
    write_atomically(file, &serde_json::to_vec_pretty(&saved)?)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use glassdeck_scanner_proto::usb::Release;

    use super::*;

    fn depth(value: u16) -> OverrideDepth {
        OverrideDepth::new(value).unwrap()
    }

    fn key(actuation: u16, overridden: bool) -> KeyTravel {
        KeyTravel { travel: 0, peak: 0, actuation, keymap_actuation: 571, release: Release::At(327), pressed: false, overridden }
    }

    #[test]
    fn only_keys_the_scanner_holds_differently_are_sent() {
        let moved = Moved::from([(1, depth(400)), (2, depth(450)), (3, depth(500))]);
        let keys = [key(571, true), key(400, true), key(571, false), key(480, true), key(571, false)];
        assert_eq!(
            out_of_step(&moved, &keys),
            [
                ActuationOverride { key: 0, to: None },
                ActuationOverride { key: 2, to: Some(depth(450)) },
                ActuationOverride { key: 3, to: Some(depth(500)) },
            ]
        );
    }

    #[test]
    fn moved_keys_are_kept_across_a_restart_and_a_bad_file_is_refused() {
        let folder = std::env::temp_dir().join(format!("glassdeck-key-actuations-{}", std::process::id()));
        let _ = fs::remove_dir_all(&folder);
        fs::create_dir_all(&folder).unwrap();
        let kept = KeyActuations::open(&folder);
        kept.save(55, Some(depth(400))).unwrap();
        kept.save(54, Some(depth(500))).unwrap();
        kept.save(54, None).unwrap();
        assert_eq!(KeyActuations::open(&folder).get(), Ok(Moved::from([(55, depth(400))])));
        fs::write(folder.join(FILE), r#"{ "55": 100 }"#).unwrap();
        assert!(KeyActuations::open(&folder).get().is_err());
        fs::remove_dir_all(&folder).unwrap();
    }
}
