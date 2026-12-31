//! The library's layers, as the Layers screens show and edit them.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use anyhow::anyhow;
use glassdeck_key_layers::doc::placeable;
use glassdeck_key_layers::details::{LayerDetails, PlacedKey, SetSettings, SubLayer as SubLayerDetails, SubLayerKeys as SubLayerKeysDetails, SubLayerName};
use glassdeck_key_layers::sub_layers::showing;
use glassdeck_package::{API, Deck, DeckFormat, DeckManifest, Kind, MANIFEST, NeedsNewer, NewerFormat, PackageId, PackageType, QualifiedId, new_manifest, write_details};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value as Json};
use specta::Type;

use crate::library::{self, LibraryError, NewPackage, SourceEdit, UnreadablePackage, Unopenable, create_package, first_version, manifest_text, write_files};
use crate::revision;

/// A layer as the screens edit it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Type)]
pub struct Layer {
    pub title: String,
    pub version: String,
    /// Each key set the layer uses, with its settings in this layer
    pub sets: BTreeMap<String, Map<String, Json>>,
    /// Topmost first
    pub sub_layers: Vec<SubLayer>,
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

/// A layer that was just made, with the revision its editor saves over next.
#[derive(Clone, Debug, Serialize, Type)]
pub struct CreatedLayer {
    pub id: String,
    pub revision: String,
}

impl Layer {
    /// One with nothing on its keys yet.
    pub fn starting(title: &str) -> Self {
        let main = SubLayer { name: "main".into(), on_by_default: true, keys: SubLayerKeys::Fixed { slots: BTreeMap::new() } };
        Self { title: title.trim().to_owned(), version: first_version().to_string(), sets: BTreeMap::new(), sub_layers: vec![main] }
    }

    fn read(manifest: &DeckManifest, details: LayerDetails) -> Self {
        Self {
            title: manifest.title.clone(),
            version: manifest.version.to_string(),
            sets: details.sets().iter().map(|(id, settings)| (id.clone(), settings.options.clone())).collect(),
            sub_layers: details.sub_layers().iter().cloned().map(SubLayer::from).collect(),
        }
    }

    fn details(&self) -> Result<LayerDetails, LibraryError> {
        let sets = self.sets.iter().map(|(id, options)| (id.clone(), SetSettings { options: options.clone() })).collect();
        let sub_layers = self.sub_layers.iter().cloned().map(SubLayerDetails::try_from).collect::<Result<_, _>>()?;
        LayerDetails::new(sets, sub_layers).map_err(|e| LibraryError::InvalidLayer { reason: e.to_string() })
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
        let name = SubLayerName::parse(&name).map_err(|e| LibraryError::InvalidLayer { reason: e.to_string() })?;
        let keys = match keys {
            SubLayerKeys::Fixed { slots } => SubLayerKeysDetails::Fixed(slots.into_iter().map(|(key, placed)| (key, placed.into())).collect()),
            SubLayerKeys::Dynamic => SubLayerKeysDetails::Dynamic,
        };
        Ok(Self { name, on_by_default, keys })
    }
}

/// Why `name` can't be a sub-layer's, beside those called `others`.
pub fn sub_layer_name_problem(name: &str, others: &[String]) -> Option<String> {
    SubLayerName::parse_new(name, others).err().map(|e| e.to_string())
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
    let (_, revision) = revision::open(folder, &[])?;
    Ok(Some(LayerItem { id: QualifiedId::new(manifest.kind, &manifest.id).to_string(), layer: Layer::read(&manifest, details), revision, shown }))
}

pub fn open_layer(root: &Path, id: &QualifiedId) -> Result<LayerItem, LibraryError> {
    let folder = library::typed_folder(root, id, PackageType::Layer)?;
    summarize(&folder)?.ok_or(LibraryError::NotFound { id: id.to_string() })
}

/// The key sets that `layers` use, which all have to be in the library.
pub fn key_sets_of(root: &Path, layers: &[String]) -> Result<BTreeSet<String>, LibraryError> {
    let mut sets = BTreeSet::new();
    for id in layers {
        let folder = library::typed_folder(root, &library::parse_id(id)?, PackageType::Layer)?;
        let (manifest, _) = DeckManifest::read(&folder).map_err(library::bad_manifest(&folder))?;
        sets.extend(usable_details(&folder, &manifest)?.sets().keys().cloned());
    }
    Ok(sets)
}

/// What the layer says, or why Glassdeck can't use it.
fn usable_details(folder: &Path, manifest: &DeckManifest) -> Result<LayerDetails, LibraryError> {
    let mistake = |e: anyhow::Error| {
        if e.chain().any(|cause| cause.is::<NeedsNewer>() || cause.is::<NewerFormat>()) {
            return library::bad_manifest(folder)(e);
        }
        library::unopenable(folder, Unopenable::LayerMistake { reason: e.root_cause().to_string() }, &e)
    };
    let Kind::Layer(details) = manifest.manifest().map_err(mistake)?.kind else { return Err(mistake(anyhow!("it isn't a layer"))) };
    let misplaced = details.placed().find_map(|(key, _)| placeable(key).err());
    match misplaced {
        Some(e) => Err(mistake(e.into())),
        None => Ok(details),
    }
}

/// Saves `layer` as a new one, under an id made from its title.
pub fn create_layer(root: &Path, layer: &Layer) -> Result<CreatedLayer, LibraryError> {
    let _editing = library::editing();
    let base = PackageId::from_name("local.user", &layer.title).unwrap_or_else(|_| PackageId::parse("local.user.layer").expect("it's an id"));
    let new = NewPackage::numbered(root, PackageType::Layer, &checked_title(layer)?, &base);
    Ok(CreatedLayer { revision: write_layer(root, &new, layer)?, id: new.qualified.to_string() })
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
            let edit = SourceEdit { title: layer.title.clone(), version: layer.version.clone(), files: Vec::new() };
            revision::save_over(&folder, &[], opened, || library::write_sources_and(&folder, edit, &[], |manifest| set_details(manifest, details)))
        }
        (Some(folder), None) => Err(LibraryError::ChangedOnDisk { revision: revision::open(&folder, &[])?.1 }),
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
        return Err(LibraryError::InvalidTitle { reason: "Give the layer a title".into() });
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

/// Writes `layer` with the id and title of `new`. Returns its revision.
pub fn write_layer(root: &Path, new: &NewPackage, layer: &Layer) -> Result<String, LibraryError> {
    let version = library::parse_version(&layer.version)?;
    let manifest = new_manifest(&new.id, &new.title, &version, Some(API), PackageType::Layer, Some(details_json(layer)?));
    let folder = create_package(root, new, |folder| write_files(folder, [(MANIFEST, manifest_text(&manifest))]))?;
    Ok(revision::open(&folder, &[])?.1)
}

/// Unpacks a layer `.deck` as a source folder.
pub fn import_layer(root: &Path, deck: &Path) -> Result<LayerItem, LibraryError> {
    let package = Deck::open(deck).map_err(library::not_a_package)?;
    if package.id().package_type() != PackageType::Layer {
        return Err(LibraryError::NotALayer { reason: format!("{} isn't a layer", package.manifest().id) });
    }
    let folder = library::unpack_into_library(root, &package)?;
    summarize(&folder)?.ok_or(LibraryError::NotFound { id: package.id().to_string() })
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::path::PathBuf;

    use glassdeck_package::content_hash;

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
        assert_eq!(create_layer(&root, &star_citizen()).unwrap().id, "layer.local.user.star-citizen");
        assert_eq!(create_layer(&root, &star_citizen()).unwrap().id, "layer.local.user.star-citizen-2");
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
    fn a_layer_that_cant_be_used_says_why_in_the_list_and_when_applied() {
        let root = library("mistakes");
        let made = create_layer(&root, &star_citizen()).unwrap();
        let manifest = root.join(&made.id).join(MANIFEST);
        let right = fs::read_to_string(&manifest).unwrap();
        for (from, to, says) in [("\"F8\"", "\"KC_F8\"", "KC_F8 isn't a key id: write F8"), ("\"F8\"", "\"KC_F13\"", "F13 can only be sent"), ("\"binds\"", "\"end\"", "\"end\"")] {
            fs::write(&manifest, right.replace(from, to)).unwrap();
            let listed = list_layers(&root).unwrap();
            assert!(listed.layers.is_empty(), "{to}");
            let Unopenable::LayerMistake { reason } = &listed.unreadable[0].why else { panic!("{:?}", listed.unreadable) };
            assert!(reason.contains(says), "{reason}");
            let applied = key_sets_of(&root, std::slice::from_ref(&made.id)).unwrap_err();
            assert_eq!(applied, LibraryError::Unreadable { id: made.id.clone(), why: Unopenable::LayerMistake { reason: reason.clone() } });
        }
        fs::write(&manifest, right).unwrap();
        assert_eq!(key_sets_of(&root, &[made.id]).unwrap(), BTreeSet::from([MEDIA.to_owned()]));
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn a_layer_is_saved_only_over_the_version_that_was_opened() {
        let root = library("revisions");
        let titled = |title: &str| Layer::starting(title);
        let on_disk = || list_layers(&root).unwrap().layers.first().map(|item| (item.layer.title.clone(), item.revision.clone()));
        let made = create_layer(&root, &titled("Music")).unwrap();
        let id = QualifiedId::parse(&made.id).unwrap();
        let saved = save_layer(&root, &id, Some(&made.revision), &titled("Louder")).unwrap();
        assert_eq!(on_disk().unwrap(), ("Louder".into(), saved.clone()));

        let stale = save_layer(&root, &id, Some(&made.revision), &titled("Mine"));
        assert!(matches!(stale, Err(LibraryError::ChangedOnDisk { revision }) if revision == saved));
        assert_eq!(on_disk().unwrap().0, "Louder", "a refused save writes nothing");

        fs::remove_dir_all(root.join(&made.id)).unwrap();
        assert!(matches!(save_layer(&root, &id, Some(&saved), &titled("Mine")), Err(LibraryError::DeletedOnDisk)));
        assert!(on_disk().is_none());
        save_layer(&root, &id, None, &titled("Back")).unwrap();
        assert_eq!(on_disk().unwrap().0, "Back");
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn saving_keeps_what_the_editor_doesnt_show() {
        let root = library("unknown-fields");
        let made = create_layer(&root, &star_citizen()).unwrap();
        let folder = root.join(&made.id);
        fs::write(folder.join("notes.md"), "mine").unwrap();
        let id = QualifiedId::parse(&made.id).unwrap();
        save_layer(&root, &id, Some(&open_layer(&root, &id).unwrap().revision), &Layer { version: "1.2.0".into(), ..star_citizen() }).unwrap();
        assert_eq!(fs::read_to_string(folder.join("notes.md")).unwrap(), "mine");
        assert_eq!(open_layer(&root, &id).unwrap().layer.version, "1.2.0");
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn a_layer_goes_out_as_a_deck_and_comes_back_the_same() {
        let (root, other) = (library("deck"), library("deck-other"));
        let made = create_layer(&root, &star_citizen()).unwrap();
        let folder = root.join(&made.id);
        let deck = root.join("star-citizen.deck");
        library::export_widget(&folder, &deck).unwrap();
        let imported = import_layer(&other, &deck).unwrap();
        assert_eq!((imported.id.as_str(), &imported.layer), (made.id.as_str(), &star_citizen()));
        assert_eq!(content_hash(&folder).unwrap(), content_hash(&other.join(&made.id)).unwrap());
        fs::remove_dir_all(&root).unwrap();
        fs::remove_dir_all(&other).unwrap();
    }

    #[test]
    fn a_sub_layers_name_says_what_is_wrong_with_it() {
        let others = ["combat".to_owned()];
        assert_eq!(sub_layer_name_problem("flight_2", &others), None);
        for (name, says) in [
            ("end", "\"end\" is a word in Luau, so a script can't use it as a name."),
            ("2nd", "Use a to z, 0 to 9 and _, and don't start with a digit."),
            ("On foot", "Use a to z, 0 to 9 and _, and don't start with a digit."),
            ("combat", "This layer already has \"combat\"."),
        ] {
            assert_eq!(sub_layer_name_problem(name, &others).as_deref(), Some(says));
        }
        assert!(sub_layer_name_problem("", &others).is_some());
    }
}
