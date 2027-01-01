//! The names of the Controlled layers that a controller test uses.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use anyhow::{Context, Result};
use glassdeck_package::content_hash;

use crate::picture::{changed_since_applied, left_out, not_shown};
use crate::picture::Package;
use crate::projects::{RunningApp, find_in_library, package_id};

/// What the Controlled layers are called.
pub struct Names {
    pub names: BTreeSet<String>,
    pub notes: Vec<String>,
}

/// The names given, or those of the setup that was last applied.
pub fn names(given: Option<&[String]>, library: &Path, app: &dyn RunningApp) -> Result<Names> {
    if let Some(given) = given {
        return Ok(Names { names: given.iter().cloned().collect(), notes: Vec::new() });
    }
    let applied = app.applied().context("the names of the Controlled layers aren't known. Give them in `layers`")?;
    let stacks = &applied.theme.stacks;
    let controlled: BTreeSet<String> = stacks.base.iter().chain(&stacks.fn_).filter(|entry| entry.controlled).map(|entry| entry.layer.0.clone()).collect();
    if controlled.is_empty() {
        let note = "the setup that was last applied has no Controlled layers. Give the names to test with in `layers`";
        return Ok(Names { names: BTreeSet::new(), notes: vec![note.to_owned()] });
    }
    let mut notes = if left_out(&applied).iter().any(|id| controlled.contains(id)) { not_shown(&applied) } else { Vec::new() };
    let copies: BTreeMap<String, String> = applied.copies.packages.into_iter().map(|copy| (copy.package, copy.content_hash)).collect();
    let mut names = BTreeSet::new();
    for id in controlled {
        match package_id(&id).and_then(|id| find_in_library(&id, library)).and_then(Package::open) {
            Ok(layer) => {
                let now = content_hash(&layer.folder)?;
                if copies.get(&id).is_some_and(|applied| *applied != now) {
                    notes.push(changed_since_applied(&id));
                }
                names.insert(layer.title);
            }
            Err(e) => notes.push(format!("couldn't read the name of the Controlled layer {id}: {e:#}")),
        }
    }
    Ok(Names { names, notes })
}
