//! Key layers as the keyboard is sent them, and what has to be true of them.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::sync::Arc;

use glassdeck_layout::Variant;
use glassdeck_layout::key_id::KeyId;
use serde::{Deserialize, Serialize};

use crate::details::{LayerDetails, PlacedKey, SubLayer, SubLayerName};
use crate::sub_layers::{OwnKey, OwnKeys, SubLayersNow, showing};
use crate::{Layer, LayerId, Library, Options, Placement, SetId, SetKeyId, Slot, Stacks};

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
    /// By the layer package's qualified id
    pub layers: BTreeMap<String, SentLayer>,
    pub stacks: Stacks,
    /// What each installed key set the layers use declares, by set then id. Built-in sets aren't listed.
    #[serde(default)]
    pub key_sets: BTreeMap<String, DeclaredKeys>,
    /// The controller package that turns the Controlled layers on and off, by qualified id
    #[serde(default)]
    pub controller: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SentLayer {
    /// What a controller calls it by
    pub title: String,
    pub details: LayerDetails,
    /// Whether it has a script, which its package on the keyboard has
    #[serde(default)]
    pub scripted: bool,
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

pub(crate) fn error(text: String) -> DocError {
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
    title: String,
    scripted: bool,
    /// Topmost first
    sub_layers: Vec<CheckedSubLayer>,
}

#[derive(Clone, Debug, PartialEq)]
struct CheckedSubLayer {
    name: SubLayerName,
    on_by_default: bool,
    keys: Vec<(KeyId, Placement)>,
}

impl KeyLayersDoc {
    pub fn check(&self) -> Result<CheckedDoc, DocError> {
        let layers = self.layers.iter().map(|(id, layer)| Ok((LayerId(id.clone()), self.check_layer(id, layer)?))).collect::<Result<BTreeMap<_, _>, DocError>>()?;
        if let Some(entry) = self.stacks.base.iter().chain(&self.stacks.fn_).find(|e| !layers.contains_key(&e.layer)) {
            return Err(error(format!("a stack lists {}, which isn't sent with it", entry.layer.0)));
        }
        Ok(CheckedDoc { layers, stacks: self.stacks.clone(), controller: self.controller.clone() })
    }

    fn check_layer(&self, id: &str, SentLayer { title, details, scripted }: &SentLayer) -> Result<CheckedLayer, DocError> {
        if let Some(set) = details.sets().keys().find(|set| !self.key_sets.contains_key(*set)) {
            return Err(error(format!("{id} uses the key set {set}, which isn't installed")));
        }
        let sets: SetOptions = details.sets().iter().map(|(set, settings)| (set.as_str(), Arc::new(settings.options.clone()))).collect();
        let sub_layers = details.sub_layers().iter().map(|sub_layer| self.check_sub_layer(id, sub_layer, &sets)).collect::<Result<_, _>>()?;
        Ok(CheckedLayer { title: title.clone(), scripted: *scripted, sub_layers })
    }

    fn check_sub_layer(&self, layer: &str, sub_layer: &SubLayer, sets: &SetOptions) -> Result<CheckedSubLayer, DocError> {
        let placement = |(name, placed): (&String, &PlacedKey)| {
            let on_key = |e: DocError| error(format!("{layer} has a mistake in {} on {name}: {e}", sub_layer.name));
            let key = placeable(name).map_err(on_key)?;
            Ok((key, self.placement(placed, sets).map_err(on_key)?))
        };
        let keys = sub_layer.fixed_keys().into_iter().flatten().map(placement).collect::<Result<_, _>>()?;
        Ok(CheckedSubLayer { name: sub_layer.name.clone(), on_by_default: sub_layer.on_by_default, keys })
    }

    fn placement(&self, placed: &PlacedKey, sets: &SetOptions) -> Result<Placement, DocError> {
        let Some(set_options) = sets.get(placed.set()).cloned() else {
            return Err(error(format!("it takes a key from {}, but the layer's sets don't list that key set", placed.set())));
        };
        let declared = declared_as(placed, &self.key_sets[placed.set()])?;
        Ok(Placement {
            set: SetId(placed.set().to_owned()),
            key: SetKeyId(placed.id().to_owned()),
            prevents_default: declared.prevents_default(),
            options: Arc::new(placed.options()),
            set_options,
        })
    }
}

/// Each key set's settings in one layer, by the set's id.
type SetOptions<'a> = BTreeMap<&'a str, Arc<Options>>;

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

    /// The layers that have a script.
    pub fn scripted(&self) -> impl Iterator<Item = &LayerId> {
        self.layers.iter().filter(|(_, layer)| layer.scripted).map(|(id, _)| id)
    }

    /// Every package the doc runs, by qualified id: the key sets its layers use, the layers with a script,
    /// and its controller.
    pub fn packages(&self) -> BTreeSet<&str> {
        let sub_layers = self.layers.values().flat_map(|layer| &layer.sub_layers);
        let sets = sub_layers.flat_map(|sub_layer| &sub_layer.keys).map(|(_, placement)| placement.set.0.as_str());
        sets.chain(self.scripted().map(|layer| layer.0.as_str())).chain(self.controller()).collect()
    }

    /// `now` is what the layers' scripts have made of them. A layer it doesn't have shows its defaults.
    pub fn place(&self, variant: Variant, now: &BTreeMap<LayerId, SubLayersNow>) -> Placed {
        let mut placed = Placed { stacks: self.stacks.clone(), ..Placed::default() };
        for (id, layer) in &self.layers {
            let now = now.get(id);
            let sub_layers: Vec<_> = layer.sub_layers.iter().map(|sub_layer| (sub_layer.is_on(now), sub_layer.on_slots(variant, id, now))).collect();
            let missing = sub_layers.iter().flat_map(|(_, on_slots)| &on_slots.missing);
            placed.unplaced.extend(missing.map(|key| format!("{key} in {}", id.0)));
            let slots = showing(sub_layers.iter().map(|(on, on_slots)| (*on, &on_slots.keys)));
            let slots = slots.into_iter().map(|(slot, placement)| (*slot, placement.clone())).collect();
            placed.library.insert(id.clone(), Layer { title: layer.title.clone(), slots });
        }
        placed
    }
}

/// A sub-layer's keys on one keyboard, and those that keyboard doesn't have.
struct OnSlots {
    keys: BTreeMap<Slot, Placement>,
    missing: Vec<KeyId>,
}

impl CheckedSubLayer {
    fn is_on(&self, now: Option<&SubLayersNow>) -> bool {
        now.map_or(self.on_by_default, |now| now.on.contains(&self.name))
    }

    fn on_slots(&self, variant: Variant, layer: &LayerId, now: Option<&SubLayersNow>) -> OnSlots {
        let filled = now.and_then(|now| now.filled.get(&self.name)).map(|keys| own_placements(layer, keys));
        let mut on_slots = OnSlots { keys: BTreeMap::new(), missing: Vec::new() };
        for (key, placement) in self.keys.iter().cloned().chain(filled.into_iter().flatten()) {
            match key.position(variant).and_then(Slot::new) {
                Some(slot) => {
                    on_slots.keys.insert(slot, placement);
                }
                None => on_slots.missing.push(key),
            }
        }
        on_slots
    }
}

/// A layer's own keys go by the layer's id, as its script draws them.
fn own_placements(layer: &LayerId, keys: &OwnKeys) -> Vec<(KeyId, Placement)> {
    let placement = |own: &OwnKey| Placement {
        set: SetId(layer.0.clone()),
        key: SetKeyId(own.id.clone()),
        prevents_default: own.prevents_default,
        options: Arc::clone(&own.options),
        set_options: Arc::default(),
    };
    keys.iter().map(|(key, own)| (*key, placement(own))).collect()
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
            "layer.local.user.music": { "title": "Music", "details": {
                "sets": { "key_set.local.user.media": {}, "key_set.local.user.shortcuts": {} },
                "sub_layers": [
                    { "name": "paused", "type": "fixed", "on_by_default": false, "slots": {
                        "F9": { "set": "key_set.local.user.media", "id": "prev", "type": "action" } } },
                    { "name": "filled", "type": "dynamic", "on_by_default": true },
                    { "name": "main", "type": "fixed", "on_by_default": true, "slots": {
                        "F7": { "set": "key_set.local.user.media", "id": "prev", "type": "action" },
                        "F8": { "set": "key_set.local.user.shortcuts", "id": "logo", "type": "visual" },
                        "Backslash": { "set": "key_set.local.user.shortcuts", "id": "blank", "type": "action", "options": { "label": "Hi" } } } } ] } } },
        "stacks": { "base": [ { "layer": "layer.local.user.music", "priority": "high", "controlled": true } ], "fn": [ { "layer": "layer.local.user.music" } ] }
    }"#;

    fn music_id() -> LayerId {
        LayerId("layer.local.user.music".into())
    }

    fn slot(key: &str, variant: Variant) -> Slot {
        Slot::new(KeyId::parse(key).unwrap().position(variant).unwrap()).unwrap()
    }

    #[test]
    fn an_action_goes_on_the_key_its_id_names_on_either_board() {
        for (variant, backslash) in [(Variant::Ansi, 44), (Variant::Iso, 58)] {
            let placed = doc(MUSIC).check().unwrap().place(variant, &BTreeMap::new());
            let music = &placed.library[&music_id()];
            assert_eq!(music.title, "Music");
            assert_eq!(music.slots.len(), 3);
            let prev = &music.slots[&slot("F7", variant)];
            assert_eq!((&prev.key, prev.prevents_default), (&SetKeyId("prev".into()), true));
            let blank = &music.slots[&Slot::new(backslash).unwrap()];
            assert_eq!((&blank.key, &blank.options["label"]), (&SetKeyId("blank".into()), &"Hi".into()));
            assert_eq!(placed.stacks.base, [StackEntry { layer: music_id(), priority: LayerPriority::High, controlled: true }]);
            assert_eq!(placed.stacks.fn_, [StackEntry { layer: music_id(), priority: LayerPriority::Normal, controlled: false }]);
            assert!(placed.unplaced.is_empty());
        }
    }

    #[test]
    fn a_visual_changes_the_keys_look_and_the_key_still_types() {
        let placed = doc(MUSIC).check().unwrap().place(Variant::Ansi, &BTreeMap::new());
        let music = &placed.library[&music_id()];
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
        assert!(checked.place(Variant::Ansi, &BTreeMap::new()).unplaced.is_empty());
        let iso = checked.place(Variant::Iso, &BTreeMap::new());
        assert_eq!(iso.unplaced, ["Insert in layer.local.user.music"]);
        assert_eq!(iso.library[&music_id()].slots.len(), 2);
    }

    #[test]
    fn a_layers_script_decides_which_of_its_sub_layers_show_and_what_fills_them() {
        let checked = doc(MUSIC).check().unwrap();
        let name = |name: &str| SubLayerName::parse(name).unwrap();
        let own = OwnKey { id: "label".into(), options: Arc::default(), prevents_default: true };
        let now = SubLayersNow { on: [name("paused"), name("filled")].into(), filled: [(name("filled"), [(KeyId::parse("F7").unwrap(), own)].into())].into() };
        let placed = checked.place(Variant::Ansi, &[(music_id(), now)].into());
        let shown: Vec<(usize, &str, &str)> = placed.library[&music_id()].slots.iter().map(|(slot, placed)| (slot.index(), placed.set.0.as_str(), placed.key.0.as_str())).collect();
        assert_eq!(shown, [(7, "layer.local.user.music", "label"), (9, MEDIA, "prev")], "main is off, so F8 and Backslash show nothing");
    }

    #[test]
    fn bad_docs_are_refused_with_the_reason() {
        let refused = |from: &str, to: &str| {
            let json = MUSIC.replace(from, to);
            assert_ne!(json, MUSIC);
            doc(&json).check().unwrap_err().0
        };
        assert!(refused("\"layer\": \"layer.local.user.music\", \"priority\"", "\"layer\": \"gone\", \"priority\"").contains("gone"));
        assert!(refused("\"id\": \"prev\"", "\"id\": \"rewind\"").contains("no action rewind; it has prev"));
        assert!(refused("\"key_set.local.user.media\": {}, ", "").contains("don't list that key set"));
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
    fn unknown_fields_are_refused() {
        let json = MUSIC.replace("\"title\": \"Music\"", "\"title\": \"Music\", \"colour\": 1");
        assert!(serde_json::from_str::<KeyLayersDoc>(&json).is_err());
    }
}
