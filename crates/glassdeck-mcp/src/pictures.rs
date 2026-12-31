//! What an AI asks of `picture` and `keyboard_picture`, and what it gets.

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::running::TestMessage;

const DEFAULT_SECONDS: f64 = 0.2;

fn default_seconds() -> f64 {
    DEFAULT_SECONDS
}

/// Option values by path.
pub type OptionValues = Map<String, Value>;

/// Sizes and places are in keyboard pixels, and times in seconds from the start, here and below.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PictureRequest {
    /// A library id, or the full path of one package's folder
    pub target: String,
    #[serde(default)]
    pub width: Option<u32>,
    #[serde(default)]
    pub height: Option<u32>,
    #[serde(default)]
    pub options: OptionValues,
    #[serde(default)]
    pub keys: Option<Vec<PressedKey>>,
    /// Only for a layer, in place of its `host.luau`
    #[serde(default)]
    pub messages: Vec<TestMessage>,
    #[serde(default = "default_seconds")]
    pub seconds: f64,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PressedKey {
    pub key: String,
    #[serde(default)]
    pub down_at: f64,
    /// None while it's still held
    #[serde(default)]
    pub up_at: Option<f64>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct KeyboardPictureRequest {
    #[serde(default)]
    pub start_from: StartFrom,
    #[serde(default)]
    pub folder: Option<String>,
    #[serde(default)]
    pub background: Option<ChosenBackground>,
    #[serde(default)]
    pub effect: Option<ChosenPackage>,
    #[serde(default)]
    pub widgets: Option<Vec<ChosenWidget>>,
    #[serde(default)]
    pub layers: Option<Vec<String>>,
    #[serde(default)]
    pub fn_layers: Option<Vec<String>>,
    #[serde(default)]
    pub controlled_on: Vec<String>,
    #[serde(default)]
    pub keys: Vec<PressedKey>,
    #[serde(default = "default_seconds")]
    pub seconds: f64,
    #[serde(default)]
    pub area: Option<Area>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StartFrom {
    /// What the user last applied
    #[default]
    Keyboard,
    Empty,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ChosenPackage {
    pub package: String,
    #[serde(default)]
    pub options: OptionValues,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ChosenBackground {
    pub package: String,
    #[serde(default)]
    pub options: OptionValues,
    /// `keyboard` always gives it. An AI may leave it out
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub runs_on: Option<RunsOn>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RunsOn {
    Keyboard,
    Pc,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ChosenWidget {
    pub package: String,
    pub x: u32,
    pub y: u32,
    pub w: u32,
    pub h: u32,
    #[serde(default)]
    pub options: OptionValues,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Area {
    pub x: u32,
    pub y: u32,
    pub w: u32,
    pub h: u32,
}

/// A picture tool's answer.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Picture {
    pub mime_type: String,
    /// In base64
    pub data: String,
    pub about: AboutPicture,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AboutPicture {
    pub width: u32,
    pub height: u32,
    /// What the picture leaves out
    pub notes: Vec<String>,
    /// What the scripts said, oldest first
    pub log: Vec<LogLine>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct LogLine {
    /// The package's id
    pub from: String,
    pub kind: LogKind,
    pub text: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LogKind {
    Print,
    Error,
}
