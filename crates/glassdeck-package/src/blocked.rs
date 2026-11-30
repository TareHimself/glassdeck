//! Packages that aren't run any more: each was made for an older API, with no promise that it would
//! work on this one, and crashed. A change to the package, or to the API, means it's tried again.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use glassdeck_proto::BlockedPackage;
use serde::{Deserialize, Serialize};

use crate::{API, ApiVersion, QualifiedId};

/// Long enough for any useful error, and short enough to send
const MAX_ERROR_BYTES: usize = 1024;

/// A package made for an older API, with no promise that it works on this one. Kept from when it
/// starts, so if it crashes, the exact one that ran is blocked.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Unpromised {
    pub package: QualifiedId,
    /// Its `.deck`'s digest, which its board has too
    pub deck: String,
    pub made_for: ApiVersion,
}

impl Unpromised {
    pub fn crashed(&self, error: &str) -> Blocked {
        let Self { package, deck, made_for } = self.clone();
        let mut end = error.len().min(MAX_ERROR_BYTES);
        while !error.is_char_boundary(end) {
            end -= 1;
        }
        Blocked { package, deck, made_for, crashed_on: API, error: error[..end].to_owned() }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Blocked {
    pub package: QualifiedId,
    pub deck: String,
    pub made_for: ApiVersion,
    pub crashed_on: ApiVersion,
    pub error: String,
}

impl Blocked {
    /// As the Link carries it.
    pub fn to_wire(&self) -> BlockedPackage {
        let Self { package, deck, made_for, crashed_on, error } = self;
        BlockedPackage {
            package: package.to_string(),
            deck: deck.clone(),
            made_for: made_for.to_string(),
            crashed_on: crashed_on.to_string(),
            error: error.clone(),
        }
    }

    pub fn from_wire(wire: &BlockedPackage) -> Result<Self> {
        Ok(Self {
            package: QualifiedId::parse(&wire.package)?,
            deck: wire.deck.clone(),
            made_for: ApiVersion::parse(&wire.made_for)?,
            crashed_on: ApiVersion::parse(&wire.crashed_on)?,
            error: wire.error.clone(),
        })
    }
}

/// The blocked packages, kept across restarts. Each has one entry, for its latest crash.
pub struct BlockList {
    file: PathBuf,
    entries: BTreeMap<QualifiedId, Blocked>,
}

impl BlockList {
    pub fn empty(file: PathBuf) -> Self {
        Self { file, entries: BTreeMap::new() }
    }

    /// Leaves out those that crashed on another API, so they're tried again.
    pub fn open(file: &Path) -> Result<Self> {
        let saved: Vec<Blocked> = match fs::read(file) {
            Ok(text) => serde_json::from_slice(&text).with_context(|| format!("parsing {}", file.display()))?,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Vec::new(),
            Err(e) => return Err(e).with_context(|| format!("reading {}", file.display())),
        };
        let mut list = Self::empty(file.to_owned());
        for blocked in saved {
            list.add(blocked);
        }
        Ok(list)
    }

    /// The entry for exactly this version of `package`.
    pub fn find(&self, package: &QualifiedId, deck: &str) -> Option<&Blocked> {
        self.entries.get(package).filter(|blocked| blocked.deck == deck)
    }

    pub fn all(&self) -> Vec<Blocked> {
        self.entries.values().cloned().collect()
    }

    /// Returns whether that changed anything. It doesn't if this version is already blocked, or if it
    /// crashed on another API. `save` keeps the change.
    pub fn add(&mut self, blocked: Blocked) -> bool {
        if blocked.crashed_on != API || self.find(&blocked.package, &blocked.deck).is_some() {
            return false;
        }
        self.entries.insert(blocked.package.clone(), blocked);
        true
    }

    pub fn save(&self) -> Result<()> {
        if let Some(folder) = self.file.parent() {
            fs::create_dir_all(folder).with_context(|| format!("creating {}", folder.display()))?;
        }
        let staging = self.file.with_extension("json.tmp");
        fs::write(&staging, serde_json::to_vec_pretty(&self.all())?).with_context(|| format!("writing {}", staging.display()))?;
        fs::rename(&staging, &self.file).with_context(|| format!("moving {} into place", self.file.display()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn clock(deck: &str) -> Unpromised {
        Unpromised { package: QualifiedId::parse("widget.local.user.clock").unwrap(), deck: deck.into(), made_for: ApiVersion::parse("0.1.0").unwrap() }
    }

    #[test]
    fn only_the_version_that_crashed_on_this_api_is_blocked_even_after_a_restart() {
        let folder = std::env::temp_dir().join(format!("glassdeck-blocked-{}", std::process::id()));
        let _ = fs::remove_dir_all(&folder);
        let file = folder.join("state").join("blocked.json");
        let mut list = BlockList::open(&file).unwrap();
        assert!(list.add(clock("a").crashed("it broke")));
        assert!(!list.add(clock("a").crashed("again")), "it's already blocked");
        list.save().unwrap();

        let mut list = BlockList::open(&file).unwrap();
        let id = clock("a").package;
        assert_eq!(list.find(&id, "a"), Some(&clock("a").crashed("it broke")));
        assert_eq!(Blocked::from_wire(&list.all()[0].to_wire()).unwrap(), list.all()[0]);
        assert_eq!(list.find(&id, "b"), None, "it was edited");

        assert!(list.add(clock("b").crashed("still broken")));
        assert_eq!(list.all(), [clock("b").crashed("still broken")], "its newest crash replaces the old one");

        let elsewhere = Blocked { crashed_on: ApiVersion::parse("0.1.9").unwrap(), ..clock("c").crashed("old") };
        assert!(!list.add(elsewhere.clone()));
        fs::write(&file, serde_json::to_vec(&[elsewhere]).unwrap()).unwrap();
        assert!(BlockList::open(&file).unwrap().all().is_empty(), "the API has changed since");

        fs::write(&file, "nonsense").unwrap();
        assert!(BlockList::open(&file).is_err());
        fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn a_long_error_is_cut_between_characters() {
        let error = clock("a").crashed(&"\u{e9}".repeat(MAX_ERROR_BYTES)).error;
        assert_eq!(error, "\u{e9}".repeat(MAX_ERROR_BYTES / 2));
        let odd = clock("a").crashed(&format!("x{}", "\u{e9}".repeat(MAX_ERROR_BYTES))).error;
        assert_eq!(odd.len(), MAX_ERROR_BYTES - 1);
    }
}
