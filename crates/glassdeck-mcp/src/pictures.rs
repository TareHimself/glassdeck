//! What an AI asks of `picture`, and what it gets.

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

const DEFAULT_SECONDS: f64 = 0.2;

fn default_seconds() -> f64 {
    DEFAULT_SECONDS
}

/// Option values by path.
pub type OptionValues = Map<String, Value>;

/// Sizes and places are in keyboard pixels, and times in seconds from the start.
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

/// `picture`'s answer.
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
