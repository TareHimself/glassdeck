//! The keyboard's keymap.json, read again when it changes, so the labels follow a remap.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime};

use anyhow::Result;
use glassdeck_layout::Variant;
use glassdeck_layout::keymap::Keymap;

const CHECK_EVERY: Duration = Duration::from_secs(2);

pub struct KeymapFile {
    path: PathBuf,
    variant: Variant,
    modified: Option<SystemTime>,
    checked: Instant,
}

impl KeymapFile {
    /// Watches `path` from now on; whatever it holds now is what the receiver started with.
    pub fn new(path: PathBuf, variant: Variant, now: Instant) -> Self {
        let modified = modified(&path);
        Self { path, variant, modified, checked: now }
    }

    /// The keymap again if the file changed since it was last read. One that can't be read is
    /// reported, and the labels stay as they are.
    pub fn reread(&mut self, now: Instant) -> Option<Keymap> {
        if now.saturating_duration_since(self.checked) < CHECK_EVERY {
            return None;
        }
        self.checked = now;
        let modified = modified(&self.path);
        if modified == self.modified {
            return None;
        }
        self.modified = modified;
        match read(&self.path, self.variant) {
            Ok(keymap) => {
                println!("Key labels: loaded {} again, because it changed", self.path.display());
                Some(keymap)
            }
            Err(e) => {
                eprintln!("error: reading the changed keymap {}: {e:#}; the labels stay as they were", self.path.display());
                None
            }
        }
    }
}

pub fn read(path: &Path, variant: Variant) -> Result<Keymap> {
    Keymap::parse(&std::fs::read_to_string(path)?, variant)
}

fn modified(path: &Path) -> Option<SystemTime> {
    std::fs::metadata(path).and_then(|m| m.modified()).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    const DEFAULT: &str = include_str!("../../glassdeck-layout/keymaps/default.json");

    fn touch(path: &Path, text: &str, at: SystemTime) {
        std::fs::write(path, text).unwrap();
        std::fs::File::options().write(true).open(path).unwrap().set_modified(at).unwrap();
    }

    #[test]
    fn a_changed_keymap_is_read_again_once_and_not_before_the_next_check() {
        let dir = std::env::temp_dir().join(format!("glassdeck-keymap-file-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("keymap.json");
        let then = SystemTime::now() - Duration::from_secs(60);
        touch(&path, DEFAULT, then);
        let start = Instant::now();
        let mut file = KeymapFile::new(path.clone(), Variant::Ansi, start);
        assert!(file.reread(start + CHECK_EVERY).is_none(), "unchanged");

        let remapped = DEFAULT.replacen("\"KC_ESCAPE\"", "\"KC_A\"", 1);
        assert_ne!(remapped, DEFAULT);
        touch(&path, &remapped, then + Duration::from_secs(1));
        assert!(file.reread(start + CHECK_EVERY + Duration::from_millis(10)).is_none(), "too soon to look");
        let keymap = file.reread(start + CHECK_EVERY * 2).expect("read again");
        assert_eq!(keymap.label(0, 0), "A");
        assert!(file.reread(start + CHECK_EVERY * 3).is_none(), "read once");

        touch(&path, "not json", then + Duration::from_secs(2));
        assert!(file.reread(start + CHECK_EVERY * 4).is_none(), "a broken keymap keeps the labels");
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
