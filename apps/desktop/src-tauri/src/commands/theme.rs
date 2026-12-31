//! What glassdeckd shows, and applying a theme to it.

use std::path::PathBuf;
use std::sync::Arc;

use glassdeck_api::{Status, Streams, Theme, ThemeApplied, ThemePush};
use serde::Serialize;
use specta::Type;
use tauri::{AppHandle, State};

use crate::boards::{Workshop, packages_of, runs_on};
use crate::copies::{LibraryCopies, LibraryCopy};
use crate::glassdeckd::{self, Glassdeckd, GlassdeckdError};
use crate::key_layers;
use crate::library::{self, LibraryError};
use crate::logged::logged;
use crate::native::native_libraries;
use crate::quit::{Busy, Task};
use crate::secrets::ChosenSecrets;
use crate::videos::Conversions;
use super::in_library;

#[tauri::command]
#[specta::specta]
pub async fn status(glassdeckd: State<'_, Glassdeckd>) -> Result<Status, GlassdeckdError> {
    glassdeckd.status().await
}

#[tauri::command]
#[specta::specta]
pub async fn theme(glassdeckd: State<'_, Glassdeckd>) -> Result<Theme, GlassdeckdError> {
    glassdeckd.theme().await
}

#[tauri::command]
#[specta::specta]
pub async fn streams(glassdeckd: State<'_, Glassdeckd>) -> Result<Streams, GlassdeckdError> {
    glassdeckd.streams().await
}

/// Starts a WebRTC session for the page to watch a stream live; see `Glassdeckd::watch_stream`.
#[tauri::command]
#[specta::specta]
pub async fn watch_stream(glassdeckd: State<'_, Glassdeckd>, name: String, offer: String) -> Result<glassdeckd::Watching, GlassdeckdError> {
    glassdeckd.watch_stream(&name, offer).await
}

#[tauri::command]
#[specta::specta]
pub async fn stop_watching(glassdeckd: State<'_, Glassdeckd>, stream: String, session: u32) -> Result<(), GlassdeckdError> {
    glassdeckd.stop_watching(&stream, session).await
}

/// What a stream's monitor shows now, as a base64 JPEG, for the keyboard preview of a chosen stream.
#[tauri::command]
#[specta::specta]
pub async fn stream_snapshot(glassdeckd: State<'_, Glassdeckd>, name: String) -> Result<String, GlassdeckdError> {
    use base64::Engine;
    Ok(base64::engine::general_purpose::STANDARD.encode(glassdeckd.stream_snapshot(&name).await?))
}

/// Why Apply didn't reach the keyboard.
#[derive(Clone, Debug, Serialize, Type)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum ApplyError {
    /// A package couldn't be packed from the library
    Library { error: LibraryError },
    /// A secret typed into the app couldn't be stored
    /// Secrets couldn't be kept in Windows' credential store; the log says why
    Secrets,
    Glassdeckd { error: GlassdeckdError },
}

/// Where Apply leaves each package for glassdeckd to read, overwritten on every Apply.
pub(crate) fn outbox() -> Result<PathBuf, LibraryError> {
    let folder = library::data()?.cache().join("outbox");
    std::fs::create_dir_all(&folder).map_err(library::io(format!("creating {}", folder.display())))?;
    Ok(folder)
}

/// What Apply did.
#[derive(Clone, Debug, Serialize, Type)]
pub struct Applied {
    pub theme: ThemeApplied,
}

/// Packs each package `theme` uses from the library, the built-in background aside, and makes its board,
/// unless the outbox has them from the same content and app; then makes it the active theme.
#[tauri::command]
#[specta::specta]
pub async fn apply_theme(
    app: AppHandle,
    glassdeckd: State<'_, Glassdeckd>,
    conversions: State<'_, Conversions>,
    copies: State<'_, LibraryCopies>,
    secrets: State<'_, Arc<ChosenSecrets>>,
    theme: Theme,
) -> Result<Applied, ApplyError> {
    let busy = Busy::start(&app, Task::Apply);
    let mut used = packages_of(&theme);
    for id in &used {
        conversions.check_done(id).map_err(|error| ApplyError::Library { error })?;
    }
    let stacked: Vec<String> = theme.stacks.base.iter().chain(&theme.stacks.fn_).map(|entry| entry.layer.0.clone()).collect();
    let layers = in_library(move |root| library::layer_files(root, &stacked)).await.map_err(|error| ApplyError::Library { error })?;
    used.extend(library::layer_key_sets(&layers).map_err(|error| ApplyError::Library { error })?);
    let copies = copies.inner().clone();
    let used: Vec<_> = used.into_iter().map(|id| (runs_on(&theme, &id), id)).collect();
    let packages = in_library(move |root| {
        let mut workshop = Workshop::open(root, outbox()?, native_libraries()?, copies)?;
        let built = used.into_iter().map(|(runs_on, id)| Ok((workshop.build(&id, runs_on)?, id)));
        let built = built.map(|built| built.map(|(package, id)| (id, package))).collect::<Result<_, LibraryError>>()?;
        workshop.save()?;
        Ok(built)
    })
    .await
    .map_err(|error| ApplyError::Library { error })?;
    secrets.store_chosen().map_err(|e| logged("keeping the chosen secrets", &e, ApplyError::Secrets))?;
    let theme = glassdeckd.put_theme(&ThemePush { theme, packages, layers }).await.map_err(|error| ApplyError::Glassdeckd { error })?;
    busy.completed();
    Ok(Applied { theme })
}

/// What the library has of each of `ids`.
#[tauri::command]
#[specta::specta]
pub async fn library_copies(copies: State<'_, LibraryCopies>, ids: Vec<String>) -> Result<std::collections::BTreeMap<String, LibraryCopy>, LibraryError> {
    let copies = copies.inner().clone();
    in_library(move |root| copies.find(root, ids)).await
}

/// A rectangle on the 1920x1080 panel, in panel pixels.
#[derive(Clone, Copy, Debug, Serialize, Type)]
pub struct PanelRect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

#[derive(Clone, Debug, Serialize, Type)]
pub struct PanelLayout {
    pub keys: Vec<PanelRect>,
    /// Each key's label from the keymap's base layer, in the same order as `keys`
    pub labels: Vec<String>,
    /// Each key's id in a layer file, or null for an Fn key
    pub slots: Vec<Option<&'static str>>,
    pub widget_area: PanelRect,
}

/// Where the keys and the widget area sit on the panel, for the canvas preview's overlays.
#[tauri::command]
#[specta::specta]
pub fn panel_layout() -> PanelLayout {
    let layout = glassdeck_layout::Layout::new(glassdeck_layout::Variant::Ansi);
    let keymap = glassdeck_layout::keymap::Keymap::default_for(glassdeck_layout::Variant::Ansi);
    let rect = |r: &glassdeck_layout::Rect| PanelRect { x: r.x, y: r.y, w: r.width, h: r.height };
    PanelLayout {
        keys: layout.keys.iter().map(rect).collect(),
        labels: (0..layout.keys.len()).map(|key| keymap.label(0, key)).collect(),
        slots: key_layers::placeable_ids(glassdeck_layout::Variant::Ansi),
        widget_area: rect(&layout.widget_area),
    }
}
