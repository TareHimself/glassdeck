//! The user's regional settings, which scripts follow: language, clock, temperature unit and decimal mark.

use anyhow::{Context, Result, bail};

use crate::os;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Temperature {
    Celsius,
    Fahrenheit,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Locale {
    /// Such as "en-GB"
    pub language: String,
    pub hour24: bool,
    pub temperature: Temperature,
    /// What separates a number's whole part from its fraction: "." or ","
    pub decimal: String,
}

impl Locale {
    /// What a keyboard that has never heard from a PC uses.
    pub fn never_told() -> Self {
        Self { language: "en".into(), hour24: true, temperature: Temperature::Celsius, decimal: ".".into() }
    }

    /// As four lines, for a file or an environment variable: language, "24" or "12", "C" or "F", the decimal mark.
    pub fn encode(&self) -> String {
        let clock = if self.hour24 { "24" } else { "12" };
        let unit = match self.temperature {
            Temperature::Celsius => "C",
            Temperature::Fahrenheit => "F",
        };
        format!("{}\n{clock}\n{unit}\n{}", self.language, self.decimal)
    }

    pub fn decode(text: &str) -> Result<Self> {
        let mut lines = text.split('\n');
        let mut next = |what: &str| lines.next().with_context(|| format!("the locale is missing its {what}"));
        let language = next("language")?.to_owned();
        let hour24 = match next("clock")? {
            "24" => true,
            "12" => false,
            other => bail!("a locale's clock must be 12 or 24, not {other:?}"),
        };
        let temperature = match next("temperature unit")? {
            "C" => Temperature::Celsius,
            "F" => Temperature::Fahrenheit,
            other => bail!("a locale's temperature unit must be C or F, not {other:?}"),
        };
        let decimal = next("decimal mark")?.to_owned();
        if language.is_empty() || decimal.is_empty() {
            bail!("a locale needs a language and a decimal mark");
        }
        Ok(Self { language, hour24, temperature, decimal })
    }
}

/// This machine's settings now.
pub fn locale() -> Result<Locale> {
    os::preferences::locale()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_locale_survives_its_text_form() {
        let us = Locale { language: "en-US".into(), hour24: false, temperature: Temperature::Fahrenheit, decimal: ".".into() };
        assert_eq!(us.encode(), "en-US\n12\nF\n.");
        assert_eq!(Locale::decode(&us.encode()).unwrap(), us);
        assert_eq!(Locale::decode(&Locale::never_told().encode()).unwrap(), Locale::never_told());
        for bad in ["", "en\n24\nC", "en\n13\nC\n.", "en\n24\nK\n.", "\n24\nC\n."] {
            assert!(Locale::decode(bad).is_err(), "{bad:?}");
        }
    }

    #[cfg(windows)]
    #[test]
    fn this_pc_has_a_locale() {
        let here = locale().unwrap();
        assert!(!here.language.is_empty() && !here.decimal.is_empty(), "{here:?}");
    }
}
