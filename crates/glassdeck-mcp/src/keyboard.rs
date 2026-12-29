//! What an AI gets from `keyboard`. `keyboard_picture` takes its background, effect and widgets as they are.

use serde::{Deserialize, Serialize};

use crate::{ChosenBackground, ChosenPackage, ChosenWidget};

/// The setup the user last applied.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct AppliedKeyboard {
    pub background: ChosenBackground,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub effect: Option<ChosenPackage>,
    /// The topmost last
    pub widgets: Vec<ChosenWidget>,
    /// Topmost first, here and below
    pub layers: Vec<StackedLayer>,
    /// While Fn is held
    pub fn_layers: Vec<StackedLayer>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub controller: Option<String>,
    /// Sentences on where the keyboard differs from this or from the library
    pub notes: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct StackedLayer {
    pub id: String,
    /// Whether the controller turns it on and off
    pub controlled: bool,
}
