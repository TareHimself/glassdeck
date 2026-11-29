use std::fs::{File, TryLockError};
use std::path::Path;

use anyhow::{Context, Result};

const LOCK: &str = ".glassdeck-keyboard.lock";

/// This PC's turn to use the keyboard, until it's dropped or the process ends.
pub struct Turn {
    _lock: File,
}

impl Turn {
    /// Waits while another `glassdeck` command has the keyboard.
    pub fn wait() -> Result<Self> {
        // Not in AppData: Windows gives programs started by packaged apps a copy of their own.
        let home = std::env::home_dir().context("this user has no home folder")?;
        let path = home.join(LOCK);
        let lock = open(&path)?;
        if !try_lock(&lock, &path)? {
            println!("another glassdeck command is using the keyboard; waiting for it to finish");
            lock.lock().with_context(|| format!("locking {}", path.display()))?;
        }
        Ok(Self { _lock: lock })
    }
}

fn open(path: &Path) -> Result<File> {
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
        let path = std::env::temp_dir().join(format!("glassdeck-turn-{}", std::process::id()));
        let first = open(&path).unwrap();
        let second = open(&path).unwrap();
        assert!(try_lock(&first, &path).unwrap());
        assert!(!try_lock(&second, &path).unwrap());
        drop(first);
        assert!(try_lock(&second, &path).unwrap());
        drop(second);
        std::fs::remove_file(path).unwrap();
    }
}
