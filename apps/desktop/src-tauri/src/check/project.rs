//! What there is to check: the packages and layers of the library or of a project folder.

use std::fs;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail, ensure};
use glassdeck_key_layers::doc::{LAYERS_FOLDER, LAYER_FORMAT, LayerFile, layer_file_name};
use glassdeck_package::{DeckManifest, MANIFEST, QualifiedId};

use crate::key_layers::{LAYER_EXTENSION, read_layer_file};
use crate::projects::ItemId;

pub struct Project {
    pub packages: Vec<FoundPackage>,
    pub layers: Vec<FoundLayer>,
}

pub struct FoundPackage {
    /// Its manifest's id, or its folder's name when the manifest doesn't say
    pub id: String,
    pub path: PathBuf,
}

pub struct FoundLayer {
    /// Its whole file name, when that isn't a layer's
    pub id: String,
    pub path: PathBuf,
}

impl Project {
    pub fn library_item(library: &Path, item: &ItemId) -> Result<Self> {
        let (id, path) = (item.as_str().to_owned(), item.find_in_library(library)?);
        Ok(match item {
            ItemId::Package(_) => Self { packages: vec![FoundPackage { id, path }], layers: Vec::new() },
            ItemId::Layer { .. } => Self { packages: Vec::new(), layers: vec![FoundLayer { id, path }] },
        })
    }

    /// `folder` is one package, or has packages in it and their layers in `layers/`.
    pub fn folder(folder: &Path) -> Result<Self> {
        ensure!(folder.is_dir(), "there is no folder {}", folder.display());
        if folder.join(MANIFEST).is_file() {
            return Ok(Self { packages: vec![FoundPackage::at(folder)], layers: Vec::new() });
        }
        let project = Self::found_in(folder)?;
        if project.packages.is_empty() && project.layers.is_empty() {
            bail!("{} has no {MANIFEST}, no packages in folders of their own, and no layers in {LAYERS_FOLDER}/", folder.display());
        }
        Ok(project)
    }

    /// The packages and layers in `folder`, which there may be none of.
    pub fn found_in(folder: &Path) -> Result<Self> {
        let paths = if folder.is_dir() { sorted_paths(folder)? } else { Vec::new() };
        Ok(Self {
            packages: paths.iter().filter(|path| is_package(path)).map(|path| FoundPackage::at(path)).collect(),
            layers: layers_in(&folder.join(LAYERS_FOLDER))?,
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

impl FoundLayer {
    pub fn at(path: PathBuf) -> Self {
        let name = name_of(&path);
        let id = name.strip_suffix(LAYER_EXTENSION).filter(|id| layer_file_name(id).is_ok()).map(str::to_owned);
        Self { id: id.unwrap_or(name), path }
    }

    /// Fails for a layer Glassdeck can't use.
    pub fn read(&self) -> Result<LayerFile> {
        ensure!(layer_file_name(&self.id).is_ok(), "a layer's file is named <id>{LAYER_EXTENSION}, and the id has only lowercase letters, digits and dashes");
        let file = read_layer_file(&self.path)?;
        ensure!(file.format == LAYER_FORMAT, "its format is {}, not {LAYER_FORMAT}", file.format);
        Ok(file)
    }
}

/// A folder whose name starts with a dot, such as `.git`, never is one. Also a folder that is named as a package and has no manifest, which is a mistake to report.
pub fn is_package(path: &Path) -> bool {
    !name_of(path).starts_with('.') && path.is_dir() && (path.join(MANIFEST).is_file() || QualifiedId::parse(&name_of(path)).is_ok())
}

/// Every JSON file, as one with a wrong name is likely a layer that Glassdeck doesn't show.
pub fn layers_in(folder: &Path) -> Result<Vec<FoundLayer>> {
    if !folder.is_dir() {
        return Ok(Vec::new());
    }
    let json = sorted_paths(folder)?.into_iter().filter(|path| path.is_file() && path.extension().is_some_and(|e| e == "json"));
    Ok(json.map(FoundLayer::at).collect())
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
