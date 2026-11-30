//! The API that packages are written for: Slang's `glassdeck` module, and the Luau APIs of all four scripts.

use std::fmt;

use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};

/// This build's. Raise it whenever any part of the API changes, as glassdeck-slang's README says.
pub const API: ApiVersion = ApiVersion { major: 0, minor: 1, patch: 0 };

/// A semver version, `major.minor.patch`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct ApiVersion {
    major: u32,
    minor: u32,
    patch: u32,
}

impl ApiVersion {
    pub fn parse(text: &str) -> Result<Self> {
        let number = |part: &str| part.parse().ok().filter(|n: &u32| n.to_string() == part);
        let parts: Option<Vec<u32>> = text.split('.').map(number).collect();
        let Some(&[major, minor, patch]) = parts.as_deref() else { anyhow::bail!("API {text:?} isn't major.minor.patch, like {API}") };
        Ok(Self { major, minor, patch })
    }

    /// The numbers that change when something could break. Before 1.0, the minor one does too.
    fn breaking(self) -> (u32, u32) {
        (self.major, if self.major == 0 { self.minor } else { 0 })
    }

    /// Checks that something written for `needed` works with this version: it has all that `needed`
    /// had, and nothing that could break it since.
    fn check_supports(self, needed: Self) -> Result<()> {
        ensure!(needed <= self, "it needs a newer Glassdeck, with API {needed} (this one has {self})");
        ensure!(needed.breaking() == self.breaking(), "it's made for an older API, {needed} (this Glassdeck has {self})");
        Ok(())
    }
}

/// Checks the API version of a package that has a script or shader against this build's.
pub fn check_api(needed: Option<ApiVersion>) -> Result<()> {
    let needed = needed.with_context(|| format!("it has a script or shader, so its manifest needs the API version it's made for, like \"api\": \"{API}\""))?;
    API.check_supports(needed)
}

impl fmt::Display for ApiVersion {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}.{}.{}", self.major, self.minor, self.patch)
    }
}

impl TryFrom<String> for ApiVersion {
    type Error = anyhow::Error;
    fn try_from(text: String) -> Result<Self> {
        Self::parse(&text)
    }
}

impl From<ApiVersion> for String {
    fn from(version: ApiVersion) -> Self {
        version.to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn versions_are_three_plain_numbers() {
        for good in ["0.1.0", "1.0.0", "10.20.30", "0.0.0"] {
            assert_eq!(ApiVersion::parse(good).unwrap().to_string(), good);
        }
        for bad in ["", "1", "1.0", "1.0.0.0", "v1.0.0", "1.0.x", "01.0.0", "+1.0.0", "1.0.0-beta", "1..0", " 1.0.0", "4294967296.0.0"] {
            assert!(ApiVersion::parse(bad).is_err(), "{bad}");
        }
        assert!(ApiVersion::parse("0.10.0").unwrap() > ApiVersion::parse("0.9.0").unwrap());
    }

    #[test]
    fn additions_are_fine_and_breaking_changes_arent() {
        let check = |ours: &str, needed: &str| ApiVersion::parse(ours).unwrap().check_supports(ApiVersion::parse(needed).unwrap()).map_err(|e| e.to_string());
        for (ours, needed) in [("0.1.0", "0.1.0"), ("0.1.3", "0.1.0"), ("1.0.0", "1.0.0"), ("1.2.0", "1.0.5"), ("1.2.3", "1.2.3")] {
            assert_eq!(check(ours, needed), Ok(()), "{ours} and {needed}");
        }
        for (ours, needed) in [("0.1.3", "0.1.5"), ("0.1.3", "0.2.0"), ("0.9.0", "1.0.0"), ("1.2.0", "1.2.1"), ("1.2.0", "2.0.0")] {
            assert!(check(ours, needed).unwrap_err().contains("needs a newer Glassdeck"), "{ours} and {needed}");
        }
        for (ours, needed) in [("0.1.3", "0.0.9"), ("0.2.0", "0.1.9"), ("1.0.0", "0.9.0"), ("2.0.0", "1.9.9")] {
            assert!(check(ours, needed).unwrap_err().contains("made for an older API"), "{ours} and {needed}");
        }
    }
}
