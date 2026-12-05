//! The decks and boards Apply hands glassdeckd, and what each was built from, so Apply only builds the
//! packages that changed. Files left as they are also let glassdeckd keep its copies without reading them.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};

use crate::stills::{FileStamp, source_files};

const RECORD: &str = "built.json";

/// What a package's deck and board are built from: its content, and the programs that build them.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Inputs {
    pub content_hash: String,
    pub builder: Vec<FileStamp>,
}

/// A file's size and modified time.
type Stamp = (u64, u128);

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct Built {
    inputs: Inputs,
    deck: Stamp,
    board: Stamp,
}

pub struct Outbox {
    folder: PathBuf,
    built: BTreeMap<String, Built>,
}

impl Outbox {
    pub fn open(folder: PathBuf) -> Result<Self> {
        let record = folder.join(RECORD);
        let built = match fs::read(&record) {
            Ok(bytes) => serde_json::from_slice(&bytes).with_context(|| format!("reading {}", record.display()))?,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => BTreeMap::new(),
            Err(e) => return Err(e).with_context(|| format!("reading {}", record.display())),
        };
        Ok(Self { folder, built })
    }

    pub fn folder(&self) -> &Path {
        &self.folder
    }

    /// Whether `deck` and `board` are still the files built for `id` from `inputs`.
    pub fn is_current(&self, id: &str, inputs: &Inputs, deck: &Path, board: &Path) -> Result<bool> {
        let Some(built) = self.built.get(id).filter(|built| built.inputs == *inputs) else { return Ok(false) };
        Ok(stamp(deck)? == Some(built.deck) && stamp(board)? == Some(built.board))
    }

    /// Notes that `deck` and `board`, as they are now, were built for `id` from `inputs`.
    pub fn record(&mut self, id: &str, inputs: Inputs, deck: &Path, board: &Path) -> Result<()> {
        let written = |path: &Path| stamp(path)?.with_context(|| format!("{} isn't there", path.display()));
        let built = Built { inputs, deck: written(deck)?, board: written(board)? };
        self.built.insert(id.to_owned(), built);
        Ok(())
    }

    pub fn save(&self) -> Result<()> {
        let record = self.folder.join(RECORD);
        let staging = record.with_extension("json.tmp");
        fs::write(&staging, serde_json::to_vec_pretty(&self.built)?).with_context(|| format!("writing {}", staging.display()))?;
        fs::rename(&staging, &record).with_context(|| format!("moving {} into place", record.display()))
    }
}

/// The programs that build decks and boards: this app, and the native libraries it loads.
pub fn builder(native: &Path) -> Result<Vec<FileStamp>> {
    let app = std::env::current_exe().context("finding the app")?;
    let (len, modified) = stamp(&app)?.context("the app isn't there")?;
    let mut programs = vec![(app.display().to_string(), len, modified)];
    programs.extend(source_files(native)?);
    Ok(programs)
}

fn stamp(path: &Path) -> Result<Option<Stamp>> {
    match fs::metadata(path) {
        Ok(meta) => {
            let modified = meta.modified()?.duration_since(UNIX_EPOCH).map_or(0, |d| d.as_millis());
            Ok(Some((meta.len(), modified)))
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e).with_context(|| format!("reading {}", path.display())),
    }
}

#[cfg(test)]
mod tests {
    use std::fs::File;
    use std::time::{Duration, SystemTime};

    use super::*;

    fn inputs(content_hash: &str) -> Inputs {
        Inputs { content_hash: content_hash.into(), builder: vec![("app".into(), 1, 2)] }
    }

    #[test]
    fn only_files_built_from_the_same_inputs_and_left_as_they_were_are_current() {
        let folder = std::env::temp_dir().join(format!("glassdeck-outbox-{}", std::process::id()));
        let _ = fs::remove_dir_all(&folder);
        fs::create_dir_all(&folder).unwrap();
        let (deck, board) = (folder.join("clock.deck"), folder.join("clock.board"));
        fs::write(&deck, "deck").unwrap();
        fs::write(&board, "board").unwrap();
        let mut outbox = Outbox::open(folder.clone()).unwrap();
        assert!(!outbox.is_current("clock", &inputs("a"), &deck, &board).unwrap(), "nothing recorded");

        outbox.record("clock", inputs("a"), &deck, &board).unwrap();
        outbox.save().unwrap();
        let outbox = Outbox::open(folder.clone()).unwrap();
        assert!(outbox.is_current("clock", &inputs("a"), &deck, &board).unwrap(), "after a restart");
        assert!(!outbox.is_current("clock", &inputs("b"), &deck, &board).unwrap(), "new content");
        let rebuilt = Inputs { builder: vec![("app".into(), 1, 3)], ..inputs("a") };
        assert!(!outbox.is_current("clock", &rebuilt, &deck, &board).unwrap(), "a new app");
        assert!(!outbox.is_current("other", &inputs("a"), &deck, &board).unwrap(), "another package");

        File::options().write(true).open(&board).unwrap().set_modified(SystemTime::now() + Duration::from_secs(5)).unwrap();
        assert!(!outbox.is_current("clock", &inputs("a"), &deck, &board).unwrap(), "a board written since");
        fs::remove_file(&deck).unwrap();
        assert!(!outbox.is_current("clock", &inputs("a"), &deck, &board).unwrap(), "a deck that's gone");
        fs::remove_dir_all(&folder).unwrap();
    }
}
