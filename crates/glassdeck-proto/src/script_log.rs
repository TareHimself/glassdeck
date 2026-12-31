//! What the scripts on the keyboard printed, and the errors that stopped them, on their way to the host.

use crate::{ProtoError, u32_at};

/// The most characters of a line that are kept
pub const MOST_CHARACTERS: usize = 1000;
/// The most bytes of text in one message
pub const MOST_TEXT_BYTES: usize = 4 * 1024;
/// The end of a line that was longer
pub const CUT: &str = "...";

const PRINT: u8 = 0;
const ERROR: u8 = 1;
const FAILURE: u8 = 2;
/// How many lines were left out, then the package id's length
const FIXED_LEN: usize = 5;
/// The kind, how long ago, then the text's length
const LINE_FIXED_LEN: usize = 7;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ScriptLineKind {
    Print,
    /// Why the script stopped
    Error,
    /// Why a package without a `keyboard.luau` failed
    Failure,
}

/// A line's text, no longer than `MOST_CHARACTERS`. A longer one is cut, and ends in `...`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LineText(String);

impl LineText {
    pub fn new(text: String) -> Self {
        if text.chars().count() <= MOST_CHARACTERS {
            return Self(text);
        }
        let kept: String = text.chars().take(MOST_CHARACTERS - CUT.len()).collect();
        Self(kept + CUT)
    }

    /// Whether it's as long as a cut line, and ends like one
    pub fn may_be_cut(&self) -> bool {
        self.0.ends_with(CUT) && self.0.chars().count() == MOST_CHARACTERS
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }

    pub fn into_string(self) -> String {
        self.0
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ScriptLine {
    pub kind: ScriptLineKind,
    /// How long before the message was made, as the keyboard's clock can be wrong
    pub ago_ms: u32,
    pub text: LineText,
}

/// Some lines of one package, oldest first.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ScriptLog {
    /// The package's id
    pub from: String,
    pub lines: Vec<ScriptLine>,
    /// How many lines of any package the keyboard dropped since the last message, as too many waited
    pub left_out: u32,
}

impl ScriptLog {
    pub(crate) fn write(&self, out: &mut Vec<u8>) {
        out.extend_from_slice(&self.left_out.to_le_bytes());
        out.push(u8::try_from(self.from.len()).expect("package ids are at most 255 bytes"));
        out.extend_from_slice(self.from.as_bytes());
        for ScriptLine { kind, ago_ms, text } in &self.lines {
            out.push(match kind {
                ScriptLineKind::Print => PRINT,
                ScriptLineKind::Error => ERROR,
                ScriptLineKind::Failure => FAILURE,
            });
            out.extend_from_slice(&ago_ms.to_le_bytes());
            let text = text.as_str().as_bytes();
            out.extend_from_slice(&u16::try_from(text.len()).expect("a line is at most MOST_CHARACTERS").to_le_bytes());
            out.extend_from_slice(text);
        }
    }

    pub(crate) fn read(body: &[u8]) -> Result<Self, ProtoError> {
        let (fixed, rest) = body.split_at_checked(FIXED_LEN).ok_or(ProtoError::BadScriptLog)?;
        let (from, mut rest) = rest.split_at_checked(usize::from(fixed[4])).ok_or(ProtoError::BadScriptLog)?;
        let mut lines = Vec::new();
        while !rest.is_empty() {
            let (fixed, after) = rest.split_at_checked(LINE_FIXED_LEN).ok_or(ProtoError::BadScriptLog)?;
            let (text, after) = after.split_at_checked(usize::from(u16::from_le_bytes([fixed[5], fixed[6]]))).ok_or(ProtoError::BadScriptLog)?;
            let kind = match fixed[0] {
                PRINT => ScriptLineKind::Print,
                ERROR => ScriptLineKind::Error,
                FAILURE => ScriptLineKind::Failure,
                _ => return Err(ProtoError::BadScriptLog),
            };
            lines.push(ScriptLine { kind, ago_ms: u32_at(fixed, 1), text: LineText::new(utf8(text)?) });
            rest = after;
        }
        Ok(Self { from: utf8(from)?, lines, left_out: u32_at(fixed, 0) })
    }
}

fn utf8(bytes: &[u8]) -> Result<String, ProtoError> {
    String::from_utf8(bytes.to_vec()).map_err(|_| ProtoError::TextNotUtf8)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_long_line_is_cut_and_says_so() {
        let whole = "é".repeat(MOST_CHARACTERS);
        assert_eq!(LineText::new(whole.clone()).as_str(), whole);
        let cut = LineText::new(whole + "é").into_string();
        assert_eq!(cut.chars().count(), MOST_CHARACTERS);
        assert!(cut.ends_with("é..."), "{cut}");
    }

    #[test]
    fn a_log_that_doesnt_add_up_is_refused() {
        let line = ScriptLine { kind: ScriptLineKind::Print, ago_ms: 1, text: LineText::new("a".into()) };
        let mut body = Vec::new();
        ScriptLog { from: "a".into(), lines: vec![line], left_out: 0 }.write(&mut body);
        assert!(ScriptLog::read(&body).is_ok());
        assert!(matches!(ScriptLog::read(&body[..body.len() - 1]), Err(ProtoError::BadScriptLog)));
        assert!(matches!(ScriptLog::read(&[0; 3]), Err(ProtoError::BadScriptLog)));
        body[FIXED_LEN + 1] = 9;
        assert!(matches!(ScriptLog::read(&body), Err(ProtoError::BadScriptLog)), "a kind of line nobody knows");
    }
}
