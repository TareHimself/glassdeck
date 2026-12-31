//! Script errors as the editors show them.

use glassdeck_luau::located::Located;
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

pub fn located(text: &str) -> ScriptError {
    let Located { file, line, message, syntax } = Located::in_error(text);
    ScriptError { file, line, message, syntax }
}
