//! What the library has of each package, for the app to compare with what was last applied.

use std::collections::BTreeMap;
use std::path::Path;
use std::sync::{Arc, Mutex, PoisonError};

use anyhow::Result;
use glassdeck_package::content_hash;
use serde::Serialize;
use specta::Type;

use crate::library::{self, LibraryError};
use crate::stills::{FileStamp, source_files};

#[derive(Clone, Debug, PartialEq, Serialize, Type)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum LibraryCopy {
    Found { content_hash: String },
    /// It can't be packed as it is, so applying it says why
    Unusable,
    /// There's nothing to apply
    Missing,
}

struct Hashed {
    files: Vec<FileStamp>,
    hash: String,
}

/// Each package's content hash, with the files it's from. It's only worked out again if one changes.
#[derive(Clone, Default)]
pub struct LibraryCopies(Arc<Mutex<BTreeMap<String, Hashed>>>);

impl LibraryCopies {
    pub fn find(&self, root: &Path, ids: Vec<String>) -> Result<BTreeMap<String, LibraryCopy>, LibraryError> {
        let copy = |id: String| {
            // What was applied can still have ids from an older version
            let Ok(package) = library::parse_id(&id) else { return Ok((id, LibraryCopy::Missing)) };
            let copy = match library::package_folder(root, &package) {
                Ok(folder) => self.hash(&id, &folder.path).map_or_else(
                    |e| {
                        eprintln!("error: working out the content hash of {id}: {e:#}");
                        LibraryCopy::Unusable
                    },
                    |content_hash| LibraryCopy::Found { content_hash },
                ),
                Err(LibraryError::NotFound { .. }) => LibraryCopy::Missing,
                Err(e) => return Err(e),
            };
            Ok((id, copy))
        };
        ids.into_iter().map(copy).collect()
    }

    /// Locked while it hashes, so two checks at once don't both hash a large video.
    pub fn hash(&self, id: &str, folder: &Path) -> Result<String> {
        let mut known = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        // Listed first, so an edit made while it hashes is noticed next time
        let files = source_files(folder)?;
        if let Some(hashed) = known.get(id).filter(|hashed| hashed.files == files) {
            return Ok(hashed.hash.clone());
        }
        let hash = content_hash(folder)?;
        known.insert(id.to_owned(), Hashed { files, hash: hash.clone() });
        Ok(hash)
    }
}

#[cfg(test)]
mod tests {
    use std::fs::{self, File};
    use std::time::{Duration, SystemTime};

    use super::*;

    const CLOCK: &str = r#"{ "format": 1, "api": "0.3.0", "id": "local.user.clock", "title": "Clock", "version": "1.0.0", "type": "widget", "details": { "format": 1, "size": { "w": 64, "h": 32 } } }"#;

    #[test]
    fn an_id_from_an_older_version_is_missing_and_the_others_are_found() {
        let root = std::env::temp_dir().join(format!("glassdeck-copies-old-{}", std::process::id()));
        let clock = "widget.local.user.clock";
        fs::create_dir_all(root.join(clock)).unwrap();
        fs::write(root.join(clock).join("manifest.json"), CLOCK).unwrap();
        let found = LibraryCopies::default().find(&root, vec!["music".into(), clock.into()]).unwrap();
        assert_eq!(found["music"], LibraryCopy::Missing);
        assert!(matches!(found[clock], LibraryCopy::Found { .. }));
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn it_says_what_the_library_has_and_hashes_again_when_a_file_changes() {
        let root = std::env::temp_dir().join(format!("glassdeck-copies-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let (clock, gone) = ("widget.local.user.clock", "widget.local.user.gone");
        let folder = root.join(clock);
        let script = folder.join("keyboard.luau");
        fs::create_dir_all(&folder).unwrap();
        fs::write(folder.join("manifest.json"), CLOCK).unwrap();
        let write = |text: &str, time: SystemTime| {
            fs::write(&script, text).unwrap();
            File::options().write(true).open(&script).unwrap().set_modified(time).unwrap();
        };
        let copies = LibraryCopies::default();
        let find = |id: &str| copies.find(&root, vec![id.to_owned()]).unwrap().remove(id).unwrap();
        let now = || LibraryCopy::Found { content_hash: content_hash(&folder).unwrap() };
        let time = SystemTime::now() - Duration::from_secs(60);

        write("return 1", time);
        let first = find(clock);
        assert_eq!(first, now());
        write("return 2", time);
        assert_ne!(first, now());
        assert_eq!(find(clock), first, "it isn't read again while its files look the same");
        write("return 2", time + Duration::from_secs(1));
        assert_eq!(find(clock), now(), "a new time");
        write("return 34", time + Duration::from_secs(1));
        assert_eq!(find(clock), now(), "a new size");
        fs::write(folder.join("LICENSE"), "MIT").unwrap();
        assert_eq!(find(clock), now(), "a new file");

        fs::write(folder.join("manifest.json"), "{").unwrap();
        assert_eq!(find(clock), LibraryCopy::Unusable);
        fs::write(folder.join("manifest.json"), CLOCK).unwrap();
        assert_eq!(find(clock), now(), "it works again");
        assert_eq!(find(gone), LibraryCopy::Missing);
        assert_eq!(find("../elsewhere"), LibraryCopy::Missing, "it looks nowhere else");
        fs::remove_dir_all(&root).unwrap();
    }
}
