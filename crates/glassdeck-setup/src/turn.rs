//! Only one Glassdeck program on this PC uses the keyboard over USB at a time.

use std::fs::{self, File, TryLockError};
use std::path::Path;

use anyhow::{Context, Result};
use glassdeck_paths::DataFolder;

/// This PC's turn to use the keyboard, until it's dropped or the program ends.
pub struct Turn {
    _lock: File,
}

impl Turn {
    /// Waits while another program has the keyboard, after calling `on_wait`.
    pub fn wait(on_wait: impl FnOnce()) -> Result<Self> {
        let path = DataFolder::find()?.keyboard_lock();
        let lock = open(&path)?;
        if !try_lock(&lock, &path)? {
            on_wait();
            lock.lock().with_context(|| format!("locking {}", path.display()))?;
        }
        Ok(Self { _lock: lock })
    }

    /// `None` if another program has the keyboard.
    pub fn try_take() -> Result<Option<Self>> {
        Self::try_at(&DataFolder::find()?.keyboard_lock())
    }

    fn try_at(path: &Path) -> Result<Option<Self>> {
        let lock = open(path)?;
        Ok(try_lock(&lock, path)?.then_some(Self { _lock: lock }))
    }
}

fn open(path: &Path) -> Result<File> {
    if let Some(folder) = path.parent() {
        fs::create_dir_all(folder).with_context(|| format!("creating {}", folder.display()))?;
    }
    File::options()
        .create(true)
        .truncate(false)
        .write(true)
        .open(path)
        .with_context(|| format!("opening {}", path.display()))
}

fn try_lock(lock: &File, path: &Path) -> Result<bool> {
    match lock.try_lock() {
        Ok(()) => Ok(true),
        Err(TryLockError::WouldBlock) => Ok(false),
        Err(TryLockError::Error(e)) => Err(e).with_context(|| format!("locking {}", path.display())),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_one_holder_at_a_time() {
        let folder = std::env::temp_dir().join(format!("glassdeck-turn-{}", std::process::id()));
        let path = folder.join("keyboard.lock");
        let first = Turn::try_at(&path).unwrap();
        assert!(first.is_some());
        assert!(Turn::try_at(&path).unwrap().is_none());
        drop(first);
        assert!(Turn::try_at(&path).unwrap().is_some());
        fs::remove_dir_all(folder).unwrap();
    }
}
