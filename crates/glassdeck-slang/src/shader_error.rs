use std::fmt;

use crate::Status;

/// Slang refused the shader itself.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ShaderError {
    pub status: Status,
    /// Empty if Slang named no line, such as for a missing entry point
    pub mistakes: Vec<ShaderMistake>,
    /// All that Slang wrote, which shows the line of each mistake
    pub diagnostics: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ShaderMistake {
    pub file: String,
    /// From 1
    pub line: u32,
    /// Slang's number for this kind of mistake
    pub code: u32,
    /// Slang's own
    pub message: String,
}

impl ShaderError {
    pub(crate) fn new(status: Status, diagnostics: &str) -> Self {
        Self { status, mistakes: diagnostics.lines().filter_map(mistake).collect(), diagnostics: diagnostics.trim().to_owned() }
    }
}

impl fmt::Display for ShaderError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.diagnostics.is_empty() { write!(f, "Slang failed without an error message ({:?})", self.status) } else { f.write_str(&self.diagnostics) }
    }
}

impl std::error::Error for ShaderError {}

/// From "canvas.slang(18): error 20001: message". Line 0 is the compiler itself giving up.
fn mistake(text: &str) -> Option<ShaderMistake> {
    let (place, said) = text.split_once("): error ").or_else(|| text.split_once("): fatal error "))?;
    let (file, line) = place.rsplit_once('(')?;
    let (code, message) = said.split_once(": ")?;
    let line = line.parse().ok().filter(|line| *line > 0)?;
    Some(ShaderMistake { file: file.to_owned(), line, code: code.parse().ok()?, message: message.to_owned() })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_mistake_has_its_place_but_not_the_compiler_giving_up() {
        let text = "canvas.slang(18): error 20001: unexpected '{', expected identifier\nfloat broken( { return nope; }\n              ^\ncanvas.slang(30): error 30015: undefined identifier 'nope'\n(0): error 39999: import of module 'canvas' failed\n(0): fatal error 39999: compilation ceased";
        let error = ShaderError::new(Status::CompileFailed, text);
        let mistake = |line, code, message: &str| ShaderMistake { file: "canvas.slang".into(), line, code, message: message.into() };
        assert_eq!(error.mistakes, [mistake(18, 20001, "unexpected '{', expected identifier"), mistake(30, 30015, "undefined identifier 'nope'")]);
        assert_eq!(error.to_string(), text);
    }

    #[test]
    fn a_shader_error_always_says_something() {
        assert!(ShaderError::new(Status::EntryPointNotFound, " ").to_string().contains("EntryPointNotFound"));
    }
}
