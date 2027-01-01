//! Checks a layer's names: its key sets, what it takes from them, and the keys that goes on.

use std::collections::{BTreeMap, BTreeSet};

use glassdeck_key_layers::error::LayerError;
use glassdeck_key_layers::details::{LayerDetails, SubLayer};
use glassdeck_key_layers::doc::{DeclaredKeys, declared_as, placeable};
use glassdeck_layout::Variant;
use glassdeck_layout::key_id::KeyId;
use glassdeck_mcp::{Place, Problem, Severity};
use glassdeck_package::{MANIFEST, PackageType, QualifiedId};

use super::Folders;
use super::problem::{error_at, layer_mistake, mistake};
use super::project::Project;
use crate::key_layers::declared_keys;
use crate::library::typed_folder;

/// The keys a key set has, as far as a layer can use them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SetKeys {
    Known(DeclaredKeys),
    /// The set is there, but its own mistakes hide its keys
    Unreadable(String),
    Missing,
}

/// `set`'s keys, from the project if it has that set, else from the library.
pub fn set_keys(set: &str, project: &Project, folders: &Folders) -> SetKeys {
    let Ok(id) = QualifiedId::parse(set) else { return SetKeys::Missing };
    if id.package_type() != PackageType::KeySet {
        return SetKeys::Missing;
    }
    let folder = match project.package(set) {
        Some(package) => package.path.clone(),
        None => match typed_folder(&folders.library, &id, PackageType::KeySet) {
            Ok(folder) => folder,
            Err(_) => return SetKeys::Missing,
        },
    };
    match declared_keys(&folder, &id, &folders.scratch) {
        Ok(keys) => SetKeys::Known(keys),
        Err(e) => SetKeys::Unreadable(format!("{e:#}").lines().next().unwrap_or_default().to_owned()),
    }
}

pub fn layer_problems(layer: &str, details: &LayerDetails, set_keys: impl Fn(&str) -> SetKeys) -> Vec<Problem> {
    let used: BTreeSet<&str> = details.sets().keys().map(String::as_str).chain(details.placed().map(|(_, placed)| placed.set())).collect();
    let sets = used.into_iter().map(|set| (set, set_keys(set))).collect();
    let manifest = Place::File { file: MANIFEST.to_owned(), line: None, column: None };
    let keys = details.sub_layers().iter().flat_map(|sub_layer| key_problems(layer, details, sub_layer, &sets));
    set_problems(layer, &manifest, &sets).into_iter().chain(keys).collect()
}

fn set_problems(layer: &str, file: &Place, sets: &BTreeMap<&str, SetKeys>) -> Vec<Problem> {
    let problem = |(set, keys): (&&str, &SetKeys)| match keys {
        SetKeys::Known(_) => None,
        SetKeys::Unreadable(why) => Some(error_at(layer, file.clone(), mistake("set_unreadable", Some(set)), format!("couldn't read the keys of {set}: {why}"))),
        SetKeys::Missing => Some(error_at(layer, file.clone(), mistake("set_not_found", Some(set)), format!("key set {set} not found"))),
    };
    sets.iter().filter_map(problem).collect()
}

fn key_problems(layer: &str, details: &LayerDetails, sub_layer: &SubLayer, sets: &BTreeMap<&str, SetKeys>) -> Vec<Problem> {
    let mut problems = Vec::new();
    for (key, placed) in sub_layer.fixed_keys().into_iter().flatten() {
        let place = || Place::Key { key: key.clone(), sub_layer: sub_layer.name.to_string() };
        let wrong = |e: LayerError| error_at(layer, place(), layer_mistake(&e), e.to_string());
        match placeable(key) {
            Err(e) => problems.push(wrong(e)),
            Ok(id) => problems.extend(missing_on_a_board(id).map(|message| Problem { severity: Severity::Warning, ..error_at(layer, place(), mistake("not_on_every_keyboard", Some(key)), message) })),
        }
        if !details.sets().contains_key(placed.set()) {
            problems.push(wrong(LayerError::SetNotListed { set: placed.set().to_owned() }));
        }
        if let Some(SetKeys::Known(declared)) = sets.get(placed.set())
            && let Err(e) = declared_as(placed, declared)
        {
            problems.push(wrong(e));
        }
    }
    problems
}

fn missing_on_a_board(key: KeyId) -> Option<String> {
    let (has, lacks) = match (key.position(Variant::Ansi), key.position(Variant::Iso)) {
        (Some(_), None) => ("ANSI", "ISO"),
        (None, Some(_)) => ("ISO", "ANSI"),
        _ => return None,
    };
    Some(format!("only {has} keyboards have {key}, so an {lacks} keyboard shows nothing for it"))
}
