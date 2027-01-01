//! What can be wrong with a layer. `Display` is for developers: logs, the command line and the AI tools.

use std::fmt;

use glassdeck_layout::key_id::{KeyId, NotAKeyId};
use serde::Serialize;
use specta::Type;

use crate::doc::KeyType;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum LayerError {
    /// A field that is missing, unknown or of the wrong type, in serde's words
    Malformed { message: String },
    NoSubLayers,
    SubLayerName { name: String, problem: SubLayerNameProblem },
    SubLayerNameTaken { name: String },
    /// A dynamic sub-layer with slots, which only its script fills
    DynamicWithSlots { sub_layer: String },
    /// What a layer puts on a key has `key` from before, instead of `id` and `type`
    OldPlacedKey { set: String },
    PlacedKeyWithoutId { set: String },
    PlacedKeyWithoutType { id: String },
    VisualWithOptions { id: String },
    NotAKey { key: String, problem: KeyProblem },
    /// A key that its set doesn't declare; `declared` are those it does
    NotDeclared { set: String, id: String, key_type: KeyType, declared: Vec<String> },
    WrongType { set: String, id: String, declared: KeyType },
    /// A layer's sets don't list the one a key is from
    SetNotListed { set: String },
    /// A layer uses a key set that isn't installed
    SetNotInstalled { layer: String, set: String },
    /// A stack lists a layer that wasn't sent with it
    LayerNotSent { layer: String },
    OnKey { layer: String, sub_layer: String, key: String, problem: Box<LayerError> },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum SubLayerNameProblem {
    /// It has to be a to z, 0 to 9 and _, and not start with a digit
    Characters,
    LuauWord,
}

/// Why nothing can be put on a key that a layer names. `instead` is what was probably meant: one id, or
/// ANSI's then ISO's for a position that isn't the same key on both.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type)]
pub struct KeyProblem {
    pub instead: Vec<String>,
    /// Set if that key, or the one that was meant, is one that nothing can be put on
    pub taken: Option<TakenKey>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type)]
pub struct TakenKey {
    pub key: String,
    pub why: WhyTaken,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum WhyTaken {
    /// The keyboard has no such key, so a script can only send it
    OnlySent,
    SwitchesLayers,
}

impl TakenKey {
    /// Set if nothing can be put on `key`.
    pub(crate) fn of(key: KeyId) -> Option<Self> {
        let why = if !key.is_on_a_board() {
            WhyTaken::OnlySent
        } else if key.sends().is_none() {
            WhyTaken::SwitchesLayers
        } else {
            return None;
        };
        Some(Self { key: key.to_string(), why })
    }
}

impl KeyProblem {
    pub(crate) fn of_unknown(unknown: &NotAKeyId) -> Self {
        Self { instead: unknown.instead().iter().map(ToString::to_string).collect(), taken: unknown.instead().iter().find_map(|key| TakenKey::of(*key)) }
    }

    fn describe(&self, key: &str, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match (self.instead.as_slice(), &self.taken) {
            ([], Some(taken)) => write!(f, "{taken}"),
            ([], None) => write!(f, "{key} isn't a key id. Use one such as F7, Digit1 or PageUp"),
            ([id], None) => write!(f, "{key} isn't a key id. Use {id}"),
            ([ansi, iso, ..], None) => write!(f, "{key} isn't a key id. Use {ansi}, or {iso} on an ISO keyboard"),
            ([_], Some(taken)) => write!(f, "{key} isn't a key id, and {taken}"),
            ([ansi, iso, ..], Some(taken)) => write!(f, "{key} isn't a key id. It is {ansi} on an ANSI keyboard and {iso} on an ISO one, and {taken}"),
        }
    }
}

impl fmt::Display for TakenKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let Self { key, why } = self;
        match why {
            WhyTaken::OnlySent => write!(f, "{key} can only be sent, because the keyboard has no such key"),
            WhyTaken::SwitchesLayers => write!(f, "nothing can be put on {key}, because the keyboard switches layers with it"),
        }
    }
}

const TYPES: &str = "\"type\": \"action\" for one a script draws and runs, or \"visual\" for one that only changes the look";

impl LayerError {
    /// The id of the layer it's about, when the error is from checking several.
    pub fn layer(&self) -> Option<&str> {
        match self {
            Self::SetNotInstalled { layer, .. } | Self::LayerNotSent { layer } | Self::OnKey { layer, .. } => Some(layer),
            _ => None,
        }
    }
}

impl fmt::Display for LayerError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Malformed { message } => f.write_str(message),
            Self::NoSubLayers => write!(f, "a layer needs at least one sub-layer"),
            Self::SubLayerName { name, problem: SubLayerNameProblem::Characters } => {
                write!(f, "{name:?} isn't a valid sub-layer name. Use a to z, 0 to 9 and _, and don't start with a digit, for example combat_2")
            }
            Self::SubLayerName { name, problem: SubLayerNameProblem::LuauWord } => write!(f, "{name:?} can't be a sub-layer name, because it is a reserved word in Luau"),
            Self::SubLayerNameTaken { name } => write!(f, "the layer already has a sub-layer called {name:?}"),
            Self::DynamicWithSlots { sub_layer } => write!(f, "{sub_layer} is dynamic, so the layer's script fills it: leave out its slots"),
            Self::OldPlacedKey { set } => write!(f, "a key from {set} has \"key\". Write \"id\" instead, and {TYPES}"),
            Self::PlacedKeyWithoutId { set } => write!(f, "a key from {set} is missing its \"id\""),
            Self::PlacedKeyWithoutType { id } => write!(f, "{id} is missing its type. Write {TYPES}"),
            Self::VisualWithOptions { id } => write!(f, "{id} is a visual, which has no options: leave them out"),
            Self::NotAKey { key, problem } => problem.describe(key, f),
            Self::NotDeclared { set, id, key_type, declared } if declared.is_empty() => write!(f, "{set} has no {key_type} {id}, because the key set is empty"),
            Self::NotDeclared { set, id, key_type, declared } => write!(f, "{set} has no {key_type} {id}; it has {}", declared.join(", ")),
            Self::WrongType { set, id, declared: KeyType::Action } => write!(f, "{id} in {set} is an action: write \"type\": \"action\""),
            Self::WrongType { set, id, declared: KeyType::Visual } => write!(f, "{id} in {set} is a visual: write \"type\": \"visual\" and leave out options"),
            Self::SetNotListed { set } => write!(f, "a key is from {set}, but the layer's sets don't list that key set"),
            Self::SetNotInstalled { layer, set } => write!(f, "{layer} uses the key set {set}, which isn't installed"),
            Self::LayerNotSent { layer } => write!(f, "a stack lists {layer}, but the layer wasn't sent"),
            Self::OnKey { layer, sub_layer, key, problem } => write!(f, "{layer} has an error in {sub_layer} on {key}: {problem}"),
        }
    }
}

impl std::error::Error for LayerError {}
