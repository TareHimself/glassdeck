//! Starts packages with what the app's New buttons write.

use std::path::Path;

use anyhow::{Result, anyhow, ensure};
use glassdeck_mcp::{ApiKind, Made};
use glassdeck_package::{PackageId, PackageType, QualifiedId};
use glassdeck_paths::DataFolder;

use super::{ProjectFolder, alone};
use crate::backgrounds::{NewBackground, NewContent, create_background};
use crate::check::Folders;
use crate::controllers::write_controller;
use crate::effects::{NewEffect, Program, create_effect};
use crate::key_layers::{Layer, NewKeySet, create_key_set, in_own_folder, write_layer};
use crate::library::{Dims, LibraryError, NewPackage, NewWidget, Sizing, create_widget};

/// Writes a starter into the project folder `folder`.
pub fn make(folder: &str, kind: ApiKind, title: &str, id: Option<&str>, folders: &Folders) -> Result<Made> {
    let project = ProjectFolder::parse_for_adding(folder, &DataFolder::around(&folders.library))?;
    let _alone = alone();
    in_own_folder(&folders.scratch, |made_in| {
        let id = write_starter(made_in, kind, title, id, &folders.scratch)?;
        ensure!(!folders.library.join(id.as_str()).exists(), "the library has {id} already, so nothing was written. Use `copy` to change that one, or give this another id");
        project.check_free(std::slice::from_ref(&id))?;
        let from = made_in.join(id.as_str());
        let files = project.add(&[(id.clone(), from)])?;
        Ok(Made { id: id.as_str().to_owned(), files })
    })
}

/// Writes one in `root`, which is laid out like a library.
pub fn write_starter(root: &Path, kind: ApiKind, title: &str, id: Option<&str>, scratch: &Path) -> Result<QualifiedId> {
    let package_type = package_type(kind);
    let package = package_id(package_type, title, id)?;
    let (title, id) = (title.to_owned(), package.id().to_string());
    match kind {
        ApiKind::Widget => create_widget(root, NewWidget { title, id, sizing: starting_size() }).map(drop),
        ApiKind::ScriptEffect => create_effect(root, NewEffect { title, id, program: Program::Script }).map(drop),
        ApiKind::ShaderEffect => create_effect(root, NewEffect { title, id, program: Program::Shader }).map(drop),
        ApiKind::Canvas => create_background(root, NewBackground { title, id, content: NewContent::Canvas }).map(drop),
        ApiKind::KeySet => create_key_set(root, NewKeySet { title, id }, scratch).map(drop),
        ApiKind::Controller => NewPackage::parse(package_type, &title, &id).and_then(|new| write_controller(root, &new)).map(drop),
        ApiKind::Layer => NewPackage::parse(package_type, &title, &id).and_then(|new| write_layer(root, &new, &Layer::starting(&title))).map(drop),
    }
    .map_err(plain)?;
    Ok(package)
}

fn package_type(kind: ApiKind) -> PackageType {
    match kind {
        ApiKind::Widget => PackageType::Widget,
        ApiKind::ScriptEffect | ApiKind::ShaderEffect => PackageType::Effect,
        ApiKind::Canvas => PackageType::Background,
        ApiKind::KeySet => PackageType::KeySet,
        ApiKind::Controller => PackageType::Controller,
        ApiKind::Layer => PackageType::Layer,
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
