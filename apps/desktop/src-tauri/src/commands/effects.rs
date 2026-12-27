//! Key effects and their previews.

use glassdeck_package::Deck;
use tauri::{AppHandle, State};

use crate::effect_preview::{self, EffectPicture, EffectPreview, EffectSource, PreviewedEffect, StillError};
use crate::effects;
use crate::library::{self, LibraryError};
use crate::lsp;
use crate::native::native_libraries;
use crate::preview;
use crate::resources;
use crate::revision::Saved;
use crate::script_errors;
use super::{in_library, pick};

#[tauri::command]
#[specta::specta]
pub async fn list_effects() -> Result<effects::EffectList, LibraryError> {
    in_library(effects::list_effects).await
}

#[tauri::command]
#[specta::specta]
pub async fn create_effect(effect: effects::NewEffect) -> Result<effects::EffectSummary, LibraryError> {
    in_library(move |root| effects::create_effect(root, effect)).await
}

#[tauri::command]
#[specta::specta]
pub async fn read_effect(id: String) -> Result<effects::EffectSource, LibraryError> {
    let id = library::parse_id(&id)?;
    in_library(move |root| {
        effects::effect_folder(root, &id)?;
        resources::forget_deleted(&library::deleted_folder(root, &id))?;
        effects::read_effect(root, &id)
    })
    .await
}

#[tauri::command]
#[specta::specta]
pub async fn save_effect(id: String, opened: String, edit: effects::EffectEdit) -> Result<Saved<effects::EffectSummary>, LibraryError> {
    let id = library::parse_id(&id)?;
    in_library(move |root| effects::save_effect(root, &id, &opened, edit)).await
}

/// Checks the effect as saved: a shader effect's shader compiles, and the scripts type-check. Gives its
/// language servers the effect's types.
#[tauri::command]
#[specta::specta]
pub async fn check_effect(known: State<'_, lsp::PackageTypes>, id: String) -> Result<effects::EffectCheck, LibraryError> {
    let id = library::parse_id(&id)?;
    let checked = id.clone();
    let (check, types) = in_library(move |root| effects::check_effect(root, &checked, &native_libraries()?)).await?;
    if let Some(types) = types {
        known.set(id, types);
    }
    Ok(check)
}

/// A shader effect copied from the built-in ring.
#[tauri::command]
#[specta::specta]
pub async fn copy_ring() -> Result<effects::EffectSummary, LibraryError> {
    in_library(effects::copy_ring).await
}

#[tauri::command]
#[specta::specta]
pub async fn import_effect(app: AppHandle) -> Result<Option<effects::EffectSummary>, LibraryError> {
    let Some(deck) = pick(app, |dialog| dialog.add_filter("Glassdeck package", &[Deck::EXTENSION]).blocking_pick_file()).await? else {
        return Ok(None);
    };
    in_library(move |root| effects::import_effect(root, &deck).map(Some)).await
}

pub(crate) async fn effect_source(effect: PreviewedEffect) -> Result<EffectSource, LibraryError> {
    let (id, edit) = match effect {
        PreviewedEffect::BuiltIn => return Ok(EffectSource::BuiltIn),
        PreviewedEffect::Starting { program } => return Ok(EffectSource::Starting(program)),
        PreviewedEffect::Saved { id } => (id, None),
        PreviewedEffect::Edited { id, edit } => (id, Some(edit)),
    };
    let id = library::parse_id(&id)?;
    let folder = in_library(move |root| effects::effect_folder(root, &id)).await?;
    Ok(EffectSource::Folder { folder, edit })
}

/// Starts drawing a key effect as presses arrive; frames arrive as `EffectPreviewUpdate`s.
#[tauri::command]
#[specta::specta]
pub async fn preview_effect(preview: State<'_, EffectPreview>, run: preview::PreviewRun, effect: PreviewedEffect) -> Result<(), LibraryError> {
    let source = effect_source(effect).await?;
    preview.send(effect_preview::Command::Show { run, source });
    Ok(())
}

/// A key of the layout going down or up, by its index, for the previewed effect.
#[tauri::command]
#[specta::specta]
pub fn press_effect_key(preview: State<'_, EffectPreview>, key: u16, down: bool) {
    preview.send(effect_preview::Command::Key { key, down });
}

#[tauri::command]
#[specta::specta]
pub fn stop_effect_preview(preview: State<'_, EffectPreview>, run: preview::PreviewRun) {
    preview.send(effect_preview::Command::Stop(run));
}

/// A press of J, as a library card shows the effect. `None` if it draws nothing there then.
#[tauri::command]
#[specta::specta]
pub async fn effect_still(preview: State<'_, EffectPreview>, effect: PreviewedEffect) -> Result<Option<EffectPicture>, StillError> {
    let source = effect_source(effect).await.map_err(|error| StillError::Library { error })?;
    let (reply, answer) = std::sync::mpsc::sync_channel(1);
    preview.send(effect_preview::Command::Still { source, reply });
    let stopped = |reason: String| StillError::Failed { error: script_errors::located(&reason) };
    let drawn = tauri::async_runtime::spawn_blocking(move || answer.recv()).await.map_err(|e| stopped(e.to_string()))?;
    drawn.map_err(|_| stopped("the key effect preview has stopped".into()))?.map_err(|error| StillError::Failed { error })
}
