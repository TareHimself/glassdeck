//! Canvas, video and image backgrounds, and their previews.

use std::path::{Path, PathBuf};

use glassdeck_package::Deck;
use tauri::{AppHandle, State};

use crate::backgrounds::{self, BackgroundSummary, CanvasCheck, CanvasSource, NewBackground};
use crate::canvas_preview::{self, CanvasPreview};
use crate::images;
use crate::library::{self, LibraryError, SourceEdit, SourceFile};
use crate::lsp;
use crate::native::native_libraries;
use crate::preview;
use crate::revision::Saved;
use crate::stills;
use crate::videos::{self, Conversions, ConversionState, VideoBackground, VideoCut, VideoFacts};
use crate::texts;
use super::{allow_file, in_library, pick};

#[tauri::command]
#[specta::specta]
pub async fn import_background(app: AppHandle) -> Result<Option<backgrounds::BackgroundSummary>, LibraryError> {
    let Some(deck) = pick(app, |dialog| dialog.add_filter(texts::PACKAGE_FILES, &[Deck::EXTENSION]).blocking_pick_file()).await? else {
        return Ok(None);
    };
    in_library(move |root| backgrounds::import_background(root, &deck).map(Some)).await
}

#[tauri::command]
#[specta::specta]
pub async fn list_backgrounds() -> Result<backgrounds::BackgroundList, LibraryError> {
    in_library(backgrounds::list_backgrounds).await
}

#[tauri::command]
#[specta::specta]
pub async fn create_background(
    app: AppHandle,
    conversions: State<'_, Conversions>,
    stills: State<'_, stills::Stills>,
    background: NewBackground,
) -> Result<BackgroundSummary, LibraryError> {
    let (made, conversion) = in_library(move |root| backgrounds::create_background(root, background)).await?;
    match conversion {
        Some(conversion) => conversions.start(app, conversion),
        None => stills.request(made.id.clone()),
    }
    Ok(made)
}

/// Draws the canvas's still from `at` seconds in, now and whenever it's redrawn.
#[tauri::command]
#[specta::specta]
pub async fn set_preview_time(stills: State<'_, stills::Stills>, id: String, at: f32) -> Result<BackgroundSummary, LibraryError> {
    let id = library::parse_id(&id)?;
    let saved = in_library(move |root| backgrounds::set_preview_time(root, &id, at)).await?;
    stills.request(saved.id.clone());
    Ok(saved)
}

/// Draws the package's still again in the background; a `StillUpdate` says when it's done.
#[tauri::command]
#[specta::specta]
pub fn request_still(stills: State<'_, stills::Stills>, id: String) {
    stills.request(id);
}

/// The built-in gradient's still, once drawn; it has no library folder or summary to carry it.
#[tauri::command]
#[specta::specta]
pub async fn built_in_still() -> Result<Option<stills::Still>, LibraryError> {
    in_library(|root| Ok(stills::built_in(root))).await
}

#[tauri::command]
#[specta::specta]
pub fn canvas_template() -> Vec<SourceFile> {
    backgrounds::canvas_template()
}

/// Asks Media Foundation what a video file the user chose is, and allows it for playback in the app.
#[tauri::command]
#[specta::specta]
pub async fn video_facts(app: AppHandle, path: String) -> Result<VideoFacts, LibraryError> {
    let file = PathBuf::from(&path);
    let facts = in_library(move |_| videos::facts(&file)).await?;
    allow_file(&app, Path::new(&path))?;
    Ok(facts)
}

/// The frame at `seconds` of a video file, as a base64 JPEG.
#[tauri::command]
#[specta::specta]
pub async fn video_frame(path: String, seconds: f64) -> Result<String, LibraryError> {
    in_library(move |_| videos::source_frame(Path::new(&path), seconds)).await
}

/// A video background, with its converted file allowed for playback in the app.
#[tauri::command]
#[specta::specta]
pub async fn read_video(app: AppHandle, conversions: State<'_, Conversions>, id: String) -> Result<VideoBackground, LibraryError> {
    let id = library::parse_id(&id)?;
    let conversions = conversions.inner().clone();
    let video = in_library(move |root| videos::read_video(root, &id, &conversions)).await?;
    if let Some(converted) = &video.video {
        allow_file(&app, Path::new(&converted.path))?;
    }
    Ok(video)
}

/// Sets the preview image to the converted video's frame at `seconds`; the new image, as a base64 JPEG.
#[tauri::command]
#[specta::specta]
pub async fn set_video_preview(id: String, seconds: f64) -> Result<String, LibraryError> {
    let id = library::parse_id(&id)?;
    in_library(move |root| videos::set_preview(root, &id, seconds)).await
}

#[tauri::command]
#[specta::specta]
pub async fn read_image(id: String) -> Result<images::ImageBackground, LibraryError> {
    let id = library::parse_id(&id)?;
    in_library(move |root| images::read_image(root, &id)).await
}

/// Puts a new picture in place of the background's, cropped and scaled to the panel; its still is redrawn.
#[tauri::command]
#[specta::specta]
pub async fn replace_image(stills: State<'_, stills::Stills>, id: String, source: String) -> Result<images::ImageBackground, LibraryError> {
    let id = library::parse_id(&id)?;
    let replaced = in_library(move |root| images::replace(root, &id, Path::new(&source))).await?;
    stills.request(replaced.background.id.clone());
    Ok(replaced)
}

/// Converts a new file into the background, cut as given.
#[tauri::command]
#[specta::specta]
pub async fn replace_video(app: AppHandle, conversions: State<'_, Conversions>, id: String, source: String, cut: VideoCut) -> Result<(), LibraryError> {
    let qualified = library::parse_id(&id)?;
    let before = conversions.claim(&app, &id)?;
    let claimed = qualified;
    match in_library(move |root| videos::replace(root, &claimed, Path::new(&source), cut)).await {
        Ok(conversion) => {
            conversions.start(app, conversion);
            Ok(())
        }
        Err(e) => {
            conversions.set(&app, &id, before);
            Err(e)
        }
    }
}

/// Every video conversion running or failed since the app started, by qualified id.
#[tauri::command]
#[specta::specta]
pub fn video_conversions(conversions: State<'_, Conversions>) -> std::collections::HashMap<String, ConversionState> {
    conversions.all()
}

#[tauri::command]
#[specta::specta]
pub async fn read_canvas(id: String) -> Result<CanvasSource, LibraryError> {
    let id = library::parse_id(&id)?;
    in_library(move |root| backgrounds::read_canvas(root, &id)).await
}

#[tauri::command]
#[specta::specta]
pub async fn save_canvas(stills: State<'_, stills::Stills>, id: String, opened: String, edit: SourceEdit) -> Result<Saved<BackgroundSummary>, LibraryError> {
    let id = library::parse_id(&id)?;
    let saved = in_library(move |root| backgrounds::save_canvas(root, &id, &opened, edit)).await?;
    stills.saved(saved.summary.id.clone());
    Ok(saved)
}

/// Compiles the canvas as saved and type-checks its scripts.
#[tauri::command]
#[specta::specta]
pub async fn check_canvas(known: State<'_, lsp::PackageTypes>, id: String) -> Result<CanvasCheck, LibraryError> {
    let id = library::parse_id(&id)?;
    let checked = id.clone();
    let (check, types) = in_library(move |root| backgrounds::check_canvas(root, &checked, &native_libraries()?)).await?;
    if let Some(types) = types {
        known.set(id, types);
    }
    Ok(check)
}

/// Compiles a canvas's unsaved files and starts drawing them; frames arrive as `CanvasUpdate`s.
#[tauri::command]
#[specta::specta]
pub fn preview_canvas(
    preview: State<'_, CanvasPreview>,
    id: Option<String>,
    files: Vec<SourceFile>,
    values: serde_json::Map<String, serde_json::Value>,
    run: preview::PreviewRun,
) {
    preview.send(canvas_preview::Command::Show { run, package: id, files, values });
}

#[tauri::command]
#[specta::specta]
pub fn canvas_options(preview: State<'_, CanvasPreview>, values: serde_json::Map<String, serde_json::Value>) {
    preview.send(canvas_preview::Command::Options(values));
}

#[tauri::command]
#[specta::specta]
pub fn play_canvas(preview: State<'_, CanvasPreview>, playing: bool) {
    preview.send(canvas_preview::Command::Play(playing));
}

#[tauri::command]
#[specta::specta]
pub fn restart_canvas(preview: State<'_, CanvasPreview>) {
    preview.send(canvas_preview::Command::Restart);
}

/// A key of the layout going down or up, by its index, for the canvas being previewed.
#[tauri::command]
#[specta::specta]
pub fn press_canvas_key(preview: State<'_, CanvasPreview>, key: u16, down: bool) {
    preview.send(canvas_preview::Command::Key { key, down });
}

#[tauri::command]
#[specta::specta]
pub fn stop_canvas(preview: State<'_, CanvasPreview>) {
    preview.send(canvas_preview::Command::Stop);
}

/// Asks for a video file to make a background from. `None` when the dialog is cancelled.
#[tauri::command]
#[specta::specta]
pub async fn pick_video(app: AppHandle) -> Result<Option<String>, LibraryError> {
    let picked = pick(app, |dialog| dialog.add_filter(texts::VIDEO_FILES, &VIDEO_EXTENSIONS).blocking_pick_file()).await?;
    Ok(picked.map(|p| p.display().to_string()))
}

/// Asks for a picture to make an image background from. `None` when the dialog is cancelled.
#[tauri::command]
#[specta::specta]
pub async fn pick_image(app: AppHandle) -> Result<Option<String>, LibraryError> {
    let picked = pick(app, |dialog| dialog.add_filter(texts::PICTURE_FILES, &images::EXTENSIONS).blocking_pick_file()).await?;
    Ok(picked.map(|p| p.display().to_string()))
}

/// A canvas's live preview failed in the page, such as without WebGL. `id`: its package, if it is one.
#[tauri::command]
#[specta::specta]
pub fn canvas_preview_failed(id: Option<String>, why: String) {
    crate::script_log::preview_failed(canvas_preview::label(id.as_deref()), &anyhow::Error::msg(why));
}

/// A picked picture as it will fill the panel, as a base64 JPEG.
#[tauri::command]
#[specta::specta]
pub async fn preview_image(path: String) -> Result<String, LibraryError> {
    tauri::async_runtime::spawn_blocking(move || images::preview(Path::new(&path)))
        .await
        .map_err(library::internal("previewing a picture"))?
}

/// What Media Foundation reads on Windows without extra codecs.
pub(crate) const VIDEO_EXTENSIONS: [&str; 6] = ["mp4", "m4v", "mov", "mkv", "webm", "wmv"];
