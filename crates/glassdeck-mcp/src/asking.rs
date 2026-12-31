//! What an AI asks the user to apply, and what it hears back.

use serde::{Deserialize, Deserializer, Serialize};

use crate::{ChosenBackground, ChosenPackage, ChosenWidget, StackedLayer};

/// The parts to change, each as `keyboard` gives it. What is left out stays as the user last applied it.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ApplyRequest {
    /// Topmost first, here and below
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub layers: Option<Vec<StackedLayer>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fn_layers: Option<Vec<StackedLayer>>,
    #[serde(default, skip_serializing_if = "Part::is_kept")]
    pub controller: Part<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub background: Option<ChosenBackground>,
    #[serde(default, skip_serializing_if = "Part::is_kept")]
    pub effect: Part<ChosenPackage>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub widgets: Option<Vec<ChosenWidget>>,
}

/// A part the keyboard can do without: left out to keep it, null for none.
#[derive(Clone, Debug, Default, PartialEq)]
pub enum Part<T> {
    #[default]
    Kept,
    Nothing,
    Chosen(T),
}

impl<T> Part<T> {
    fn is_kept(&self) -> bool {
        matches!(self, Self::Kept)
    }
}

impl<T: Serialize> Serialize for Part<T> {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        match self {
            Self::Kept | Self::Nothing => serializer.serialize_none(),
            Self::Chosen(chosen) => chosen.serialize(serializer),
        }
    }
}

impl<'de, T: Deserialize<'de>> Deserialize<'de> for Part<T> {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        Ok(Option::deserialize(deserializer)?.map_or(Self::Nothing, Self::Chosen))
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ApplyAnswer {
    pub answer: Answer,
    /// The same in a sentence, with what the AI can do next
    pub explanation: String,
    pub notes: Vec<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Answer {
    Applied,
    /// The user accepted, and the keyboard gets it once it's connected
    Saved,
    No,
    ShownInOverview,
    Failed,
    NotYet,
    NothingToChange,
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::*;

    #[test]
    fn a_part_left_out_is_kept_and_null_is_none() {
        let read = |asked: Value| serde_json::from_value::<ApplyRequest>(asked).unwrap().controller;
        assert_eq!(read(json!({})), Part::Kept);
        assert_eq!(read(json!({ "controller": null })), Part::Nothing);
        assert_eq!(read(json!({ "controller": "controller.a.b.c" })), Part::Chosen("controller.a.b.c".into()));
        for asked in [json!({}), json!({ "effect": null }), json!({ "layers": [{ "id": "layer.local.user.music", "controlled": true }] })] {
            assert_eq!(serde_json::to_value(serde_json::from_value::<ApplyRequest>(asked.clone()).unwrap()).unwrap(), asked);
        }
    }
}
