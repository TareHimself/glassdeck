//! Which build of Glassdeck is in a keyboard package, and which one the keyboard is running.

use std::fmt;

use anyhow::{Error, Result, ensure};
use serde::{Deserialize, Serialize};

use crate::format::{BoardFormat, Format};
use crate::{API, ApiVersion, MURRINE_VERSION};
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
        ensure!(hex, "{text:?} isn't a build's ID");
        Ok(Self(text.to_owned()))
    }
}

impl TryFrom<String> for BuildId {
    type Error = Error;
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
    /// Of a canvas's Murrine code in a `.board`
    pub murrine: u32,
    pub api: ApiVersion,
}

impl Versions {
    /// This program's.
    pub const CURRENT: Self = Self {
        link: BuildLink::Released(glassdeck_proto::VERSION),
        board: BoardFormat::FORMAT,
        canvas: BoardFormat::CANVAS_DETAILS,
        murrine: MURRINE_VERSION,
        api: API,
    };

    /// Each version that's different in `to`, and what has to be updated with the keyboard.
    pub fn changes(&self, to: &Self) -> Vec<String> {
        let change = |what: &str, from: String, to: String, update: &str| (from != to).then(|| format!("{what} {from} to {to}: {update}"));
        let applied = "glassdeckd, the app and what's applied";
        [
            (self.link != to.link).then(|| format!("Link {} to {}: glassdeckd and the app", self.link, to.link)),
            change(".board format", self.board.to_string(), to.board.to_string(), applied),
            change("canvas format", self.canvas.to_string(), to.canvas.to_string(), applied),
            change("Murrine code", self.murrine.to_string(), to.murrine.to_string(), applied),
            change("API", self.api.to_string(), to.api.to_string(), "glassdeckd, the app and the library"),
        ]
        .into_iter()
        .flatten()
        .collect()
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
                .ok_or_else(|| de::Error::custom(format!("a Link version is release+wire, not {text:?}"))),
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
        let next = Versions { link: other_wire, board: now.board + 1, canvas: now.canvas + 1, murrine: now.murrine + 1, api: ApiVersion::parse("99.0.0").unwrap() };
        let changes = now.changes(&next);
        assert_eq!(changes.len(), 5);
        assert!(changes[0].starts_with("Link") && changes[4].contains("99.0.0: glassdeckd, the app and the library"), "{changes:?}");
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
