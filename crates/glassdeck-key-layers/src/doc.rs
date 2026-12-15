//! Key layers as library files and as the keyboard gets them: slots by name, keys by set and id.

use std::collections::BTreeMap;
use std::fmt;

use glassdeck_layout::keymap::{KeyAction, Keymap};
use serde::{Deserialize, Serialize};

use crate::built_in::BuiltInKey;
use crate::{Entry, Layer, LayerId, Library, Options, Placement, Priority, SetId, KeyId, Slot, Stacks};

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
    /// By slot name: a code such as `KC_F7`, which follows remaps, or a position such as `key:84`
    #[serde(default)]
    pub slots: BTreeMap<String, PlacedKey>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SetSettings {
    #[serde(default)]
    pub options: Options,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PlacedKey {
    pub set: String,
    pub key: String,
    #[serde(default)]
    pub options: Options,
}

/// What the keyboard is sent: the layers both stacks use, and the stacks.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct KeyLayersDoc {
    pub layers: BTreeMap<String, LayerFile>,
    pub stacks: StacksDoc,
    /// The keys each installed key set the layers use declares, by set then key id. Built-in sets aren't listed.
    #[serde(default)]
    pub key_sets: BTreeMap<String, DeclaredKeys>,
    /// The controller package that turns the Controlled layers on and off, by qualified id
    #[serde(default)]
    pub controller: Option<String>,
}

pub type DeclaredKeys = BTreeMap<String, DeclaredKey>;

/// What a key set's `script.key` says about one key.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DeclaredKey {
    pub title: String,
    pub prevents_default: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StacksDoc {
    #[serde(default)]
    pub base: Vec<EntryDoc>,
    #[serde(default, rename = "fn")]
    pub fn_: Vec<EntryDoc>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EntryDoc {
    pub layer: String,
    #[serde(default)]
    pub priority: PriorityDoc,
    #[serde(default)]
    pub controlled: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PriorityDoc {
    High,
    #[default]
    Normal,
    Low,
}

impl From<PriorityDoc> for Priority {
    fn from(p: PriorityDoc) -> Self {
        match p {
            PriorityDoc::High => Self::High,
            PriorityDoc::Normal => Self::Normal,
            PriorityDoc::Low => Self::Low,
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

/// Where a layer puts a key, before the keyboard's keymap says which slot that is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SlotName {
    /// The first key whose base keymap action sends this code
    Code(String),
    Position(Slot),
}

impl SlotName {
    pub fn parse(name: &str) -> Result<Self, DocError> {
        if let Some(position) = name.strip_prefix("key:") {
            let slot = position.parse().ok().and_then(Slot::new);
            return slot.map(Self::Position).ok_or_else(|| error(format!("{name} isn't a key position")));
        }
        if name.starts_with("KC_") && name.len() > 3 {
            return Ok(Self::Code(name.to_owned()));
        }
        Err(error(format!("{name} is neither a code such as KC_F7 nor a position such as key:84")))
    }

    pub fn resolve(&self, keymap: &Keymap) -> Option<Slot> {
        match self {
            Self::Position(slot) => Some(*slot),
            Self::Code(code) => keymap
                .base()
                .iter()
                .position(|action| matches!(action, KeyAction::Key { code: c, .. } if c == code))
                .and_then(Slot::new),
        }
    }
}

/// A doc whose layers, slot names, keys and stack entries check out, before a keymap places it.
#[derive(Clone, Debug, PartialEq)]
pub struct CheckedDoc {
    layers: BTreeMap<LayerId, CheckedLayer>,
    stacks: Stacks,
    controller: Option<String>,
}

#[derive(Clone, Debug, PartialEq)]
struct CheckedLayer {
    name: String,
    sets: Vec<(SetId, Options)>,
    slots: Vec<(SlotName, Placement)>,
}

/// The keys only a package declares, so far none: plugin keys come with `script.key`.
impl KeyLayersDoc {
    pub fn check(&self) -> Result<CheckedDoc, DocError> {
        let layers = self.layers.iter().map(|(id, file)| Ok((LayerId(id.clone()), self.check_layer(id, file)?))).collect::<Result<BTreeMap<_, _>, DocError>>()?;
        let entries = |stack: &[EntryDoc]| {
            stack
                .iter()
                .map(|e| {
                    let layer = LayerId(e.layer.clone());
                    if !layers.contains_key(&layer) {
                        return Err(error(format!("a stack lists the layer {}, which isn't sent with it", e.layer)));
                    }
                    Ok(Entry { layer, priority: e.priority.into(), controlled: e.controlled })
                })
                .collect::<Result<Vec<_>, DocError>>()
        };
        let stacks = Stacks { base: entries(&self.stacks.base)?, fn_: entries(&self.stacks.fn_)? };
        Ok(CheckedDoc { layers, stacks, controller: self.controller.clone() })
    }
}

impl KeyLayersDoc {
    fn check_layer(&self, id: &str, file: &LayerFile) -> Result<CheckedLayer, DocError> {
        if file.format != LAYER_FORMAT {
            return Err(error(format!("the layer {id} has format {}, not the {LAYER_FORMAT} this build reads", file.format)));
        }
        if let Some(set) = file.sets.keys().find(|set| !BuiltInKey::is_built_in_set(set) && !self.key_sets.contains_key(*set)) {
            return Err(error(format!("the layer {id} uses the key set {set}, which isn't installed")));
        }
        let sets = file.sets.iter().map(|(set, settings)| (SetId(set.clone()), settings.options.clone())).collect();
        let mut slots = Vec::with_capacity(file.slots.len());
        for (name, placed) in &file.slots {
            let slot = SlotName::parse(name)?;
            if !file.sets.contains_key(&placed.set) {
                return Err(error(format!("the layer {id} places a key from {} on {name} but doesn't use that key set", placed.set)));
            }
            let prevents_default = self.declared(&placed.set, &placed.key).ok_or_else(|| error(format!("{} has no key {}", placed.set, placed.key)))?;
            match BuiltInKey::find(&placed.set, &placed.key) {
                Some(BuiltInKey::Image) => BuiltInKey::picture(&placed.options).map(drop),
                Some(key) => key.sends(&placed.options).map(drop),
                None => Ok(()),
            }
            .map_err(|why| error(format!("{name} in the layer {id}: {why}")))?;
            let set_options = file.sets[&placed.set].options.clone();
            let placement = Placement { set: SetId(placed.set.clone()), key: KeyId(placed.key.clone()), prevents_default, options: placed.options.clone(), set_options };
            slots.push((slot, placement));
        }
        Ok(CheckedLayer { name: file.name.clone(), sets, slots })
    }

    /// Whether `set`'s `key` prevents the default action, if the set has that key.
    fn declared(&self, set: &str, key: &str) -> Option<bool> {
        match BuiltInKey::find(set, key) {
            Some(built_in) => Some(built_in.prevents_default()),
            None => self.key_sets.get(set)?.get(key).map(|declared| declared.prevents_default),
        }
    }
}

/// The layers on this keyboard's slots, and the slot names its keymap has no key for.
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

    pub fn place(&self, keymap: &Keymap) -> Placed {
        let mut unplaced = Vec::new();
        let library = self
            .layers
            .iter()
            .map(|(id, layer)| {
                let mut slots = BTreeMap::new();
                for (name, placement) in &layer.slots {
                    match name.resolve(keymap) {
                        Some(slot) => {
                            slots.insert(slot, placement.clone());
                        }
                        None => unplaced.push(format!("{} in {}", slot_name_text(name), id.0)),
                    }
                }
                (id.clone(), Layer { name: layer.name.clone(), sets: layer.sets.clone(), slots })
            })
            .collect();
        Placed { library, stacks: self.stacks.clone(), unplaced }
    }
}

fn slot_name_text(name: &SlotName) -> String {
    match name {
        SlotName::Code(code) => code.clone(),
        SlotName::Position(slot) => format!("key:{}", slot.index()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::built_in::MEDIA_ICONS_SET;
    use glassdeck_layout::Variant;

    fn doc(json: &str) -> KeyLayersDoc {
        serde_json::from_str(json).unwrap()
    }

    const MUSIC: &str = r#"{
        "layers": {
            "music": { "format": 1, "name": "Music",
                "sets": { "media-icons": {}, "builtin": {} },
                "slots": {
                    "KC_F7": { "set": "media-icons", "key": "prev" },
                    "key:20": { "set": "builtin", "key": "send", "options": { "label": "Hi", "code": "KC_F13" } } } } },
        "stacks": { "base": [ { "layer": "music", "priority": "high", "controlled": true } ], "fn": [ { "layer": "music" } ] }
    }"#;

    #[test]
    fn a_doc_checks_and_places_by_code_and_position() {
        let keymap = Keymap::default_for(Variant::Ansi);
        let placed = doc(MUSIC).check().unwrap().place(&keymap);
        let f7 = SlotName::Code("KC_F7".into()).resolve(&keymap).unwrap();
        let music = &placed.library[&LayerId("music".into())];
        assert_eq!(music.name, "Music");
        assert_eq!(music.slots[&f7].key, KeyId("prev".into()));
        assert!(!music.slots[&f7].prevents_default);
        let send = &music.slots[&Slot::new(20).unwrap()];
        assert!(send.prevents_default);
        assert_eq!(send.options["label"], "Hi");
        assert_eq!(placed.stacks.base, [Entry { layer: LayerId("music".into()), priority: Priority::High, controlled: true }]);
        assert_eq!(placed.stacks.fn_, [Entry { layer: LayerId("music".into()), priority: Priority::Normal, controlled: false }]);
        assert!(placed.unplaced.is_empty());
    }

    #[test]
    fn a_code_no_key_sends_is_left_unplaced() {
        let json = MUSIC.replace("KC_F7", "KC_F24");
        let placed = doc(&json).check().unwrap().place(&Keymap::default_for(Variant::Ansi));
        assert_eq!(placed.unplaced, ["KC_F24 in music"]);
        assert_eq!(placed.library[&LayerId("music".into())].slots.len(), 1);
    }

    #[test]
    fn bad_docs_are_refused_with_the_reason() {
        let refused = |json: String| doc(&json).check().unwrap_err().0;
        assert!(refused(MUSIC.replace("\"layer\": \"music\", \"priority\"", "\"layer\": \"gone\", \"priority\"")).contains("gone"));
        assert!(refused(MUSIC.replace("\"key\": \"prev\"", "\"key\": \"rewind\"")).contains("no key rewind"));
        assert!(refused(MUSIC.replace("\"media-icons\": {}, ", "")).contains("doesn't use that key set"));
        assert!(refused(MUSIC.replace("key:20", "key:96")).contains("isn't a key position"));
        assert!(refused(MUSIC.replace("KC_F7", "F7")).contains("neither a code"));
        assert!(refused(MUSIC.replace("\"format\": 1", "\"format\": 2")).contains("format 2"));
        assert!(refused(MUSIC.replace(MEDIA_ICONS_SET, "key_set.local.user.spotify")).contains("isn't installed"));
    }

    #[test]
    fn a_plugin_key_is_checked_against_what_its_set_declares() {
        let spotify = "key_set.local.user.spotify";
        let mut doc = doc(&MUSIC.replace(MEDIA_ICONS_SET, spotify).replace("\"key\": \"prev\"", "\"key\": \"play_pause\""));
        let play_pause = DeclaredKey { title: "Play/Pause".into(), prevents_default: true };
        doc.key_sets.insert(spotify.into(), [("play_pause".into(), play_pause)].into());
        let placed = doc.check().unwrap().place(&Keymap::default_for(Variant::Ansi));
        assert!(placed.library[&LayerId("music".into())].slots.values().any(|p| p.set.0 == spotify && p.prevents_default));
        doc.key_sets.get_mut(spotify).unwrap().clear();
        assert!(doc.check().unwrap_err().0.contains("has no key play_pause"));
    }

    #[test]
    fn layer_ids_make_safe_file_names() {
        assert_eq!(layer_file_name("music-2").unwrap(), "music-2.layer.json");
        for bad in ["", "Music", "../x", "a.b", "a b"] {
            assert!(layer_file_name(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn an_image_key_needs_a_small_base64_picture() {
        let image = |options: &str| MUSIC.replace(r#"{ "set": "media-icons", "key": "prev" }"#, &format!(r#"{{ "set": "builtin", "key": "image", "options": {options} }}"#));
        assert!(doc(&image(r#"{ "picture": "iVBORw0KGgo=" }"#)).check().is_ok());
        let refused = |json: String| doc(&json).check().unwrap_err().0;
        assert!(refused(image("{}")).contains("needs a picture"));
        assert!(refused(image(r#"{ "picture": "not base64!" }"#)).contains("isn't base64"));
        let big = "A".repeat(crate::built_in::MAX_PICTURE_BYTES / 3 * 4 + 8);
        assert!(refused(image(&format!(r#"{{ "picture": "{big}" }}"#))).contains("KiB"));
    }

    #[test]
    fn unknown_fields_are_refused() {
        let json = MUSIC.replace("\"name\": \"Music\"", "\"name\": \"Music\", \"colour\": 1");
        assert!(serde_json::from_str::<KeyLayersDoc>(&json).is_err());
    }
}
