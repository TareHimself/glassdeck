//! Starts packages and layers with what the app's New buttons write.

use std::path::Path;

use anyhow::{Result, anyhow, ensure};
use glassdeck_mcp::{ApiKind, Made};
use glassdeck_package::{PackageId, PackageType, QualifiedId};
use glassdeck_paths::DataFolder;

use super::{ItemId, ProjectFolder, alone};
use crate::backgrounds::{NewBackground, NewContent, create_background};
use crate::check::Folders;
use crate::controllers::write_controller;
use crate::effects::{NewEffect, Program, create_effect};
use crate::key_layers::{Layer, NewKeySet, create_key_set, create_layer, in_own_folder};
use crate::library::{Dims, LibraryError, NewPackage, NewWidget, Sizing, create_widget};

/// Writes a starter into the project folder `folder`.
pub fn make(folder: &str, kind: ApiKind, title: &str, id: Option<&str>, folders: &Folders) -> Result<Made> {
    let project = ProjectFolder::parse_for_adding(folder, &DataFolder::around(&folders.library))?;
    let _alone = alone();
    in_own_folder(&folders.scratch, |made_in| {
        let id = write_starter(made_in, kind, title, id, &folders.scratch)?;
        ensure!(!id.place_in(&folders.library).exists(), "the library has {id} already, so nothing was written. Use `copy` to change that one, or give this another {}", names_it(kind));
        project.check_free(std::slice::from_ref(&id))?;
        let from = id.place_in(made_in);
        let files = project.add(&[(id.clone(), from)])?;
        Ok(Made { id: id.as_str().to_owned(), files })
    })
}

fn names_it(kind: ApiKind) -> &'static str {
    if kind == ApiKind::Layer { "title" } else { "id" }
}

/// Writes one in `root`, which is laid out like a library.
pub fn write_starter(root: &Path, kind: ApiKind, title: &str, id: Option<&str>, scratch: &Path) -> Result<ItemId> {
    let Some(package_type) = package_type(kind) else {
        ensure!(id.is_none(), "a layer's id is made from its title, so leave `id` out");
        let layer = Layer { name: title.trim().to_owned(), sets: Default::default(), slots: Default::default() };
        return ItemId::parse(&create_layer(root, layer).map_err(plain)?);
    };
    let package = package_id(package_type, title, id)?;
    let (title, id) = (title.to_owned(), package.id().to_string());
    match kind {
        ApiKind::Widget => create_widget(root, NewWidget { title, id, sizing: starting_size() }).map(drop),
        ApiKind::ScriptEffect => create_effect(root, NewEffect { title, id, program: Program::Script }).map(drop),
        ApiKind::ShaderEffect => create_effect(root, NewEffect { title, id, program: Program::Shader }).map(drop),
        ApiKind::Canvas => create_background(root, NewBackground { title, id, content: NewContent::Canvas }).map(drop),
        ApiKind::KeySet => create_key_set(root, NewKeySet { title, id }, scratch).map(drop),
        ApiKind::Controller => NewPackage::parse(package_type, &title, &id).and_then(|new| write_controller(root, &new)).map(drop),
        ApiKind::Layer => unreachable!("it has no package type"),
    }
    .map_err(plain)?;
    Ok(ItemId::Package(package))
}

/// None for a layer, which isn't a package.
fn package_type(kind: ApiKind) -> Option<PackageType> {
    match kind {
        ApiKind::Widget => Some(PackageType::Widget),
        ApiKind::ScriptEffect | ApiKind::ShaderEffect => Some(PackageType::Effect),
        ApiKind::Canvas => Some(PackageType::Background),
        ApiKind::KeySet => Some(PackageType::KeySet),
        ApiKind::Controller => Some(PackageType::Controller),
        ApiKind::Layer => None,
    }
}

/// `id` can also have the type in front, as every other tool gives and takes it.
fn package_id(package_type: PackageType, title: &str, id: Option<&str>) -> Result<QualifiedId> {
    let Some(id) = id else {
        let made = PackageId::from_name("local.user", title).map_err(|_| anyhow!("no id can be made from the title {title:?}, so give an `id`, such as local.user.clock"))?;
        return Ok(QualifiedId::new(package_type, &made));
    };
    match QualifiedId::parse(id) {
        Ok(qualified) if qualified.package_type() == package_type => Ok(qualified),
        _ => Ok(QualifiedId::new(package_type, &PackageId::parse(id)?)),
    }
}

/// As the New widget dialog starts.
fn starting_size() -> Sizing {
    Sizing::Range { size: Dims { w: 320, h: 160 }, min: Dims { w: 160, h: 80 }, max: Dims { w: 640, h: 240 } }
}

fn plain(error: LibraryError) -> anyhow::Error {
    match error {
        LibraryError::InvalidTitle { reason } | LibraryError::InvalidId { reason } => anyhow!(reason),
        other => anyhow!("{other:?}"),
    }
}
