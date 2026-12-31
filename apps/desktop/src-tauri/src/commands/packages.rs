//! Widgets, and what every package in the library can have done to it.

use std::path::Path;
use std::sync::Arc;

use glassdeck_package::{Deck, PackageType};
use glassdeck_platform::secrets::{Secret, SecretName};
use tauri::{AppHandle, Manager, State};

use crate::backgrounds;
use crate::canvas_preview::{self, CanvasPreview};
use crate::effects;
use crate::library::{self, Dims, LibraryError, NewWidget, SourceEdit, SourceFile, WidgetSource, WidgetSummary};
use crate::native::native_libraries;
use crate::options::{self, OptionsPanel};
use crate::preview::{self, Preview};
use crate::resources;
use crate::revision::Saved;
use crate::secrets::ChosenSecrets;
use crate::stills;
use crate::videos::Conversions;
use crate::widget_layer::{self, PlacedSource, WidgetLayer};
use super::{in_library, pick, reveal_in_explorer};

pub(crate) fn export(package: &library::PackageFolder, out: &Path, native: &Path) -> Result<Deck, LibraryError> {
    match package.id.package_type() {
        PackageType::Widget | PackageType::KeySet | PackageType::Controller | PackageType::Layer => library::export_widget(&package.path, out),
        PackageType::Effect => effects::export_effect(&package.path, out),
        PackageType::Background => backgrounds::export_background(package, out, native),
    }
}

#[tauri::command]
#[specta::specta]
pub async fn list_widgets() -> Result<library::WidgetList, LibraryError> {
    in_library(library::list_widgets).await
}

/// Runs every widget the theme places; their tiles arrive as `WidgetLayerUpdate`s.
#[tauri::command]
#[specta::specta]
pub async fn preview_widget_layer(layer: State<'_, WidgetLayer>, widgets: Vec<PlacedSource>, run: preview::PreviewRun) -> Result<(), LibraryError> {
    let widgets = in_library(move |root| {
        Ok(widgets.into_iter().map(|w| (library::parse_id(&w.package).and_then(|id| library::widget_folder(root, &id)).ok(), w)).collect::<Vec<_>>())
    })
    .await?;
    layer.send(widget_layer::Command::Show(run, widgets));
    Ok(())
}

#[tauri::command]
#[specta::specta]
pub fn stop_widget_layer(layer: State<'_, WidgetLayer>) {
    layer.send(widget_layer::Command::Stop);
}

#[tauri::command]
#[specta::specta]
pub async fn create_widget(stills: State<'_, stills::Stills>, widget: NewWidget) -> Result<WidgetSummary, LibraryError> {
    let made = in_library(move |root| library::create_widget(root, widget)).await?;
    stills.request(made.id.clone());
    Ok(made)
}

/// Copies a widget or background; the copy's qualified id.
#[tauri::command]
#[specta::specta]
pub async fn duplicate_package(id: String) -> Result<String, LibraryError> {
    let id = library::parse_id(&id)?;
    in_library(move |root| library::duplicate_package(root, &id).map(|copy| copy.to_string())).await
}

#[tauri::command]
#[specta::specta]
pub async fn rename_package(id: String, title: String) -> Result<(), LibraryError> {
    let id = library::parse_id(&id)?;
    in_library(move |root| library::rename_package(root, &id, &title)).await
}

#[tauri::command]
#[specta::specta]
pub async fn delete_package(secrets: State<'_, Arc<ChosenSecrets>>, id: String) -> Result<(), LibraryError> {
    let id = library::parse_id(&id)?;
    let deleted = id.clone();
    in_library(move |root| library::delete_package(root, &deleted)).await?;
    secrets.forget(id.as_str()).map_err(library::failed("forgetting a package's secrets"))
}

#[tauri::command]
#[specta::specta]
pub async fn reveal_package(id: String) -> Result<(), LibraryError> {
    let id = library::parse_id(&id)?;
    in_library(move |root| {
        let folder = library::package_folder(root, &id)?.path;
        reveal_in_explorer(&folder).map_err(|e| library::failed("showing a package in Explorer")(e.into()))
    })
    .await
}

#[tauri::command]
#[specta::specta]
pub async fn read_widget(id: String) -> Result<WidgetSource, LibraryError> {
    let id = library::parse_id(&id)?;
    in_library(move |root| {
        library::widget_folder(root, &id)?;
        resources::forget_deleted(&library::deleted_folder(root, &id))?;
        library::read_widget(root, &id)
    })
    .await
}

#[tauri::command]
#[specta::specta]
pub async fn save_widget(stills: State<'_, stills::Stills>, id: String, opened: String, edit: SourceEdit) -> Result<Saved<WidgetSummary>, LibraryError> {
    let id = library::parse_id(&id)?;
    let saved = in_library(move |root| library::save_widget(root, &id, &opened, edit)).await?;
    stills.saved(saved.summary.id.clone());
    Ok(saved)
}

#[tauri::command]
#[specta::specta]
pub async fn widget_options(app: AppHandle, id: String, source: String, values: serde_json::Map<String, serde_json::Value>) -> OptionsPanel {
    let secrets = Arc::clone(&app.state::<Arc<ChosenSecrets>>());
    let is_set = move |path: &str| secrets.is_set(&SecretName::new(&id, path)?);
    // It runs the package's script, which mustn't be able to hold up the window
    tauri::async_runtime::spawn_blocking(move || options::options_panel(&source, &values, &is_set))
        .await
        .unwrap_or_else(|e| OptionsPanel::Failed { reason: e.to_string() })
}

/// Holds a secret typed into the app until Apply stores it. Previews of its package use it from now on.
#[tauri::command]
#[specta::specta]
pub fn choose_secret(
    secrets: State<'_, Arc<ChosenSecrets>>,
    widget: State<'_, Preview>,
    layer: State<'_, WidgetLayer>,
    canvas: State<'_, CanvasPreview>,
    id: String,
    path: String,
    value: String,
) -> Result<(), LibraryError> {
    let refused = |e: anyhow::Error| LibraryError::InvalidSecret { reason: format!("{e:#}") };
    secrets.choose(SecretName::new(&id, &path).map_err(refused)?, Secret::new(value).map_err(refused)?);
    widget.send(preview::Command::SecretChosen(id.clone()));
    layer.send(widget_layer::Command::SecretChosen(id.clone()));
    canvas.send(canvas_preview::Command::SecretChosen(id));
    Ok(())
}

/// The packages with a secret that Apply hasn't stored yet.
#[tauri::command]
#[specta::specta]
pub fn waiting_secrets(secrets: State<'_, Arc<ChosenSecrets>>) -> Vec<String> {
    secrets.waiting_packages().into_iter().collect()
}

/// Starts the preview of a widget with the editor's unsaved scripts; frames arrive as `PreviewUpdate`s.
#[tauri::command]
#[specta::specta]
pub async fn preview_widget(
    preview: State<'_, Preview>,
    id: String,
    files: Vec<SourceFile>,
    size: Dims,
    values: serde_json::Map<String, serde_json::Value>,
    run: preview::PreviewRun,
) -> Result<(), LibraryError> {
    let id = library::parse_id(&id)?;
    let folder = in_library(move |root| library::widget_folder(root, &id)).await?;
    preview.send(preview::Command::Show { run, folder, files, size, values });
    Ok(())
}

#[tauri::command]
#[specta::specta]
pub fn preview_resize(preview: State<'_, Preview>, size: Dims) {
    preview.send(preview::Command::Resize(size));
}

#[tauri::command]
#[specta::specta]
pub fn preview_options(preview: State<'_, Preview>, values: serde_json::Map<String, serde_json::Value>) {
    preview.send(preview::Command::Options(values));
}

#[tauri::command]
#[specta::specta]
pub fn stop_preview(preview: State<'_, Preview>, run: preview::PreviewRun) {
    preview.send(preview::Command::Stop(run));
}

/// Asks where to save, then packs the widget, key effect or background there. `None` when the dialog is cancelled.
#[tauri::command]
#[specta::specta]
pub async fn export_package(app: AppHandle, conversions: State<'_, Conversions>, id: String) -> Result<Option<String>, LibraryError> {
    conversions.check_done(&id)?;
    let id = library::parse_id(&id)?;
    let package = in_library(move |root| library::package_folder(root, &id)).await?;
    let name = Deck::file_name(&package.id);
    let Some(out) = pick(app, move |dialog| dialog.add_filter("Glassdeck package", &[Deck::EXTENSION]).set_file_name(name).blocking_save_file()).await? else {
        return Ok(None);
    };
    in_library(move |_| {
        export(&package, &out, &native_libraries()?)?;
        Ok(Some(out.display().to_string()))
    })
    .await
}

/// Asks for a `.deck`, then unpacks it into the library. `None` when the dialog is cancelled.
#[tauri::command]
#[specta::specta]
pub async fn import_widget(app: AppHandle) -> Result<Option<WidgetSummary>, LibraryError> {
    let Some(deck) = pick(app, |dialog| dialog.add_filter("Glassdeck package", &[Deck::EXTENSION]).blocking_pick_file()).await? else {
        return Ok(None);
    };
    in_library(move |root| library::import_widget(root, &deck).map(Some)).await
}
