//! Which version of a package's files this is: for an editor, what it opened, and for an import,
//! all of them.

use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

use anyhow::Context;
use glassdeck_package::{MANIFEST, PackageType, data_hash, json_hash};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};
use specta::Type;

use crate::library::{LibraryError, SourceFile, editing, failed, io, read_manifest, read_sources};
use crate::projects::files_of;

/// A larger file is only known by its hash and size.
const LARGEST_TEXT: u64 = 256 * 1024;

/// What a save answers with: the package as it is now, and the revision its editor saves over next.
#[derive(Clone, Debug, Serialize, Type)]
pub struct Saved<S> {
    pub summary: S,
    pub revision: String,
}

/// `names` in `folder` with a missing one as empty, and their revision.
pub(crate) fn open(folder: &Path, names: &[&str]) -> Result<(Vec<SourceFile>, String), LibraryError> {
    let manifest = read_manifest(folder)?;
    let files = read_sources(folder, names)?;
    let revision = revision_of(&manifest, &files)?;
    Ok((files, revision))
}

/// Runs `write` only while `names` in `folder` are still at the revision `opened`, and gives their new one.
/// If it fails, the files are put back, as what it did write would look like another program's change.
pub(crate) fn save_over(folder: &Path, names: &[&str], opened: &str, write: impl FnOnce() -> Result<(), LibraryError>) -> Result<String, LibraryError> {
    save_over_at(folder, names, opened, |disk, folder| disk.revision(folder), write)
}

/// As [`save_over`], for a `write` that needs nothing of the manifest that's there, so that one may be broken.
pub(crate) fn save_whole_over(folder: &Path, names: &[&str], opened: &str, write: impl FnOnce() -> Result<(), LibraryError>) -> Result<String, LibraryError> {
    save_over_at(folder, names, opened, |disk, folder| disk.revision_or_broken(folder), write)
}

/// The revision [`save_whole_over`] saves over.
pub(crate) fn whole(folder: &Path, names: &[&str]) -> Result<String, LibraryError> {
    OnDisk::read(folder, names)?.revision_or_broken(folder)
}

fn save_over_at(folder: &Path, names: &[&str], opened: &str, revision: fn(&OnDisk, &Path) -> Result<String, LibraryError>, write: impl FnOnce() -> Result<(), LibraryError>) -> Result<String, LibraryError> {
    let _editing = editing();
    let before = OnDisk::read(folder, names)?;
    let now = revision(&before, folder)?;
    if now != opened {
        return Err(LibraryError::ChangedOnDisk { revision: now });
    }
    if let Err(why) = write() {
        before.put_back(folder);
        return Err(why);
    }
    OnDisk::read(folder, names)?.revision(folder)
}

/// An editor's files as they are on disk, whatever is in them. None is a missing one.
struct OnDisk<'a> {
    files: Vec<(&'a str, Option<Vec<u8>>)>,
    manifest: Option<Vec<u8>>,
}

impl<'a> OnDisk<'a> {
    fn read(folder: &Path, names: &[&'a str]) -> Result<Self, LibraryError> {
        let files = names.iter().map(|name| Ok((*name, bytes_of(folder, name)?))).collect::<Result<_, LibraryError>>()?;
        Ok(Self { files, manifest: bytes_of(folder, MANIFEST)? })
    }

    fn revision(&self, folder: &Path) -> Result<String, LibraryError> {
        let files: Vec<SourceFile> = self.files.iter().map(|(name, bytes)| SourceFile { name: (*name).to_owned(), text: bytes_as_text(bytes) }).collect();
        revision_of(&read_manifest(folder)?, &files)
    }

    fn revision_or_broken(&self, folder: &Path) -> Result<String, LibraryError> {
        match self.revision(folder) {
            Err(LibraryError::Unreadable { .. }) => {
                let files: Vec<(&str, String)> = self.files.iter().map(|(name, bytes)| (*name, bytes_as_text(bytes))).collect();
                json_hash(&json!({ "broken": bytes_as_text(&self.manifest), "files": files })).map_err(failed("working out a package's revision"))
            }
            known => known,
        }
    }

    fn put_back(&self, folder: &Path) {
        for (name, before) in self.files.iter().map(|(name, bytes)| (*name, bytes)).chain([(MANIFEST, &self.manifest)]) {
            if bytes_of(folder, name).is_ok_and(|now| now == *before) {
                continue;
            }
            let path = folder.join(name);
            let done = before.as_ref().map_or_else(|| fs::remove_file(&path), |bytes| fs::write(&path, bytes));
            if let Err(e) = done {
                eprintln!("error: putting {} back after a save that failed: {e}", path.display());
            }
        }
    }
}

fn bytes_as_text(bytes: &Option<Vec<u8>>) -> String {
    match bytes.as_deref().map(std::str::from_utf8) {
        None => String::new(),
        Some(Ok(text)) => text.to_owned(),
        Some(Err(_)) => format!("not text: {bytes:?}"),
    }
}

fn bytes_of(folder: &Path, name: &str) -> Result<Option<Vec<u8>>, LibraryError> {
    let path = folder.join(name);
    match fs::read(&path) {
        Ok(bytes) => Ok(Some(bytes)),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(io(format!("reading {}", path.display()))(e)),
    }
}

/// A hash of only what the editor writes, so new pictures, a preview time or an API update don't count as changes.
fn revision_of(manifest: &Map<String, Value>, files: &[SourceFile]) -> Result<String, LibraryError> {
    let files: Vec<(&str, &str)> = files.iter().map(|f| (f.name.as_str(), f.text.as_str())).collect();
    let edited = json!({ "title": manifest.get("title"), "version": manifest.get("version"), "settings": edited_settings(manifest), "files": files });
    json_hash(&edited).map_err(failed("working out a package's revision"))
}

/// The details an editor saves: how an effect draws, a key set's designed keys, and a layer's sub-layers. The other
/// editors save none.
fn edited_settings(manifest: &Map<String, Value>) -> Option<&Value> {
    let kind = manifest.get("type")?;
    let edits_details = [PackageType::Effect, PackageType::KeySet, PackageType::Layer].iter().any(|t| *kind == json!(t));
    manifest.get("details").filter(|_| edits_details)
}

/// All files of a package at one moment, by name.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Contents(BTreeMap<String, FileContent>);

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FileContent {
    pub hash: String,
    /// None for a large file, a picture and the like
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
}

impl Contents {
    pub fn read(package: &Path) -> anyhow::Result<Self> {
        files_of(package)?.into_iter().map(|(name, path)| Ok((name.clone(), FileContent::read(&name, &path)?))).collect::<anyhow::Result<_>>().map(Self)
    }

    /// Stands for exactly these files.
    pub fn revision(&self) -> String {
        let hashes: BTreeMap<&str, &str> = self.0.iter().map(|(name, file)| (name.as_str(), file.hash.as_str())).collect();
        json_hash(&hashes).expect("names and hashes serialize")
    }

    pub fn names(&self) -> impl Iterator<Item = &str> {
        self.0.keys().map(String::as_str)
    }

    pub fn file(&self, name: &str) -> Option<&FileContent> {
        self.0.get(name)
    }

    #[cfg(test)]
    pub fn of_text(text: &str) -> Self {
        Self([("keyboard.luau".to_owned(), FileContent { hash: text.to_owned(), text: Some(text.to_owned()) })].into())
    }
}

impl FileContent {
    fn read(name: &str, path: &Path) -> anyhow::Result<Self> {
        let reading = || format!("reading {}", path.display());
        // The app saves with its own line endings, which isn't a change to the text
        let text = text_of(path)?.map(|text| text.replace("\r\n", "\n"));
        let hash = match (settings_in(name, text.as_deref()), &text) {
            (Some(settings), _) => json_hash(&settings)?,
            (None, Some(text)) => data_hash(text.as_bytes()).with_context(reading)?,
            (None, None) => fs::File::open(path).and_then(data_hash).with_context(reading)?,
        };
        Ok(Self { hash, text })
    }
}

/// A manifest, which the app writes again in its own layout, so only what it says counts.
fn settings_in(name: &str, text: Option<&str>) -> Option<Value> {
    text.filter(|_| name == MANIFEST).and_then(|text| serde_json::from_str(text).ok())
}

/// The file's text, or None for one that is large or isn't text.
pub fn text_of(path: &Path) -> anyhow::Result<Option<String>> {
    let reading = || format!("reading {}", path.display());
    if fs::metadata(path).with_context(reading)?.len() > LARGEST_TEXT {
        return Ok(None);
    }
    let bytes = fs::read(path).with_context(reading)?;
    Ok(String::from_utf8(bytes).ok().filter(|text| !text.contains('\0')))
}

#[cfg(test)]
mod tests {

    use glassdeck_package::QualifiedId;

    use super::*;
    use crate::backgrounds::{NewBackground, NewContent, create_background, read_canvas, save_canvas, set_preview_time};
    use crate::effects::{EffectEdit, NewEffect, Program, create_effect, read_effect, save_effect};
    use crate::library::{SourceEdit, write_manifest};

    #[test]
    fn new_pictures_a_preview_time_or_an_api_update_dont_stop_a_save() {
        let root = std::env::temp_dir().join(format!("glassdeck-revision-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        create_background(&root, NewBackground { title: "Aurora".into(), id: "local.user.aurora".into(), content: NewContent::Canvas }).unwrap();
        create_effect(&root, NewEffect { title: "Glow".into(), id: "local.user.glow".into(), program: Program::Script }).unwrap();
        let (aurora, glow) = (QualifiedId::parse("background.local.user.aurora").unwrap(), QualifiedId::parse("effect.local.user.glow").unwrap());
        let canvas = read_canvas(&root, &aurora).unwrap();
        let effect = read_effect(&root, &glow).unwrap();

        set_preview_time(&root, &aurora, 4.5).unwrap();
        for id in [&aurora, &glow] {
            let folder = root.join(id.to_string());
            fs::create_dir_all(folder.join("assets/keyboard")).unwrap();
            fs::write(folder.join("assets/keyboard/icon.png"), b"a new picture").unwrap();
            let mut manifest = read_manifest(&folder).unwrap();
            manifest.insert("api".into(), json!("0.0.1"));
            write_manifest(&folder, &manifest).unwrap();
        }

        let edit = |title: &str, files: &[SourceFile]| SourceEdit { title: title.into(), version: "1.1.0".into(), files: files.to_vec() };
        let saved = save_canvas(&root, &aurora, &canvas.revision, edit("Dawn", &canvas.files)).unwrap();
        assert_eq!(saved.summary.title, "Dawn");
        let glowing = EffectEdit { source: edit("Shine", &effect.files), draws: effect.effect.draws, linger: effect.effect.linger };
        assert_eq!(save_effect(&root, &glow, &effect.revision, glowing).unwrap().summary.title, "Shine");
        let stale = save_canvas(&root, &aurora, &canvas.revision, edit("Dusk", &canvas.files));
        assert!(matches!(stale, Err(LibraryError::ChangedOnDisk { revision }) if revision == saved.revision));
        fs::remove_dir_all(&root).unwrap();
    }

    fn scratch(name: &str) -> std::path::PathBuf {
        let root = std::env::temp_dir().join(format!("glassdeck-revision-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        root
    }

    fn edit_of(effect: &crate::effects::EffectSource, title: &str) -> EffectEdit {
        let source = SourceEdit { title: title.into(), version: "1.1.0".into(), files: effect.files.clone() };
        EffectEdit { source, draws: effect.effect.draws, linger: effect.effect.linger }
    }

    fn effect_in(root: &Path, program: Program) -> QualifiedId {
        create_effect(root, NewEffect { title: "Glow".into(), id: "local.user.glow".into(), program }).unwrap();
        QualifiedId::parse("effect.local.user.glow").unwrap()
    }

    #[test]
    fn each_thing_an_editor_saves_counts_as_changed() {
        let root = scratch("edited");
        let glow = effect_in(&root, Program::Script);
        let folder = root.join(glow.to_string());
        let as_made = read_manifest(&folder).unwrap();
        let mut lingering = as_made["details"].clone();
        lingering["linger"] = json!(2.5);
        let changes: [(&str, Value); 3] = [("title", json!("Theirs")), ("version", json!("9.0.0")), ("details", lingering)];
        for (name, value) in changes {
            let opened = read_effect(&root, &glow).unwrap();
            let mut manifest = as_made.clone();
            assert!(manifest.insert(name.into(), value).is_some(), "a manifest has {name}");
            write_manifest(&folder, &manifest).unwrap();
            assert!(matches!(save_effect(&root, &glow, &opened.revision, edit_of(&opened, "Mine")), Err(LibraryError::ChangedOnDisk { .. })), "{name}");
            write_manifest(&folder, &as_made).unwrap();
            assert_eq!(read_effect(&root, &glow).unwrap().revision, opened.revision);
        }
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    #[cfg(windows)]
    fn a_save_that_fails_halfway_writes_nothing_and_can_be_tried_again() {
        use std::os::windows::fs::OpenOptionsExt;
        const OTHERS_MAY_READ: u32 = 1;
        let root = scratch("halfway");
        let glow = effect_in(&root, Program::Script);
        let folder = root.join(glow.to_string());
        let effect = read_effect(&root, &glow).unwrap();
        let mut edit = edit_of(&effect, "Mine");
        for file in &mut edit.source.files {
            file.text = format!("-- mine: {}", file.name);
        }
        let before = Contents::read(&folder).unwrap().revision();
        let held = fs::File::options().read(true).share_mode(OTHERS_MAY_READ).open(folder.join("host.luau")).unwrap();
        assert!(matches!(save_effect(&root, &glow, &effect.revision, edit.clone()), Err(LibraryError::Io)));
        assert_eq!(Contents::read(&folder).unwrap().revision(), before);
        drop(held);
        assert_eq!(save_effect(&root, &glow, &effect.revision, edit).unwrap().summary.title, "Mine");
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn a_script_on_disk_that_isnt_text_can_be_saved_over() {
        let root = scratch("not-text");
        let glow = effect_in(&root, Program::Script);
        let effect = read_effect(&root, &glow).unwrap();
        let script = root.join(glow.to_string()).join("keyboard.luau");
        fs::write(&script, [b'-', b'-', 0xff]).unwrap();
        let Err(LibraryError::ChangedOnDisk { revision }) = save_effect(&root, &glow, &effect.revision, edit_of(&effect, "Mine")) else { panic!("it changed") };
        save_effect(&root, &glow, &revision, edit_of(&effect, "Mine")).unwrap();
        assert_eq!(fs::read_to_string(&script).unwrap(), effect.files[0].text);
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn saving_an_effect_over_one_of_the_other_kind_makes_it_yours_again() {
        for (mine, theirs) in [(Program::Shader, Program::Script), (Program::Script, Program::Shader)] {
            let root = scratch("other-kind");
            let glow = effect_in(&root, mine);
            let opened = read_effect(&root, &glow).unwrap();
            fs::remove_dir_all(&root).unwrap();
            effect_in(&root, theirs);
            let Err(LibraryError::ChangedOnDisk { revision }) = save_effect(&root, &glow, &opened.revision, edit_of(&opened, "Mine")) else { panic!("it changed") };
            save_effect(&root, &glow, &revision, edit_of(&opened, "Mine")).unwrap();
            let saved = read_effect(&root, &glow).unwrap();
            assert_eq!(saved.effect.program, mine);
            assert_eq!(json!(saved.files), json!(opened.files));
            fs::remove_dir_all(&root).unwrap();
        }
    }

    #[test]
    fn a_shader_that_a_script_effect_keeps_beside_it_stays_after_a_save() {
        let root = scratch("kept-shader");
        let glow = effect_in(&root, Program::Script);
        let shader = root.join(glow.to_string()).join("effect.slang");
        fs::write(&shader, "// for later").unwrap();
        let effect = read_effect(&root, &glow).unwrap();
        save_effect(&root, &glow, &effect.revision, edit_of(&effect, "Mine")).unwrap();
        assert_eq!(fs::read_to_string(&shader).unwrap(), "// for later");
        fs::remove_dir_all(&root).unwrap();
    }
}
