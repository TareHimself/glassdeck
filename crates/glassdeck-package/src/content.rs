//! A hash of what a package runs and shows, to tell whether two copies are the same. A source folder and
//! the `.deck` packed from it have the same one, whatever order their manifest's fields are in.

use std::collections::BTreeMap;
use std::fs::File;
use std::io::Read;
use std::path::Path;

use anyhow::{Context, Result, ensure};
use serde_json::Value;

use crate::entry::{EntryKind, EntryName};
use crate::folder::{deck_files, is_blank_script};
use crate::{Deck, DeckFormat, DeckManifest, EntryReader, Fnv, MANIFEST, format};

/// Manifest fields that don't change what a package runs or shows
const NOT_CONTENT: [&str; 2] = ["$schema", "preview_at"];

/// The content hash of a source folder, as its `.deck` would have.
pub fn content_hash(folder: &Path) -> Result<String> {
    let (source, text) = DeckManifest::read(folder)?;
    let manifest = source.manifest().with_context(|| format!("parsing {}", folder.join(MANIFEST).display()))?;
    let mut hash = ContentHash::new(&text)?;
    for (name, path) in deck_files(folder, &manifest)? {
        let mut file = File::open(&path).with_context(|| format!("opening {}", path.display()))?;
        let len = file.metadata().with_context(|| format!("reading {}", path.display()))?.len();
        hash.add(&name, len, &mut file).with_context(|| format!("reading {}", path.display()))?;
    }
    Ok(hash.finish())
}

impl Deck {
    /// The content hash, the same as that of the folder it was packed from.
    pub fn content_hash(&self) -> Result<String> {
        let mut names: Vec<&EntryName> = self.entries.keys().filter(|name| *name.kind() != EntryKind::Manifest).collect();
        names.sort_unstable_by(|a, b| a.as_str().cmp(b.as_str()));
        let mut hash = ContentHash::new(&self.bytes(MANIFEST)?)?;
        for name in names {
            if matches!(name.kind(), EntryKind::Script(_)) && self.text(name.as_str())?.is_none_or(|script| is_blank_script(&script)) {
                continue;
            }
            let entry = self.entries[name];
            hash.add(name.as_str(), entry.len, &mut EntryReader::new(self, entry)).with_context(|| format!("reading {name} in {}", self.id()))?;
        }
        Ok(hash.finish())
    }
}

/// A hash of `value` as JSON, whatever order its objects' keys are in.
pub fn json_hash(value: &impl serde::Serialize) -> Result<String> {
    let mut hash = Fnv::new();
    hash.add(sorted_json(&serde_json::to_value(value)?).as_bytes());
    Ok(hash.hex())
}

/// A hash of everything `data` has.
pub fn data_hash(mut data: impl Read) -> std::io::Result<String> {
    let mut hash = Fnv::new();
    hash.add_all(|buf| data.read(buf))?;
    Ok(hash.hex())
}

struct ContentHash(Fnv);

impl ContentHash {
    fn new(manifest: &[u8]) -> Result<Self> {
        let mut manifest = format::parse_manifest::<DeckFormat>(manifest)?;
        if let Value::Object(fields) = &mut manifest {
            fields.retain(|name, _| !NOT_CONTENT.contains(&name.as_str()));
        }
        let sorted = sorted_json(&manifest);
        let mut hash = Self(Fnv::new());
        hash.add(MANIFEST, sorted.len() as u64, &mut sorted.as_bytes())?;
        Ok(hash)
    }

    fn add(&mut self, name: &str, len: u64, data: &mut impl Read) -> Result<()> {
        self.0.add(&(name.len() as u64).to_le_bytes());
        self.0.add(name.as_bytes());
        self.0.add(&len.to_le_bytes());
        let read = self.0.add_all(|buf| data.read(buf))?;
        ensure!(read == len, "it changed while it was being read");
        Ok(())
    }

    fn finish(self) -> String {
        self.0.hex()
    }
}

/// Sorts every object's keys itself, as serde_json only does without its `preserve_order` feature, which
/// any dependency can turn on.
fn sorted_json(value: &Value) -> String {
    match value {
        Value::Object(fields) => {
            let fields: BTreeMap<&str, &Value> = fields.iter().map(|(name, value)| (name.as_str(), value)).collect();
            let fields: Vec<String> = fields.into_iter().map(|(name, value)| format!("{}:{}", Value::from(name), sorted_json(value))).collect();
            format!("{{{}}}", fields.join(","))
        }
        Value::Array(items) => format!("[{}]", items.iter().map(sorted_json).collect::<Vec<_>>().join(",")),
        _ => value.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::path::PathBuf;

    use super::*;
    use crate::tests::Scratch;
    use crate::pack_folder;

    const CLOCK: &str = r#"{ "format": 1, "api": "0.3.0", "id": "local.user.clock", "title": "Clock", "version": "1.0.0", "type": "widget", "details": { "format": 1, "size": { "w": 64, "h": 32 } } }"#;

    fn write(folder: &Path, name: &str, text: &str) {
        let path = folder.join(name);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }

    fn clock(scratch: &Scratch) -> PathBuf {
        let folder = scratch.0.join("clock");
        write(&folder, MANIFEST, CLOCK);
        write(&folder, "keyboard.luau", "return {}");
        write(&folder, "LICENSE", "MIT");
        write(&folder, "assets/host/zones.json", "{}");
        write(&folder, "assets/keyboard/face.svg", "<svg/>");
        folder
    }

    #[test]
    fn a_folder_and_its_deck_have_the_same_hash() {
        let scratch = Scratch::new("content-same");
        let folder = clock(&scratch);
        write(&folder, "host.luau", "-- nothing yet\n");
        write(&folder, "notes.txt", "not part of a deck");
        let hash = content_hash(&folder).unwrap();
        let deck = pack_folder(&folder, &scratch.0.join("clock.deck")).unwrap();
        assert_eq!(deck.content_hash().unwrap(), hash);
    }

    #[test]
    fn a_blank_script_in_a_deck_counts_as_none() {
        let scratch = Scratch::new("content-blank");
        let folder = clock(&scratch);
        let mut writer = crate::PackageWriter::<DeckFormat>::create(&scratch.0.join("blank.deck"), CLOCK.as_bytes()).unwrap();
        for (name, path) in deck_files(&folder, &DeckManifest::parse(CLOCK.as_bytes()).unwrap().manifest().unwrap()).unwrap() {
            writer.add_file(&name, &path).unwrap();
        }
        writer.add_bytes("host.luau", b"-- nothing yet\n").unwrap();
        assert_eq!(writer.finish().unwrap().content_hash().unwrap(), content_hash(&folder).unwrap());
    }

    #[test]
    fn what_doesnt_change_the_package_doesnt_change_its_hash() {
        let scratch = Scratch::new("content-ignored");
        let folder = clock(&scratch);
        let hash = content_hash(&folder).unwrap();
        let reordered = r#"{"$schema": "../manifest.schema.json", "preview_at": 2.5,
            "details": {"size": {"h": 32, "w": 64}, "format": 1}, "type": "widget",
            "version": "1.0.0", "title": "Clock", "id": "local.user.clock", "api": "0.3.0", "format": 1}"#;
        for (name, text) in [(MANIFEST, reordered), ("notes.txt", "a note"), ("preview.png", "a picture"), ("config.luau", "  \n"), (".glassdeck/host.d.luau", "x")] {
            write(&folder, name, text);
            assert_eq!(content_hash(&folder).unwrap(), hash, "{name}");
        }
    }

    #[test]
    fn every_other_edit_changes_it_and_undoing_one_changes_it_back() {
        let scratch = Scratch::new("content-edits");
        let folder = clock(&scratch);
        let hash = content_hash(&folder).unwrap();
        let edits = [
            (MANIFEST, CLOCK.replace("1.0.0", "1.0.1")),
            (MANIFEST, CLOCK.replace("\"w\": 64", "\"w\": 65")),
            (MANIFEST, CLOCK.replace("0.3.0", "0.1.0")),
            ("keyboard.luau", "return  {}".to_owned()),
            ("LICENSE", "Apache".to_owned()),
            ("assets/host/zones.json", "[]".to_owned()),
            ("assets/keyboard/face.svg", String::new()),
        ];
        for (name, text) in edits {
            let before = fs::read_to_string(folder.join(name)).unwrap();
            write(&folder, name, &text);
            assert_ne!(content_hash(&folder).unwrap(), hash, "{name}: {text}");
            write(&folder, name, &before);
            assert_eq!(content_hash(&folder).unwrap(), hash, "{name} put back");
        }

        write(&folder, "bridge.luau", "return 1");
        assert_ne!(content_hash(&folder).unwrap(), hash, "a new file");
        fs::remove_file(folder.join("bridge.luau")).unwrap();
        fs::rename(folder.join("assets/host/zones.json"), folder.join("assets/host/places.json")).unwrap();
        assert_ne!(content_hash(&folder).unwrap(), hash, "a renamed file");
    }

    #[test]
    fn bytes_cant_move_between_files_unnoticed() {
        let hash = |files: &[(&str, &str)]| {
            let mut hash = ContentHash::new(CLOCK.as_bytes()).unwrap();
            for (name, data) in files {
                hash.add(name, data.len() as u64, &mut data.as_bytes()).unwrap();
            }
            hash.finish()
        };
        // What comes before "c"'s contents, without its length
        let looks_like_c = format!("b{}c", "\u{1}\0\0\0\0\0\0\0");
        let all = [
            hash(&[("a", "bc")]),
            hash(&[("ab", "c")]),
            hash(&[("a", "b"), ("c", "")]),
            hash(&[("a", ""), ("bc", "")]),
            hash(&[("a", &looks_like_c)]),
        ];
        assert_eq!(all.iter().collect::<std::collections::BTreeSet<_>>().len(), all.len());
    }

    #[test]
    fn a_file_that_changes_while_its_read_isnt_hashed() {
        let mut hash = ContentHash::new(CLOCK.as_bytes()).unwrap();
        assert!(hash.add("a", 3, &mut &b"12"[..]).is_err());
        assert!(hash.add("a", 3, &mut &b"1234"[..]).is_err());
    }

    #[test]
    fn a_folder_that_cant_be_packed_has_no_hash() {
        let scratch = Scratch::new("content-unfinished");
        let folder = clock(&scratch);
        write(&folder, MANIFEST, r#"{ "format": 1, "id": "local.user.clock", "title": "Clock", "version": "1.0.0", "type": "widget" }"#);
        assert!(format!("{:#}", content_hash(&folder).unwrap_err()).contains("details"));
        assert!(content_hash(&scratch.0.join("gone")).is_err());
    }

    #[test]
    fn keys_are_sorted_at_every_level() {
        let value: Value = serde_json::from_str(r#"{"b": [{"d": 1, "c": "x\"y"}, null], "a": 2.5}"#).unwrap();
        assert_eq!(sorted_json(&value), r#"{"a":2.5,"b":[{"c":"x\"y","d":1},null]}"#);
    }
}
