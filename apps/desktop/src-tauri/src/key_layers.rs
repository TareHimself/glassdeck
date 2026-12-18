//! The library's layers (`.layer.json` files) and key sets, as the Layers and Key sets screens show them.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::atomic::{AtomicU64, Ordering};

use base64::Engine;

use glassdeck_key_layers::doc::{layer_file_name, LayerFile, PlacedKey, SetSettings, LAYERS_FOLDER, LAYER_FORMAT};
use glassdeck_layout::keymap::{KeyAction, Keymap};
use glassdeck_package::{new_manifest, write_details, DeckFormat, DeckManifest, DesignedKey, Kind, KeySetDetails, PackageId, PackageType, QualifiedId, API, CONFIG_SCRIPT, KEYBOARD_SCRIPT, MANIFEST};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value as Json};
use specta::Type;

use crate::library::{self, first_version, io, luau_string, manifest_text, LibraryError, SourceEdit, SourceFile, UnreadablePackage};

const LAYER_EXTENSION: &str = ".layer.json";

/// A layer as the screens edit it: the file's fields, without its format.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Type)]
pub struct Layer {
    pub name: String,
    /// Each key set the layer uses, with its settings in this layer
    pub sets: BTreeMap<String, Map<String, Json>>,
    /// By slot name, as [`PanelLayout::slots`](crate::PanelLayout) names them
    pub slots: BTreeMap<String, Placed>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Type)]
pub struct Placed {
    pub set: String,
    pub key: String,
    pub options: Map<String, Json>,
}

#[derive(Clone, Debug, Serialize, Type)]
pub struct LayerItem {
    pub id: String,
    pub layer: Layer,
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
            slots: file.slots.into_iter().map(|(slot, p)| (slot, Placed { set: p.set, key: p.key, options: p.options })).collect(),
        }
    }
}

impl From<Layer> for LayerFile {
    fn from(layer: Layer) -> Self {
        Self {
            format: LAYER_FORMAT,
            name: layer.name.trim().to_owned(),
            sets: layer.sets.into_iter().map(|(id, options)| (id, SetSettings { options })).collect(),
            slots: layer.slots.into_iter().map(|(slot, p)| (slot, PlacedKey { set: p.set, key: p.key, options: p.options })).collect(),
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
        match read_layer_file(&path) {
            Ok(file) => layers.push(LayerItem { id, layer: file.into() }),
            Err(reason) => unreadable.push(UnreadablePackage { id, reason }),
        }
    }
    layers.sort_by(|a, b| (a.layer.name.to_lowercase(), &a.id).cmp(&(b.layer.name.to_lowercase(), &b.id)));
    unreadable.sort_by(|a, b| a.id.cmp(&b.id));
    Ok(LayerList { layers, unreadable })
}

fn read_layer_file(path: &Path) -> Result<LayerFile, String> {
    let text = fs::read_to_string(path).map_err(|e| format!("reading {}: {e}", path.display()))?;
    serde_json::from_str(&text).map_err(|e| format!("{}: {e}", path.display()))
}

/// Saves `layer` as `id`, or as a new layer named for it when `id` is None. Returns its id.
pub fn save_layer(root: &Path, id: Option<String>, layer: Layer) -> Result<String, LibraryError> {
    if layer.name.trim().is_empty() {
        return Err(LibraryError::InvalidTitle { reason: "Give the layer a name".into() });
    }
    let id = match id {
        Some(id) => id,
        None => free_layer_id(root, &layer.name)?,
    };
    let path = layer_path(root, &id)?;
    let file = LayerFile::from(layer);
    let folder = layers_folder(root);
    fs::create_dir_all(&folder).map_err(io(format!("creating {}", folder.display())))?;
    let text = serde_json::to_vec_pretty(&file).map_err(|e| LibraryError::Io { reason: e.to_string() })?;
    glassdeck_paths::write_atomically(&path, &text).map_err(|e| LibraryError::Io { reason: format!("writing {}: {e:#}", path.display()) })?;
    Ok(id)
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
    let path = layer_path(root, id)?;
    if !path.is_file() {
        return Err(LibraryError::NotFound { id: id.to_owned() });
    }
    trash::delete(&path).map_err(|e| LibraryError::Io { reason: format!("moving {} to the Recycle Bin: {e}", path.display()) })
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
    let unreadable = |reason: String| LibraryError::Unreadable { folder: folder.display().to_string(), reason };
    if !folder.join(MANIFEST).is_file() {
        return Ok(None);
    }
    let (deck, _) = DeckManifest::read(folder).map_err(|e| unreadable(format!("{e:#}")))?;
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
fn declared(folder: &Path, id: &QualifiedId, scratch: &Path) -> anyhow::Result<Vec<SetKey>> {
    in_own_folder(scratch, |own| declared_in(folder, id, own))
}

fn declared_in(folder: &Path, id: &QualifiedId, own: &Path) -> anyhow::Result<Vec<SetKey>> {
    let deck = Rc::new(glassdeck_package::pack_folder(folder, &own.join(glassdeck_package::Deck::file_name(id)))?);
    let declared = glassdeck_widget::key_set::declare(&deck);
    let designed = match &deck.manifest().kind {
        Kind::KeySet(details) => details.designed.clone(),
        _ => Vec::new(),
    };
    let design_of = |id: &str| designed.iter().find(|d| d.id == id).map(|d| KeyDesign { look: d.look.clone(), tint: d.tint.clone() });
    Ok(declared?.into_iter().map(|(id, key)| SetKey { design: design_of(&id), id, title: key.title, prevents_default: key.prevents_default }).collect())
}

/// The scripts a key set's editor shows: `config.luau` declares the keys, and `keyboard.luau` runs them.
const SCRIPTS: [&str; 2] = [CONFIG_SCRIPT, KEYBOARD_SCRIPT];

#[derive(Clone, Debug, Serialize, Type)]
pub struct KeySetSource {
    pub key_set: KeySetSummary,
    pub files: Vec<SourceFile>,
}

fn summarized(folder: &Path, id: &QualifiedId, scratch: &Path) -> Result<KeySetSummary, LibraryError> {
    summarize_key_set(folder, scratch)?.ok_or(LibraryError::NotFound { id: id.to_string() })
}

pub fn read_key_set(root: &Path, id: &QualifiedId, scratch: &Path) -> Result<KeySetSource, LibraryError> {
    let folder = library::typed_folder(root, id, PackageType::KeySet)?;
    Ok(KeySetSource { key_set: summarized(&folder, id, scratch)?, files: library::read_sources(&folder, &SCRIPTS)? })
}

pub fn save_key_set(root: &Path, id: &QualifiedId, edit: SourceEdit, designed: Vec<DesignedKeyEdit>, scratch: &Path) -> Result<KeySetSummary, LibraryError> {
    let folder = library::typed_folder(root, id, PackageType::KeySet)?;
    let designed = designed_details(designed)?;
    library::write_sources(&folder, edit, &SCRIPTS)?;
    let mut manifest = library::read_manifest(&folder)?;
    let details = manifest.entry("details").or_insert_with(|| Json::Object(Map::new()));
    let Json::Object(details) = details else { return Err(LibraryError::Io { reason: "the manifest's details aren't an object".into() }) };
    if designed.is_empty() {
        details.remove("designed");
    } else {
        details.insert("designed".into(), serde_json::to_value(designed).expect("designed keys serialize"));
    }
    library::write_manifest(&folder, &manifest)?;
    summarized(&folder, id, scratch)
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

/// A key as the saved set draws it, as a `data:` PNG URL. `w` and `h` are the key's size in pixels.
pub fn draw_set_key(root: &Path, id: &QualifiedId, key: &str, (w, h): (u32, u32), pressed: bool, scratch: &Path) -> Result<String, LibraryError> {
    draw_alone(root, id, glassdeck_widget::key_set::ShownKey { slot: 0, key: key.to_owned(), options: Map::new(), set_options: Map::new(), size: (w, h) }, pressed, scratch)
}

/// A key as a layer places it, drawn with that layer's values for its set and its own options.
pub fn draw_placed_key(root: &Path, id: &QualifiedId, key: &str, options: Map<String, Json>, set_options: Map<String, Json>, size: (u32, u32), scratch: &Path) -> Result<String, LibraryError> {
    draw_alone(root, id, glassdeck_widget::key_set::ShownKey { slot: 0, key: key.to_owned(), options, set_options, size }, false, scratch)
}

fn draw_alone(root: &Path, id: &QualifiedId, shown: glassdeck_widget::key_set::ShownKey, pressed: bool, scratch: &Path) -> Result<String, LibraryError> {
    let folder = library::typed_folder(root, id, PackageType::KeySet)?;
    let png = alone_png(&folder, id, shown, pressed, scratch).map_err(|e| LibraryError::Io { reason: format!("{e:#}") })?;
    Ok(format!("data:image/png;base64,{}", base64::engine::general_purpose::STANDARD.encode(png)))
}

fn alone_png(folder: &Path, id: &QualifiedId, shown: glassdeck_widget::key_set::ShownKey, pressed: bool, scratch: &Path) -> anyhow::Result<Vec<u8>> {
    let drawn = with_board(folder, id, scratch, |installed| glassdeck_widget::key_set::KeySet::draw_alone(installed, shown, pressed, glassdeck_widget::built_in_font()))?;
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
    let failed = |e: anyhow::Error| LibraryError::Io { reason: format!("{e:#}") };
    let keys = declared(&folder, id, scratch).map_err(failed)?;
    let shown = keys
        .iter()
        .enumerate()
        .map(|(slot, key)| glassdeck_widget::key_set::ShownKey { slot, key: key.id.clone(), options: Map::new(), set_options: Map::new(), size: (w, h) })
        .collect();
    let drawn = with_board(&folder, id, scratch, |installed| glassdeck_widget::key_set::KeySet::draw_each(installed, shown, glassdeck_widget::built_in_font())).map_err(failed)?;
    drawn
        .into_iter()
        .map(|(key, pixmap)| Ok(DrawnKey { key, face: format!("data:image/png;base64,{}", base64::engine::general_purpose::STANDARD.encode(pixmap.encode_png()?)) }))
        .collect::<anyhow::Result<_>>()
        .map_err(failed)
}

/// Runs `run` in a new folder under `scratch`, then removes it: several keys of one set draw at once.
fn in_own_folder<T>(scratch: &Path, run: impl FnOnce(&Path) -> anyhow::Result<T>) -> anyhow::Result<T> {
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
    let title = new.title.trim().to_owned();
    if title.is_empty() {
        return Err(LibraryError::InvalidTitle { reason: "Give the key set a title".into() });
    }
    let id = PackageId::parse(new.id.trim()).map_err(|e| LibraryError::InvalidId { reason: e.to_string() })?;
    let qualified = QualifiedId::new(PackageType::KeySet, &id);
    let folder = root.join(qualified.as_str());
    if folder.exists() {
        return Err(LibraryError::AlreadyExists { id: qualified.to_string() });
    }
    let details = write_details::<DeckFormat>(&Kind::KeySet(KeySetDetails::default())).expect("a key set's details serialize");
    let manifest = new_manifest(&id, &title, &first_version(), Some(API), PackageType::KeySet, Some(details));
    let staging = root.join(format!(".new-{}", qualified.as_str()));
    fs::create_dir_all(&staging).map_err(io(format!("creating {}", staging.display())))?;
    for (name, text) in [(MANIFEST, manifest_text(&manifest)), (CONFIG_SCRIPT, starting_config(&title)), (KEYBOARD_SCRIPT, starting_script(&title))] {
        let path = staging.join(name);
        fs::write(&path, text).map_err(io(format!("writing {}", path.display())))?;
    }
    fs::rename(&staging, &folder).map_err(io(format!("moving {} into place", folder.display())))?;
    summarize_key_set(&folder, scratch)?.ok_or_else(|| LibraryError::Unreadable { folder: folder.display().to_string(), reason: "the new key set didn't read back".into() })
}

fn starting_config(title: &str) -> String {
    let title = luau_string(title);
    format!("key(\"main\", {title}, {{ prevents_default = true }})\n")
}

fn starting_script(title: &str) -> String {
    let title = luau_string(title);
    format!(
        "script.keys.main.on_draw(function(key: MainKey, ui: Ui)\n    ui:text({title}, {{ size = ui.size, font_size = ui.size.y * 0.25, align = \"center\" }})\nend)\n"
    )
}

/// What each key on the panel is called in a layer file, or None for a key that switches layers and
/// can't take a placement. A key sending a code the keymap has only once is named by its code.
pub fn slot_names(keymap: &Keymap) -> Vec<Option<String>> {
    let base = keymap.base();
    base.iter()
        .enumerate()
        .map(|(i, action)| match action {
            KeyAction::Layer { .. } => None,
            KeyAction::Key { code, .. } if base.iter().position(|a| matches!(a, KeyAction::Key { code: c, .. } if c == code)) == Some(i) => Some(code.clone()),
            _ => Some(format!("key:{i}")),
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scratch(name: &str) -> PathBuf {
        let root = std::env::temp_dir().join(format!("glassdeck-key-layers-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        root
    }

    #[test]
    fn layers_save_under_a_free_id_and_list_back() {
        let root = scratch("layers");
        let layer = Layer { name: "Music keys".into(), sets: BTreeMap::from([("key_set.local.user.media".into(), Map::new())]), slots: BTreeMap::from([("KC_F8".into(), Placed { set: "key_set.local.user.media".into(), key: "play".into(), options: Map::new() })]) };
        assert_eq!(save_layer(&root, None, layer.clone()).unwrap(), "music-keys");
        assert_eq!(save_layer(&root, None, layer.clone()).unwrap(), "music-keys-2");
        let listed = list_layers(&root).unwrap();
        assert_eq!(listed.layers.iter().map(|l| l.id.as_str()).collect::<Vec<_>>(), ["music-keys", "music-keys-2"]);
        assert_eq!(listed.layers[0].layer, layer);
        assert!(save_layer(&root, Some("music-keys".into()), Layer { name: " ".into(), ..layer }).is_err(), "a name is needed");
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
                let mut running = glassdeck_widget::key_set::KeySet::start(installed);
                running.show(vec![glassdeck_widget::key_set::ShownKey { slot: 0, key: key.into(), options: Map::new(), set_options: Map::new(), size: (48, 48) }]);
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
                let alone = draw_set_key(&root, &id, &k.key, (96, 96), false, &scratch).unwrap_or_else(|e| panic!("{set}/{} draws alone: {e:?}", k.key));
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
                threads.spawn(|| draw_set_key(&root, &id, "play", (16, 16), false, &scratch).unwrap());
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
        let config = "option(\"accent\", field.color(color.hex(\"#ff0000\")))\nkey(\"scene\", \"Scene\", nil, function() option(\"number\", field.number(1)) end)\n";
        let keyboard = "local accent = color.hex(\"#ff0000\")\nscript.on_options(function(options) accent = options.accent end)\nscript.keys.scene.on_draw(function(key, ui) ui:rect({ size = vector.create(ui.size.x, key.options.number), fill = accent }) end)\n";
        save_key_set(&root, &id, SourceEdit { title: "OBS".into(), version: "1.0.0".into(), files: vec![file(CONFIG_SCRIPT, config), file(KEYBOARD_SCRIPT, keyboard)] }, Vec::new(), &scratch).unwrap();
        let draw = |options: Json, set_options: Json| draw_placed_key(&root, &id, "scene", options.as_object().unwrap().clone(), set_options.as_object().unwrap().clone(), (16, 16), &scratch).unwrap();
        let none = serde_json::json!({});
        let plain = draw(none.clone(), none.clone());
        assert_eq!(plain, draw_set_key(&root, &id, "scene", (16, 16), false, &scratch).unwrap());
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
        let config = "key(\"record\", \"Record\", { prevents_default = true })\nkey(\"replay\", \"Replay\")\n";
        let edit = |text: &str| SourceEdit { title: "OBS".into(), version: "1.0.1".into(), files: vec![SourceFile { name: CONFIG_SCRIPT.into(), text: text.into() }] };
        let saved = save_key_set(&root, &id, edit(config), Vec::new(), &scratch).unwrap();
        assert_eq!(saved.version, "1.0.1");
        assert_eq!(saved.keys, [SetKey { id: "record".into(), title: "Record".into(), prevents_default: true, design: None }, SetKey { id: "replay".into(), title: "Replay".into(), prevents_default: false, design: None }]);
        let broken = save_key_set(&root, &id, edit("error(\"no\")"), Vec::new(), &scratch).unwrap();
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
        let saved = save_key_set(&root, &id, edit.clone(), vec![replay], &scratch).unwrap();
        assert_eq!(saved.problem, None);
        assert_eq!(saved.keys, [SetKey { id: "replay".into(), title: "Replay".into(), prevents_default: false, design: Some(design.clone()) }]);
        assert!(draw_set_key(&root, &id, "replay", (24, 24), false, &scratch).unwrap().starts_with("data:image/png;base64,"));
        assert!(draw_set_key(&root, &id, "gone", (24, 24), false, &scratch).is_err(), "a key the set doesn't have");

        let twice = vec![
            DesignedKeyEdit { id: "a".into(), title: "A".into(), design: design.clone() },
            DesignedKeyEdit { id: "a".into(), title: "B".into(), design },
        ];
        assert!(matches!(save_key_set(&root, &id, edit.clone(), twice, &scratch), Err(LibraryError::InvalidId { .. })));
        assert!(save_key_set(&root, &id, edit, Vec::new(), &scratch).unwrap().keys.is_empty(), "taking them all out empties the set");
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn slots_are_named_by_code_and_fn_takes_none() {
        let keymap = Keymap::default_for(glassdeck_layout::Variant::Ansi);
        let names = slot_names(&keymap);
        assert_eq!(names[1].as_deref(), Some("KC_F1"));
        assert!(names.iter().any(Option::is_none), "the Fn keys switch layers");
        for (i, name) in names.iter().enumerate() {
            if let Some(name) = name {
                assert_eq!(glassdeck_key_layers::doc::SlotName::parse(name).unwrap().resolve(&keymap).map(|s| s.index()), Some(i), "{name}");
            }
        }
    }
}
