//! Remembers what a project folder last had from the library, to tell the user's changes from an AI's.

use std::collections::BTreeMap;
use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, ensure};
use glassdeck_package::QualifiedId;
use serde::{Deserialize, Serialize};

use crate::check::project::sorted_paths;
use crate::revision::Contents;

const FORMAT: u32 = 1;

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Record {
    format: u32,
    folder: PathBuf,
    /// By id
    items: BTreeMap<String, Contents>,
}

impl Record {
    /// `folder`'s in `imports`. One that can't be read counts as none, which only makes an import stop more often.
    pub fn of(imports: &Path, folder: &Path) -> Result<Self> {
        forget_gone(imports)?;
        let file = file_of(imports, folder)?;
        let new = Self { format: FORMAT, folder: folder.to_owned(), items: BTreeMap::new() };
        if !file.is_file() {
            return Ok(new);
        }
        Ok(read(&file).unwrap_or_else(|e| {
            eprintln!("error: couldn't read {}, so Glassdeck starts a new one: {e:#}", file.display());
            new
        }))
    }

    pub fn last(&self, id: &QualifiedId) -> Option<&Contents> {
        self.items.get(id.as_str())
    }

    pub fn with(mut self, items: impl IntoIterator<Item = (String, Contents)>) -> Self {
        self.items.extend(items);
        self
    }

    pub fn save(&self, imports: &Path) -> Result<()> {
        let text = serde_json::to_vec(self).context("writing a project's record")?;
        glassdeck_paths::write_atomically(&file_of(imports, &self.folder)?, &text).context("saving a project's record")
    }
}

fn file_of(imports: &Path, folder: &Path) -> Result<PathBuf> {
    let name = glassdeck_package::data_hash(folder.as_os_str().as_encoded_bytes()).context("naming a project's record")?;
    Ok(imports.join(format!("{name}.json")))
}

fn read(file: &Path) -> Result<Record> {
    let record: Record = serde_json::from_slice(&fs::read(file)?)?;
    ensure!(record.format == FORMAT, "its format is {}, not {FORMAT}", record.format);
    Ok(record)
}

/// Deletes the records of folders that are gone. One on a drive that isn't there now may come back.
fn forget_gone(imports: &Path) -> Result<()> {
    if !imports.is_dir() {
        return Ok(());
    }
    for file in sorted_paths(imports)? {
        let Ok(record) = read(&file) else { continue };
        let drive_is_there = record.folder.ancestors().last().is_some_and(Path::exists);
        if drive_is_there && !record.folder.exists() {
            match fs::remove_file(&file) {
                Err(e) if e.kind() != ErrorKind::NotFound => return Err(e).with_context(|| format!("deleting {}", file.display())),
                _ => {}
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_record_goes_with_its_project_folder() {
        let room = std::env::temp_dir().join(format!("glassdeck-record-{}", std::process::id()));
        let _ = fs::remove_dir_all(&room);
        let (imports, kept, gone) = (room.join("imports"), room.join("kept"), room.join("gone"));
        let item = QualifiedId::parse("layer.local.user.music").unwrap();
        for folder in [&kept, &gone] {
            fs::create_dir_all(folder).unwrap();
            Record::of(&imports, folder).unwrap().with([("layer.local.user.music".to_owned(), Contents::default())]).save(&imports).unwrap();
        }
        assert!(Record::of(&imports, &gone).unwrap().last(&item).is_some());
        fs::remove_dir(&gone).unwrap();
        assert!(Record::of(&imports, &kept).unwrap().last(&item).is_some());
        assert_eq!(fs::read_dir(&imports).unwrap().count(), 1);
        fs::write(file_of(&imports, &kept).unwrap(), "{").unwrap();
        assert!(Record::of(&imports, &kept).unwrap().last(&item).is_none(), "one that can't be read counts as none");
        fs::remove_dir_all(&room).unwrap();
    }
}
