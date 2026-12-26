//! Script errors as the editors show them: at their file and line, with the message alone, rather than
//! Luau's text with its chunk name and traceback.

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

const CHUNK_START: &str = "[string \"";
const CHUNK_END: &str = "\"]:";

/// Finds `[string "file"]:line: message` in Luau's error text. An error raised by a built-in only has its
/// place in the traceback, so the message is the first line then.
pub fn located(text: &str) -> ScriptError {
    let syntax = text.contains("syntax error");
    let first = text.lines().next().unwrap_or_default();
    let (place, message) = match chunk_place(first) {
        Some((file, line, message)) => (Some((file, line)), message),
        None => (chunk_place(text).map(|(file, line, _)| (file, line)), first),
    };
    ScriptError { file: place.map(|(file, _)| file.to_owned()), line: place.and_then(|(_, line)| line.trim().parse().ok()), message: message.trim().to_owned(), syntax }
}

/// The first place `text` names: its file, its line, and what follows.
fn chunk_place(text: &str) -> Option<(&str, &str, &str)> {
    let (_, rest) = text.split_once(CHUNK_START)?;
    let (file, rest) = rest.split_once(CHUNK_END)?;
    let (line, rest) = rest.split_once(':')?;
    Some((file, line, rest))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_runtime_error_is_its_file_line_and_message_without_the_traceback() {
        let text = "running keyboard.luau: runtime error: [string \"keyboard.luau\"]:12: attempt to index nil with 'on_draw'\nstack traceback:\n\t[C]: in ?";
        assert_eq!(
            located(text),
            ScriptError { file: Some("keyboard.luau".into()), line: Some(12), message: "attempt to index nil with 'on_draw'".into(), syntax: false }
        );
    }

    #[test]
    fn an_error_from_a_built_in_takes_its_place_from_the_traceback() {
        let text = "running config.luau: bad argument #2: expected string\nstack traceback:\n\t[C]: in function 'key'\n\t[string \"config.luau\"]:3: in function <[string \"config.luau\"]:1>\n";
        assert_eq!(
            located(text),
            ScriptError { file: Some("config.luau".into()), line: Some(3), message: "running config.luau: bad argument #2: expected string".into(), syntax: false }
        );
    }

    #[test]
    fn a_syntax_error_says_so() {
        let error = located("running keyboard.luau: syntax error: [string \"keyboard.luau\"]:12: Incomplete statement: expected assignment or a function call");
        assert!(error.syntax);
        assert_eq!(error.line, Some(12));
    }

    #[test]
    fn text_without_a_location_is_kept_as_the_message() {
        assert_eq!(located("the widget drew nothing").message, "the widget drew nothing");
        assert_eq!(located("the widget drew nothing").line, None);
    }
}
