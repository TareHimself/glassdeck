use std::fmt;

/// An error from running a script, at its file and line.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ScriptError {
    pub kind: ScriptErrorKind,
    /// The script it's in, such as `keyboard.luau`, when Luau named it
    pub file: Option<String>,
    pub line: Option<u32>,
    /// Luau's message, without its place and traceback
    pub message: String,
    /// Empty for a script that doesn't parse
    pub traceback: String,
    /// What was running, such as `in script.on_draw`, or empty
    pub context: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ScriptErrorKind {
    /// It doesn't parse
    Syntax,
    Runtime,
    /// A call went over `CALL_LIMIT`
    TookTooLong,
}

const CHUNK_START: &str = "[string \"";
const CHUNK_END: &str = "\"]:";
const RUNTIME: &str = "runtime error: ";
const SYNTAX: &str = "syntax error: ";
const TRACEBACK: &str = "stack traceback:";

impl ScriptError {
    /// What `error` says about a script, also when the script isn't what failed, such as a picture that
    /// couldn't be drawn. That has no place.
    pub fn of(error: &anyhow::Error) -> Self {
        match error.downcast_ref::<Self>() {
            Some(script) => {
                let context: Vec<String> = error.chain().take_while(|cause| !cause.is::<Self>()).map(ToString::to_string).collect();
                Self { context: context.join(": "), ..script.clone() }
            }
            None => Self::message(format!("{error:#}")),
        }
    }

    /// One that isn't at a place in a script.
    pub fn message(message: String) -> Self {
        Self { kind: ScriptErrorKind::Runtime, file: None, line: None, message, traceback: String::new(), context: String::new() }
    }

    /// From the text of one, as it is kept or sent.
    pub fn from_text(text: &str) -> Self {
        let (message, traceback) = text.split_once(TRACEBACK).unwrap_or((text, ""));
        Self { traceback: traceback.trim().to_owned(), ..Self::message(message.trim().to_owned()) }
    }

    /// `keyboard.luau:12: attempt to index nil with 'mode'`
    pub fn headline(&self) -> String {
        match (&self.file, self.line) {
            (Some(file), Some(line)) => format!("{file}:{line}: {}", self.message),
            _ => self.message.clone(),
        }
    }
}

/// Luau only gives text: `runtime error: [string "file"]:line: message`, then the traceback. An error raised
/// by a built-in only has its place in the traceback.
impl From<&mlua::Error> for ScriptError {
    fn from(error: &mlua::Error) -> Self {
        let text = error.to_string();
        let (said, traceback) = text.split_once(TRACEBACK).map_or((text.as_str(), ""), |(said, traceback)| (said, traceback));
        let (place, message) = match place(said) {
            Some((file, line, message)) => (Some((file, line)), message),
            None => (place(traceback).map(|(file, line, _)| (file, line)), said.trim_start_matches(RUNTIME).trim_start_matches(SYNTAX)),
        };
        Self {
            kind: if matches!(error, mlua::Error::SyntaxError { .. }) { ScriptErrorKind::Syntax } else { ScriptErrorKind::Runtime },
            file: place.map(|(file, _)| file.to_owned()),
            line: place.map(|(_, line)| line),
            message: message.trim().to_owned(),
            traceback: traceback.trim().to_owned(),
            context: String::new(),
        }
    }
}

/// What was running, the headline, then the traceback
impl fmt::Display for ScriptError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if !self.context.is_empty() {
            write!(f, "{}: ", self.context)?;
        }
        f.write_str(&self.headline())?;
        if self.traceback.is_empty() { Ok(()) } else { write!(f, "\n{TRACEBACK}\n\t{}", self.traceback) }
    }
}

impl std::error::Error for ScriptError {}

/// The first place `text` names: its file, its line, and what follows.
fn place(text: &str) -> Option<(&str, u32, &str)> {
    let (_, rest) = text.split_once(CHUNK_START)?;
    let (file, rest) = rest.split_once(CHUNK_END)?;
    let (line, rest) = rest.split_once(':')?;
    Some((file, line.trim().parse().ok()?, rest))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Vm;

    fn error_of(source: &str) -> ScriptError {
        let vm = Vm::new().unwrap();
        vm.seal().unwrap();
        ScriptError::of(&vm.load::<()>(source, "keyboard.luau").unwrap_err())
    }

    #[test]
    fn a_runtime_error_has_its_file_line_and_message_without_the_traceback() {
        let error = error_of("local options = nil\nprint(options.mode)");
        assert_eq!((error.kind, error.file.as_deref(), error.line), (ScriptErrorKind::Runtime, Some("keyboard.luau"), Some(2)));
        assert_eq!(error.message, "attempt to index nil with 'mode'");
        assert_eq!(error.headline(), "keyboard.luau:2: attempt to index nil with 'mode'");
        assert!(error.to_string().starts_with("keyboard.luau:2: "), "{error}");
    }

    #[test]
    fn an_error_from_a_built_in_takes_its_place_from_the_traceback() {
        let error = error_of("\nlocal n = ('x'):rep({})");
        assert_eq!((error.file.as_deref(), error.line), (Some("keyboard.luau"), Some(2)), "{error}");
    }

    #[test]
    fn a_script_that_doesnt_parse_is_a_syntax_error() {
        let error = error_of("\n\nlocal = 3");
        assert_eq!((error.kind, error.file.as_deref(), error.line), (ScriptErrorKind::Syntax, Some("keyboard.luau"), Some(3)), "{error}");
        assert!(!error.message.contains("syntax error"), "{error}");
    }

    #[test]
    fn a_call_that_takes_too_long_has_its_own_kind() {
        let error = error_of("while true do end");
        assert_eq!((error.kind, error.message.as_str()), (ScriptErrorKind::TookTooLong, "used more than 100 ms of CPU time"));
    }

    #[test]
    fn an_error_outside_a_script_is_only_a_message() {
        let error = ScriptError::of(&anyhow::anyhow!("no such picture").context("drawing"));
        assert_eq!((error.file, error.message.as_str()), (None, "drawing: no such picture"));
    }
}
