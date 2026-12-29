//! Checks a layer's names: its key sets, what it takes from them, and the keys that goes on.

use std::collections::{BTreeMap, BTreeSet};

use glassdeck_key_layers::doc::{DeclaredKeys, LayerFile, PlacedKey, declared_as, placeable};
use glassdeck_layout::Variant;
use glassdeck_layout::key_id::KeyId;
use glassdeck_mcp::{Checked, Place, Problem, Severity};
use glassdeck_package::{PackageType, QualifiedId};

use super::Folders;
use super::problem::{error_at, json_error};
use super::project::{FoundLayer, Project, name_of};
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

pub fn check_layer(layer: &FoundLayer, set_keys: impl Fn(&str) -> SetKeys) -> (Checked, Vec<Problem>) {
    let name = name_of(&layer.path);
    let checked = Checked { within: layer.id.clone(), files: vec![name.clone()] };
    let whole_file = || Place::File { file: name.clone(), line: None, column: None };
    let file = match layer.read() {
        Ok(file) => file,
        Err(e) => {
            let problem = e.downcast_ref().map_or_else(|| error_at(&layer.id, whole_file(), format!("{e:#}")), |json| json_error(&layer.id, &name, json));
            return (checked, vec![problem]);
        }
    };
    let sets = used_sets(&file).into_iter().map(|set| (set, set_keys(set))).collect();
    let mut problems = set_problems(&layer.id, &whole_file(), &sets);
    problems.extend(key_problems(&layer.id, &file, &sets));
    (checked, problems)
}

fn used_sets(file: &LayerFile) -> BTreeSet<&str> {
    file.sets.keys().map(String::as_str).chain(file.slots.values().map(PlacedKey::set)).collect()
}

fn set_problems(layer: &str, file: &Place, sets: &BTreeMap<&str, SetKeys>) -> Vec<Problem> {
    let problem = |(set, keys): (&&str, &SetKeys)| match keys {
        SetKeys::Known(_) => None,
        SetKeys::Unreadable(why) => Some(error_at(layer, file.clone(), format!("the keys of {set} can't be read: {why}"))),
        SetKeys::Missing => Some(error_at(layer, file.clone(), format!("there is no key set {set}"))),
    };
    sets.iter().filter_map(problem).collect()
}

fn key_problems(layer: &str, file: &LayerFile, sets: &BTreeMap<&str, SetKeys>) -> Vec<Problem> {
    let mut problems = Vec::new();
    for (key, placed) in &file.slots {
        let wrong = |message: String| error_at(layer, Place::Key { key: key.clone() }, message);
        match placeable(key) {
            Err(e) => problems.push(wrong(e.to_string())),
            Ok(key) => problems.extend(missing_on_a_board(key).map(|message| Problem { severity: Severity::Warning, ..wrong(message) })),
        }
        if !file.sets.contains_key(placed.set()) {
            problems.push(wrong(format!("the layer's sets don't list {}", placed.set())));
        }
        if let Some(SetKeys::Known(declared)) = sets.get(placed.set())
            && let Err(e) = declared_as(placed, declared)
        {
            problems.push(wrong(e.to_string()));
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
    Some(format!("only {has} keyboards have {key}, so nothing shows on an {lacks} one"))
}
