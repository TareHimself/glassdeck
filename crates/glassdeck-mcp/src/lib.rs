//! What the Glassdeck app and `glassdeck mcp` agree on: the tools an AI can call, what they answer, and
//! the file that says how to reach the app.

mod answers;
mod asking;
mod keyboard;
mod pictures;
mod running;
mod tools;

pub use answers::{
    ApiTypes, CheckReport, Checked, Copied, ExampleFile, FileChange, FileDifference, FoundFile, Imported, LibraryItem, Listed, ListedState, Listing, Made, Mistake, PackageFiles, Place, Problem,
    ScriptTypeFiles, Severity, TypeFile, WhyKept,
};
pub use asking::{Answer, ApplyAnswer, ApplyRequest, Part};
pub use keyboard::{AppliedKeyboard, StackedLayer};
pub use pictures::{
    AboutPicture, Area, ChosenBackground, ChosenPackage, ChosenWidget, KeyboardPictureRequest, LogKind, LogLine, OptionValues, Picture, PictureRequest, PressedKey, RunsOn, StartFrom,
};
pub use running::{AppliedLog, AppliedLogLine, ControllerStep, ControllerTest, ControllerTested, Filled, FilledKey, RunLog, RunRequest, TestMessage};
pub use tools::{ApiKind, Call, Tool, Writes, tools};

use serde::{Deserialize, Serialize};

/// The version of [`ConnectionFile`] and the calls.
pub const FORMAT: u32 = 1;

/// Where the app takes a [`Call`] as JSON, by POST.
pub const CALL_PATH: &str = "/call";

/// How to reach the running app: `http://127.0.0.1:<port>` with the bearer token.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ConnectionFile {
    pub format: u32,
    pub port: u16,
    pub token: String,
}

/// Why the app didn't do a call, in words for the AI. Any answer that isn't a success has one.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Refusal {
    pub error: String,
}
