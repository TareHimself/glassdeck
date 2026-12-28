//! Answers `list` and `read`: what is in the library, and the files of one package or layer.

use std::fs;
use std::path::Path;

use anyhow::{Context, Result};
use glassdeck_key_layers::doc::LAYERS_FOLDER;
use glassdeck_mcp::{FoundFile, Listed, ListedState, Listing, PackageFiles};
use glassdeck_package::{DeckManifest, QualifiedId};

use crate::check::project::{FoundLayer, is_package, layers_in, name_of, sorted_paths};
use crate::projects::{ItemId, files_of};
use crate::revision::text_of;

pub fn list(library: &Path) -> Result<Listing> {
    if !library.is_dir() {
        return Ok(Listing { items: Vec::new() });
    }
    let packages = sorted_paths(library)?.into_iter().filter(|path| is_package(path));
    let layers = layers_in(&library.join(LAYERS_FOLDER))?;
    Ok(Listing { items: packages.map(|path| listed_package(&path)).chain(layers.iter().map(listed_layer)).collect() })
}

/// By its folder's name, which is its id in the library.
fn listed_package(path: &Path) -> Listed {
    let id = name_of(path);
    let named = QualifiedId::parse(&id).ok().map(|id| id.package_type().as_str());
    let read = DeckManifest::read(path).and_then(|(manifest, _)| {
        manifest.manifest()?;
        Ok(manifest)
    });
    match read {
        Ok(manifest) => Listed { id, kind: manifest.kind.as_str(), state: ListedState::Package { title: manifest.title, version: manifest.version.to_string() } },
        Err(e) => Listed { id, kind: named.unwrap_or("package"), state: ListedState::Unreadable { unreadable: format!("{e:#}") } },
    }
}

fn listed_layer(layer: &FoundLayer) -> Listed {
    let state = match layer.read() {
        Ok(file) => ListedState::Layer { title: file.name },
        Err(e) => ListedState::Unreadable { unreadable: format!("{e:#}") },
    };
    Listed { id: layer.id.clone(), kind: "layer", state }
}

/// The files of a package, by its id, or of a layer, by its own.
pub fn read(library: &Path, id: &str) -> Result<PackageFiles> {
    let place = ItemId::parse(id)?.find_in_library(library)?;
    Ok(PackageFiles { id: id.to_owned(), files: found_files(&place)? })
}

pub fn found_files(place: &Path) -> Result<Vec<FoundFile>> {
    files_of(place)?.into_iter().map(|(name, path)| found_file(&path, name)).collect()
}

fn found_file(path: &Path, name: String) -> Result<FoundFile> {
    let size = fs::metadata(path).with_context(|| format!("reading {name}"))?.len();
    Ok(FoundFile { name, size, text: text_of(path)? })
}
