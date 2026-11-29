use std::fmt;
use std::path::Path;

use anyhow::{Error, Result, ensure};
use serde::{Deserialize, Serialize};

/// A key scanner's USB serial, which names its keyboard. Only ASCII letters and digits, so it's safe
/// in a file name.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct Serial(String);

impl Serial {
    pub fn parse(text: &str) -> Result<Self> {
        ensure!(
            (8..=32).contains(&text.len()) && text.bytes().all(|b| b.is_ascii_alphanumeric()),
            "{text:?} isn't a keyboard's serial"
        );
        Ok(Self(text.to_owned()))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl TryFrom<String> for Serial {
    type Error = Error;
    fn try_from(text: String) -> Result<Self> {
        Self::parse(&text)
    }
}

impl From<Serial> for String {
    fn from(serial: Serial) -> Self {
        serial.0
    }
}

impl AsRef<Path> for Serial {
    fn as_ref(&self) -> &Path {
        self.0.as_ref()
    }
}

impl fmt::Display for Serial {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str(&self.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_letters_and_digits_are_a_serial() {
        assert_eq!(Serial::parse("E6614103E7452D2F").unwrap().as_str(), "E6614103E7452D2F");
        let bad = [
            "", "short", "..\\..\\elsewhere", "../../elsewhere", "C:\\somewhere\\x", "\\\\server\\share",
            "E6614103.zip", "E661 4103E745", "E6614103\u{e9}7452", "E6614103\nE745", "E6614103E7452D2FE6614103E7452D2F0",
        ];
        for text in bad {
            assert!(Serial::parse(text).is_err(), "{text:?}");
            assert!(serde_json::from_value::<Serial>(text.into()).is_err(), "{text:?}");
        }
    }
}
