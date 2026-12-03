//! The library's key effects: listing, making, editing, exporting and importing them. An effect's
//! folder is like a widget's: `manifest.json`, the same four scripts, and `assets/`.

use std::fs;
use std::path::{Path, PathBuf};

use glassdeck_package::{
    API, Deck, DeckFormat, DeckManifest, EffectArea, EffectDetails, EffectProgram, Kind, MANIFEST, OPTIONS_SCRIPT, HOST_SCRIPT, KEYBOARD_SCRIPT, PackageId, PackageType, Preview,
    QualifiedId, new_manifest, write_details,
};
use serde::{Deserialize, Serialize};
use serde_json::json;
use specta::Type;

use crate::library::{
    LibraryError, SCRIPTS, SourceEdit, SourceFile, UnreadablePackage, first_version, has_script, io, list_packages, manifest_text, read_manifest, read_sources,
    typed_folder, write_manifest, write_sources,
};

/// Where an effect draws each press, as the app shows it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum Draws {
    /// The key and two keys of room on every side
    AroundKey,
    WholeBoard,
}

impl From<EffectArea> for Draws {
    fn from(area: EffectArea) -> Self {
        match area {
            EffectArea::Key => Self::AroundKey,
            EffectArea::Board => Self::WholeBoard,
        }
    }
}

impl From<Draws> for EffectArea {
    fn from(draws: Draws) -> Self {
        match draws {
            Draws::AroundKey => Self::Key,
            Draws::WholeBoard => Self::Board,
        }
    }
}

#[derive(Clone, Debug, Serialize, Type)]
pub struct EffectSummary {
    pub id: String,
    pub title: String,
    pub version: String,
    pub draws: Draws,
    /// Seconds a press keeps drawing after its key comes up
    pub linger: f32,
    pub has_options: bool,
    pub runs_on_host: bool,
    /// Set if semver doesn't promise that it works on this API
    pub older_api: Option<crate::trial::OlderApi>,
}

#[derive(Clone, Debug, Deserialize, Type)]
pub struct NewEffect {
    pub title: String,
    pub id: String,
}

#[derive(Clone, Debug, Serialize, Type)]
pub struct EffectList {
    pub effects: Vec<EffectSummary>,
    pub unreadable: Vec<UnreadablePackage>,
}

/// An effect as the editor opens it: its summary and every script, a missing one as empty.
#[derive(Clone, Debug, Serialize, Type)]
pub struct EffectSource {
    pub effect: EffectSummary,
    pub files: Vec<SourceFile>,
}

/// What the effect editor saves: its scripts, title and version, and where and how long it draws.
#[derive(Clone, Debug, Deserialize, Type)]
pub struct EffectEdit {
    pub source: SourceEdit,
    pub draws: Draws,
    pub linger: f32,
}

/// A new effect's `keyboard.luau`: two outlines grow out from the key, and fade once it's up.
const STARTING_SCRIPT: &str = "local GROW_SECONDS = 0.15
local FADE_SECONDS = 0.3
local OUTLINES = { { reach = 0.3, alpha = 0.9 }, { reach = 0.75, alpha = 0.45 } }

script.on.draw_press(function(ui: Ui, press: Press)
    local fade = if press.released then 1 - press.released / FADE_SECONDS else 1
    if fade <= 0 then
        press.done()
        return
    end
    local key = press.key
    local grown = math.min(press.age / GROW_SECONDS, 1)
    for _, outline in OUTLINES do
        local out = key.h * outline.reach * grown
        local stroke = string.format(\"#7fe0a8%02x\", math.floor(outline.alpha * fade * 255))
        ui:rect(key.x - out, key.y - out, key.w + out * 2, key.h + out * 2, { radius = key.radius + out / 2, stroke = stroke, stroke_width = 2 })
    end
end)
";

/// What draws the effect in `folder`, if its manifest can be read as an effect's.
pub fn program_of(folder: &Path) -> Option<EffectProgram> {
    let (deck, _) = DeckManifest::read(folder).ok()?;
    deck.manifest().ok()?.effect().map(|details| details.program)
}

pub fn effect_folder(root: &Path, id: &str) -> Result<PathBuf, LibraryError> {
    typed_folder(root, id, PackageType::Effect)
}

fn summarize(folder: &Path) -> Result<Option<EffectSummary>, LibraryError> {
    let unreadable = |reason: String| LibraryError::Unreadable { folder: folder.display().to_string(), reason };
    if !folder.join(MANIFEST).is_file() {
        return Ok(None);
    }
    let (deck, _) = DeckManifest::read(folder).map_err(|e| unreadable(format!("{e:#}")))?;
    if deck.kind != PackageType::Effect {
        return Ok(None);
    }
    let checked = deck.manifest().map_err(|e| unreadable(format!("{e:#}")))?;
    let details = checked.effect().expect("its type is effect");
    Ok(Some(EffectSummary {
        id: QualifiedId::new(deck.kind, &deck.id).to_string(),
        title: deck.title.clone(),
        version: deck.version.to_string(),
        draws: details.area.into(),
        linger: details.linger,
        has_options: has_script(folder, OPTIONS_SCRIPT)?,
        runs_on_host: has_script(folder, HOST_SCRIPT)?,
        older_api: crate::trial::older_api(folder),
    }))
}

pub fn list_effects(root: &Path) -> Result<EffectList, LibraryError> {
    let (mut effects, unreadable) = list_packages(root, PackageType::Effect, summarize)?;
    effects.sort_by_key(|e| e.title.to_lowercase());
    Ok(EffectList { effects, unreadable })
}

/// Makes a new effect from its starting script, with the other three scripts empty.
pub fn create_effect(root: &Path, new: NewEffect) -> Result<EffectSummary, LibraryError> {
    let title = new.title.trim().to_owned();
    if title.is_empty() {
        return Err(LibraryError::InvalidTitle { reason: "Give the effect a title".into() });
    }
    let id = PackageId::parse(new.id.trim()).map_err(|e| LibraryError::InvalidId { reason: e.to_string() })?;
    let qualified = QualifiedId::new(PackageType::Effect, &id);
    let folder = root.join(qualified.as_str());
    if folder.exists() {
        return Err(LibraryError::AlreadyExists { id: qualified.to_string() });
    }
    let details = write_details::<DeckFormat>(&Kind::Effect(EffectDetails::starting(EffectProgram::Script))).expect("an effect's details serialize");
    let deck = new_manifest(&id, &title, &first_version(), Some(API), PackageType::Effect, Some(details));
    let staging = root.join(format!(".new-{}", qualified.as_str()));
    fs::create_dir_all(&staging).map_err(io(format!("creating {}", staging.display())))?;
    for (name, text) in [(MANIFEST, manifest_text(&deck)), (KEYBOARD_SCRIPT, STARTING_SCRIPT.to_owned()), (OPTIONS_SCRIPT, String::new()), (HOST_SCRIPT, String::new())] {
        let path = staging.join(name);
        fs::write(&path, text).map_err(io(format!("writing {}", path.display())))?;
    }
    fs::rename(&staging, &folder).map_err(io(format!("moving {} into place", folder.display())))?;
    summarize(&folder)?.ok_or_else(|| LibraryError::Unreadable { folder: folder.display().to_string(), reason: "the new effect didn't read back".into() })
}

pub fn read_effect(root: &Path, id: &str) -> Result<EffectSource, LibraryError> {
    let folder = effect_folder(root, id)?;
    let effect = summarize(&folder)?.ok_or(LibraryError::NotFound { id: id.to_owned() })?;
    Ok(EffectSource { effect, files: read_sources(&folder, &SCRIPTS)? })
}

/// Saves the editor's scripts, title and version, and where and how long the effect draws.
pub fn save_effect(root: &Path, id: &str, edit: EffectEdit) -> Result<EffectSummary, LibraryError> {
    let folder = effect_folder(root, id)?;
    write_effect(&folder, edit)?;
    summarize(&folder)?.ok_or(LibraryError::NotFound { id: id.to_owned() })
}

/// Writes the editor's scripts, title and version, and where and how long the effect draws, into an
/// effect's folder: the library's, or the preview's copy of it.
pub fn write_effect(folder: &Path, edit: EffectEdit) -> Result<(), LibraryError> {
    let unreadable = |reason: String| LibraryError::Unreadable { folder: folder.display().to_string(), reason };
    let (current, _) = DeckManifest::read(folder).map_err(|e| unreadable(format!("{e:#}")))?;
    let program = current.manifest().map_err(|e| unreadable(format!("{e:#}")))?.effect().map(|details| details.program).ok_or_else(|| unreadable("it isn't a key effect".into()))?;
    let details = EffectDetails::new(program, edit.draws.into(), edit.linger).map_err(|reason| LibraryError::InvalidEffect { reason })?;
    write_sources(folder, edit.source, &SCRIPTS)?;
    let mut deck = read_manifest(folder)?;
    let written = write_details::<DeckFormat>(&Kind::Effect(details)).expect("an effect's details serialize");
    deck.insert("details".into(), json!(written));
    write_manifest(folder, &deck)
}

pub fn export_effect(root: &Path, id: &str, out: &Path, preview: Option<&Preview>) -> Result<Deck, LibraryError> {
    let folder = effect_folder(root, id)?;
    glassdeck_package::pack_folder(&folder, out, preview).map_err(|e| LibraryError::Io { reason: format!("{e:#}") })
}

/// Unpacks an effect `.deck` as a source folder.
pub fn import_effect(root: &Path, deck: &Path) -> Result<EffectSummary, LibraryError> {
    let not_an_effect = |reason: String| LibraryError::NotAnEffect { reason };
    let package = Deck::open(deck).map_err(|e| not_an_effect(format!("{e:#}")))?;
    if package.manifest().effect().is_none() {
        return Err(not_an_effect(format!("{} isn't a key effect", package.manifest().id)));
    }
    let folder = root.join(package.id().as_str());
    if folder.exists() {
        return Err(LibraryError::AlreadyExists { id: package.id().to_string() });
    }
    let staging = root.join(format!(".new-{}", package.id()));
    if staging.exists() {
        fs::remove_dir_all(&staging).map_err(io(format!("clearing {}", staging.display())))?;
    }
    fs::create_dir_all(root).map_err(io(format!("creating {}", root.display())))?;
    package.unpack(&staging).map_err(|e| not_an_effect(format!("{e:#}")))?;
    fs::rename(&staging, &folder).map_err(io(format!("moving {} into place", folder.display())))?;
    summarize(&folder)?.ok_or(LibraryError::NotFound { id: package.id().to_string() })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scratch(name: &str) -> PathBuf {
        let root = std::env::temp_dir().join(format!("glassdeck-effects-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(&root).unwrap();
        root
    }

    #[test]
    fn a_new_effect_draws_around_its_key_and_saves_its_settings() {
        let root = scratch("new");
        let made = create_effect(&root, NewEffect { title: "Glow".into(), id: "local.user.glow".into() }).unwrap();
        assert_eq!((made.id.as_str(), made.draws, made.linger, made.has_options), ("effect.local.user.glow", Draws::AroundKey, 0.3, false));
        let opened = read_effect(&root, &made.id).unwrap();
        assert_eq!(opened.files.iter().map(|f| f.name.as_str()).collect::<Vec<_>>(), SCRIPTS);
        assert!(opened.files[0].text.contains("script.on.draw_press"));

        let source = SourceEdit { title: "Glow".into(), version: "1.1.0".into(), files: opened.files.clone() };
        let saved = save_effect(&root, &made.id, EffectEdit { source, draws: Draws::WholeBoard, linger: 1.5 }).unwrap();
        assert_eq!((saved.version.as_str(), saved.draws, saved.linger), ("1.1.0", Draws::WholeBoard, 1.5));
        let source = SourceEdit { title: "Glow".into(), version: "1.1.0".into(), files: opened.files };
        assert!(matches!(save_effect(&root, &made.id, EffectEdit { source, draws: Draws::AroundKey, linger: 20.0 }), Err(LibraryError::InvalidEffect { .. })));

        let listed = list_effects(&root).unwrap();
        assert_eq!(listed.effects.len(), 1);
        let deck = export_effect(&root, &made.id, &root.join("glow.deck"), None).unwrap();
        drop(deck);
        let other = scratch("import");
        assert_eq!(import_effect(&other, &root.join("glow.deck")).unwrap().draws, Draws::WholeBoard);
        fs::remove_dir_all(&root).unwrap();
        fs::remove_dir_all(&other).unwrap();
    }
}
