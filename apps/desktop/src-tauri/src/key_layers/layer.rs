//! The library's layers, as the Layers screens show and edit them.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use anyhow::anyhow;
use glassdeck_key_layers::error::LayerError;
use glassdeck_key_layers::doc::placeable;
use glassdeck_key_layers::details::{LayerDetails, PlacedKey, SetSettings, SubLayer as SubLayerDetails, SubLayerKeys as SubLayerKeysDetails, SubLayerName};
use glassdeck_key_layers::sub_layers::showing;
use glassdeck_package::{API, ApiVersion, BRIDGE_SCRIPT, CONFIG_SCRIPT, HOST_SCRIPT, KEYBOARD_SCRIPT, Deck, DeckFormat, DeckManifest, Kind, MANIFEST, PackageId, PackageType, QualifiedId, new_manifest, write_details};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value as Json};
use specta::Type;

use crate::library::{self, LibraryError, NewPackage, SourceEdit, SourceFile, UnreadablePackage, Unopenable, create_package, first_version, manifest_text, write_files};
use crate::revision::{self, Saved};

/// The scripts a layer's script page shows.
const SCRIPTS: [&str; 4] = [CONFIG_SCRIPT, KEYBOARD_SCRIPT, HOST_SCRIPT, BRIDGE_SCRIPT];

/// What the layer editor saves beside the manifest.
const LAYER_FILES: [&str; 1] = [KEYBOARD_SCRIPT];

/// A layer as the screens edit it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Type)]
pub struct Layer {
    pub title: String,
    pub version: String,
    /// Each key set the layer uses, with its settings in this layer
    pub sets: BTreeMap<String, Map<String, Json>>,
    /// Topmost first
    pub sub_layers: Vec<SubLayer>,
    /// Its `keyboard.luau`, which uses the sub-layers by name, so renaming one changes both
    pub keyboard_script: String,
}

/// A layer's scripts, as its script page edits them.
#[derive(Clone, Debug, Serialize, Type)]
pub struct LayerScripts {
    pub layer: Layer,
    pub files: Vec<SourceFile>,
    pub revision: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Type)]
pub struct SubLayer {
    pub name: String,
    pub on_by_default: bool,
    pub keys: SubLayerKeys,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Type)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum SubLayerKeys {
    /// By the id of the key each goes on, as [`PanelLayout::slots`](crate::commands::theme::PanelLayout) names them
    Fixed { slots: BTreeMap<String, Placed> },
    /// The layer's script fills it
    Dynamic,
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
    pub revision: String,
    /// What is on each key while only the sub-layers that are on by default are on
    pub shown: BTreeMap<String, Placed>,
}

#[derive(Clone, Debug, Serialize, Type)]
pub struct LayerList {
    pub layers: Vec<LayerItem>,
    pub unreadable: Vec<UnreadablePackage>,
}

impl Layer {
    /// One with nothing on its keys yet.
    pub fn starting(title: &str) -> Self {
        let main = SubLayer { name: "main".into(), on_by_default: true, keys: SubLayerKeys::Fixed { slots: BTreeMap::new() } };
        Self { title: title.trim().to_owned(), version: first_version().to_string(), sets: BTreeMap::new(), sub_layers: vec![main], keyboard_script: String::new() }
    }

    fn read(manifest: &DeckManifest, details: LayerDetails, keyboard_script: String) -> Self {
        Self {
            title: manifest.title.clone(),
            version: manifest.version.to_string(),
            sets: details.sets().iter().map(|(id, settings)| (id.clone(), settings.options.clone())).collect(),
            sub_layers: details.sub_layers().iter().cloned().map(SubLayer::from).collect(),
            keyboard_script,
        }
    }

    fn details(&self) -> Result<LayerDetails, LibraryError> {
        let sets = self.sets.iter().map(|(id, options)| (id.clone(), SetSettings { options: options.clone() })).collect();
        let sub_layers = self.sub_layers.iter().cloned().map(SubLayerDetails::try_from).collect::<Result<_, _>>()?;
        LayerDetails::new(sets, sub_layers).map_err(invalid_layer)
    }
}

impl From<SubLayerDetails> for SubLayer {
    fn from(SubLayerDetails { name, on_by_default, keys }: SubLayerDetails) -> Self {
        let keys = match keys {
            SubLayerKeysDetails::Fixed(slots) => SubLayerKeys::Fixed { slots: slots.into_iter().map(|(key, placed)| (key, placed.into())).collect() },
            SubLayerKeysDetails::Dynamic => SubLayerKeys::Dynamic,
        };
        Self { name: name.to_string(), on_by_default, keys }
    }
}

impl TryFrom<SubLayer> for SubLayerDetails {
    type Error = LibraryError;

    fn try_from(SubLayer { name, on_by_default, keys }: SubLayer) -> Result<Self, LibraryError> {
        let name = SubLayerName::parse(&name).map_err(invalid_layer)?;
        let keys = match keys {
            SubLayerKeys::Fixed { slots } => SubLayerKeysDetails::Fixed(slots.into_iter().map(|(key, placed)| (key, placed.into())).collect()),
            SubLayerKeys::Dynamic => SubLayerKeysDetails::Dynamic,
        };
        Ok(Self { name, on_by_default, keys })
    }
}

fn invalid_layer(problem: LayerError) -> LibraryError {
    library::refused(problem.clone(), LibraryError::InvalidLayer { problem })
}

/// Why `name` can't be a sub-layer's, beside those called `others`.
pub fn sub_layer_name_problem(name: &str, others: &[String]) -> Option<LayerError> {
    SubLayerName::parse_new(name, others).err()
}

pub fn list_layers(root: &Path) -> Result<LayerList, LibraryError> {
    let (mut layers, unreadable) = library::list_packages(root, PackageType::Layer, summarize)?;
    layers.sort_by(|a, b| (a.layer.title.to_lowercase(), &a.id).cmp(&(b.layer.title.to_lowercase(), &b.id)));
    Ok(LayerList { layers, unreadable })
}

fn summarize(folder: &Path) -> Result<Option<LayerItem>, LibraryError> {
    if !folder.join(MANIFEST).is_file() {
        return Ok(None);
    }
    let (manifest, _) = DeckManifest::read(folder).map_err(library::bad_manifest(folder))?;
    if manifest.kind != PackageType::Layer {
        return Ok(None);
    }
    let details = usable_details(folder, &manifest)?;
    let on = details.sub_layers().iter().filter_map(|sub_layer| Some((sub_layer.on_by_default, sub_layer.fixed_keys()?)));
    let shown = showing(on).into_iter().map(|(key, placed)| (key.clone(), placed.clone().into())).collect();
    let (files, revision) = revision::open(folder, &LAYER_FILES)?;
    let keyboard_script = files.into_iter().map(|file| file.text).collect();
    Ok(Some(LayerItem { id: QualifiedId::new(manifest.kind, &manifest.id).to_string(), layer: Layer::read(&manifest, details, keyboard_script), revision, shown }))
}

pub fn open_layer(root: &Path, id: &QualifiedId) -> Result<LayerItem, LibraryError> {
    let folder = library::typed_folder(root, id, PackageType::Layer)?;
    summarize(&folder)?.ok_or(LibraryError::NotFound { id: id.to_string() })
}

/// The key sets that `layers` use, which all have to be in the library.
pub fn key_sets_of(root: &Path, layers: &[String]) -> Result<BTreeSet<String>, LibraryError> {
    let mut sets = BTreeSet::new();
    for id in layers {
        let missing = || LibraryError::LayerMissing { id: id.clone() };
        let parsed = QualifiedId::parse(id).map_err(|_| missing())?;
        let folder = library::typed_folder(root, &parsed, PackageType::Layer).map_err(|_| missing())?;
        let (manifest, _) = DeckManifest::read(&folder).map_err(library::bad_manifest(&folder))?;
        sets.extend(usable_details(&folder, &manifest)?.sets().keys().cloned());
    }
    Ok(sets)
}

/// What the layer says, or why Glassdeck can't use it.
fn usable_details(folder: &Path, manifest: &DeckManifest) -> Result<LayerDetails, LibraryError> {
    let Kind::Layer(details) = manifest.manifest().map_err(library::bad_manifest(folder))?.kind else {
        return Err(library::unopenable(folder, Unopenable::ManifestMistake, &anyhow!("{} isn't a layer", manifest.id)));
    };
    let misplaced = details.placed().find_map(|(key, _)| placeable(key).err());
    match misplaced {
        Some(problem) => Err(library::unopenable(folder, Unopenable::LayerMistake { problem: problem.clone() }, &problem.into())),
        None => Ok(details),
    }
}

/// Saves `layer` as a new one, under an id made from its title. Returns that.
pub fn create_layer(root: &Path, layer: &Layer) -> Result<String, LibraryError> {
    let _editing = library::editing();
    let base = PackageId::from_name("local.user", &layer.title).unwrap_or_else(|_| PackageId::parse("local.user.layer").expect("it's an id"));
    let new = NewPackage::numbered(root, PackageType::Layer, &checked_title(layer)?, &base);
    write_layer(root, &new, layer)?;
    Ok(new.qualified.to_string())
}

/// Saves over the layer `id` while it's still at the revision `opened`, which is None once it was deleted.
/// Returns its new one.
pub fn save_layer(root: &Path, id: &QualifiedId, opened: Option<&str>, layer: &Layer) -> Result<String, LibraryError> {
    let there = match library::typed_folder(root, id, PackageType::Layer) {
        Ok(folder) => Some(folder),
        Err(LibraryError::NotFound { .. }) => None,
        Err(e) => return Err(e),
    };
    match (there, opened) {
        (Some(folder), Some(opened)) => {
            let details = details_json(layer)?;
            let files = vec![SourceFile { name: KEYBOARD_SCRIPT.into(), text: layer.keyboard_script.clone() }];
            let edit = SourceEdit { title: layer.title.clone(), version: layer.version.clone(), files };
            let revision = revision::save_whole_over(&folder, &LAYER_FILES, opened, || {
                repair_manifest(&folder, manifest_of(&id.id(), &checked_title(layer)?, layer)?)?;
                library::write_sources_and(&folder, edit, &LAYER_FILES, |manifest| set_details(manifest, details))
            })?;
            open_layer(root, id)?;
            Ok(revision)
        }
        (Some(folder), None) => Err(LibraryError::ChangedOnDisk { revision: revision::whole(&folder, &LAYER_FILES)? }),
        (None, Some(_)) => Err(LibraryError::DeletedOnDisk),
        (None, None) => {
            let _editing = library::editing();
            write_layer(root, &NewPackage { title: checked_title(layer)?, id: id.id(), qualified: id.clone() }, layer)
        }
    }
}

fn checked_title(layer: &Layer) -> Result<String, LibraryError> {
    let title = layer.title.trim();
    if title.is_empty() {
        return Err(LibraryError::MissingTitle);
    }
    Ok(title.to_owned())
}

fn details_json(layer: &Layer) -> Result<Json, LibraryError> {
    Ok(write_details::<DeckFormat>(&Kind::Layer(layer.details()?)).expect("a layer's details serialize"))
}

fn set_details(manifest: &mut Map<String, Json>, details: Json) -> Result<(), LibraryError> {
    manifest.insert("details".into(), details);
    Ok(())
}

pub fn read_layer_scripts(root: &Path, id: &QualifiedId) -> Result<LayerScripts, LibraryError> {
    let layer = open_layer(root, id)?.layer;
    let (files, revision) = revision::open(&library::typed_folder(root, id, PackageType::Layer)?, &SCRIPTS)?;
    Ok(LayerScripts { layer, files, revision })
}

pub fn save_layer_scripts(root: &Path, id: &QualifiedId, opened: &str, edit: SourceEdit) -> Result<Saved<Layer>, LibraryError> {
    let folder = library::typed_folder(root, id, PackageType::Layer)?;
    let revision = revision::save_over(&folder, &SCRIPTS, opened, || library::write_sources(&folder, edit, &SCRIPTS))?;
    Ok(Saved { summary: open_layer(root, id)?.layer, revision })
}

/// Writes `layer` with the id and title of `new`. Returns its revision.
pub fn write_layer(root: &Path, new: &NewPackage, layer: &Layer) -> Result<String, LibraryError> {
    let manifest = manifest_of(&new.id, &new.title, layer)?;
    let scripts = SCRIPTS.map(|name| (name, if name == KEYBOARD_SCRIPT { layer.keyboard_script.clone() } else { String::new() }));
    let files = [(MANIFEST, manifest_text(&manifest))].into_iter().chain(scripts);
    let folder = create_package(root, new, |folder| write_files(folder, files))?;
    Ok(revision::open(&folder, &LAYER_FILES)?.1)
}

fn manifest_of(id: &PackageId, title: &str, layer: &Layer) -> Result<Map<String, Json>, LibraryError> {
    let version = library::parse_version(&layer.version)?;
    Ok(new_manifest(id, title, &version, Some(API), PackageType::Layer, Some(details_json(layer)?)))
}

/// Makes `folder` have a layer's manifest again if a mistake broke it, with what `fresh` has in place of what's
/// wrong. Everything else in it stays.
fn repair_manifest(folder: &Path, fresh: Map<String, Json>) -> Result<(), LibraryError> {
    let mut manifest = match library::read_manifest(folder) {
        Ok(manifest) => manifest,
        Err(LibraryError::Unreadable { .. }) => return library::write_manifest(folder, &fresh),
        Err(e) => return Err(e),
    };
    let is_right = |field: &str, now: &Json| match field {
        "format" => now.is_u64(),
        "api" => serde_json::from_value::<ApiVersion>(now.clone()).is_ok(),
        _ => fresh.get(field) == Some(now),
    };
    let wrong: Vec<&str> = ["format", "id", "type", "api"].into_iter().filter(|field| !manifest.get(*field).is_some_and(|now| is_right(field, now))).collect();
    if wrong.is_empty() {
        return Ok(());
    }
    manifest.extend(wrong.into_iter().map(|field| (field.to_owned(), fresh[field].clone())));
    library::write_manifest(folder, &manifest)
}

/// Unpacks a layer `.deck` as a source folder.
pub fn import_layer(root: &Path, deck: &Path) -> Result<LayerItem, LibraryError> {
    let package = Deck::open(deck).map_err(library::not_a_package)?;
    if package.id().package_type() != PackageType::Layer {
        return Err(LibraryError::WrongType { id: package.id().to_string(), wanted: PackageType::Layer });
    }
    let folder = library::unpack_into_library(root, &package)?;
    summarize(&folder)?.ok_or(LibraryError::NotFound { id: package.id().to_string() })
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::path::PathBuf;

    use glassdeck_key_layers::error::SubLayerNameProblem;
    use glassdeck_package::content_hash;
    use serde_json::json;

    use super::*;

    const MEDIA: &str = "key_set.local.user.media";

    fn library(name: &str) -> PathBuf {
        let root = std::env::temp_dir().join(format!("glassdeck-layers-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(&root).unwrap();
        root
    }

    fn play() -> Placed {
        Placed::Action { set: MEDIA.into(), id: "play".into(), options: Map::new() }
    }

    fn sub_layer(name: &str, on_by_default: bool, keys: &[(&str, Placed)]) -> SubLayer {
        SubLayer { name: name.into(), on_by_default, keys: SubLayerKeys::Fixed { slots: keys.iter().map(|(key, placed)| ((*key).to_owned(), placed.clone())).collect() } }
    }

    fn star_citizen() -> Layer {
        let logo = Placed::Visual { set: MEDIA.into(), id: "logo".into() };
        Layer {
            sets: [(MEDIA.to_owned(), Map::new())].into(),
            sub_layers: vec![
                sub_layer("combat", false, &[("F7", logo.clone())]),
                SubLayer { name: "binds".into(), on_by_default: false, keys: SubLayerKeys::Dynamic },
                sub_layer("flight", true, &[("F7", play())]),
                sub_layer("main", true, &[("F7", logo.clone()), ("F8", logo)]),
            ],
            ..Layer::starting("Star Citizen")
        }
    }

    #[test]
    fn a_layer_saves_under_a_free_id_and_shows_the_keys_that_are_on_by_default() {
        let root = library("list");
        assert_eq!(create_layer(&root, &star_citizen()).unwrap(), "layer.local.user.star-citizen");
        assert_eq!(create_layer(&root, &star_citizen()).unwrap(), "layer.local.user.star-citizen-2");
        let listed = list_layers(&root).unwrap();
        assert!(listed.unreadable.is_empty(), "{:?}", listed.unreadable);
        assert_eq!(listed.layers[0].layer, star_citizen());
        assert_eq!(listed.layers[0].shown.keys().collect::<Vec<_>>(), ["F7", "F8"]);
        assert_eq!(listed.layers[0].shown["F7"], play(), "the higher sub-layer that is on wins, and combat is off");
        assert!(create_layer(&root, &Layer { title: " ".into(), ..star_citizen() }).is_err(), "a title is needed");
        let twice = Layer { sub_layers: vec![sub_layer("main", true, &[]), sub_layer("main", false, &[])], ..star_citizen() };
        assert!(matches!(create_layer(&root, &twice), Err(LibraryError::InvalidLayer { .. })));
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn a_new_layer_has_all_four_script_files_and_runs_none_until_you_write_one() {
        let root = library("scripts");
        let made = create_layer(&root, &star_citizen()).unwrap();
        let (id, folder) = (QualifiedId::parse(&made).unwrap(), root.join(&made));
        for name in ["config.luau", "keyboard.luau", "host.luau", "bridge.luau"] {
            assert_eq!(fs::read_to_string(folder.join(name)).unwrap(), "", "{name}");
        }
        let runs = || glassdeck_package::pack_folder(&folder, &root.join("check.deck")).unwrap().runs_a_script().unwrap();
        assert!(!runs());

        let before = open_layer(&root, &id).unwrap().revision;
        let opened = read_layer_scripts(&root, &id).unwrap();
        let written = SourceFile { name: KEYBOARD_SCRIPT.into(), text: "sublayers.combat:set_active(true)\n".into() };
        let edit = SourceEdit { title: opened.layer.title, version: opened.layer.version, files: vec![written.clone()] };
        assert_eq!(save_layer_scripts(&root, &id, &opened.revision, edit.clone()).unwrap().summary.keyboard_script, written.text);
        assert!(runs());
        assert!(matches!(save_layer_scripts(&root, &id, &opened.revision, edit), Err(LibraryError::ChangedOnDisk { .. })));
        assert!(matches!(save_layer(&root, &id, Some(&before), &star_citizen()), Err(LibraryError::ChangedOnDisk { .. })), "the layer editor saves the script too");
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn a_layer_that_cant_be_used_says_why_in_the_list_and_when_applied() {
        let root = library("mistakes");
        let made = create_layer(&root, &star_citizen()).unwrap();
        let manifest = root.join(&made).join(MANIFEST);
        let right = fs::read_to_string(&manifest).unwrap();
        for (from, to, says) in [("\"F8\"", "\"KC_F8\"", "KC_F8 isn't a key id. Use F8"), ("\"F8\"", "\"KC_F13\"", "F13 can only be sent"), ("\"binds\"", "\"end\"", "\"end\"")] {
            fs::write(&manifest, right.replace(from, to)).unwrap();
            let listed = list_layers(&root).unwrap();
            assert!(listed.layers.is_empty(), "{to}");
            let Unopenable::LayerMistake { problem } = &listed.unreadable[0].why else { panic!("{:?}", listed.unreadable) };
            assert!(problem.to_string().contains(says), "{problem}");
            let applied = key_sets_of(&root, std::slice::from_ref(&made)).unwrap_err();
            assert_eq!(applied, LibraryError::Unreadable { id: made.clone(), why: Unopenable::LayerMistake { problem: problem.clone() } });
        }
        fs::write(&manifest, right).unwrap();
        assert_eq!(key_sets_of(&root, &[made]).unwrap(), BTreeSet::from([MEDIA.to_owned()]));
        for gone in ["new-layer", "layer.local.user.gone", MEDIA] {
            assert_eq!(key_sets_of(&root, &[gone.to_owned()]).unwrap_err(), LibraryError::LayerMissing { id: gone.into() });
        }
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn a_layer_is_saved_only_over_the_version_that_was_opened() {
        let root = library("revisions");
        let titled = |title: &str| Layer::starting(title);
        let on_disk = || list_layers(&root).unwrap().layers.first().map(|item| (item.layer.title.clone(), item.revision.clone()));
        let made = create_layer(&root, &titled("Music")).unwrap();
        let id = QualifiedId::parse(&made).unwrap();
        let first = open_layer(&root, &id).unwrap().revision;
        let saved = save_layer(&root, &id, Some(&first), &titled("Louder")).unwrap();
        assert_eq!(on_disk().unwrap(), ("Louder".into(), saved.clone()));

        let stale = save_layer(&root, &id, Some(&first), &titled("Mine"));
        assert!(matches!(stale, Err(LibraryError::ChangedOnDisk { revision }) if revision == saved));
        assert_eq!(on_disk().unwrap().0, "Louder", "a refused save writes nothing");

        fs::remove_dir_all(root.join(&made)).unwrap();
        assert!(matches!(save_layer(&root, &id, Some(&saved), &titled("Mine")), Err(LibraryError::DeletedOnDisk)));
        assert!(on_disk().is_none());
        save_layer(&root, &id, None, &titled("Back")).unwrap();
        assert_eq!(on_disk().unwrap().0, "Back");
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn mine_can_be_saved_over_a_layer_whose_manifest_got_broken() {
        let root = library("broken");
        let made = create_layer(&root, &star_citizen()).unwrap();
        let id = QualifiedId::parse(&made).unwrap();
        let (folder, opened) = (root.join(&made), open_layer(&root, &id).unwrap().revision);
        fs::write(folder.join("host.luau"), "print('kept')").unwrap();
        let utf_16: Vec<u8> = "{}".encode_utf16().flat_map(u16::to_le_bytes).collect();
        for broken in [b"{ \"format\": 1,", &b""[..], b"[]", b"{}", b"{ \"api\": 5, \"id\": [] }", &[0xff, 0xfe], &utf_16] {
            fs::write(folder.join(MANIFEST), broken).unwrap();
            let Err(LibraryError::ChangedOnDisk { revision }) = save_layer(&root, &id, Some(&opened), &star_citizen()) else { panic!("it asks first") };
            assert_eq!(fs::read(folder.join(MANIFEST)).unwrap(), broken, "nothing is written before the answer");
            save_layer(&root, &id, Some(&revision), &star_citizen()).unwrap();
            let saved = open_layer(&root, &id).unwrap();
            assert_eq!((saved.layer, saved.revision), (star_citizen(), opened.clone()));
        }
        assert_eq!(fs::read_to_string(folder.join("host.luau")).unwrap(), "print('kept')");
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn saving_keeps_every_field_the_editor_doesnt_show_also_beside_a_wrong_one() {
        let root = library("wrong-field");
        let made = create_layer(&root, &star_citizen()).unwrap();
        let id = QualifiedId::parse(&made).unwrap();
        let (path, opened) = (root.join(&made).join(MANIFEST), open_layer(&root, &id).unwrap().revision);
        let read = || serde_json::from_slice::<Map<String, Json>>(&fs::read(&path).unwrap()).unwrap();
        for (field, wrong) in [("license", json!(5)), ("preview_at", json!("soon")), ("later", json!({ "a": 1 }))] {
            let mut manifest = read();
            manifest.extend([("author".into(), json!("me")), ("description".into(), json!("for flying")), (field.into(), wrong)]);
            fs::write(&path, manifest_text(&manifest)).unwrap();
            let _ = save_layer(&root, &id, Some(&opened), &star_citizen());
            assert_eq!(read(), manifest, "{field}");
            manifest.remove(field);
            fs::write(&path, manifest_text(&manifest)).unwrap();
        }
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn a_save_says_so_when_the_layer_cant_be_opened_after_it() {
        let root = library("saved-unopenable");
        let made = create_layer(&root, &star_citizen()).unwrap();
        let id = QualifiedId::parse(&made).unwrap();
        let (path, opened) = (root.join(&made).join(MANIFEST), open_layer(&root, &id).unwrap().revision);
        let good: Map<String, Json> = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
        for (field, wrong) in [("license", json!(5)), ("format", json!(7)), ("api", json!("99.0.0")), ("preview_at", json!("soon")), ("later", json!(1))] {
            let mut manifest = good.clone();
            manifest.insert(field.into(), wrong);
            fs::write(&path, manifest_text(&manifest)).unwrap();
            let saved = save_layer(&root, &id, Some(&opened), &star_citizen()).map(drop);
            assert_eq!(saved, open_layer(&root, &id).map(drop), "{field}");
        }
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn saving_keeps_what_the_editor_doesnt_show() {
        let root = library("unknown-fields");
        let made = create_layer(&root, &star_citizen()).unwrap();
        let folder = root.join(&made);
        fs::write(folder.join("notes.md"), "mine").unwrap();
        let id = QualifiedId::parse(&made).unwrap();
        save_layer(&root, &id, Some(&open_layer(&root, &id).unwrap().revision), &Layer { version: "1.2.0".into(), ..star_citizen() }).unwrap();
        assert_eq!(fs::read_to_string(folder.join("notes.md")).unwrap(), "mine");
        assert_eq!(open_layer(&root, &id).unwrap().layer.version, "1.2.0");
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn a_layer_goes_out_as_a_deck_and_comes_back_the_same() {
        let (root, other) = (library("deck"), library("deck-other"));
        let made = create_layer(&root, &star_citizen()).unwrap();
        let folder = root.join(&made);
        let deck = root.join("star-citizen.deck");
        library::pack(&folder, &deck).unwrap();
        let imported = import_layer(&other, &deck).unwrap();
        assert_eq!((imported.id.as_str(), &imported.layer), (made.as_str(), &star_citizen()));
        assert_eq!(content_hash(&folder).unwrap(), content_hash(&other.join(&made)).unwrap());
        fs::remove_dir_all(&root).unwrap();
        fs::remove_dir_all(&other).unwrap();
    }

    #[test]
    fn a_sub_layers_name_says_what_is_wrong_with_it() {
        let others = ["combat".to_owned()];
        assert_eq!(sub_layer_name_problem("flight_2", &others), None);
        for (name, says) in [
            ("end", LayerError::SubLayerName { name: "end".into(), problem: SubLayerNameProblem::LuauWord }),
            ("2nd", LayerError::SubLayerName { name: "2nd".into(), problem: SubLayerNameProblem::Characters }),
            ("On foot", LayerError::SubLayerName { name: "On foot".into(), problem: SubLayerNameProblem::Characters }),
            ("combat", LayerError::SubLayerNameTaken { name: "combat".into() }),
        ] {
            assert_eq!(sub_layer_name_problem(name, &others), Some(says));
        }
        assert!(sub_layer_name_problem("", &others).is_some());
    }
}
