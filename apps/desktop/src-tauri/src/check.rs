//! Finds mistakes in packages and layers, from the library or from a project folder that is laid out like it.

mod layers;
mod package;
mod problem;
pub mod project;

use std::path::{Path, PathBuf};

use anyhow::{Result, anyhow};
use glassdeck_mcp::{CheckReport, Place, Problem};
use glassdeck_package::{MANIFEST, QualifiedId};

use problem::error_at;
use project::{FoundPackage, Project, name_of};

/// The folders a check reads, and `scratch`, the only one it writes in.
pub struct Folders {
    pub library: PathBuf,
    /// Where the Luau checker and Slang are
    pub native: PathBuf,
    pub scratch: PathBuf,
}

/// What to check, as an AI names it.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Target {
    Package(QualifiedId),
    Layer(String),
    Folder(PathBuf),
}

impl Target {
    fn parse(text: &str) -> Result<Self> {
        if Path::new(text).is_absolute() {
            return Ok(Self::Folder(text.into()));
        }
        if let Ok(id) = QualifiedId::parse(text) {
            return Ok(Self::Package(id));
        }
        glassdeck_key_layers::doc::layer_file_name(text)
            .map(|_| Self::Layer(text.to_owned()))
            .map_err(|_| anyhow!("{text:?} is neither a library id, such as widget.local.user.clock, nor a folder's full path"))
    }
}

/// Checks `target`: a library id, or a folder's full path.
pub fn check(target: &str, folders: &Folders) -> Result<CheckReport> {
    let project = match Target::parse(target)? {
        Target::Package(id) => Project::library_package(&folders.library, &id)?,
        Target::Layer(id) => Project::library_layer(&folders.library, &id)?,
        Target::Folder(folder) => Project::folder(&folder)?,
    };
    let mut report = CheckReport { problems: repeated_ids(&project.packages), checked: Vec::new() };
    for package in &project.packages {
        let (checked, problems) = package::check_package(package, folders)?;
        report.checked.push(checked);
        report.problems.extend(problems);
    }
    for layer in &project.layers {
        let (checked, problems) = layers::check_layer(layer, |set| layers::set_keys(set, &project, folders));
        report.checked.push(checked);
        report.problems.extend(problems);
    }
    Ok(report)
}

/// Glassdeck keeps one package per id, so of two with the same one, only one could be in the library.
fn repeated_ids(packages: &[FoundPackage]) -> Vec<Problem> {
    let repeats = packages.iter().enumerate().filter_map(|(at, package)| Some((packages[..at].iter().find(|before| before.id == package.id)?, package)));
    let problem = |(first, repeat): (&FoundPackage, &FoundPackage)| {
        let manifest = Place::File { file: MANIFEST.to_owned(), line: None, column: None };
        error_at(&repeat.id, manifest, format!("the folders {} and {} have the same id", name_of(&first.path), name_of(&repeat.path)))
    };
    repeats.map(problem).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_target_is_a_library_id_or_a_full_path() {
        assert_eq!(Target::parse("widget.local.user.clock").unwrap(), Target::Package(QualifiedId::parse("widget.local.user.clock").unwrap()));
        assert_eq!(Target::parse("music").unwrap(), Target::Layer("music".into()));
        assert_eq!(Target::parse("C:\\projects\\keys").unwrap(), Target::Folder("C:\\projects\\keys".into()));
        for wrong in ["", "projects\\keys", "../music", "C:keys"] {
            assert!(Target::parse(wrong).is_err(), "{wrong:?} was taken");
        }
    }
}
