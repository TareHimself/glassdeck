//! A package's resource files.

use std::path::{Path, PathBuf};

use tauri::AppHandle;

use crate::library::{self, LibraryError};
use crate::resources;
use crate::sprites;
use super::{allow_file, in_dialog, in_library, path_of};

pub(crate) async fn in_resources<T: Send + 'static>(id: String, call: impl FnOnce(&Path) -> Result<T, LibraryError> + Send + 'static) -> Result<T, LibraryError> {
    let id = library::parse_id(&id)?;
    in_library(move |root| call(&library::resources_folder(root, &id)?)).await
}

/// As `in_resources`, for a call that changes the files, which waits for a save or an import that runs.
async fn change_resources<T: Send + 'static>(id: String, call: impl FnOnce(&Path) -> Result<T, LibraryError> + Send + 'static) -> Result<T, LibraryError> {
    in_resources(id, |folder| {
        let _editing = library::editing();
        call(folder)
    })
    .await
}

/// The widget's resources, each with its key in `script.resources`.
#[tauri::command]
#[specta::specta]
pub async fn list_resources(id: String) -> Result<resources::ResourceList, LibraryError> {
    in_resources(id, resources::list).await
}

/// A resource's text, such as an SVG's, which the gallery reads for its size.
#[tauri::command]
#[specta::specta]
pub async fn read_resource(id: String, half: resources::Half, path: String) -> Result<String, LibraryError> {
    let path = resources::resource_path(&path)?;
    in_resources(id, move |folder| resources::read_text(folder, half, &path)).await
}

/// Where a resource's file is, allowed for the webview to load as a picture.
#[tauri::command]
#[specta::specta]
pub async fn resource_file(app: AppHandle, id: String, half: resources::Half, path: String) -> Result<String, LibraryError> {
    let path = resources::resource_path(&path)?;
    let file = in_resources(id, move |folder| resources::file(folder, half, &path)).await?;
    allow_file(&app, &file)?;
    Ok(file.to_string_lossy().into_owned())
}

/// Copies files from disk into a folder of the half ("" for its top).
#[tauri::command]
#[specta::specta]
pub async fn add_resource_files(id: String, half: resources::Half, folder: String, sources: Vec<String>) -> Result<resources::ResourceList, LibraryError> {
    let folder = resources::folder_path(&folder)?;
    change_resources(id, move |widget| resources::add_files(widget, half, folder.as_ref(), &sources)).await
}

/// What the add-GIF dialog shows of the GIF at `source`, added to `folder`.
#[tauri::command]
#[specta::specta]
pub async fn gif_facts(app: AppHandle, id: String, half: resources::Half, folder: String, source: String) -> Result<sprites::GifFacts, LibraryError> {
    let folder = resources::folder_path(&folder)?;
    let file = PathBuf::from(&source);
    let facts = in_resources(id, move |widget| sprites::gif_facts(&resources::in_half(widget, half, folder.as_ref()), Path::new(&source))).await?;
    allow_file(&app, &file)?;
    Ok(facts)
}

/// Adds a GIF to `folder` as a sprite or as its first frame.
#[tauri::command]
#[specta::specta]
pub async fn add_gif(id: String, half: resources::Half, folder: String, source: String, how: sprites::GifAs) -> Result<resources::Renamed, LibraryError> {
    let folder = resources::folder_path(&folder)?;
    change_resources(id, move |widget| {
        let prefix = folder.as_ref().map_or(String::new(), |folder| format!("{}/", folder.as_str()));
        let path = sprites::add_gif(&resources::in_half(widget, half, folder.as_ref()), &prefix, Path::new(&source), how)?;
        Ok(resources::Renamed { path, list: resources::list(widget)? })
    })
    .await
}

/// Sets each frame's delay, in ms, of the sprite at `path`.
#[tauri::command]
#[specta::specta]
pub async fn set_sprite_timing(id: String, half: resources::Half, path: String, delays: Vec<u32>) -> Result<resources::ResourceList, LibraryError> {
    let path = resources::resource_path(&path)?;
    change_resources(id, move |widget| {
        sprites::set_timing(&resources::half_folder(widget, half), path.as_str(), &delays)?;
        resources::list(widget)
    })
    .await
}

/// Makes the PNG at `path` a sprite, cut as `cutting` says.
#[tauri::command]
#[specta::specta]
pub async fn use_as_sprite(id: String, half: resources::Half, path: String, cutting: sprites::Cutting) -> Result<resources::Renamed, LibraryError> {
    let path = resources::resource_path(&path)?;
    change_resources(id, move |widget| {
        let path = sprites::use_as_sprite(&resources::half_folder(widget, half), path.as_str(), cutting)?;
        Ok(resources::Renamed { path, list: resources::list(widget)? })
    })
    .await
}

/// Asks for files to add as resources; empty when the dialog is cancelled.
#[tauri::command]
#[specta::specta]
pub async fn pick_resource_files(app: AppHandle) -> Result<Vec<String>, LibraryError> {
    let picked = in_dialog(app, |dialog| dialog.blocking_pick_files()).await?.unwrap_or_default();
    Ok(picked.into_iter().map(|p| path_of(p).map(|p| p.display().to_string())).collect::<Result<_, _>>()?)
}

/// A new folder named `name`, made plain, in `parent` ("" for the half's top).
#[tauri::command]
#[specta::specta]
pub async fn make_resource_folder(id: String, half: resources::Half, parent: String, name: String) -> Result<resources::ResourceList, LibraryError> {
    let path = resources::resource_path(&joined(&parent, &resources::plain_name(&name)?))?;
    change_resources(id, move |folder| resources::make_folder(folder, half, &path)).await
}

/// Gives a file or folder a new name, made plain, in the same folder.
#[tauri::command]
#[specta::specta]
pub async fn rename_resource(id: String, half: resources::Half, path: String, name: String) -> Result<resources::Renamed, LibraryError> {
    let from = resources::resource_path(&path)?;
    let parent = path.rsplit_once('/').map_or("", |(parent, _)| parent);
    let plain = resources::plain_name(&name)?;
    let plain = if sprites::is_sheet(&path) && !sprites::is_sheet(&plain) { format!("{plain}.sprite.json") } else { plain };
    let to = resources::resource_path(&joined(parent, &plain))?;
    change_resources(id, move |folder| {
        let list = resources::move_to(folder, half, &from, half, &to)?;
        Ok(resources::Renamed { path: to.as_str().to_owned(), list })
    })
    .await
}

/// Moves a file or folder to `to`, in its half or the other one.
#[tauri::command]
#[specta::specta]
pub async fn move_resource(id: String, from_half: resources::Half, from: String, to_half: resources::Half, to: String) -> Result<resources::ResourceList, LibraryError> {
    let (from, to) = (resources::resource_path(&from)?, resources::resource_path(&to)?);
    change_resources(id, move |folder| resources::move_to(folder, from_half, &from, to_half, &to)).await
}

#[tauri::command]
#[specta::specta]
pub async fn delete_resource(id: String, half: resources::Half, path: String) -> Result<resources::DeletedResource, LibraryError> {
    let (id, path) = (library::parse_id(&id)?, resources::resource_path(&path)?);
    in_library(move |root| {
        let _editing = library::editing();
        resources::delete(&library::resources_folder(root, &id)?, &library::deleted_folder(root, &id), half, &path)
    })
    .await
}

#[tauri::command]
#[specta::specta]
pub async fn restore_resource(id: String, token: String) -> Result<resources::ResourceList, LibraryError> {
    let id = library::parse_id(&id)?;
    in_library(move |root| {
        let _editing = library::editing();
        resources::restore(&library::resources_folder(root, &id)?, &library::deleted_folder(root, &id), &token)
    })
    .await
}

pub(crate) fn joined(parent: &str, name: &str) -> String {
    if parent.is_empty() { name.to_owned() } else { format!("{parent}/{name}") }
}
