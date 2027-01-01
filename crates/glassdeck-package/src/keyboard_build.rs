//! Which build of Glassdeck is in a keyboard package, and which one the keyboard is running.

use std::fmt;

use serde::{Deserialize, Serialize};

use crate::error::{PackageError, PackageProblem, Result};
use crate::format::{BoardFormat, Format};
use crate::{API, API_FINGERPRINT, ApiVersion, MURRINE_CODE};
use glassdeck_proto::LinkVersion;

/// A package's [`Build`], installed beside the receiver. `device/build-ipk.py` writes it.
pub const BUILD_FILE: &str = "build.json";
/// Where the receiver writes [`Running`]. The stock bridge can only read files in /home.
pub const RUNNING_FOLDER: &str = "/home/root/glassdeck";
pub const RUNNING_FILE: &str = "running.json";

/// The start of the SHA-256 of everything in a keyboard package but its `BUILD_FILE`. It's safe in a
/// file name.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct BuildId(String);

impl BuildId {
    pub const LEN: usize = 16;

    pub fn parse(text: &str) -> Result<Self> {
        let hex = text.len() == Self::LEN && text.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'));
        if !hex {
            return Err(PackageProblem::BuildHex { what: "a build's id", digits: Self::LEN, value: text.to_owned() }.into());
        }
        Ok(Self(text.to_owned()))
    }
}

impl TryFrom<String> for BuildId {
    type Error = PackageError;
    fn try_from(text: String) -> Result<Self> {
        Self::parse(&text)
    }
}

impl From<BuildId> for String {
    fn from(id: BuildId) -> Self {
        id.0
    }
}

impl fmt::Display for BuildId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// What has to match between the keyboard and the PC.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Versions {
    #[serde(with = "link_version")]
    pub link: BuildLink,
    /// A `.board`'s `format`
    pub board: u32,
    /// The `format` of a canvas's `details` in a `.board`
    pub canvas: u32,
    /// The fingerprint of the Murrine code in a `.board`
    #[serde(with = "murrine_code")]
    pub murrine: u32,
    #[serde(with = "api_version")]
    pub api: BuildApi,
}

impl Versions {
    /// This program's.
    pub const CURRENT: Self = Self {
        link: BuildLink::Released(glassdeck_proto::VERSION),
        board: BoardFormat::FORMAT,
        canvas: BoardFormat::CANVAS_DETAILS,
        murrine: MURRINE_CODE,
        api: BuildApi { release: API, fingerprint: Some(API_FINGERPRINT) },
    };

    /// Each version that's different in `to`, and what has to be updated with the keyboard.
    pub fn changes(&self, to: &Self) -> Vec<String> {
        let change = |what: &str, from: String, to: String, update: &str| (from != to).then(|| format!("{what} {from} to {to}: {update}"));
        let applied = "glassdeckd, the app and what's applied";
        [
            (self.link != to.link).then(|| format!("Link {} to {}: glassdeckd and the app", self.link, to.link)),
            change(".board format", self.board.to_string(), to.board.to_string(), applied),
            change("canvas format", self.canvas.to_string(), to.canvas.to_string(), applied),
            change("Murrine code", format!("{:08x}", self.murrine), format!("{:08x}", to.murrine), applied),
            change("API", self.api.to_string(), to.api.to_string(), "glassdeckd, the app and the library"),
        ]
        .into_iter()
        .flatten()
        .collect()
    }
}

/// A build's API: the release it's on, then the API's fingerprint, which builds from before API
/// fingerprints didn't write.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BuildApi {
    pub release: ApiVersion,
    pub fingerprint: Option<u32>,
}

impl BuildApi {
    /// `release`, or `release+fingerprint` with the fingerprint as eight lowercase hex digits
    pub fn parse(text: &str) -> Result<Self> {
        let (release, fingerprint) = match text.split_once('+') {
            Some((release, written)) => {
                let fingerprint = u32::from_str_radix(written, 16).ok().filter(|n| format!("{n:08x}") == written);
                (release, Some(fingerprint.ok_or_else(|| PackageProblem::BuildHex { what: "an API fingerprint", digits: 8, value: written.to_owned() })?))
            }
            None => (text, None),
        };
        Ok(Self { release: ApiVersion::parse(release)?, fingerprint })
    }

    /// Whether it's on a later release; fingerprints don't count, as semver says.
    pub fn newer_than(&self, other: &Self) -> bool {
        self.release > other.release
    }
}

impl fmt::Display for BuildApi {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.release)?;
        match self.fingerprint {
            Some(fingerprint) => write!(f, "+{fingerprint:08x}"),
            None => Ok(()),
        }
    }
}

/// `BuildApi` as text.
mod api_version {
    use serde::{Deserialize, Deserializer, Serializer, de};

    use super::BuildApi;

    pub fn serialize<S: Serializer>(api: &BuildApi, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.collect_str(api)
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(deserializer: D) -> Result<BuildApi, D::Error> {
        let text = String::deserialize(deserializer)?;
        BuildApi::parse(&text).map_err(de::Error::custom)
    }
}

/// The Murrine code's fingerprint as eight hex digits. Builds from before fingerprints wrote a number.
mod murrine_code {
    use serde::{Deserialize, Deserializer, Serializer, de};

    pub fn serialize<S: Serializer>(code: &u32, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.collect_str(&format_args!("{code:08x}"))
    }

    #[derive(Deserialize)]
    #[serde(untagged)]
    enum Written {
        Text(String),
        Number(u32),
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(deserializer: D) -> Result<u32, D::Error> {
        match Written::deserialize(deserializer)? {
            Written::Text(text) => u32::from_str_radix(&text, 16)
                .ok()
                .filter(|code| format!("{code:08x}") == text)
                .ok_or_else(|| de::Error::custom(format!("a Murrine code fingerprint is eight lowercase hex digits, not {text:?}"))),
            Written::Number(older) => Ok(older),
        }
    }
}

/// A build's Link version: this kind, or a `major.minor` one from before Link versions followed releases,
/// which a keyboard can still be running, and which only an update brings forward.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BuildLink {
    Released(LinkVersion),
    Older { major: u8, minor: u8 },
}

impl BuildLink {
    /// Whether it's from a later release than `other`. An older Link never is.
    pub fn newer_than(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Released(this), Self::Released(other)) => this.newer_release_than(other),
            (Self::Released(_), Self::Older { .. }) => true,
            (Self::Older { .. }, _) => false,
        }
    }
}

impl fmt::Display for BuildLink {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Released(version) => write!(f, "{version}"),
            Self::Older { major, minor } => write!(f, "{major}.{minor}"),
        }
    }
}

/// The Link's version as text. Older builds wrote `"major.minor"`, or before Link 18.0 only a number.
mod link_version {
    use glassdeck_proto::LinkVersion;
    use serde::{Deserialize, Deserializer, Serializer, de};

    use super::BuildLink;

    pub fn serialize<S: Serializer>(version: &BuildLink, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.collect_str(version)
    }

    #[derive(Deserialize)]
    #[serde(untagged)]
    enum Written {
        Text(String),
        Major(u8),
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(deserializer: D) -> Result<BuildLink, D::Error> {
        let older = |text: &str| {
            let (major, minor) = text.split_once('.')?;
            let number = |part: &str| part.parse().ok().filter(|n: &u8| n.to_string() == part);
            Some(BuildLink::Older { major: number(major)?, minor: number(minor)? })
        };
        match Written::deserialize(deserializer)? {
            Written::Text(text) => LinkVersion::parse(&text)
                .map(BuildLink::Released)
                .or_else(|| older(&text))
                .ok_or_else(|| de::Error::custom(format!("a Link version must be written as release+wire, not {text:?}"))),
            Written::Major(major) => Ok(BuildLink::Older { major, minor: 0 }),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Build {
    pub id: BuildId,
    /// Ends in `-changed` if it was built with changes that weren't committed
    pub commit: String,
    /// A digest of the scripts that start the receiver. New ones only run once the keyboard restarts.
    pub startup: BuildId,
    pub versions: Versions,
}

impl fmt::Display for Build {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} ({})", self.id, self.commit)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RunState {
    Starting,
    /// It has run long enough to count as working
    Up,
}

/// The receiver's own account of itself.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Running {
    pub build: Build,
    /// Different each time the receiver starts
    pub run: String,
    pub state: RunState,
    /// The `startup` of the scripts the keyboard started with
    pub started_with: BuildId,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_keyboards_package_has_these_versions() {
        let versions: Versions = serde_json::from_str(include_str!("../../../device/packages/glassdeck-bootstrap/versions.json")).unwrap();
        assert_eq!(versions, Versions::CURRENT, "a version changed: put it in device/packages/glassdeck-bootstrap/versions.json");
    }

    #[test]
    fn an_id_is_safe_in_a_file_name() {
        assert!(BuildId::parse("0123456789abcdef").is_ok());
        for bad in ["", "0123456789abcde", "0123456789abcdef0", "0123456789ABCDEF", "../456789abcdef0", "0123456789abcdeg"] {
            assert!(BuildId::parse(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn each_changed_version_says_what_to_update() {
        let now = Versions::CURRENT;
        assert!(now.changes(&now).is_empty());
        let other_wire = BuildLink::Released(LinkVersion { wire: glassdeck_proto::VERSION.wire ^ 1, ..glassdeck_proto::VERSION });
        let api = BuildApi { release: ApiVersion::parse("99.0.0").unwrap(), fingerprint: Some(1) };
        let next = Versions { link: other_wire, board: now.board + 1, canvas: now.canvas + 1, murrine: now.murrine + 1, api };
        let changes = now.changes(&next);
        assert_eq!(changes.len(), 5);
        assert!(changes[0].starts_with("Link") && changes[4].contains("99.0.0+00000001: glassdeckd, the app and the library"), "{changes:?}");
        let same_release = Versions { api: BuildApi { fingerprint: Some(API_FINGERPRINT ^ 1), ..now.api }, ..now };
        assert_eq!(now.changes(&same_release).len(), 1, "another API fingerprint is a change on the same release");
    }

    #[test]
    fn api_and_murrine_versions_are_written_with_fingerprints_and_read_from_older_builds_too() {
        let written = serde_json::to_value(Versions::CURRENT).unwrap();
        assert_eq!(written["api"], serde_json::json!(format!("{API}+{API_FINGERPRINT:08x}")));
        assert_eq!(written["murrine"], serde_json::json!(format!("{MURRINE_CODE:08x}")));
        let mut older = written;
        (older["api"], older["murrine"]) = (serde_json::json!("0.3.3"), serde_json::json!(3));
        let read: Versions = serde_json::from_value(older).unwrap();
        assert_eq!((read.api, read.murrine), (BuildApi { release: ApiVersion::parse("0.3.3").unwrap(), fingerprint: None }, 3));
        assert!(Versions::CURRENT.api.newer_than(&read.api) && !read.api.newer_than(&Versions::CURRENT.api));
        for bad in ["0.3.4+1234", "0.3.4+ABCDEF01", "0.3+12345678"] {
            assert!(BuildApi::parse(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn a_link_version_is_written_release_plus_wire_and_read_from_older_builds_too() {
        let written = serde_json::to_value(Versions::CURRENT).unwrap();
        assert_eq!(written["link"], serde_json::json!(glassdeck_proto::VERSION.to_string()));
        for (text, link) in [(serde_json::json!(17), BuildLink::Older { major: 17, minor: 0 }), (serde_json::json!("18.0"), BuildLink::Older { major: 18, minor: 0 })] {
            let mut older = written.clone();
            older["link"] = text;
            let read: Versions = serde_json::from_value(older).unwrap();
            assert_eq!(read.link, link);
            assert!(!read.link.newer_than(&Versions::CURRENT.link) && Versions::CURRENT.link.newer_than(&read.link));
        }
    }
}
