//! Finds mistakes in packages, from the library or from a project folder that is laid out like it.

mod layers;
mod package;
pub(crate) mod problem;
pub mod project;

use std::path::{Path, PathBuf};

use anyhow::{Result, anyhow};
use glassdeck_mcp::{CheckReport, Place, Problem};
use glassdeck_package::{MANIFEST, QualifiedId};

use problem::{error_at, mistake};
use project::{FoundPackage, LAYERS_FOLDER, OLD_LAYER_EXTENSION, Project, name_of};

use crate::projects::{find_in_library, package_id};

/// The folders a check reads, and `scratch`, the only one it writes in.
pub struct Folders {
    pub library: PathBuf,
    /// Where the Luau checker and Slang are
    pub native: PathBuf,
    pub scratch: PathBuf,
}

/// What to check, as an AI names it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Target {
    Package(QualifiedId),
    Folder(PathBuf),
}

impl Target {
    pub fn parse(text: &str) -> Result<Self> {
        if Path::new(text).is_absolute() {
            return Ok(Self::Folder(text.into()));
        }
        package_id(text).map(Self::Package).map_err(|e| anyhow!("{e}. A project folder is named by its full path"))
    }
}

/// Checks `target`: a library id, or a folder's full path.
pub fn check(target: &str, folders: &Folders) -> Result<CheckReport> {
    let project = match Target::parse(target)? {
        Target::Package(id) => Project::one(find_in_library(&id, &folders.library)?),
        Target::Folder(folder) => Project::folder(&folder)?,
    };
    check_project(&project, folders)
}

pub fn check_project(project: &Project, folders: &Folders) -> Result<CheckReport> {
    let mut report = CheckReport { problems: project.old_layers.iter().map(|file| old_layer(file)).chain(repeated_ids(&project.packages)).collect(), checked: Vec::new() };
    for package in &project.packages {
        let (checked, problems) = package::check_package(package, project, folders)?;
        report.checked.push(checked);
        report.problems.extend(problems);
    }
    Ok(report)
}

/// A layer from before layers were packages.
fn old_layer(file: &Path) -> Problem {
    let name = name_of(file);
    let id = name.strip_suffix(OLD_LAYER_EXTENSION).unwrap_or(&name).to_owned();
    let place = Place::File { file: format!("{LAYERS_FOLDER}/{name}"), line: None, column: None };
    let message = "a layer is a package now. Use `make` with kind \"layer\", put this file's `sets` under `details` in the new manifest.json and its `slots` in the sub-layer main, then delete this file";
    error_at(&id, place, mistake("old_layer", None), message)
}

/// Glassdeck keeps one package per id, so of two with the same one, only one could be in the library.
fn repeated_ids(packages: &[FoundPackage]) -> Vec<Problem> {
    let repeats = packages.iter().enumerate().filter_map(|(at, package)| Some((packages[..at].iter().find(|before| before.id == package.id)?, package)));
    let problem = |(first, repeat): (&FoundPackage, &FoundPackage)| {
        let manifest = Place::File { file: MANIFEST.to_owned(), line: None, column: None };
        error_at(&repeat.id, manifest, mistake("repeated_id", Some(&repeat.id)), format!("the folders {} and {} have the same id", name_of(&first.path), name_of(&repeat.path)))
    };
    repeats.map(problem).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_target_is_a_library_id_or_a_full_path() {
        assert_eq!(Target::parse("widget.local.user.clock").unwrap(), Target::Package(QualifiedId::parse("widget.local.user.clock").unwrap()));
        assert_eq!(Target::parse("C:\\projects\\keys").unwrap(), Target::Folder("C:\\projects\\keys".into()));
        for wrong in ["", "music", "projects\\keys", "../music", "C:keys"] {
            assert!(Target::parse(wrong).is_err(), "{wrong:?} was taken");
        }
    }
}
