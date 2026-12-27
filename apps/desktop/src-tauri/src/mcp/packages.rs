//! Answers `list` and `read`: what is in the library, and the files of one package or layer.

use std::fs;
use std::path::Path;

use anyhow::{Context, Result, anyhow, ensure};
use glassdeck_key_layers::doc::{LAYERS_FOLDER, layer_file_name};
use glassdeck_mcp::{FoundFile, Listed, ListedState, Listing, PackageFiles};
use glassdeck_package::{DeckManifest, QualifiedId};

use crate::check::project::{FoundLayer, is_package, layers_in, name_of, sorted_paths};

/// A larger file is listed without its text.
const LARGEST_TEXT: u64 = 256 * 1024;

pub fn list(library: &Path) -> Result<Listing> {
    if !library.is_dir() {
        return Ok(Listing { items: Vec::new() });
    }
    let packages = sorted_paths(library)?.into_iter().filter(|path| is_package(path) && !name_of(path).starts_with('.'));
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
    let files = if let Ok(package) = QualifiedId::parse(id) {
        let folder = library.join(package.as_str());
        ensure!(folder.is_dir(), "the library has no {id}");
        files_under(&folder, "")?
    } else {
        let name = layer_file_name(id).map_err(|_| anyhow!("{id:?} isn't the id of a package or layer"))?;
        let path = library.join(LAYERS_FOLDER).join(&name);
        ensure!(path.is_file(), "the library has no layer {id}");
        vec![found_file(&path, name)?]
    };
    Ok(PackageFiles { id: id.to_owned(), files })
}

/// `prefix`: the folders above, ending in `/`. Links are left out, as they could lead anywhere.
pub fn files_under(folder: &Path, prefix: &str) -> Result<Vec<FoundFile>> {
    let mut files = Vec::new();
    for path in sorted_paths(folder)? {
        let name = format!("{prefix}{}", name_of(&path));
        let kind = fs::symlink_metadata(&path).with_context(|| format!("reading {name}"))?.file_type();
        if kind.is_dir() {
            files.extend(files_under(&path, &format!("{name}/"))?);
        } else if kind.is_file() {
            files.push(found_file(&path, name)?);
        }
    }
    Ok(files)
}

fn found_file(path: &Path, name: String) -> Result<FoundFile> {
    let reading = || format!("reading {name}");
    let size = fs::metadata(path).with_context(reading)?.len();
    let text = if size <= LARGEST_TEXT { as_text(fs::read(path).with_context(reading)?) } else { None };
    Ok(FoundFile { name, size, text })
}

/// None for a picture, a font and the like.
fn as_text(bytes: Vec<u8>) -> Option<String> {
    String::from_utf8(bytes).ok().filter(|text| !text.contains('\0'))
}
