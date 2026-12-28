//! The library's layers (`.layer.json` files) and key sets, as the Layers and Key sets screens show them.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use anyhow::anyhow;
use base64::Engine;

use glassdeck_key_layers::doc::{layer_file_name, placeable, DeclaredKeys, LayerFile, PlacedKey, SetSettings, LAYERS_FOLDER, LAYER_FORMAT};
use glassdeck_key_layers::FwLayer;
use glassdeck_layout::Variant;
use glassdeck_layout::key_id::KeyId;
use glassdeck_layout::keymap::Keymap;
use glassdeck_package::{json_hash, new_manifest, write_details, Deck, DeckFormat, DeckManifest, DesignedKey, Kind, KeySetDetails, PackageType, QualifiedId, API, CONFIG_SCRIPT, KEYBOARD_SCRIPT, MANIFEST};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value as Json};
use specta::Type;

use glassdeck_widget::key_set::{KeySet, NamedKey, ShownKey};

use crate::check::problem::json_message;
use crate::effect_preview::{LAYOUT, still_key};
use crate::logged::logged;
use crate::library::{self, create_package, write_files, NewPackage, failed, first_version, io, luau_string, manifest_text, LibraryError, SourceEdit, SourceFile, UnreadablePackage, Unopenable};
use crate::revision::{self, Saved};

pub(crate) const LAYER_EXTENSION: &str = ".layer.json";

/// A layer as the screens edit it: the file's fields, without its format.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Type)]
pub struct Layer {
    pub name: String,
    /// Each key set the layer uses, with its settings in this layer
    pub sets: BTreeMap<String, Map<String, Json>>,
    /// By the id of the key each goes on, as [`PanelLayout::slots`](crate::commands::theme::PanelLayout) names them
    pub slots: BTreeMap<String, Placed>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Type)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Placed {
    /// One of the set's scripted keys
    Action { set: String, id: String, options: Map<String, Json> },
    /// One of its designed keys
    Visual { set: String, id: String },
}

impl From<PlacedKey> for Placed {
    fn from(key: PlacedKey) -> Self {
        match key {
            PlacedKey::Action { set, id, options } => Self::Action { set, id, options },
            PlacedKey::Visual { set, id } => Self::Visual { set, id },
        }
    }
}

impl From<Placed> for PlacedKey {
    fn from(placed: Placed) -> Self {
        match placed {
            Placed::Action { set, id, options } => Self::Action { set, id, options },
            Placed::Visual { set, id } => Self::Visual { set, id },
        }
    }
}

#[derive(Clone, Debug, Serialize, Type)]
pub struct LayerItem {
    pub id: String,
    pub layer: Layer,
    /// The same as the applied layer's, until either changes
    pub content_hash: String,
}

#[derive(Clone, Debug, Serialize, Type)]
pub struct LayerList {
    pub layers: Vec<LayerItem>,
    pub unreadable: Vec<UnreadablePackage>,
}

impl From<LayerFile> for Layer {
    fn from(file: LayerFile) -> Self {
        Self {
            name: file.name,
            sets: file.sets.into_iter().map(|(id, settings)| (id, settings.options)).collect(),
            slots: file.slots.into_iter().map(|(key, placed)| (key, placed.into())).collect(),
        }
    }
}

impl From<Layer> for LayerFile {
    fn from(layer: Layer) -> Self {
        Self {
            format: LAYER_FORMAT,
            name: layer.name.trim().to_owned(),
            sets: layer.sets.into_iter().map(|(id, options)| (id, SetSettings { options })).collect(),
            slots: layer.slots.into_iter().map(|(key, placed)| (key, placed.into())).collect(),
        }
    }
}

fn layers_folder(root: &Path) -> PathBuf {
    root.join(LAYERS_FOLDER)
}

fn layer_path(root: &Path, id: &str) -> Result<PathBuf, LibraryError> {
    let name = layer_file_name(id).map_err(|e| LibraryError::InvalidId { reason: e.to_string() })?;
    Ok(layers_folder(root).join(name))
}

pub fn list_layers(root: &Path) -> Result<LayerList, LibraryError> {
    let folder = layers_folder(root);
    let entries = match fs::read_dir(&folder) {
        Ok(entries) => entries,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(LayerList { layers: Vec::new(), unreadable: Vec::new() }),
        Err(e) => return Err(io(format!("reading {}", folder.display()))(e)),
    };
    let (mut layers, mut unreadable) = (Vec::new(), Vec::new());
    for entry in entries {
        let path = entry.map_err(io(format!("reading {}", folder.display())))?.path();
        let Some(id) = path.file_name().and_then(|n| n.to_str()).and_then(|n| n.strip_suffix(LAYER_EXTENSION)).map(str::to_owned) else { continue };
        match usable_layer(&path) {
            Ok(file) => {
                let content_hash = json_hash(&file).map_err(failed("working out a layer's content hash"))?;
                layers.push(LayerItem { id, layer: file.into(), content_hash });
            }
            Err(why) => unreadable.push(UnreadablePackage { id, why }),
        }
    }
    layers.sort_by(|a, b| (a.layer.name.to_lowercase(), &a.id).cmp(&(b.layer.name.to_lowercase(), &b.id)));
    unreadable.sort_by(|a, b| a.id.cmp(&b.id));
    Ok(LayerList { layers, unreadable })
}

pub(crate) fn read_layer_file(path: &Path) -> anyhow::Result<LayerFile> {
    Ok(serde_json::from_str(&fs::read_to_string(path)?)?)
}

/// The layer at `path`, or why Glassdeck can't use it.
pub(crate) fn usable_layer(path: &Path) -> Result<LayerFile, Unopenable> {
    let doing = format!("reading {}", path.display());
    let file = read_layer_file(path).map_err(|e| {
        let why = e.downcast_ref().map_or(Unopenable::FilesUnreadable, |json| Unopenable::LayerMistake { reason: json_mistake(json) });
        logged(&doing, &e, why)
    })?;
    match file.slots.keys().find_map(|key| placeable(key).err()) {
        Some(e) => Err(logged(&doing, &anyhow!("{e}"), Unopenable::LayerMistake { reason: e.to_string() })),
        None => Ok(file),
    }
}

fn json_mistake(error: &serde_json::Error) -> String {
    format!("on line {}: {}", error.line(), json_message(error))
}

/// Saves `layer` as a new one named for it. Returns its id.
pub fn create_layer(root: &Path, layer: Layer) -> Result<String, LibraryError> {
    let _editing = library::editing();
    let id = free_layer_id(root, &layer.name)?;
    write_layer(root, &id, layer)?;
    Ok(id)
}

/// Saves over the layer `id` while its content hash is still `opened`, which is None once it was deleted.
/// Returns its new one.
pub fn save_layer(root: &Path, id: &str, opened: Option<&str>, layer: Layer) -> Result<String, LibraryError> {
    let _editing = library::editing();
    match layer_hash(&layer_path(root, id)?)? {
        now if now.as_deref() == opened => write_layer(root, id, layer),
        Some(revision) => Err(LibraryError::ChangedOnDisk { revision }),
        None => Err(LibraryError::DeletedOnDisk),
    }
}

/// The content hash of the layer at `path`, or of its text when that isn't a layer. None when there is no file.
fn layer_hash(path: &Path) -> Result<Option<String>, LibraryError> {
    let text = match fs::read(path) {
        Ok(text) => text,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(io(format!("reading {}", path.display()))(e)),
    };
    let hash = match serde_json::from_slice::<LayerFile>(&text) {
        Ok(layer) => json_hash(&layer),
        Err(_) => json_hash(&text),
    };
    hash.map(Some).map_err(failed("working out a layer's content hash"))
}

fn write_layer(root: &Path, id: &str, layer: Layer) -> Result<String, LibraryError> {
    if layer.name.trim().is_empty() {
        return Err(LibraryError::InvalidTitle { reason: "Give the layer a name".into() });
    }
    let path = layer_path(root, id)?;
    let file = LayerFile::from(layer);
    let folder = layers_folder(root);
    fs::create_dir_all(&folder).map_err(io(format!("creating {}", folder.display())))?;
    let text = serde_json::to_vec_pretty(&file).map_err(|e| failed("writing a layer")(e.into()))?;
    glassdeck_paths::write_atomically(&path, &text).map_err(|e| failed(&format!("writing {}", path.display()))(e.into()))?;
    json_hash(&file).map_err(failed("working out a layer's content hash"))
}

/// The layer's name as an id, with -2, -3 and on when that's taken.
fn free_layer_id(root: &Path, name: &str) -> Result<String, LibraryError> {
    let base = layer_id_of(name);
    for n in 1.. {
        let id = if n == 1 { base.clone() } else { format!("{base}-{n}") };
        if !layer_path(root, &id)?.exists() {
            return Ok(id);
        }
    }
    unreachable!("some suffix is free")
}

fn layer_id_of(name: &str) -> String {
    let mut id = String::new();
    for c in name.to_lowercase().chars() {
        if c.is_ascii_alphanumeric() {
            id.push(c);
        } else if !id.ends_with('-') && !id.is_empty() {
            id.push('-');
        }
    }
    let id = id.trim_end_matches('-').to_owned();
    if id.is_empty() { "layer".into() } else { id }
}

pub fn delete_layer(root: &Path, id: &str) -> Result<(), LibraryError> {
    let _editing = library::editing();
    let path = layer_path(root, id)?;
    if !path.is_file() {
        return Err(LibraryError::NotFound { id: id.to_owned() });
    }
    trash::delete(&path).map_err(|e| failed(&format!("moving {} to the Recycle Bin", path.display()))(e.into()))
}

/// One key a set offers, as the screens list it.
#[derive(Clone, Debug, PartialEq, Serialize, Type)]
pub struct SetKey {
    pub id: String,
    pub title: String,
    /// While it's shown, the slot's own code isn't sent
    pub prevents_default: bool,
    /// What a designed key shows. None for a key its script declares.
    pub design: Option<KeyDesign>,
}

/// A designed key's look: one of the set's keyboard resources, maybe tinted.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Type)]
pub struct KeyDesign {
    /// The resource's name, such as `icons/replay.svg`
    pub look: String,
    /// `#rrggbbaa`
    pub tint: Option<String>,
}

/// A designed key as the editor saves it.
#[derive(Clone, Debug, PartialEq, Deserialize, Type)]
pub struct DesignedKeyEdit {
    pub id: String,
    pub title: String,
    pub design: KeyDesign,
}

#[derive(Clone, Debug, PartialEq, Serialize, Type)]
pub struct KeySetSummary {
    pub id: String,
    pub title: String,
    pub version: String,
    pub keys: Vec<SetKey>,
    /// Why its keys can't be listed: its script failed before it declared them
    pub problem: Option<String>,
}

#[derive(Clone, Debug, Serialize, Type)]
pub struct KeySetList {
    pub sets: Vec<KeySetSummary>,
    pub unreadable: Vec<UnreadablePackage>,
}

/// The library's key sets, each with the keys its script declares.
pub fn list_key_sets(root: &Path, scratch: &Path) -> Result<KeySetList, LibraryError> {
    let (mut sets, unreadable) = library::list_packages(root, PackageType::KeySet, |folder| summarize_key_set(folder, scratch))?;
    sets.sort_by_key(|s| s.title.to_lowercase());
    Ok(KeySetList { sets, unreadable })
}

fn summarize_key_set(folder: &Path, scratch: &Path) -> Result<Option<KeySetSummary>, LibraryError> {
    if !folder.join(MANIFEST).is_file() {
        return Ok(None);
    }
    let (deck, _) = DeckManifest::read(folder).map_err(library::bad_manifest(folder))?;
    if deck.kind != PackageType::KeySet {
        return Ok(None);
    }
    let id = QualifiedId::new(deck.kind, &deck.id);
    let (keys, problem) = match declared(folder, &id, scratch) {
        Ok(keys) => (keys, None),
        Err(e) => (Vec::new(), Some(format!("{e:#}"))),
    };
    Ok(Some(KeySetSummary { id: id.to_string(), title: deck.title.clone(), version: deck.version.to_string(), keys, problem }))
}

/// Packs the folder and reads the keys its `config.luau` declares, then its designed keys, as glassdeckd does.
pub(crate) fn declared(folder: &Path, id: &QualifiedId, scratch: &Path) -> anyhow::Result<Vec<SetKey>> {
    in_own_folder(scratch, |own| declared_in(folder, id, own))
}

/// The same as a layer's checks need them.
pub(crate) fn declared_keys(folder: &Path, id: &QualifiedId, scratch: &Path) -> anyhow::Result<DeclaredKeys> {
    in_own_folder(scratch, |own| glassdeck_widget::key_set::declare(&packed(folder, id, own)?))
}

fn packed(folder: &Path, id: &QualifiedId, own: &Path) -> anyhow::Result<Rc<Deck>> {
    Ok(Rc::new(glassdeck_package::pack_folder(folder, &own.join(Deck::file_name(id)))?))
}

fn declared_in(folder: &Path, id: &QualifiedId, own: &Path) -> anyhow::Result<Vec<SetKey>> {
    let deck = packed(folder, id, own)?;
    let keys = glassdeck_widget::key_set::declare(&deck)?;
    let designed = match &deck.manifest().kind {
        Kind::KeySet(details) => details.designed.clone(),
        _ => Vec::new(),
    };
    let design_of = |id: &str| designed.iter().find(|d| d.id == id).map(|d| KeyDesign { look: d.look.clone(), tint: d.tint.clone() });
    Ok(keys.into_iter().map(|(id, key)| SetKey { design: design_of(&id), id, title: key.title().to_owned(), prevents_default: key.prevents_default() }).collect())
}

/// The scripts a key set's editor shows: `config.luau` declares the keys, and `keyboard.luau` runs them.
const SCRIPTS: [&str; 2] = [CONFIG_SCRIPT, KEYBOARD_SCRIPT];

#[derive(Clone, Debug, Serialize, Type)]
pub struct KeySetSource {
    pub key_set: KeySetSummary,
    pub files: Vec<SourceFile>,
    pub revision: String,
}

fn summarized(folder: &Path, id: &QualifiedId, scratch: &Path) -> Result<KeySetSummary, LibraryError> {
    summarize_key_set(folder, scratch)?.ok_or(LibraryError::NotFound { id: id.to_string() })
}

pub fn read_key_set(root: &Path, id: &QualifiedId, scratch: &Path) -> Result<KeySetSource, LibraryError> {
    let folder = library::typed_folder(root, id, PackageType::KeySet)?;
    let (files, revision) = revision::open(&folder, &SCRIPTS)?;
    Ok(KeySetSource { key_set: summarized(&folder, id, scratch)?, files, revision })
}

pub fn save_key_set(root: &Path, id: &QualifiedId, opened: &str, edit: SourceEdit, designed: Vec<DesignedKeyEdit>, scratch: &Path) -> Result<Saved<KeySetSummary>, LibraryError> {
    let folder = library::typed_folder(root, id, PackageType::KeySet)?;
    let designed = designed_details(designed)?;
    let revision = revision::save_over(&folder, &SCRIPTS, opened, || library::write_sources_and(&folder, edit, &SCRIPTS, |manifest| set_designed(manifest, &designed)))?;
    Ok(Saved { summary: summarized(&folder, id, scratch)?, revision })
}

fn set_designed(manifest: &mut Map<String, Json>, designed: &[DesignedKey]) -> Result<(), LibraryError> {
    let details = manifest.entry("details").or_insert_with(|| Json::Object(Map::new()));
    let Json::Object(details) = details else { return Err(failed("saving a key set")(anyhow!("the manifest's details aren't an object"))) };
    if designed.is_empty() {
        details.remove("designed");
    } else {
        details.insert("designed".into(), serde_json::to_value(designed).expect("designed keys serialize"));
    }
    Ok(())
}

/// The manifest's designed keys, each with an id and a title, no id twice.
fn designed_details(designed: Vec<DesignedKeyEdit>) -> Result<Vec<DesignedKey>, LibraryError> {
    let mut seen = std::collections::BTreeSet::new();
    designed
        .into_iter()
        .map(|key| {
            let (id, title) = (key.id.trim().to_owned(), key.title.trim().to_owned());
            if title.is_empty() {
                return Err(LibraryError::InvalidTitle { reason: "Give each designed key a title".into() });
            }
            if id.is_empty() || !seen.insert(id.clone()) {
                return Err(LibraryError::InvalidId { reason: format!("Each designed key needs its own id, and {id:?} isn't") });
            }
            Ok(DesignedKey { id, title, look: key.design.look, tint: key.design.tint })
        })
        .collect()
}

/// A key as the saved set draws it while it's held down, as a `data:` PNG URL. `w` and `h` are the key's size in pixels.
pub fn draw_pressed_key(root: &Path, id: &QualifiedId, key: &str, (w, h): (u32, u32), scratch: &Path) -> Result<String, LibraryError> {
    draw_alone(root, id, ShownKey { slot: 0, on: preview_key(), id: key.to_owned(), options: Arc::default(), set_options: Arc::default(), size: (w, h) }, true, scratch)
}

/// The key a layer puts something on, by its id, and whether Fn is held.
#[derive(Clone, Debug, Deserialize, Type)]
pub struct OnKey {
    pub id: String,
    pub with_fn: bool,
}

/// What a layer puts on a key, as it draws there, with that layer's values for its set.
pub fn draw_placed_key(root: &Path, on: &OnKey, placed: Placed, set_options: Map<String, Json>, size: (u32, u32), scratch: &Path) -> Result<String, LibraryError> {
    let placed = PlacedKey::from(placed);
    let set = library::parse_id(placed.set())?;
    let key = KeyId::parse(&on.id).map_err(|e| failed("finding the key to draw on")(e.into()))?;
    let on = named_key(key, if on.with_fn { FwLayer::Fn } else { FwLayer::Base });
    let id = placed.id().to_owned();
    let options = match placed {
        PlacedKey::Action { options, .. } => options,
        PlacedKey::Visual { .. } => Map::new(),
    };
    draw_alone(root, &set, ShownKey { slot: 0, on, id, options: Arc::new(options), set_options: Arc::new(set_options), size }, false, scratch)
}

/// The key a set's keys are drawn on when no layer has put them on one.
pub fn preview_key() -> NamedKey {
    named_key(KeyId::at(usize::from(still_key()), LAYOUT).expect("the preview's key is on the board"), FwLayer::Base)
}

fn named_key(id: KeyId, layer: FwLayer) -> NamedKey {
    let label = id.position(LAYOUT).map(|at| Keymap::default_for(LAYOUT).label(layer.keymap_layer(), at)).unwrap_or_default();
    NamedKey { id, label }
}

fn draw_alone(root: &Path, id: &QualifiedId, shown: ShownKey, pressed: bool, scratch: &Path) -> Result<String, LibraryError> {
    let folder = library::typed_folder(root, id, PackageType::KeySet)?;
    let png = alone_png(&folder, id, shown, pressed, scratch).map_err(failed("drawing a key"))?;
    Ok(format!("data:image/png;base64,{}", base64::engine::general_purpose::STANDARD.encode(png)))
}

fn alone_png(folder: &Path, id: &QualifiedId, shown: ShownKey, pressed: bool, scratch: &Path) -> anyhow::Result<Vec<u8>> {
    let drawn = with_board(folder, id, scratch, |installed| KeySet::draw_alone(installed, shown, pressed, glassdeck_widget::built_in_font()))?;
    Ok(drawn.encode_png()?)
}

/// A key's look as its set draws it, as a `data:` PNG URL.
#[derive(Clone, Debug, Serialize, Type)]
pub struct DrawnKey {
    pub key: String,
    pub face: String,
}

/// Every key of the saved set, each drawn once at `w` by `h` pixels.
pub fn draw_set_keys(root: &Path, id: &QualifiedId, (w, h): (u32, u32), scratch: &Path) -> Result<Vec<DrawnKey>, LibraryError> {
    let folder = library::typed_folder(root, id, PackageType::KeySet)?;
    let keys = declared(&folder, id, scratch).map_err(failed("reading a key set's keys"))?;
    let shown = keys
        .iter()
        .enumerate()
        .map(|(slot, key)| ShownKey { slot, on: preview_key(), id: key.id.clone(), options: Arc::default(), set_options: Arc::default(), size: (w, h) })
        .collect();
    let drawn = with_board(&folder, id, scratch, |installed| KeySet::draw_each(installed, shown, glassdeck_widget::built_in_font())).map_err(failed("drawing a key set"))?;
    drawn
        .into_iter()
        .map(|(key, pixmap)| Ok(DrawnKey { key, face: format!("data:image/png;base64,{}", base64::engine::general_purpose::STANDARD.encode(pixmap.encode_png()?)) }))
        .collect::<anyhow::Result<_>>()
        .map_err(failed("drawing a key set"))
}

/// Runs `run` in a new folder under `scratch`, then removes it: several keys of one set draw at once.
pub(crate) fn in_own_folder<T>(scratch: &Path, run: impl FnOnce(&Path) -> anyhow::Result<T>) -> anyhow::Result<T> {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let own = scratch.join(NEXT.fetch_add(1, Ordering::Relaxed).to_string());
    fs::create_dir_all(&own)?;
    let made = run(&own);
    let _ = fs::remove_dir_all(&own);
    made
}

/// Runs `run` on the folder packed and made into a board.
fn with_board<T>(folder: &Path, id: &QualifiedId, scratch: &Path, run: impl FnOnce(glassdeck_widget::Installed) -> anyhow::Result<T>) -> anyhow::Result<T> {
    in_own_folder(scratch, |own| on_board(folder, id, own, run))
}

fn on_board<T>(folder: &Path, id: &QualifiedId, own: &Path, run: impl FnOnce(glassdeck_widget::Installed) -> anyhow::Result<T>) -> anyhow::Result<T> {
    let deck_path = own.join(glassdeck_package::Deck::file_name(id));
    let deck = glassdeck_package::pack_folder(folder, &deck_path)?;
    let board = deck.write_board(&deck_path.with_extension("board"), glassdeck_package::NothingToCompile, glassdeck_package::BoardPictures::AsTheyAre)?;
    run(glassdeck_widget::Installed { package: Rc::new(board), modified: std::time::SystemTime::now() })
}

#[derive(Clone, Debug, Deserialize, Type)]
pub struct NewKeySet {
    pub title: String,
    pub id: String,
}

/// A new key set whose script declares one key that draws its title.
pub fn create_key_set(root: &Path, new: NewKeySet, scratch: &Path) -> Result<KeySetSummary, LibraryError> {
    let new = NewPackage::parse(PackageType::KeySet, &new.title, &new.id)?;
    let details = write_details::<DeckFormat>(&Kind::KeySet(KeySetDetails::default())).expect("a key set's details serialize");
    let manifest = new_manifest(&new.id, &new.title, &first_version(), Some(API), PackageType::KeySet, Some(details));
    let files = [(MANIFEST, manifest_text(&manifest)), (CONFIG_SCRIPT, starting_config(&new.title)), (KEYBOARD_SCRIPT, starting_script(&new.title))];
    let folder = create_package(root, &new, |folder| write_files(folder, files))?;
    summarize_key_set(&folder, scratch)?.ok_or_else(|| library::unreadable_files(&folder)(anyhow!("the new key set didn't read back")))
}

fn starting_config(title: &str) -> String {
    let title = luau_string(title);
    format!("action(\"main\", {title}, {{ prevents_default = true }})\n")
}

fn starting_script(title: &str) -> String {
    let title = luau_string(title);
    format!(
        "script.actions.main.on_draw(function(key: MainKey, ui: Ui)\n    ui:text({title}, {{ size = ui.size, font_size = ui.size.y * 0.25, align = \"center\" }})\nend)\n"
    )
}

/// The id a layer file has for each key on the panel, or None for an Fn key, which nothing can be put on.
pub fn placeable_ids(variant: Variant) -> Vec<Option<&'static str>> {
    let id = |key: KeyId| key.sends().map(|_| key.as_str());
    (0..).map_while(|position| KeyId::at(position, variant)).map(id).collect()
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn on_f7() -> OnKey {
        OnKey { id: "F7".into(), with_fn: false }
    }

    fn placed(set: &QualifiedId, action: &str, options: Json) -> Placed {
        Placed::Action { set: set.to_string(), id: action.into(), options: options.as_object().unwrap().clone() }
    }

    fn scratch(name: &str) -> PathBuf {
        let root = std::env::temp_dir().join(format!("glassdeck-key-layers-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        root
    }

    fn revision_of(root: &Path, id: &QualifiedId, scratch: &Path) -> String {
        read_key_set(root, id, scratch).unwrap().revision
    }

    #[test]
    fn a_layer_with_an_old_name_says_what_to_write_in_the_list_and_when_applied() {
        let root = scratch("old-layer");
        fs::create_dir_all(layers_folder(&root)).unwrap();
        let path = layers_folder(&root).join("music.layer.json");
        let on = |key: &str, field: &str| format!(r#"{{ "format": 1, "name": "Music", "sets": {{ "s": {{}} }}, "slots": {{ "{key}": {{ "set": "s", {field} }} }} }}"#);
        let action = r#""id": "play", "type": "action""#;
        for (text, says) in [
            (on("F7", r#""key": "play""#), "write \"id\" instead of \"key\""),
            (on("KC_F7", action), "KC_F7 isn't a key id: write F7"),
            (on("KC_F13", action), "F13 can only be sent"),
        ] {
            fs::write(&path, &text).unwrap();
            let listed = list_layers(&root).unwrap();
            assert!(listed.layers.is_empty());
            let Unopenable::LayerMistake { reason } = &listed.unreadable[0].why else { panic!("{:?}", listed.unreadable) };
            assert!(reason.contains(says), "{reason}");
            let applied = library::layer_key_sets(&library::layer_files(&root, &["music".to_owned()]).unwrap()).unwrap_err();
            assert_eq!(applied, LibraryError::Unreadable { id: "music".into(), why: Unopenable::LayerMistake { reason: reason.clone() } });
        }
        fs::write(&path, on("F7", action)).unwrap();
        assert_eq!(list_layers(&root).unwrap().layers.len(), 1);
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn layers_save_under_a_free_id_and_list_back() {
        let root = scratch("layers");
        let layer = Layer { name: "Music keys".into(), sets: BTreeMap::from([("key_set.local.user.media".into(), Map::new())]), slots: BTreeMap::from([
            ("F8".into(), Placed::Action { set: "key_set.local.user.media".into(), id: "play".into(), options: Map::new() }),
            ("F9".into(), Placed::Visual { set: "key_set.local.user.media".into(), id: "logo".into() }),
        ]) };
        assert_eq!(create_layer(&root, layer.clone()).unwrap(), "music-keys");
        assert_eq!(create_layer(&root, layer.clone()).unwrap(), "music-keys-2");
        let listed = list_layers(&root).unwrap();
        assert_eq!(listed.layers.iter().map(|l| l.id.as_str()).collect::<Vec<_>>(), ["music-keys", "music-keys-2"]);
        assert_eq!(listed.layers[0].layer, layer);
        assert!(save_layer(&root, "music-keys", Some(&listed.layers[0].content_hash), Layer { name: " ".into(), ..layer }).is_err(), "a name is needed");
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn a_layer_is_saved_only_over_the_version_that_was_opened() {
        let root = scratch("layer-revisions");
        let named = |name: &str| Layer { name: name.into(), sets: BTreeMap::new(), slots: BTreeMap::new() };
        let on_disk = || list_layers(&root).unwrap().layers.first().map(|item| (item.layer.name.clone(), item.content_hash.clone()));
        let id = create_layer(&root, named("Music")).unwrap();
        let (_, opened) = on_disk().unwrap();
        let saved = save_layer(&root, &id, Some(&opened), named("Louder")).unwrap();
        assert_eq!(on_disk().unwrap(), ("Louder".into(), saved.clone()));

        let stale = save_layer(&root, &id, Some(&opened), named("Mine"));
        assert!(matches!(stale, Err(LibraryError::ChangedOnDisk { revision }) if revision == saved));
        assert_eq!(on_disk().unwrap().0, "Louder", "a refused save writes nothing");

        fs::write(layer_path(&root, &id).unwrap(), b"{ broken \xff").unwrap();
        let Err(LibraryError::ChangedOnDisk { revision }) = save_layer(&root, &id, Some(&saved), named("Mine")) else { panic!("a broken layer is another version") };
        let saved = save_layer(&root, &id, Some(&revision), named("Mine")).unwrap();

        fs::remove_file(layer_path(&root, &id).unwrap()).unwrap();
        assert!(matches!(save_layer(&root, &id, Some(&saved), named("Mine")), Err(LibraryError::DeletedOnDisk)));
        assert!(on_disk().is_none());
        save_layer(&root, &id, None, named("Back")).unwrap();
        assert_eq!(on_disk().unwrap().0, "Back");
        fs::remove_dir_all(&root).unwrap();
    }

    /// The sample key sets in content/key-sets, copied into a library at `root`.
    fn sample_sets(root: &Path) {
        let content = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../content/key-sets");
        for name in ["media", "shortcuts"] {
            let folder = root.join(format!("key_set.local.user.{name}"));
            fs::create_dir_all(&folder).unwrap();
            for file in [MANIFEST, CONFIG_SCRIPT, KEYBOARD_SCRIPT] {
                fs::copy(content.join(name).join(file), folder.join(file)).unwrap();
            }
        }
    }

    #[test]
    fn the_sample_key_sets_draw_every_key_and_send_their_codes() {
        use glassdeck_layout::usage::{SendUsage, send_usage};
        let root = scratch("samples");
        let scratch = root.join(".scratch");
        sample_sets(&root);
        let listed = list_key_sets(&root, &scratch).unwrap();
        let keys_of = |title: &str| listed.sets.iter().find(|s| s.title == title).unwrap().keys.iter().map(|k| (k.id.clone(), k.prevents_default)).collect::<Vec<_>>();
        let preventing = |ids: &[&str]| ids.iter().map(|id| (id.to_string(), true)).collect::<Vec<_>>();
        assert_eq!(keys_of("Media"), preventing(&["mute", "next", "play", "prev", "vol_down", "vol_up"]));
        assert_eq!(keys_of("Shortcuts"), preventing(&["blank", "bright", "dim", "lock", "sleep"]));

        let code = |code: &str| send_usage(code).unwrap();
        let expected: [(&str, &str, Vec<SendUsage>); 10] = [
            ("media", "prev", vec![code("KC_MEDIA_PREV_TRACK")]),
            ("media", "play", vec![code("KC_MEDIA_PLAY_PAUSE")]),
            ("media", "next", vec![code("KC_MEDIA_NEXT_TRACK")]),
            ("media", "mute", vec![code("KC_AUDIO_MUTE")]),
            ("media", "vol_down", vec![code("KC_AUDIO_VOL_DOWN")]),
            ("media", "vol_up", vec![code("KC_AUDIO_VOL_UP")]),
            ("shortcuts", "lock", vec![code("KC_LEFT_GUI"), code("KC_L")]),
            ("shortcuts", "dim", vec![code("KC_BRIGHTNESS_DOWN")]),
            ("shortcuts", "bright", vec![code("KC_BRIGHTNESS_UP")]),
            ("shortcuts", "sleep", vec![code("KC_SYSTEM_SLEEP")]),
        ];
        for (set, key, held) in expected {
            let id = QualifiedId::parse(&format!("key_set.local.user.{set}")).unwrap();
            let folder = library::typed_folder(&root, &id, PackageType::KeySet).unwrap();
            let sends = with_board(&folder, &id, &scratch, |installed| {
                let mut running = KeySet::start(installed, None);
                running.show(vec![ShownKey { slot: 0, on: preview_key(), id: key.into(), options: Arc::default(), set_options: Arc::default(), size: (48, 48) }]);
                running.press(0, true);
                running.press(0, false);
                Ok(running.take_sends())
            })
            .unwrap();
            let downs: Vec<SendUsage> = sends.iter().filter(|s| s.down).map(|s| s.usage).collect();
            assert_eq!(downs, held, "{set}/{key} holds these down");
            assert_eq!(sends.iter().filter(|s| !s.down).count(), held.len(), "{set}/{key} lets them all go");
            let drawn = draw_set_keys(&root, &id, (48, 48), &scratch).unwrap();
            assert!(drawn.iter().all(|k| k.face.starts_with("data:image/png;base64,")), "{set} draws every key");
            for k in &drawn {
                let alone = draw_placed_key(&root, &on_f7(), placed(&id, &k.key, json!({})), Map::new(), (96, 96), &scratch).unwrap_or_else(|e| panic!("{set}/{} draws alone: {e:?}", k.key));
                assert!(alone.starts_with("data:image/png;base64,"), "{set}/{} draws alone", k.key);
            }
        }
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn one_set_draws_on_several_threads_at_once() {
        let root = scratch("at-once");
        let scratch = root.join(".scratch");
        sample_sets(&root);
        let id = QualifiedId::parse("key_set.local.user.media").unwrap();
        std::thread::scope(|threads| {
            for _ in 0..8 {
                threads.spawn(|| draw_placed_key(&root, &on_f7(), placed(&id, "play", json!({})), Map::new(), (16, 16), &scratch).unwrap());
            }
        });
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn a_new_key_set_lists_with_the_key_its_script_declares() {
        let root = scratch("sets");
        let made = create_key_set(&root, NewKeySet { title: "Spotify".into(), id: "local.user.spotify".into() }, &root.join(".scratch")).unwrap();
        assert_eq!(made.problem, None);
        assert_eq!(made.keys, [SetKey { id: "main".into(), title: "Spotify".into(), prevents_default: true, design: None }]);
        let listed = list_key_sets(&root, &root.join(".scratch")).unwrap();
        assert_eq!(listed.sets.iter().map(|s| s.id.as_str()).collect::<Vec<_>>(), ["key_set.local.user.spotify"]);
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn each_key_of_a_set_comes_back_drawn() {
        let root = scratch("drawn");
        let made = create_key_set(&root, NewKeySet { title: "Spotify".into(), id: "local.user.spotify".into() }, &root.join(".scratch")).unwrap();
        let drawn = draw_set_keys(&root, &QualifiedId::parse(&made.id).unwrap(), (16, 16), &root.join(".scratch")).unwrap();
        assert_eq!(drawn.iter().map(|k| k.key.as_str()).collect::<Vec<_>>(), ["main"]);
        assert!(drawn[0].face.starts_with("data:image/png;base64,"));
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn a_placed_key_draws_with_its_own_and_its_sets_options() {
        let root = scratch("placed");
        let scratch = root.join(".scratch");
        let made = create_key_set(&root, NewKeySet { title: "OBS".into(), id: "local.user.obs-placed".into() }, &scratch).unwrap();
        let id = QualifiedId::parse(&made.id).unwrap();
        let file = |name: &str, text: &str| SourceFile { name: name.into(), text: text.into() };
        let config = "option(\"accent\", field.color(color.hex(\"#ff0000\")))\naction(\"scene\", \"Scene\", nil, function() option(\"number\", field.number(1)) end)\n";
        let keyboard = "local accent = color.hex(\"#ff0000\")\nscript.on_options(function(options) accent = options.accent end)\nscript.actions.scene.on_draw(function(key, ui) ui:rect({ size = vector.create(ui.size.x, key.options.number), fill = accent }) end)\n";
        save_key_set(&root, &id, &revision_of(&root, &id, &scratch), SourceEdit { title: "OBS".into(), version: "1.0.0".into(), files: vec![file(CONFIG_SCRIPT, config), file(KEYBOARD_SCRIPT, keyboard)] }, Vec::new(), &scratch).unwrap();
        let draw = |options: Json, set_options: Json| draw_placed_key(&root, &on_f7(), placed(&id, "scene", options), set_options.as_object().unwrap().clone(), (16, 16), &scratch).unwrap();
        let none = serde_json::json!({});
        let plain = draw(none.clone(), none.clone());
        let together = draw_set_keys(&root, &id, (16, 16), &scratch).unwrap();
        assert_eq!(plain, together.iter().find(|k| k.key == "scene").unwrap().face);
        assert_ne!(plain, draw(serde_json::json!({ "number": 9 }), none.clone()), "the key's own option");
        assert_ne!(plain, draw(none, serde_json::json!({ "accent": "#00ff00ff" })), "the set's option");
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn a_saved_key_set_lists_the_keys_its_new_config_declares() {
        let root = scratch("edit");
        let scratch = root.join(".scratch");
        let made = create_key_set(&root, NewKeySet { title: "OBS".into(), id: "local.user.obs".into() }, &scratch).unwrap();
        let id = QualifiedId::parse(&made.id).unwrap();
        let read = read_key_set(&root, &id, &scratch).unwrap();
        assert_eq!(read.files.iter().map(|f| f.name.as_str()).collect::<Vec<_>>(), [CONFIG_SCRIPT, KEYBOARD_SCRIPT]);
        let config = "action(\"record\", \"Record\", { prevents_default = true })\naction(\"replay\", \"Replay\")\n";
        let edit = |text: &str| SourceEdit { title: "OBS".into(), version: "1.0.1".into(), files: vec![SourceFile { name: CONFIG_SCRIPT.into(), text: text.into() }] };
        let Saved { summary: saved, revision } = save_key_set(&root, &id, &read.revision, edit(config), Vec::new(), &scratch).unwrap();
        assert_eq!(saved.version, "1.0.1");
        assert_eq!(saved.keys, [SetKey { id: "record".into(), title: "Record".into(), prevents_default: true, design: None }, SetKey { id: "replay".into(), title: "Replay".into(), prevents_default: false, design: None }]);
        let broken = save_key_set(&root, &id, &revision, edit("error(\"no\")"), Vec::new(), &scratch).unwrap().summary;
        assert!(broken.problem.is_some(), "a config.luau that fails says why");
        assert!(read_key_set(&root, &QualifiedId::parse("widget.local.user.obs").unwrap(), &scratch).is_err(), "only key sets open here");
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn a_saved_key_set_keeps_its_designed_keys() {
        let root = scratch("designed");
        let scratch = root.join(".scratch");
        let made = create_key_set(&root, NewKeySet { title: "OBS".into(), id: "local.user.obs-designed".into() }, &scratch).unwrap();
        let id = QualifiedId::parse(&made.id).unwrap();
        let folder = library::typed_folder(&root, &id, PackageType::KeySet).unwrap();
        fs::create_dir_all(folder.join("assets/keyboard/icons")).unwrap();
        fs::write(folder.join("assets/keyboard/icons/replay.svg"), r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 4 4"><rect width="4" height="4" fill="#fff"/></svg>"##).unwrap();
        let empty = |name: &str| SourceFile { name: name.into(), text: String::new() };
        let edit = SourceEdit { title: "OBS".into(), version: "1.0.0".into(), files: vec![empty(CONFIG_SCRIPT), empty(KEYBOARD_SCRIPT)] };
        let design = KeyDesign { look: "icons/replay.svg".into(), tint: Some("#ff0000ff".into()) };
        let replay = DesignedKeyEdit { id: "replay".into(), title: "Replay".into(), design: design.clone() };
        let Saved { summary: saved, revision } = save_key_set(&root, &id, &revision_of(&root, &id, &scratch), edit.clone(), vec![replay], &scratch).unwrap();
        assert_eq!(saved.problem, None);
        assert_eq!(saved.keys, [SetKey { id: "replay".into(), title: "Replay".into(), prevents_default: false, design: Some(design.clone()) }]);
        assert!(draw_placed_key(&root, &on_f7(), placed(&id, "replay", json!({})), Map::new(), (24, 24), &scratch).unwrap().starts_with("data:image/png;base64,"));
        assert!(draw_placed_key(&root, &on_f7(), placed(&id, "gone", json!({})), Map::new(), (24, 24), &scratch).is_err(), "a key the set doesn't have");

        let twice = vec![
            DesignedKeyEdit { id: "a".into(), title: "A".into(), design: design.clone() },
            DesignedKeyEdit { id: "a".into(), title: "B".into(), design },
        ];
        assert!(matches!(save_key_set(&root, &id, &revision, edit.clone(), twice, &scratch), Err(LibraryError::InvalidId { .. })));
        assert!(save_key_set(&root, &id, &revision, edit, Vec::new(), &scratch).unwrap().summary.keys.is_empty(), "taking them all out empties the set");
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn a_key_set_whose_designed_keys_changed_on_disk_isnt_saved_over() {
        let root = scratch("designed-on-disk");
        let scratch = root.join(".scratch");
        let made = create_key_set(&root, NewKeySet { title: "OBS".into(), id: "local.user.obs-changed".into() }, &scratch).unwrap();
        let id = QualifiedId::parse(&made.id).unwrap();
        let folder = library::typed_folder(&root, &id, PackageType::KeySet).unwrap();
        let key = |tint: &str| DesignedKeyEdit { id: "replay".into(), title: "Replay".into(), design: KeyDesign { look: "replay.svg".into(), tint: Some(tint.into()) } };
        let edit = SourceEdit { title: "OBS".into(), version: "1.0.0".into(), files: Vec::new() };
        let red = save_key_set(&root, &id, &revision_of(&root, &id, &scratch), edit.clone(), vec![key("#ff0000ff")], &scratch).unwrap();

        let manifest = folder.join(MANIFEST);
        let theirs = fs::read_to_string(&manifest).unwrap().replace("#ff0000ff", "#00ff00ff");
        fs::write(&manifest, &theirs).unwrap();
        let stale = save_key_set(&root, &id, &red.revision, edit, vec![key("#0000ffff")], &scratch);
        assert!(matches!(stale, Err(LibraryError::ChangedOnDisk { .. })));
        assert_eq!(fs::read_to_string(&manifest).unwrap(), theirs);
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn every_key_but_fn_can_be_placed_on_by_its_id() {
        let ids = placeable_ids(Variant::Ansi);
        assert_eq!((ids.len(), ids[1], ids[14]), (85, Some("F1"), Some("Insert")));
        assert_eq!(ids.iter().enumerate().filter(|(_, id)| id.is_none()).map(|(i, _)| i).collect::<Vec<_>>(), [75, 80]);
        assert!(ids.iter().flatten().all(|id| glassdeck_key_layers::doc::placeable(id).is_ok()));
    }
}
