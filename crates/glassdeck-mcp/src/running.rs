//! What an AI asks of `run` and `test_controller`, and what it gets.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::pictures::{LogKind, LogLine, OptionValues, PressedKey};

const RUN_SECONDS: f64 = 1.0;

fn run_seconds() -> f64 {
    RUN_SECONDS
}

/// As a `PictureRequest`, where they have the same fields.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RunRequest {
    pub target: String,
    #[serde(default)]
    pub width: Option<u32>,
    #[serde(default)]
    pub height: Option<u32>,
    #[serde(default)]
    pub options: OptionValues,
    #[serde(default)]
    pub keys: Option<Vec<PressedKey>>,
    #[serde(default = "run_seconds")]
    pub seconds: f64,
    #[serde(default)]
    pub internet: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RunLog {
    /// What the scripts said, oldest first
    pub log: Vec<LogLine>,
    pub notes: Vec<String>,
}

/// What the applied scripts said, oldest first.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AppliedLog {
    pub lines: Vec<AppliedLogLine>,
    pub notes: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AppliedLogLine {
    /// The PC's local time, as `14:03:22`
    pub at: String,
    /// The package's id
    pub from: String,
    /// `host.luau` or `keyboard.luau`. Left out when a package without a script failed
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub script: Option<String>,
    pub kind: LogKind,
    pub text: String,
}

/// Times are in seconds from the start, here and below.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ControllerTest {
    /// A library id, or the full path of one package's folder
    pub target: String,
    /// The names of the Controlled layers. None for those of the applied setup. Refused for a layer
    #[serde(default)]
    pub layers: Option<Vec<String>>,
    #[serde(default)]
    pub messages: Vec<TestMessage>,
    /// None to end after the last message
    #[serde(default)]
    pub seconds: Option<f64>,
    /// Runs its own `host.luau` too
    #[serde(default)]
    pub host: bool,
    #[serde(default)]
    pub internet: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TestMessage {
    /// Its name in `bridge.luau`
    pub message: String,
    pub value: Value,
    /// None for right after the message before it
    #[serde(default)]
    pub at: Option<f64>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ControllerTested {
    pub steps: Vec<ControllerStep>,
    pub log: Vec<LogLine>,
    pub notes: Vec<String>,
}

/// What is on at the start, after a message, or after a timer changed it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ControllerStep {
    pub at: f64,
    /// The message that was just heard
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
    /// A controller's layers, or a layer's sub-layers, topmost first
    pub on: Vec<String>,
    /// The new keys of each dynamic sub-layer that got other ones
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub filled: BTreeMap<String, Filled>,
}

/// What is on the keys of a dynamic sub-layer, by the key's id.
pub type Filled = BTreeMap<String, FilledKey>;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct FilledKey {
    /// The action
    pub id: String,
    #[serde(default, skip_serializing_if = "OptionValues::is_empty")]
    pub options: OptionValues,
}
