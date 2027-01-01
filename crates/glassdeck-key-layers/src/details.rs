//! A layer as its package's manifest has it, under `details`.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

use serde::{Deserialize, Serialize};

use crate::Options;
use crate::doc::KeyType;
use crate::error::{LayerError, SubLayerNameProblem};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(try_from = "WrittenLayer")]
pub struct LayerDetails {
    sets: BTreeMap<String, SetSettings>,
    sub_layers: Vec<SubLayer>,
}

impl LayerDetails {
    /// From a manifest's `details`.
    pub fn read(details: &serde_json::Value) -> Result<Self, LayerError> {
        WrittenLayer::deserialize(details).map_err(|e| LayerError::Malformed { message: e.to_string() })?.try_into()
    }

    /// `sub_layers` are topmost first.
    pub fn new(sets: BTreeMap<String, SetSettings>, sub_layers: Vec<SubLayer>) -> Result<Self, LayerError> {
        if sub_layers.is_empty() {
            return Err(LayerError::NoSubLayers);
        }
        let mut names = BTreeSet::new();
        if let Some(twice) = sub_layers.iter().find(|sub_layer| !names.insert(sub_layer.name.as_str())) {
            return Err(LayerError::SubLayerNameTaken { name: twice.name.to_string() });
        }
        Ok(Self { sets, sub_layers })
    }

    /// Each key set the layer uses, with its set-wide settings.
    pub fn sets(&self) -> &BTreeMap<String, SetSettings> {
        &self.sets
    }

    /// Topmost first.
    pub fn sub_layers(&self) -> &[SubLayer] {
        &self.sub_layers
    }

    /// What every fixed sub-layer puts on keys, by the key's name.
    pub fn placed(&self) -> impl Iterator<Item = (&str, &PlacedKey)> {
        self.sub_layers.iter().filter_map(SubLayer::fixed_keys).flatten().map(|(name, placed)| (name.as_str(), placed))
    }
}

/// Fields it doesn't know are ignored, as in every package's details.
#[derive(Deserialize)]
struct WrittenLayer {
    #[serde(default)]
    sets: BTreeMap<String, SetSettings>,
    sub_layers: Vec<ReadSubLayer>,
}

impl TryFrom<WrittenLayer> for LayerDetails {
    type Error = LayerError;

    fn try_from(WrittenLayer { sets, sub_layers }: WrittenLayer) -> Result<Self, LayerError> {
        Self::new(sets, sub_layers.into_iter().map(SubLayer::try_from).collect::<Result<_, _>>()?)
    }
}

/// Keys of a layer that show together, while it's on.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(try_from = "ReadSubLayer", into = "WrittenSubLayer")]
pub struct SubLayer {
    pub name: SubLayerName,
    pub on_by_default: bool,
    pub keys: SubLayerKeys,
}

#[derive(Clone, Debug, PartialEq)]
pub enum SubLayerKeys {
    /// By the id of the key each goes on, such as `F7`
    Fixed(BTreeMap<String, PlacedKey>),
    /// The layer's script fills it
    Dynamic,
}

impl SubLayer {
    /// None for a dynamic one.
    pub fn fixed_keys(&self) -> Option<&BTreeMap<String, PlacedKey>> {
        match &self.keys {
            SubLayerKeys::Fixed(keys) => Some(keys),
            SubLayerKeys::Dynamic => None,
        }
    }
}

#[derive(Clone, Copy, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum SubLayerType {
    Fixed,
    Dynamic,
}

/// A sub-layer as a file has it, before its names and keys are known to make sense.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ReadSubLayer {
    name: String,
    #[serde(rename = "type")]
    sub_layer_type: SubLayerType,
    on_by_default: bool,
    slots: Option<BTreeMap<String, WrittenKey>>,
}

#[derive(Serialize)]
struct WrittenSubLayer {
    name: SubLayerName,
    #[serde(rename = "type")]
    sub_layer_type: SubLayerType,
    on_by_default: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    slots: Option<BTreeMap<String, PlacedKey>>,
}

impl TryFrom<ReadSubLayer> for SubLayer {
    type Error = LayerError;

    fn try_from(ReadSubLayer { name, sub_layer_type, on_by_default, slots }: ReadSubLayer) -> Result<Self, LayerError> {
        let name = SubLayerName::parse(&name)?;
        let keys = match (sub_layer_type, slots) {
            (SubLayerType::Fixed, slots) => {
                let placed = slots.into_iter().flatten().map(|(key, placed)| Ok((key, PlacedKey::try_from(placed)?)));
                SubLayerKeys::Fixed(placed.collect::<Result<_, LayerError>>()?)
            }
            (SubLayerType::Dynamic, None) => SubLayerKeys::Dynamic,
            (SubLayerType::Dynamic, Some(_)) => return Err(LayerError::DynamicWithSlots { sub_layer: name.to_string() }),
        };
        Ok(Self { name, on_by_default, keys })
    }
}

impl From<SubLayer> for WrittenSubLayer {
    fn from(SubLayer { name, on_by_default, keys }: SubLayer) -> Self {
        let (sub_layer_type, slots) = match keys {
            SubLayerKeys::Fixed(keys) => (SubLayerType::Fixed, Some(keys)),
            SubLayerKeys::Dynamic => (SubLayerType::Dynamic, None),
        };
        Self { name, sub_layer_type, on_by_default, slots }
    }
}

/// A name that a script can write as `sublayers.<name>`.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct SubLayerName(String);

const LUAU_WORDS: [&str; 21] = [
    "and", "break", "do", "else", "elseif", "end", "false", "for", "function", "if", "in", "local", "nil", "not", "or", "repeat", "return", "then", "true", "until", "while",
];

impl SubLayerName {
    pub fn parse(text: &str) -> Result<Self, LayerError> {
        let refused = |problem| LayerError::SubLayerName { name: text.to_owned(), problem };
        let starts_well = text.starts_with(|c: char| c.is_ascii_lowercase() || c == '_');
        if !starts_well || !text.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_') {
            return Err(refused(SubLayerNameProblem::Characters));
        }
        if LUAU_WORDS.contains(&text) {
            return Err(refused(SubLayerNameProblem::LuauWord));
        }
        Ok(Self(text.to_owned()))
    }

    /// For one more sub-layer, beside those called `taken`.
    pub fn parse_new(text: &str, taken: &[String]) -> Result<Self, LayerError> {
        let name = Self::parse(text)?;
        if taken.iter().any(|other| other == text) { Err(LayerError::SubLayerNameTaken { name: text.to_owned() }) } else { Ok(name) }
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl TryFrom<String> for SubLayerName {
    type Error = LayerError;

    fn try_from(text: String) -> Result<Self, LayerError> {
        Self::parse(&text)
    }
}

impl From<SubLayerName> for String {
    fn from(name: SubLayerName) -> Self {
        name.0
    }
}

impl fmt::Display for SubLayerName {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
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

    pub(crate) fn options(&self) -> Options {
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

impl TryFrom<WrittenKey> for PlacedKey {
    type Error = LayerError;

    fn try_from(WrittenKey { set, id, key, key_type, options }: WrittenKey) -> Result<Self, LayerError> {
        if key.is_some() {
            return Err(LayerError::OldPlacedKey { set });
        }
        let Some(id) = id else { return Err(LayerError::PlacedKeyWithoutId { set }) };
        match (key_type, options) {
            (Some(KeyType::Action), options) => Ok(Self::Action { set, id, options: options.unwrap_or_default() }),
            (Some(KeyType::Visual), None) => Ok(Self::Visual { set, id }),
            (Some(KeyType::Visual), Some(_)) => Err(LayerError::VisualWithOptions { id }),
            (None, _) => Err(LayerError::PlacedKeyWithoutType { id }),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const LAYER: &str = r#"{"sets":{"key_set.local.user.media":{"options":{"n":1}}},"sub_layers":[
        {"name":"combat","type":"fixed","on_by_default":false,"slots":{"F7":{"type":"action","set":"key_set.local.user.media","id":"prev","options":{}},"F8":{"type":"visual","set":"key_set.local.user.media","id":"logo"}}},
        {"name":"binds","type":"dynamic","on_by_default":true}]}"#;

    #[test]
    fn a_layer_is_written_as_it_is_read() {
        let layer: LayerDetails = serde_json::from_str(LAYER).unwrap();
        let json: serde_json::Value = serde_json::from_str(LAYER).unwrap();
        assert_eq!(serde_json::to_value(&layer).unwrap(), json);
        assert_eq!(layer.placed().map(|(key, _)| key).collect::<Vec<_>>(), ["F7", "F8"]);
    }

    #[test]
    fn a_layer_that_makes_no_sense_is_refused_with_the_reason() {
        let refused = |from: &str, to: &str| {
            let json = LAYER.replace(from, to);
            assert_ne!(json, LAYER);
            serde_json::from_str::<LayerDetails>(&json).unwrap_err().to_string()
        };
        assert!(refused("\"binds\"", "\"combat\"").contains("already has a sub-layer called \"combat\""));
        assert!(refused("\"binds\"", "\"Binds\"").contains("Use a to z, 0 to 9 and _"));
        assert!(refused("\"dynamic\"", "\"dynamic\",\"slots\":{}").contains("leave out its slots"));
        assert!(refused("\"dynamic\"", "\"moving\"").contains("expected `fixed` or `dynamic`"));
        assert!(refused("\"dynamic\"", "\"dynamic\",\"colour\":1").contains("colour"));
        assert!(serde_json::from_str::<LayerDetails>(r#"{"sub_layers":[]}"#).unwrap_err().to_string().contains("at least one sub-layer"));
    }

    #[test]
    fn a_sub_layers_name_is_one_a_script_can_write() {
        let refused = |name: &str| match SubLayerName::parse(name) {
            Err(LayerError::SubLayerName { name: said, problem }) if said == name => Some(problem),
            _ => None,
        };
        for good in ["combat", "_x", "on_foot2"] {
            assert_eq!(SubLayerName::parse(good).unwrap().as_str(), good);
        }
        for bad in ["", "2nd", "on foot", "Combat", "é", "a-b"] {
            assert_eq!(refused(bad), Some(SubLayerNameProblem::Characters), "{bad}");
        }
        assert_eq!(refused("end"), Some(SubLayerNameProblem::LuauWord));
        let taken = ["combat".to_owned()];
        assert_eq!(SubLayerName::parse_new("combat", &taken), Err(LayerError::SubLayerNameTaken { name: "combat".into() }));
        assert!(SubLayerName::parse_new("flight", &taken).is_ok());
    }
}
