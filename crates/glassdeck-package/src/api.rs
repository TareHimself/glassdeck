//! The API that packages are written for: Slang's `glassdeck` module, and the Luau APIs of all four scripts.

use std::fmt;

use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};

/// The release this build's API is on, which packages declare. Change it only at a release, as the
/// README says.
pub const API: ApiVersion = ApiVersion { major: 0, minor: 3, patch: 4 };
/// The API's fingerprint between releases, which glassdeck-slang's `the_api_fingerprint_is_recorded`
/// keeps up to date. A build's API is `API+API_FINGERPRINT`, as in `0.3.4+e2b57b86`.
pub const API_FINGERPRINT: u32 = 0xacee_ec29;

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

    /// Whether semver promises that something written for `needed`, which isn't newer, works with this
    /// version: nothing that could break it has changed since.
    fn promises(self, needed: Self) -> bool {
        needed.breaking() == self.breaking()
    }

    /// Something written for a newer version may use what this one doesn't have. Something older can be tried.
    fn check_not_newer(self, needed: Self) -> Result<()> {
        ensure!(needed <= self, NeedsNewer { needed, have: self });
        Ok(())
    }
}

/// A package written for a newer API than this build's. Callers find it in an error's chain with `downcast_ref`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NeedsNewer {
    pub needed: ApiVersion,
    pub have: ApiVersion,
}

impl fmt::Display for NeedsNewer {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "it needs a newer Glassdeck, with API {} (this one has {})", self.needed, self.have)
    }
}

impl std::error::Error for NeedsNewer {}

/// `needed`, if semver doesn't promise that what's written for it works on this build.
pub fn unpromised(needed: Option<ApiVersion>) -> Option<ApiVersion> {
    needed.filter(|needed| !API.promises(*needed))
}

/// Checks that this build can at least try a package that has a script or shader.
pub fn check_api(needed: Option<ApiVersion>) -> Result<()> {
    let needed = needed.with_context(|| format!("it has a script or shader, so its manifest needs the API version it's made for, like \"api\": \"{API}\""))?;
    API.check_not_newer(needed)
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
    fn newer_ones_are_refused_and_older_ones_are_tried_unless_theyre_promised() {
        let version = |text: &str| ApiVersion::parse(text).unwrap();
        for (ours, needed) in [("0.1.0", "0.1.0"), ("0.1.3", "0.1.0"), ("1.0.0", "1.0.0"), ("1.2.0", "1.0.5"), ("1.2.3", "1.2.3")] {
            assert!(version(ours).check_not_newer(version(needed)).is_ok() && version(ours).promises(version(needed)), "{ours} and {needed}");
        }
        for (ours, needed) in [("0.1.3", "0.0.9"), ("0.2.0", "0.1.9"), ("0.7.0", "0.2.0"), ("1.0.0", "0.9.0"), ("2.0.0", "1.9.9")] {
            assert!(version(ours).check_not_newer(version(needed)).is_ok() && !version(ours).promises(version(needed)), "{ours} and {needed}");
        }
        for (ours, needed) in [("0.1.3", "0.1.5"), ("0.1.3", "0.2.0"), ("0.9.0", "1.0.0"), ("1.2.0", "1.2.1"), ("1.2.0", "2.0.0")] {
            let error = version(ours).check_not_newer(version(needed)).unwrap_err().to_string();
            assert!(error.contains("needs a newer Glassdeck"), "{ours} and {needed}");
        }
        assert_eq!(unpromised(None), None);
        assert_eq!(unpromised(Some(API)), None);
        assert_eq!(unpromised(Some(version("0.1.0"))), Some(version("0.1.0")));
    }
}
