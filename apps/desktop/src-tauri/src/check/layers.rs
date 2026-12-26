//! Checks a layer's names: its key sets, their keys, and the keyboard keys they go on.

use std::collections::{BTreeMap, BTreeSet};

use glassdeck_key_layers::doc::{LayerFile, SlotName};
use glassdeck_layout::Variant;
use glassdeck_layout::keymap::Keymap;
use glassdeck_mcp::{Checked, Place, Problem, Severity};
use glassdeck_package::{PackageType, QualifiedId};

use super::Folders;
use super::problem::{error_at, json_error};
use super::project::{FoundLayer, Project, name_of};
use crate::key_layers::declared;
use crate::library::typed_folder;

/// The keys a key set has, as far as a layer can use them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SetKeys {
    Known(BTreeSet<String>),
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
    match declared(&folder, &id, &folders.scratch) {
        Ok(keys) => SetKeys::Known(keys.into_iter().map(|key| key.id).collect()),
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
    problems.extend(slot_problems(&layer.id, &file, &sets, &default_keymaps()));
    (checked, problems)
}

fn default_keymaps() -> [Keymap; 2] {
    [Variant::Ansi, Variant::Iso].map(Keymap::default_for)
}

fn used_sets(file: &LayerFile) -> BTreeSet<&str> {
    file.sets.keys().chain(file.slots.values().map(|placed| &placed.set)).map(String::as_str).collect()
}

fn set_problems(layer: &str, file: &Place, sets: &BTreeMap<&str, SetKeys>) -> Vec<Problem> {
    let problem = |(set, keys): (&&str, &SetKeys)| match keys {
        SetKeys::Known(_) => None,
        SetKeys::Unreadable(why) => Some(error_at(layer, file.clone(), format!("the keys of {set} can't be read: {why}"))),
        SetKeys::Missing => Some(error_at(layer, file.clone(), format!("there is no key set {set}"))),
    };
    sets.iter().filter_map(problem).collect()
}

fn slot_problems(layer: &str, file: &LayerFile, sets: &BTreeMap<&str, SetKeys>, keymaps: &[Keymap]) -> Vec<Problem> {
    let mut problems = Vec::new();
    for (slot, placed) in &file.slots {
        let place = Place::Key { key: slot.clone() };
        match SlotName::parse(slot) {
            Err(e) => problems.push(error_at(layer, place.clone(), e.to_string())),
            Ok(name) if !keymaps.iter().any(|keymap| name.resolve(keymap).is_some_and(|slot| slot.index() < keymap.keys())) => problems.push(Problem {
                severity: Severity::Warning,
                ..error_at(layer, place.clone(), format!("the default keymap has no {slot}, so this only shows if you mapped a key to it"))
            }),
            Ok(_) => {}
        }
        if !file.sets.contains_key(&placed.set) {
            problems.push(error_at(layer, place.clone(), format!("the layer's sets don't list {}", placed.set)));
        }
        if let Some(SetKeys::Known(keys)) = sets.get(placed.set.as_str())
            && !keys.contains(&placed.key)
        {
            let has = keys.iter().map(String::as_str).collect::<Vec<_>>().join(", ");
            problems.push(error_at(layer, place, format!("{} has no key {}; it has {has}", placed.set, placed.key)));
        }
    }
    problems
}
