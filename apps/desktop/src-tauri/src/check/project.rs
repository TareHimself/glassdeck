//! What there is to check: the packages of the library or of a project folder.

use std::fs;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail, ensure};
use glassdeck_package::{DeckManifest, MANIFEST, QualifiedId};

/// Where layers were, one file each, before they were packages
pub const LAYERS_FOLDER: &str = "layers";
pub const OLD_LAYER_EXTENSION: &str = ".layer.json";

pub struct Project {
    pub packages: Vec<FoundPackage>,
    /// Files that no longer are layers, only to say what to do with them
    pub old_layers: Vec<PathBuf>,
}

pub struct FoundPackage {
    /// Its manifest's id, or its folder's name when the manifest doesn't say
    pub id: String,
    pub path: PathBuf,
}

impl Project {
    pub fn one(package: PathBuf) -> Self {
        Self { packages: vec![FoundPackage::at(&package)], old_layers: Vec::new() }
    }

    /// `folder` is one package, or has packages in it.
    pub fn folder(folder: &Path) -> Result<Self> {
        ensure!(folder.is_dir(), "there is no folder {}", folder.display());
        if folder.join(MANIFEST).is_file() {
            return Ok(Self::one(folder.to_owned()));
        }
        let project = Self::found_in(folder)?;
        if project.packages.is_empty() && project.old_layers.is_empty() {
            bail!("{} has no {MANIFEST}, and no packages in folders of their own", folder.display());
        }
        Ok(project)
    }

    /// The packages in `folder`, which there may be none of.
    pub fn found_in(folder: &Path) -> Result<Self> {
        let paths = if folder.is_dir() { sorted_paths(folder)? } else { Vec::new() };
        Ok(Self {
            packages: paths.iter().filter(|path| is_package(path)).map(|path| FoundPackage::at(path)).collect(),
            old_layers: old_layers_in(&folder.join(LAYERS_FOLDER))?,
        })
    }

    pub fn package(&self, id: &str) -> Option<&FoundPackage> {
        self.packages.iter().find(|package| package.id == id)
    }
}

impl FoundPackage {
    pub fn at(path: &Path) -> Self {
        let id = match DeckManifest::read(path) {
            Ok((manifest, _)) => QualifiedId::new(manifest.kind, &manifest.id).to_string(),
            Err(_) => name_of(path),
        };
        Self { id, path: path.to_owned() }
    }
}

/// A folder whose name starts with a dot, such as `.git`, never is one. Also a folder that is named as a package and has no manifest, which is a mistake to report.
pub fn is_package(path: &Path) -> bool {
    !name_of(path).starts_with('.') && path.is_dir() && (path.join(MANIFEST).is_file() || QualifiedId::parse(&name_of(path)).is_ok())
}

fn old_layers_in(folder: &Path) -> Result<Vec<PathBuf>> {
    if !folder.is_dir() {
        return Ok(Vec::new());
    }
    Ok(sorted_paths(folder)?.into_iter().filter(|path| path.is_file() && name_of(path).ends_with(OLD_LAYER_EXTENSION)).collect())
}

pub fn sorted_paths(folder: &Path) -> Result<Vec<PathBuf>> {
    let reading = || format!("reading {}", folder.display());
    let entries = fs::read_dir(folder).with_context(reading)?;
    let mut paths = entries.map(|entry| Ok(entry.with_context(reading)?.path())).collect::<Result<Vec<_>>>()?;
    paths.sort();
    Ok(paths)
}

pub fn name_of(path: &Path) -> String {
    path.file_name().map_or_else(|| path.display().to_string(), |name| name.to_string_lossy().into_owned())
}
