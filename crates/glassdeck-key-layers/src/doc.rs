//! Key layers as library files and as the keyboard gets them: which action or visual of a key set goes on which key.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::sync::Arc;

use glassdeck_layout::Variant;
use glassdeck_layout::key_id::KeyId;
use serde::{Deserialize, Serialize};

use crate::{Layer, LayerId, Library, Options, Placement, SetId, SetKeyId, Slot, Stacks};

pub const LAYER_FORMAT: u32 = 1;

/// Where the app's library keeps its layers, under its root.
pub const LAYERS_FOLDER: &str = "layers";

/// A layer's file name in [`LAYERS_FOLDER`]: its id, which is lowercase letters, digits and dashes.
pub fn layer_file_name(id: &str) -> Result<String, DocError> {
    let fits = !id.is_empty() && id.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-');
    if fits { Ok(format!("{id}.layer.json")) } else { Err(error(format!("{id:?} isn't a layer id: lowercase letters, digits and dashes"))) }
}

/// A `.layer.json` in the app's library.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LayerFile {
    pub format: u32,
    pub name: String,
    /// Each key set the layer uses, with its set-wide settings
    #[serde(default)]
    pub sets: BTreeMap<String, SetSettings>,
    /// By the id of the key each goes on, such as `F7`
    #[serde(default)]
    pub slots: BTreeMap<String, PlacedKey>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SetSettings {
    #[serde(default)]
    pub options: Options,
}

/// What a layer puts on a key: something a key set declares.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case", try_from = "WrittenKey")]
pub enum PlacedKey {
    /// A script draws it, and runs when it's pressed
    Action { set: String, id: String, options: Options },
    /// Only changes how the key looks
    Visual { set: String, id: String },
}

impl PlacedKey {
    pub fn set(&self) -> &str {
        match self {
            Self::Action { set, .. } | Self::Visual { set, .. } => set,
        }
    }

    /// Its id in its key set.
    pub fn id(&self) -> &str {
        match self {
            Self::Action { id, .. } | Self::Visual { id, .. } => id,
        }
    }

    pub fn key_type(&self) -> KeyType {
        match self {
            Self::Action { .. } => KeyType::Action,
            Self::Visual { .. } => KeyType::Visual,
        }
    }

    fn options(&self) -> Options {
        match self {
            Self::Action { options, .. } => options.clone(),
            Self::Visual { .. } => Options::new(),
        }
    }
}

/// A placed key as a file has it, before it's known to make sense.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct WrittenKey {
    set: String,
    id: Option<String>,
    /// What `id` and `type` were before; read only to say so
    key: Option<serde::de::IgnoredAny>,
    #[serde(rename = "type")]
    key_type: Option<KeyType>,
    options: Option<Options>,
}

const TYPES: &str = "\"type\": \"action\" for one a script draws and runs, or \"visual\" for one that only changes the look";

impl TryFrom<WrittenKey> for PlacedKey {
    type Error = DocError;

    fn try_from(WrittenKey { set, id, key, key_type, options }: WrittenKey) -> Result<Self, DocError> {
        if key.is_some() {
            return Err(error(format!("write \"id\" instead of \"key\", and {TYPES}")));
        }
        let id = id.ok_or_else(|| error(format!("what a layer takes from {set} needs its \"id\" there")))?;
        match (key_type, options) {
            (Some(KeyType::Action), options) => Ok(Self::Action { set, id, options: options.unwrap_or_default() }),
            (Some(KeyType::Visual), None) => Ok(Self::Visual { set, id }),
            (Some(KeyType::Visual), Some(_)) => Err(error(format!("{id} is a visual, which has no options: leave them out"))),
            (None, _) => Err(error(format!("{id} needs a type: write {TYPES}"))),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum KeyType {
    Action,
    Visual,
}

impl KeyType {
    fn article(self) -> &'static str {
        match self {
            Self::Action => "an",
            Self::Visual => "a",
        }
    }
}

impl fmt::Display for KeyType {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Action => "action",
            Self::Visual => "visual",
        })
    }
}

/// What the keyboard is sent: the layers both stacks use, and the stacks.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct KeyLayersDoc {
    pub layers: BTreeMap<String, LayerFile>,
    pub stacks: Stacks,
    /// What each installed key set the layers use declares, by set then id. Built-in sets aren't listed.
    #[serde(default)]
    pub key_sets: BTreeMap<String, DeclaredKeys>,
    /// The controller package that turns the Controlled layers on and off, by qualified id
    #[serde(default)]
    pub controller: Option<String>,
}

pub type DeclaredKeys = BTreeMap<String, DeclaredKey>;

/// What a key set says about one of its actions or visuals.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case", deny_unknown_fields)]
pub enum DeclaredKey {
    Action { title: String, prevents_default: bool },
    Visual { title: String },
}

impl DeclaredKey {
    pub fn title(&self) -> &str {
        match self {
            Self::Action { title, .. } | Self::Visual { title } => title,
        }
    }

    pub fn prevents_default(&self) -> bool {
        matches!(self, Self::Action { prevents_default: true, .. })
    }

    pub fn key_type(&self) -> KeyType {
        match self {
            Self::Action { .. } => KeyType::Action,
            Self::Visual { .. } => KeyType::Visual,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DocError(pub String);

impl fmt::Display for DocError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for DocError {}

fn error(text: String) -> DocError {
    DocError(text)
}

/// The key called `name`, if a layer can put something on it.
pub fn placeable(name: &str) -> Result<KeyId, DocError> {
    let unknown = match KeyId::parse(name) {
        Ok(key) => return why_not_placeable(key).map_or(Ok(key), Err),
        Err(unknown) => unknown,
    };
    let why_not = unknown.instead().iter().find_map(|key| why_not_placeable(*key));
    Err(match (unknown.instead(), why_not) {
        (_, None) => error(unknown.to_string()),
        ([ansi, iso], Some(why)) => error(format!("{name} isn't a key id. It is {ansi} on an ANSI keyboard and {iso} on an ISO one, and {why}")),
        (_, Some(why)) => error(format!("{name} isn't a key id, and {why}")),
    })
}

fn why_not_placeable(key: KeyId) -> Option<DocError> {
    if !key.is_on_a_board() {
        return Some(error(format!("{key} can only be sent: the keyboard has no such key to put anything on")));
    }
    key.sends().is_none().then(|| error(format!("nothing can be put on {key}, because the keyboard needs it to switch layers")))
}

/// What the key set declares under the id `placed` names, if that's of the type it says.
pub fn declared_as<'a>(placed: &PlacedKey, declared: &'a DeclaredKeys) -> Result<&'a DeclaredKey, DocError> {
    let (set, id, given) = (placed.set(), placed.id(), placed.key_type());
    let Some(key) = declared.get(id) else {
        let ids = declared.keys().map(String::as_str).collect::<Vec<_>>().join(", ");
        let has = if ids.is_empty() { "nothing".to_owned() } else { ids };
        return Err(error(format!("{set} has no {given} {id}; it has {has}")));
    };
    let is = key.key_type();
    if is != given {
        return Err(error(format!("{id} in {set} is {} {is}: write \"type\": \"{is}\"{}", is.article(), if is == KeyType::Visual { " and leave out options" } else { "" })));
    }
    Ok(key)
}

/// A doc whose layers, keys and stack entries check out, before a keyboard places it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct CheckedDoc {
    layers: BTreeMap<LayerId, CheckedLayer>,
    stacks: Stacks,
    controller: Option<String>,
}

#[derive(Clone, Debug, PartialEq)]
struct CheckedLayer {
    name: String,
    slots: Vec<(KeyId, Placement)>,
}

impl KeyLayersDoc {
    pub fn check(&self) -> Result<CheckedDoc, DocError> {
        let layers = self.layers.iter().map(|(id, file)| Ok((LayerId(id.clone()), self.check_layer(id, file)?))).collect::<Result<BTreeMap<_, _>, DocError>>()?;
        if let Some(entry) = self.stacks.base.iter().chain(&self.stacks.fn_).find(|e| !layers.contains_key(&e.layer)) {
            return Err(error(format!("a stack lists the layer {}, which isn't sent with it", entry.layer.0)));
        }
        Ok(CheckedDoc { layers, stacks: self.stacks.clone(), controller: self.controller.clone() })
    }

    fn check_layer(&self, id: &str, file: &LayerFile) -> Result<CheckedLayer, DocError> {
        if file.format != LAYER_FORMAT {
            return Err(error(format!("the layer {id} has format {}, not the {LAYER_FORMAT} this build reads", file.format)));
        }
        if let Some(set) = file.sets.keys().find(|set| !self.key_sets.contains_key(*set)) {
            return Err(error(format!("the layer {id} uses the key set {set}, which isn't installed")));
        }
        let sets: BTreeMap<SetId, Arc<Options>> = file.sets.iter().map(|(set, settings)| (SetId(set.clone()), Arc::new(settings.options.clone()))).collect();
        let mut slots = Vec::with_capacity(file.slots.len());
        for (name, placed) in &file.slots {
            let key = placeable(name).map_err(|e| error(format!("the layer {id}: {e}")))?;
            let set = SetId(placed.set().to_owned());
            let Some(set_options) = sets.get(&set).cloned() else {
                return Err(error(format!("the layer {id} puts something from {} on {name} but its sets don't list that key set", placed.set())));
            };
            let declared = declared_as(placed, &self.key_sets[placed.set()]).map_err(|e| error(format!("the layer {id} on {name}: {e}")))?;
            let placement = Placement { set, key: SetKeyId(placed.id().to_owned()), prevents_default: declared.prevents_default(), options: Arc::new(placed.options()), set_options };
            slots.push((key, placement));
        }
        Ok(CheckedLayer { name: file.name.clone(), slots })
    }
}

/// The layers on this keyboard's slots, and the keys they name that it doesn't have.
#[derive(Clone, Debug, Default)]
pub struct Placed {
    pub library: Library,
    pub stacks: Stacks,
    pub unplaced: Vec<String>,
}

impl CheckedDoc {
    /// The controller package's qualified id, if the theme has one.
    pub fn controller(&self) -> Option<&str> {
        self.controller.as_deref()
    }

    /// Every package the doc runs, by qualified id: the key sets its layers use, and its controller.
    pub fn packages(&self) -> BTreeSet<&str> {
        let sets = self.layers.values().flat_map(|layer| &layer.slots).map(|(_, placement)| placement.set.0.as_str());
        sets.chain(self.controller()).collect()
    }

    pub fn place(&self, variant: Variant) -> Placed {
        let mut unplaced = Vec::new();
        let library = self
            .layers
            .iter()
            .map(|(id, layer)| {
                let mut slots = BTreeMap::new();
                for (key, placement) in &layer.slots {
                    match key.position(variant).and_then(Slot::new) {
                        Some(slot) => {
                            slots.insert(slot, placement.clone());
                        }
                        None => unplaced.push(format!("{key} in {}", id.0)),
                    }
                }
                (id.clone(), Layer { name: layer.name.clone(), slots })
            })
            .collect();
        Placed { library, stacks: self.stacks.clone(), unplaced }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{LayerPriority, StackEntry};
    use glassdeck_layout::Variant;

    const MEDIA: &str = "key_set.local.user.media";
    const SHORTCUTS: &str = "key_set.local.user.shortcuts";

    /// `json` with the Media set's `prev` and the Shortcuts set's `blank` and its visual `logo` installed.
    fn doc(json: &str) -> KeyLayersDoc {
        let mut doc: KeyLayersDoc = serde_json::from_str(json).unwrap();
        let action = || DeclaredKey::Action { title: String::new(), prevents_default: true };
        doc.key_sets.insert(MEDIA.into(), [("prev".into(), action())].into());
        doc.key_sets.insert(SHORTCUTS.into(), [("blank".into(), action()), ("logo".into(), DeclaredKey::Visual { title: String::new() })].into());
        doc
    }

    const MUSIC: &str = r#"{
        "layers": {
            "music": { "format": 1, "name": "Music",
                "sets": { "key_set.local.user.media": {}, "key_set.local.user.shortcuts": {} },
                "slots": {
                    "F7": { "set": "key_set.local.user.media", "id": "prev", "type": "action" },
                    "F8": { "set": "key_set.local.user.shortcuts", "id": "logo", "type": "visual" },
                    "Backslash": { "set": "key_set.local.user.shortcuts", "id": "blank", "type": "action", "options": { "label": "Hi" } } } } },
        "stacks": { "base": [ { "layer": "music", "priority": "high", "controlled": true } ], "fn": [ { "layer": "music" } ] }
    }"#;

    fn slot(key: &str, variant: Variant) -> Slot {
        Slot::new(KeyId::parse(key).unwrap().position(variant).unwrap()).unwrap()
    }

    #[test]
    fn an_action_goes_on_the_key_its_id_names_on_either_board() {
        for (variant, backslash) in [(Variant::Ansi, 44), (Variant::Iso, 58)] {
            let placed = doc(MUSIC).check().unwrap().place(variant);
            let music = &placed.library[&LayerId("music".into())];
            assert_eq!(music.name, "Music");
            assert_eq!(music.slots.len(), 3);
            let prev = &music.slots[&slot("F7", variant)];
            assert_eq!((&prev.key, prev.prevents_default), (&SetKeyId("prev".into()), true));
            let blank = &music.slots[&Slot::new(backslash).unwrap()];
            assert_eq!((&blank.key, &blank.options["label"]), (&SetKeyId("blank".into()), &"Hi".into()));
            assert_eq!(placed.stacks.base, [StackEntry { layer: LayerId("music".into()), priority: LayerPriority::High, controlled: true }]);
            assert_eq!(placed.stacks.fn_, [StackEntry { layer: LayerId("music".into()), priority: LayerPriority::Normal, controlled: false }]);
            assert!(placed.unplaced.is_empty());
        }
    }

    #[test]
    fn a_visual_changes_the_keys_look_and_the_key_still_types() {
        let placed = doc(MUSIC).check().unwrap().place(Variant::Ansi);
        let music = &placed.library[&LayerId("music".into())];
        let f8 = slot("F8", Variant::Ansi);
        let keymap = glassdeck_layout::keymap::Keymap::default_for(Variant::Ansi);
        let shown = crate::shown(&[music], &keymap, crate::FwLayer::Base, f8, false);
        assert!(matches!(shown, crate::Shown::Placed(p) if p.key.0 == "logo"));
        let mask = crate::mask(&[music], &BTreeSet::new());
        assert!(!mask.contains(f8) && mask.contains(slot("F7", Variant::Ansi)));
    }

    #[test]
    fn a_key_the_board_lacks_is_left_unplaced() {
        let checked = doc(&MUSIC.replace("\"F7\"", "\"Insert\"")).check().unwrap();
        assert!(checked.place(Variant::Ansi).unplaced.is_empty());
        let iso = checked.place(Variant::Iso);
        assert_eq!(iso.unplaced, ["Insert in music"]);
        assert_eq!(iso.library[&LayerId("music".into())].slots.len(), 2);
    }

    #[test]
    fn bad_docs_are_refused_with_the_reason() {
        let refused = |from: &str, to: &str| {
            let json = MUSIC.replace(from, to);
            assert_ne!(json, MUSIC);
            doc(&json).check().unwrap_err().0
        };
        assert!(refused("\"layer\": \"music\", \"priority\"", "\"layer\": \"gone\", \"priority\"").contains("gone"));
        assert!(refused("\"id\": \"prev\"", "\"id\": \"rewind\"").contains("no action rewind; it has prev"));
        assert!(refused("\"key_set.local.user.media\": {}, ", "").contains("don't list that key set"));
        assert!(refused("\"format\": 1", "\"format\": 2").contains("format 2"));
        assert!(refused(MEDIA, "key_set.local.user.spotify").contains("isn't installed"));
    }

    #[test]
    fn an_old_name_or_the_wrong_type_is_refused_with_what_to_write() {
        let refused = |from: &str, to: &str| {
            let json = MUSIC.replace(from, to);
            assert_ne!(json, MUSIC);
            match serde_json::from_str::<KeyLayersDoc>(&json) {
                Err(e) => e.to_string(),
                Ok(_) => doc(&json).check().unwrap_err().0,
            }
        };
        assert!(refused("\"F7\"", "\"KC_F7\"").contains("KC_F7 isn't a key id: write F7"));
        assert!(refused("\"F7\"", "\"key:7\"").contains("write F7"));
        assert!(refused("\"id\": \"prev\", \"type\": \"action\"", "\"key\": \"prev\"").contains("write \"id\" instead of \"key\", and \"type\""));
        assert!(refused("\"id\": \"prev\", \"type\": \"action\"", "\"id\": \"prev\"").contains("prev needs a type: write \"type\": \"action\""));
        assert!(refused("\"id\": \"prev\", \"type\": \"action\"", "\"id\": \"prev\", \"type\": \"visual\"").contains("is an action: write \"type\": \"action\""));
        assert!(refused("\"id\": \"logo\", \"type\": \"visual\"", "\"id\": \"logo\", \"type\": \"action\"").contains("is a visual: write \"type\": \"visual\" and leave out options"));
        assert!(refused("\"id\": \"logo\", \"type\": \"visual\"", "\"id\": \"logo\", \"type\": \"visual\", \"options\": {}").contains("has no options"));
        for only_sent in ["F13", "KC_F13", "KC_MEDIA_PLAY_PAUSE"] {
            let said = refused("\"F7\"", &format!("\"{only_sent}\""));
            assert!(said.contains("can only be sent") && !said.contains("write"), "{said}");
        }
        assert!(refused("\"F7\"", "\"LeftFn\"").contains("nothing can be put on LeftFn"));
        assert!(refused("\"F7\"", "\"key:80\"").contains("It is RightFn on an ANSI keyboard and Space on an ISO one, and nothing can be put on RightFn"));
    }

    #[test]
    fn what_an_error_says_to_write_is_a_key_a_layer_takes_on_the_same_board() {
        let other_names = KeyId::all().map(|id| id.as_str().to_lowercase()).chain(["KC_F7", "KC_F13", "KC_MEDIA_PLAY_PAUSE"].map(str::to_owned));
        for name in other_names.chain((0..90).map(|position| format!("key:{position}"))) {
            let Err(said) = placeable(&name) else { continue };
            let Some((_, advice)) = said.0.split_once(": write ") else { continue };
            let ids: Vec<&str> = advice.trim_end_matches(" on an ISO keyboard").split(", or ").collect();
            assert!(ids.iter().all(|id| placeable(id).is_ok()), "{name}: {said}");
            if let Some(position) = name.strip_prefix("key:") {
                let at = |variant| KeyId::at(position.parse().unwrap(), variant).map(|key| key.to_string());
                let boards = [Variant::Ansi, Variant::Iso].map(at);
                assert!(boards.iter().flatten().all(|id| ids.contains(&id.as_str())), "{name} is {boards:?}, but it says: {said}");
            }
        }
    }

    #[test]
    fn a_placed_key_is_written_as_it_is_read() {
        for json in [r#"{"type":"action","set":"s","id":"a","options":{"n":1}}"#, r#"{"type":"visual","set":"s","id":"v"}"#] {
            let placed: PlacedKey = serde_json::from_str(json).unwrap();
            assert_eq!(serde_json::to_string(&placed).unwrap(), json);
        }
    }

    #[test]
    fn layer_ids_make_safe_file_names() {
        assert_eq!(layer_file_name("music-2").unwrap(), "music-2.layer.json");
        for bad in ["", "Music", "../x", "a.b", "a b"] {
            assert!(layer_file_name(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn unknown_fields_are_refused() {
        let json = MUSIC.replace("\"name\": \"Music\"", "\"name\": \"Music\", \"colour\": 1");
        assert!(serde_json::from_str::<KeyLayersDoc>(&json).is_err());
    }
}
