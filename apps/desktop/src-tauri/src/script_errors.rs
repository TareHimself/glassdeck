//! Script errors as the editors show them.

use glassdeck_luau::ScriptErrorKind;
use serde::Serialize;
use specta::Type;

#[derive(Clone, Debug, PartialEq, Serialize, Type)]
pub struct ScriptError {
    /// The script it's in, such as `keyboard.luau`, when Luau named it
    pub file: Option<String>,
    pub line: Option<u32>,
    pub message: String,
    /// It doesn't parse; the language server already marks these in the editor
    pub syntax: bool,
}

impl ScriptError {
    /// What `error` says about a script, also when the script isn't what failed.
    pub fn of(error: &anyhow::Error) -> Self {
        (&glassdeck_luau::ScriptError::of(error)).into()
    }
}

impl From<&glassdeck_luau::ScriptError> for ScriptError {
    fn from(error: &glassdeck_luau::ScriptError) -> Self {
        Self { file: error.file.clone(), line: error.line, message: error.message.clone(), syntax: error.kind == ScriptErrorKind::Syntax }
    }
}
