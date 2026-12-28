//! What each tool answers.

use serde::Serialize;

/// `list`'s answer.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Listing {
    pub items: Vec<Listed>,
}

/// A package or layer in the library.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Listed {
    pub id: String,
    /// `layer`, or the package's type
    #[serde(rename = "type")]
    pub kind: &'static str,
    #[serde(flatten)]
    pub state: ListedState,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(untagged)]
pub enum ListedState {
    Package { title: String, version: String },
    /// Layers have no version
    Layer { title: String },
    Unreadable { unreadable: String },
}

/// `read`'s answer.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct PackageFiles {
    pub id: String,
    pub files: Vec<FoundFile>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct FoundFile {
    /// With `/` between folders, such as `assets/keyboard/icon.svg`
    pub name: String,
    /// In bytes
    pub size: u64,
    /// Left out for a file that is too large or isn't text
    #[serde(skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
}

/// `api_types`' answer.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct ApiTypes {
    /// How the files below fit together
    pub about: String,
    /// The type files each script is checked against
    pub scripts: Vec<ScriptTypeFiles>,
    pub types: Vec<TypeFile>,
    /// A whole project folder that passes `check`
    pub example: Vec<ExampleFile>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct ScriptTypeFiles {
    pub script: String,
    pub types: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct TypeFile {
    pub name: String,
    pub text: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct ExampleFile {
    /// From the project folder, with `/` between folders
    pub path: String,
    pub text: String,
}

/// `check`'s answer.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct CheckReport {
    pub problems: Vec<Problem>,
    pub checked: Vec<Checked>,
}

/// A package or layer that was checked, and the files the check got to.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Checked {
    #[serde(rename = "in")]
    pub within: String,
    pub files: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Problem {
    /// The package's or layer's id
    #[serde(rename = "in")]
    pub within: String,
    #[serde(flatten)]
    pub place: Place,
    pub severity: Severity,
    pub message: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(untagged)]
pub enum Place {
    /// `line` and `column` count from 1
    File {
        file: String,
        #[serde(skip_serializing_if = "Option::is_none")]
        line: Option<u32>,
        #[serde(skip_serializing_if = "Option::is_none")]
        column: Option<u32>,
    },
    /// The keyboard key a layer puts something on, such as `KC_F7`
    Key { key: String },
    Unknown {},
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Severity {
    Error,
    Warning,
}

/// `make`'s answer.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Made {
    pub id: String,
    /// From the project folder, with `/` between folders
    pub files: Vec<String>,
}

/// `copy`'s answer.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Copied {
    /// From the project folder, with `/` between folders
    pub files: Vec<String>,
}

/// `import`'s answer.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(tag = "result", rename_all = "snake_case")]
pub enum Imported {
    /// Everything is in the library, by id
    Imported {
        added: Vec<String>,
        replaced: Vec<String>,
        same: Vec<String>,
        #[serde(skip_serializing_if = "Vec::is_empty")]
        warnings: Vec<Problem>,
    },
    /// Nothing was imported, as `check` finds these
    Mistakes { message: &'static str, problems: Vec<Problem> },
    /// Nothing was imported, as it would lose what the library has of these
    LibraryDiffers { message: &'static str, items: Vec<LibraryItem> },
}

/// What the library has of an item that an import didn't replace.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct LibraryItem {
    pub id: String,
    pub why: WhyKept,
    /// What `replace` has to say to import over it
    pub revision: String,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub files: Vec<FileDifference>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum WhyKept {
    /// Since the project last had it. The files' lines go from that version to the library's
    UserChanged,
    /// Since the project last had it
    UserDeleted,
    /// The project never had it from the library. The files' lines go from the project's version to the library's
    NeverCopied,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct FileDifference {
    pub name: String,
    pub change: FileChange,
    /// Those that differ, as in a unified diff. Left out for a file that is too large or isn't text
    #[serde(skip_serializing_if = "Option::is_none")]
    pub lines: Option<String>,
    /// How many more lines differ
    #[serde(skip_serializing_if = "Option::is_none")]
    pub lines_left_out: Option<usize>,
}

/// What the library's version has that the other doesn't.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum FileChange {
    Added,
    Changed,
    Deleted,
}
