//! Layers, key sets and controllers.

use std::path::PathBuf;

use crate::controllers;
use crate::key_layers;
use crate::library::{self, LibraryError, SourceEdit};
use crate::options;
use crate::resources;
use crate::revision::Saved;
use super::in_library;

/// Where the declarations pass packs key sets to run them.
pub(crate) fn key_set_scratch() -> PathBuf {
    std::env::temp_dir().join(format!("glassdeck-key-sets-{}", std::process::id()))
}

#[tauri::command]
#[specta::specta]
pub async fn list_layers() -> Result<key_layers::LayerList, LibraryError> {
    in_library(key_layers::list_layers).await
}

/// Saves a new layer. Returns its id.
#[tauri::command]
#[specta::specta]
pub async fn create_layer(layer: key_layers::Layer) -> Result<String, LibraryError> {
    in_library(move |root| key_layers::create_layer(root, layer)).await
}

/// Saves over a layer while its content hash is still `opened`, or puts it back when `opened` is null
/// because it was deleted. Returns its new content hash.
#[tauri::command]
#[specta::specta]
pub async fn save_layer(id: String, opened: Option<String>, layer: key_layers::Layer) -> Result<String, LibraryError> {
    in_library(move |root| key_layers::save_layer(root, &id, opened.as_deref(), layer)).await
}

#[tauri::command]
#[specta::specta]
pub async fn delete_layer(id: String) -> Result<(), LibraryError> {
    in_library(move |root| key_layers::delete_layer(root, &id)).await
}

#[tauri::command]
#[specta::specta]
pub async fn list_key_sets() -> Result<key_layers::KeySetList, LibraryError> {
    in_library(|root| key_layers::list_key_sets(root, &key_set_scratch())).await
}

#[tauri::command]
#[specta::specta]
pub async fn read_key_set(id: String) -> Result<key_layers::KeySetSource, LibraryError> {
    let id = library::parse_id(&id)?;
    in_library(move |root| {
        resources::forget_deleted(&library::deleted_folder(root, &id))?;
        key_layers::read_key_set(root, &id, &key_set_scratch())
    })
    .await
}

#[tauri::command]
#[specta::specta]
pub async fn save_key_set(id: String, opened: String, edit: SourceEdit, designed: Vec<key_layers::DesignedKeyEdit>) -> Result<Saved<key_layers::KeySetSummary>, LibraryError> {
    let id = library::parse_id(&id)?;
    in_library(move |root| key_layers::save_key_set(root, &id, &opened, edit, designed, &key_set_scratch())).await
}

#[tauri::command]
#[specta::specta]
pub async fn draw_pressed_key(id: String, key: String, w: u32, h: u32) -> Result<String, LibraryError> {
    let id = library::parse_id(&id)?;
    in_library(move |root| key_layers::draw_pressed_key(root, &id, &key, (w, h), &key_set_scratch())).await
}

/// A key as a layer places it, drawn with its own options and the layer's for its set.
#[tauri::command]
#[specta::specta]
pub async fn draw_placed_key(
    id: String,
    key: String,
    options: serde_json::Map<String, serde_json::Value>,
    set_options: serde_json::Map<String, serde_json::Value>,
    w: u32,
    h: u32,
) -> Result<String, LibraryError> {
    let id = library::parse_id(&id)?;
    in_library(move |root| key_layers::draw_placed_key(root, &id, &key, options, set_options, (w, h), &key_set_scratch())).await
}

/// Every key of a saved key set as it draws itself, for the libraries and the layer editor.
#[tauri::command]
#[specta::specta]
pub async fn draw_set_keys(id: String, w: u32, h: u32) -> Result<Vec<key_layers::DrawnKey>, LibraryError> {
    let id = library::parse_id(&id)?;
    in_library(move |root| key_layers::draw_set_keys(root, &id, (w, h), &key_set_scratch())).await
}

/// A key set's options in a layer: the set's own, and `key`'s when one is picked.
#[tauri::command]
#[specta::specta]
pub async fn key_set_options(
    id: String,
    set_values: serde_json::Map<String, serde_json::Value>,
    key: Option<String>,
    key_values: serde_json::Map<String, serde_json::Value>,
) -> Result<options::KeySetOptions, LibraryError> {
    let id = library::parse_id(&id)?;
    let folder = in_library(move |root| library::typed_folder(root, &id, glassdeck_package::PackageType::KeySet)).await?;
    let config = folder.join(glassdeck_package::CONFIG_SCRIPT);
    let source = if config.is_file() { std::fs::read_to_string(&config).map_err(library::io(format!("reading {}", config.display())))? } else { String::new() };
    // It runs the set's script, which mustn't be able to hold up the window
    tauri::async_runtime::spawn_blocking(move || options::key_set_options(&source, &set_values, key.as_deref(), &key_values))
        .await
        .map_err(|e| library::failed("reading a key set's options")(e.into()))
}

#[tauri::command]
#[specta::specta]
pub async fn create_key_set(key_set: key_layers::NewKeySet) -> Result<key_layers::KeySetSummary, LibraryError> {
    in_library(move |root| key_layers::create_key_set(root, key_set, &key_set_scratch())).await
}

/// A new controller, under the first free id.
#[tauri::command]
#[specta::specta]
pub async fn create_controller() -> Result<controllers::ControllerSummary, LibraryError> {
    in_library(controllers::create_controller).await
}

#[tauri::command]
#[specta::specta]
pub async fn read_controller(id: String) -> Result<controllers::ControllerSource, LibraryError> {
    let id = library::parse_id(&id)?;
    in_library(move |root| {
        resources::forget_deleted(&library::deleted_folder(root, &id))?;
        controllers::read_controller(root, &id)
    })
    .await
}

#[tauri::command]
#[specta::specta]
pub async fn save_controller(id: String, opened: String, edit: SourceEdit) -> Result<Saved<controllers::ControllerSummary>, LibraryError> {
    let id = library::parse_id(&id)?;
    in_library(move |root| controllers::save_controller(root, &id, &opened, edit)).await
}
