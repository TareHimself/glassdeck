#![windows_subsystem = "windows"]

mod awake;
mod backgrounds;
mod canvas_preview;
mod controllers;
mod copies;
mod effect_preview;
mod effects;
mod format;
mod videos;
mod glassdeckd;
mod images;
mod key_actuations;
mod key_layers;
mod keyboard;
mod keyboard_update;
mod library;
mod logged;
mod lsp;
mod options;
mod outbox;
mod preview;
mod quit;
mod resources;
mod script_errors;
mod secrets;
mod settings;
mod sprites;
mod stills;
mod tray;
mod trial;
mod widget_layer;

use backgrounds::{BackgroundSummary, CanvasCheck, CanvasSource, NewBackground};
use canvas_preview::{CanvasPreview, CanvasUpdate};
use copies::{LibraryCopies, LibraryCopy};
use widget_layer::{PlacedSource, WidgetLayer, WidgetLayerUpdate};
use videos::{ConversionState, Conversions, VideoBackground, VideoCut, VideoFacts, VideoUpdate};
use glassdeck_api::{PushedPackage, Status, Streams, Theme, ThemeApplied, ThemePush};
use glassdeck_paths::DataFolder;
use glassdeck_platform::secrets::{Secret, SecretName};
use glassdeck_slang::compile::{AstcPictures, Compilers, build_board};
use glassdeck_slang::types::HalfTypes;
use glassdeck_package::{Board, Deck, PackageType};
use glassdeckd::{Glassdeckd, GlassdeckdError, GlassdeckdUpdate};
use anyhow::Context as _;
use logged::logged;
use library::{Dims, LibraryError, NewWidget, SourceFile, SourceEdit, WidgetSource, WidgetSummary};
use options::OptionsPanel;
use outbox::{Inputs, Outbox};
use effect_preview::{EffectPicture, EffectPreview, EffectPreviewUpdate, EffectSource, PreviewedEffect, StillError};
use preview::{Preview, PreviewUpdate};
use quit::{Busy, Quit, QuitState, Task};
use secrets::ChosenSecrets;
use serde::Serialize;
use settings::{AppSettings, OnClose, Settings, SettingsError};
use specta::Type;
#[cfg(any(debug_assertions, test))]
use specta_typescript::Typescript;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use tauri::{AppHandle, Manager, State};
use tauri_plugin_dialog::{DialogExt, FileDialogBuilder, FilePath};
use windows::Win32::UI::WindowsAndMessaging::{MB_ICONERROR, MB_OK, MessageBoxW};
use windows::core::{HSTRING, w};
use tauri_specta::{Builder, ErrorHandlingMode, Event as _, collect_commands, collect_events};

#[cfg(any(debug_assertions, test))]
const BINDINGS: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../src/bindings.ts");

#[tauri::command]
#[specta::specta]
fn settings(settings: State<'_, Settings>) -> Result<AppSettings, SettingsError> {
    settings.get()
}

#[tauri::command]
#[specta::specta]
fn save_settings(settings: State<'_, Settings>, changed: AppSettings) -> Result<(), SettingsError> {
    settings.save(changed)
}

/// What to show about quitting. Changes arrive as `QuitState`s.
#[tauri::command]
#[specta::specta]
fn quit_state(quit: State<'_, Quit>) -> QuitState {
    quit.state()
}

#[tauri::command]
#[specta::specta]
fn quit_app(app: AppHandle) {
    quit::ask(&app);
}

#[tauri::command]
#[specta::specta]
fn keep_open(app: AppHandle) {
    quit::keep_open(&app);
}

#[tauri::command]
#[specta::specta]
async fn status(glassdeckd: State<'_, Glassdeckd>) -> Result<Status, GlassdeckdError> {
    glassdeckd.status().await
}

/// The keyboard as both its chips and glassdeckd see it.
#[tauri::command]
#[specta::specta]
async fn keyboard(glassdeckd: State<'_, Glassdeckd>, running: State<'_, keyboard::Running>) -> Result<keyboard::Keyboard, keyboard::KeyboardError> {
    let (status, running) = (glassdeckd.status().await.ok(), running.inner().clone());
    in_keyboard("looking at the keyboard", move || keyboard::look(&running, status.as_ref())).await
}

/// Updates Glassdeck on the keyboard if `change` is still what's offered; progress arrives as
/// `UpdateProgress`es.
#[tauri::command]
#[specta::specta]
async fn update_glassdeck(
    app: AppHandle,
    glassdeckd: State<'_, Glassdeckd>,
    running: State<'_, keyboard::Running>,
    change: keyboard_update::UpdateChange,
) -> Result<(), keyboard::KeyboardError> {
    let busy = Busy::start(&app, Task::KeyboardUpdate);
    let (versions, running) = (glassdeckd.status().await.ok().map(|status| status.versions), running.inner().clone());
    in_keyboard("starting the update", move || keyboard_update::start(app, running, change, versions, busy)).await
}

/// Carries on confirming the last update; progress arrives as `UpdateProgress`es.
#[tauri::command]
#[specta::specta]
async fn check_update_again(app: AppHandle, running: State<'_, keyboard::Running>) -> Result<(), keyboard::KeyboardError> {
    let busy = Busy::start(&app, Task::KeyboardUpdate);
    let running = running.inner().clone();
    in_keyboard("checking the update", move || keyboard_update::check_again(app, running, busy)).await
}

/// Installs the last update again, when the keyboard still runs another build; progress arrives as
/// `UpdateProgress`es.
#[tauri::command]
#[specta::specta]
async fn send_update_again(app: AppHandle, running: State<'_, keyboard::Running>) -> Result<(), keyboard::KeyboardError> {
    let busy = Busy::start(&app, Task::KeyboardUpdate);
    let running = running.inner().clone();
    in_keyboard("sending the update again", move || keyboard_update::send_again(app, running, busy)).await
}

#[tauri::command]
#[specta::specta]
fn default_backups_folder() -> Result<String, keyboard::KeyboardError> {
    keyboard::default_backups().map(|p| p.display().to_string())
}

/// Asks for a folder to keep keyboard backups in. `None` when the dialog is cancelled.
#[tauri::command]
#[specta::specta]
async fn pick_backups_folder(app: AppHandle) -> Result<Option<String>, keyboard::KeyboardError> {
    let picked = pick(app, |dialog| dialog.blocking_pick_folder()).await?;
    Ok(picked.map(|p| p.display().to_string()))
}

#[tauri::command]
#[specta::specta]
async fn keyboard_backups(listed: State<'_, keyboard::ListedBackups>, folder: String) -> Result<Vec<keyboard::BackupSummary>, keyboard::KeyboardError> {
    let backups = in_keyboard("listing the backups", move || keyboard::list(Path::new(&folder))).await?;
    listed.replace(&backups);
    Ok(backups)
}

/// Starts backing up the keyboard into `folder`; progress arrives as `SetupUpdate`s.
#[tauri::command]
#[specta::specta]
async fn back_up_keyboard(
    app: AppHandle,
    running: State<'_, keyboard::Running>,
    updates: State<'_, keyboard::BackupUpdates>,
    folder: String,
) -> Result<(), keyboard::KeyboardError> {
    let busy = Busy::start(&app, Task::Backup);
    let (running, updates) = (running.inner().clone(), updates.inner().clone());
    in_keyboard("starting the backup", move || keyboard::start_backup(app, running, updates, PathBuf::from(folder), busy)).await
}

/// The last backup run's updates so far, for a window that missed some: replayed, they give where it is.
#[tauri::command]
#[specta::specta]
fn backup_updates(updates: State<'_, keyboard::BackupUpdates>) -> Vec<keyboard::SetupUpdate> {
    updates.so_far()
}

#[tauri::command]
#[specta::specta]
fn install_glassdeck() -> Result<(), keyboard::KeyboardError> {
    Err(keyboard::KeyboardError::InstallNotReady)
}

/// Checks the backup a restore would use in full; restoring itself isn't built yet.
#[tauri::command]
#[specta::specta]
async fn restore_flux_software(backup: String) -> Result<(), keyboard::KeyboardError> {
    in_keyboard("checking the backup", move || keyboard::check_for_restore(Path::new(&backup))).await?;
    Err(keyboard::KeyboardError::RestoreNotReady)
}

/// Restarts the key scanner from its boot ROM, and waits for its firmware to answer.
#[tauri::command]
#[specta::specta]
async fn restart_key_scanner(running: State<'_, keyboard::Running>) -> Result<(), keyboard::KeyboardError> {
    let running = running.inner().clone();
    in_keyboard("restarting the key scanner", move || keyboard::restart_scanner(&running)).await
}

/// Each key's travel, read from the key scanner's RAM.
#[tauri::command]
#[specta::specta]
async fn key_travel(running: State<'_, keyboard::Running>) -> Result<keyboard::TravelRead, keyboard::KeyboardError> {
    let running = running.inner().clone();
    in_keyboard("reading key travel", move || keyboard::key_travel(&running)).await
}

/// Moves a key's actuation point, in the key scanner's RAM, or back to the keymap's with `None`.
#[tauri::command]
#[specta::specta]
async fn set_key_actuation(app: AppHandle, key: u8, to: Option<u16>) -> Result<(), keyboard::KeyboardError> {
    in_keyboard("moving the actuation point", move || {
        keyboard::set_key_actuation(&app.state::<keyboard::Running>(), &app.state::<key_actuations::KeyActuations>(), key, to)
    })
    .await
}

/// Asks for a backup made elsewhere: a zip, or with `folder`, a backup folder. `None` when the
/// dialog is cancelled.
#[tauri::command]
#[specta::specta]
async fn pick_backup(app: AppHandle, folder: bool) -> Result<Option<String>, keyboard::KeyboardError> {
    let picked = pick(app, move |dialog| if folder { dialog.blocking_pick_folder() } else { dialog.add_filter("Backup", &["zip"]).blocking_pick_file() }).await?;
    Ok(picked.map(|p| p.display().to_string()))
}

/// Checks a backup made elsewhere and adds it to `folder`. `serial` is the plugged-in keyboard's,
/// if one is: a backup of another keyboard is refused then.
#[tauri::command]
#[specta::specta]
async fn import_backup(
    listed: State<'_, keyboard::ListedBackups>,
    folder: String,
    picked: String,
    serial: Option<String>,
) -> Result<keyboard::BackupSummary, keyboard::KeyboardError> {
    let imported = in_keyboard("importing the backup", move || keyboard::import(Path::new(&folder), Path::new(&picked), serial.as_deref())).await?;
    listed.add(&imported);
    Ok(imported)
}

/// Saves a copy of a backup where the user picks. `None` when the dialog is cancelled.
#[tauri::command]
#[specta::specta]
async fn export_backup(app: AppHandle, file: String) -> Result<Option<String>, keyboard::KeyboardError> {
    let source = PathBuf::from(&file);
    let name = source.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let Some(target) = pick(app, move |dialog| dialog.set_file_name(&name).add_filter("Backup", &["zip"]).blocking_save_file()).await? else {
        return Ok(None);
    };
    in_keyboard("exporting the backup", move || {
        std::fs::copy(&source, &target).with_context(|| format!("copying {} to {}", source.display(), target.display())).map_err(keyboard::failed("exporting the backup"))?;
        Ok(Some(target.display().to_string()))
    })
    .await
}

/// Shows the app's log selected in Explorer.
#[tauri::command]
#[specta::specta]
fn reveal_app_log() -> Result<(), logged::AppLogError> {
    let data = DataFolder::find().map_err(|e| logged("finding the app's folder", &e.into(), logged::AppLogError::Failed))?;
    let file = logged::app_log(&data.logs())?;
    reveal_in_explorer(&file).map_err(|e| logged("showing the app log in Explorer", &e.into(), logged::AppLogError::Failed))
}

/// Downloads Glassdeck's logs from the keyboard into a zip the user picks. `None` when the dialog is cancelled.
#[tauri::command]
#[specta::specta]
async fn save_keyboard_logs(app: AppHandle, running: State<'_, keyboard::Running>) -> Result<Option<String>, keyboard::KeyboardError> {
    let name = format!("glassdeck-keyboard-logs-{}.zip", chrono::Local::now().format("%Y-%m-%d-%H%M"));
    let Some(target) = pick(app, move |dialog| dialog.set_file_name(&name).add_filter("Zip", &["zip"]).blocking_save_file()).await? else {
        return Ok(None);
    };
    let running = running.inner().clone();
    in_keyboard("saving the keyboard's logs", move || {
        keyboard::save_logs(&running, &target)?;
        Ok(Some(target.display().to_string()))
    })
    .await
}

const KEEP_KEY_ACTUATIONS_EVERY: std::time::Duration = std::time::Duration::from_secs(3);

/// Sends moved actuation points the key scanner lost, for as long as the app runs.
fn keep_key_actuations(app: AppHandle) {
    std::thread::spawn(move || {
        loop {
            std::thread::sleep(KEEP_KEY_ACTUATIONS_EVERY);
            // What fails is logged where it happens, and the next round tries again
            let _ = keyboard::keep_key_actuations(&app.state::<keyboard::Running>(), &app.state::<key_actuations::KeyActuations>());
        }
    });
}

/// Runs a keyboard call off the async runtime; `doing` names it if the call can't finish.
async fn in_keyboard<T: Send + 'static>(doing: &str, call: impl FnOnce() -> Result<T, keyboard::KeyboardError> + Send + 'static) -> Result<T, keyboard::KeyboardError> {
    tauri::async_runtime::spawn_blocking(call)
        .await
        .map_err(|e| logged(doing, &e.into(), keyboard::KeyboardError::Failed))?
}

/// Shows the backup's zip selected in Explorer.
#[tauri::command]
#[specta::specta]
fn reveal_backup(listed: State<'_, keyboard::ListedBackups>, file: String) -> Result<(), keyboard::KeyboardError> {
    let backup = listed.find(&file)?;
    reveal_in_explorer(&backup).map_err(|e| logged("showing the backup in Explorer", &e.into(), keyboard::KeyboardError::Failed))
}

/// Explorer's argument to select `path`. A `"` would end the quoted path and start another argument; no Windows path has one.
fn select_argument(path: &Path) -> std::io::Result<String> {
    let path = path.display().to_string();
    if path.contains('"') {
        return Err(std::io::Error::new(std::io::ErrorKind::InvalidInput, format!("{path:?} has a quote, so it isn't a path")));
    }
    Ok(format!("/select,\"{path}\""))
}

/// Opens Explorer with `path` selected. Explorer only reads `/select,"path"`, which `Command::arg` can't write: it
/// quotes the whole argument once the path has a space.
#[cfg(windows)]
fn reveal_in_explorer(path: &Path) -> std::io::Result<()> {
    use std::os::windows::process::CommandExt;
    std::process::Command::new("explorer").raw_arg(select_argument(path)?).spawn().map(|_| ())
}

#[cfg(not(windows))]
fn reveal_in_explorer(_path: &Path) -> std::io::Result<()> {
    Err(std::io::Error::new(std::io::ErrorKind::Unsupported, "Explorer is only on Windows"))
}

#[tauri::command]
#[specta::specta]
async fn theme(glassdeckd: State<'_, Glassdeckd>) -> Result<Theme, GlassdeckdError> {
    glassdeckd.theme().await
}

#[tauri::command]
#[specta::specta]
async fn streams(glassdeckd: State<'_, Glassdeckd>) -> Result<Streams, GlassdeckdError> {
    glassdeckd.streams().await
}

/// Starts a WebRTC session for the page to watch a stream live; see `Glassdeckd::watch_stream`.
#[tauri::command]
#[specta::specta]
async fn watch_stream(glassdeckd: State<'_, Glassdeckd>, name: String, offer: String) -> Result<glassdeckd::Watching, GlassdeckdError> {
    glassdeckd.watch_stream(&name, offer).await
}

#[tauri::command]
#[specta::specta]
async fn stop_watching(glassdeckd: State<'_, Glassdeckd>, stream: String, session: u32) -> Result<(), GlassdeckdError> {
    glassdeckd.stop_watching(&stream, session).await
}

/// What a stream's monitor shows now, as a base64 JPEG, for the keyboard preview of a chosen stream.
#[tauri::command]
#[specta::specta]
async fn stream_snapshot(glassdeckd: State<'_, Glassdeckd>, name: String) -> Result<String, GlassdeckdError> {
    use base64::Engine;
    Ok(base64::engine::general_purpose::STANDARD.encode(glassdeckd.stream_snapshot(&name).await?))
}

/// Why Apply didn't reach the keyboard.
#[derive(Clone, Debug, Serialize, Type)]
#[serde(tag = "kind", rename_all = "snake_case")]
enum ApplyError {
    /// A package couldn't be packed from the library
    Library { error: LibraryError },
    /// A secret typed into the app couldn't be stored
    /// Secrets couldn't be kept in Windows' credential store; the log says why
    Secrets,
    Glassdeckd { error: GlassdeckdError },
}

/// Where Apply leaves each package for glassdeckd to read, overwritten on every Apply.
fn outbox() -> Result<PathBuf, LibraryError> {
    let folder = library::data()?.cache().join("outbox");
    std::fs::create_dir_all(&folder).map_err(library::io(format!("creating {}", folder.display())))?;
    Ok(folder)
}

/// What Apply did.
#[derive(Clone, Debug, Serialize, Type)]
struct Applied {
    theme: ThemeApplied,
}

/// Packs each package `theme` uses from the library, the built-in background aside, and makes its board,
/// unless the outbox has them from the same content and app; then makes it the active theme.
#[tauri::command]
#[specta::specta]
async fn apply_theme(
    app: AppHandle,
    glassdeckd: State<'_, Glassdeckd>,
    conversions: State<'_, Conversions>,
    copies: State<'_, LibraryCopies>,
    secrets: State<'_, Arc<ChosenSecrets>>,
    theme: Theme,
) -> Result<Applied, ApplyError> {
    let busy = Busy::start(&app, Task::Apply);
    let background = theme.background.package.clone();
    let background_runs_on = match theme.background.runs_on {
        glassdeck_api::RunsOn::Keyboard => glassdeck_proto::RunsOn::Keyboard,
        glassdeck_api::RunsOn::Host => glassdeck_proto::RunsOn::Host,
    };
    let effect = theme.effect.as_ref().map(|effect| effect.package.clone()).filter(|id| id != glassdeck_proto::BUILT_IN_EFFECT);
    let mut used = std::iter::once(theme.background.package.clone())
        .filter(|id| id != glassdeck_proto::BUILT_IN_BACKGROUND)
        .chain(theme.widgets.iter().map(|w| w.package.clone()))
        .chain(effect)
        .chain(theme.stacks.controller.clone())
        .collect::<std::collections::BTreeSet<String>>();
    for id in &used {
        conversions.check_done(id).map_err(|error| ApplyError::Library { error })?;
    }
    let stacked: Vec<String> = theme.stacks.base.iter().chain(&theme.stacks.fn_).map(|entry| entry.layer.0.clone()).collect();
    let layers = in_library(move |root| library::layer_files(root, &stacked)).await.map_err(|error| ApplyError::Library { error })?;
    used.extend(library::layer_key_sets(layers.values()).map_err(|error| ApplyError::Library { error })?);
    let copies = copies.inner().clone();
    let packages = in_library(move |root| {
        let failed = |e: anyhow::Error| library::failed("applying the theme")(e);
        let native = native_libraries()?;
        let mut outbox = Outbox::open(outbox()?).map_err(failed)?;
        let builder = outbox::builder(&native).map_err(failed)?;
        let mut pictures = None;
        let mut paths = std::collections::BTreeMap::new();
        for id in used {
            let package = library::package_folder(root, &library::parse_id(&id)?)?;
            backgrounds::save_converted_details(&package.path)?;
            let deck = outbox.folder().join(Deck::file_name(&package.id));
            let board = outbox.folder().join(Board::file_name(&package.id));
            let inputs = Inputs { content_hash: copies.hash(&id, &package.path).map_err(failed)?, builder: builder.clone() };
            let runs_on = if id == background { background_runs_on } else { glassdeck_proto::RunsOn::Keyboard };
            // A board built for the host may lack what the keyboard needs to draw it.
            let current = outbox.is_current(&id, &inputs, &deck, &board).map_err(failed)?
                && !(runs_on == glassdeck_proto::RunsOn::Keyboard && id == background && Board::open(&board).map_err(failed)?.host_only());
            if !current {
                let pictures = match &mut pictures {
                    Some(loaded) => loaded,
                    None => pictures.insert(AstcPictures::load(&native).map_err(library::failed("loading the picture encoder"))?),
                };
                let packed = export(&package, &deck, &native)?;
                // Most of these are in the package's own shaders, which the user has to see to fix.
                build_board(&packed, &board, || Compilers::load(&native), pictures, runs_on).map_err(|e| LibraryError::NotBuilt { reason: format!("{e:#}") })?;
                outbox.record(&id, inputs, &deck, &board).map_err(failed)?;
            }
            paths.insert(id, PushedPackage { deck: deck.display().to_string(), board: board.display().to_string() });
        }
        outbox.save().map_err(failed)?;
        Ok(paths)
    })
    .await
    .map_err(|error| ApplyError::Library { error })?;
    secrets.store_chosen().map_err(|e| logged("keeping the chosen secrets", &e, ApplyError::Secrets))?;
    let theme = glassdeckd.put_theme(&ThemePush { theme, packages, layers }).await.map_err(|error| ApplyError::Glassdeckd { error })?;
    busy.completed();
    Ok(Applied { theme })
}

fn export(package: &library::PackageFolder, out: &Path, native: &Path) -> Result<Deck, LibraryError> {
    match package.id.package_type() {
        PackageType::Widget | PackageType::KeySet | PackageType::Controller => library::export_widget(&package.path, out),
        PackageType::Effect => effects::export_effect(&package.path, out),
        PackageType::Background => backgrounds::export_background(package, out, native),
    }
}

/// Runs a library call off the async runtime, with the library's folder.
async fn in_library<T: Send + 'static>(call: impl FnOnce(&Path) -> Result<T, LibraryError> + Send + 'static) -> Result<T, LibraryError> {
    tauri::async_runtime::spawn_blocking(move || call(&library::root()?))
        .await
        .map_err(|e| library::failed("running a library call")(e.into()))?
}

/// What the library has of each of `ids`.
#[tauri::command]
#[specta::specta]
async fn library_copies(copies: State<'_, LibraryCopies>, ids: Vec<String>) -> Result<std::collections::BTreeMap<String, LibraryCopy>, LibraryError> {
    let copies = copies.inner().clone();
    in_library(move |root| copies.find(root, ids)).await
}

/// Where the declarations pass packs key sets to run them.
fn key_set_scratch() -> PathBuf {
    std::env::temp_dir().join(format!("glassdeck-key-sets-{}", std::process::id()))
}

#[tauri::command]
#[specta::specta]
async fn list_layers() -> Result<key_layers::LayerList, LibraryError> {
    in_library(key_layers::list_layers).await
}

/// Saves a layer, as a new one when `id` is null. Returns its id.
#[tauri::command]
#[specta::specta]
async fn save_layer(id: Option<String>, layer: key_layers::Layer) -> Result<String, LibraryError> {
    in_library(move |root| key_layers::save_layer(root, id, layer)).await
}

#[tauri::command]
#[specta::specta]
async fn delete_layer(id: String) -> Result<(), LibraryError> {
    in_library(move |root| key_layers::delete_layer(root, &id)).await
}

#[tauri::command]
#[specta::specta]
async fn list_key_sets() -> Result<key_layers::KeySetList, LibraryError> {
    in_library(|root| key_layers::list_key_sets(root, &key_set_scratch())).await
}

#[tauri::command]
#[specta::specta]
async fn read_key_set(id: String) -> Result<key_layers::KeySetSource, LibraryError> {
    let id = library::parse_id(&id)?;
    in_library(move |root| {
        resources::forget_deleted(&library::deleted_folder(root, &id))?;
        key_layers::read_key_set(root, &id, &key_set_scratch())
    })
    .await
}

#[tauri::command]
#[specta::specta]
async fn save_key_set(id: String, edit: SourceEdit, designed: Vec<key_layers::DesignedKeyEdit>) -> Result<key_layers::KeySetSummary, LibraryError> {
    let id = library::parse_id(&id)?;
    in_library(move |root| key_layers::save_key_set(root, &id, edit, designed, &key_set_scratch())).await
}

#[tauri::command]
#[specta::specta]
async fn draw_set_key(id: String, key: String, w: u32, h: u32, pressed: bool) -> Result<String, LibraryError> {
    let id = library::parse_id(&id)?;
    in_library(move |root| key_layers::draw_set_key(root, &id, &key, (w, h), pressed, &key_set_scratch())).await
}

/// A key as a layer places it, drawn with its own options and the layer's for its set.
#[tauri::command]
#[specta::specta]
async fn draw_placed_key(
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
async fn draw_set_keys(id: String, w: u32, h: u32) -> Result<Vec<key_layers::DrawnKey>, LibraryError> {
    let id = library::parse_id(&id)?;
    in_library(move |root| key_layers::draw_set_keys(root, &id, (w, h), &key_set_scratch())).await
}

/// A key set's options in a layer: the set's own, and `key`'s when one is picked.
#[tauri::command]
#[specta::specta]
async fn key_set_options(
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

/// luau-check over a key set's scripts, typed as a key set's.
#[tauri::command]
#[specta::specta]
async fn check_key_set(known: State<'_, lsp::PackageTypes>, id: String) -> Result<WidgetCheck, LibraryError> {
    let id = library::parse_id(&id)?;
    let key_set = id.clone();
    let checked = in_library(move |root| {
        let folder = library::typed_folder(root, &key_set, glassdeck_package::PackageType::KeySet)?;
        let luau = glassdeck_luau_check::LuauChecker::load(&native_libraries()?).map_err(library::checker_unavailable)?;
        glassdeck_slang::pack::key_set_problems(&luau, &folder).map_err(library::checker_unavailable)
    })
    .await?;
    known.set(id, checked.types);
    Ok(WidgetCheck { problems: checked.check.problems, checked: checked.check.checked.len() as u32 })
}

#[tauri::command]
#[specta::specta]
async fn create_key_set(key_set: key_layers::NewKeySet) -> Result<key_layers::KeySetSummary, LibraryError> {
    in_library(move |root| key_layers::create_key_set(root, key_set, &key_set_scratch())).await
}

/// A new controller, under the first free id.
#[tauri::command]
#[specta::specta]
async fn create_controller() -> Result<controllers::ControllerSummary, LibraryError> {
    in_library(controllers::create_controller).await
}

#[tauri::command]
#[specta::specta]
async fn read_controller(id: String) -> Result<controllers::ControllerSource, LibraryError> {
    let id = library::parse_id(&id)?;
    in_library(move |root| {
        resources::forget_deleted(&library::deleted_folder(root, &id))?;
        controllers::read_controller(root, &id)
    })
    .await
}

#[tauri::command]
#[specta::specta]
async fn save_controller(id: String, edit: SourceEdit) -> Result<controllers::ControllerSummary, LibraryError> {
    let id = library::parse_id(&id)?;
    in_library(move |root| controllers::save_controller(root, &id, edit)).await
}

/// luau-check over a controller's scripts, typed as a controller's.
#[tauri::command]
#[specta::specta]
async fn check_controller(known: State<'_, lsp::PackageTypes>, id: String) -> Result<WidgetCheck, LibraryError> {
    let id = library::parse_id(&id)?;
    let controller = id.clone();
    let checked = in_library(move |root| {
        let folder = library::typed_folder(root, &controller, glassdeck_package::PackageType::Controller)?;
        let luau = glassdeck_luau_check::LuauChecker::load(&native_libraries()?).map_err(library::checker_unavailable)?;
        glassdeck_slang::pack::controller_problems(&luau, &folder).map_err(library::checker_unavailable)
    })
    .await?;
    known.set(id, checked.types);
    Ok(WidgetCheck { problems: checked.check.problems, checked: checked.check.checked.len() as u32 })
}

#[tauri::command]
#[specta::specta]
async fn list_widgets() -> Result<library::WidgetList, LibraryError> {
    in_library(library::list_widgets).await
}

#[tauri::command]
#[specta::specta]
async fn list_effects() -> Result<effects::EffectList, LibraryError> {
    in_library(effects::list_effects).await
}

#[tauri::command]
#[specta::specta]
async fn create_effect(effect: effects::NewEffect) -> Result<effects::EffectSummary, LibraryError> {
    in_library(move |root| effects::create_effect(root, effect)).await
}

#[tauri::command]
#[specta::specta]
async fn read_effect(id: String) -> Result<effects::EffectSource, LibraryError> {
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
async fn save_effect(id: String, edit: effects::EffectEdit) -> Result<effects::EffectSummary, LibraryError> {
    let id = library::parse_id(&id)?;
    in_library(move |root| effects::save_effect(root, &id, edit)).await
}

/// Checks the effect as saved: a shader effect's shader compiles, and the scripts type-check. Gives its
/// language servers the effect's types.
#[tauri::command]
#[specta::specta]
async fn check_effect(known: State<'_, lsp::PackageTypes>, id: String) -> Result<effects::EffectCheck, LibraryError> {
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
async fn copy_ring() -> Result<effects::EffectSummary, LibraryError> {
    in_library(effects::copy_ring).await
}

#[tauri::command]
#[specta::specta]
async fn import_effect(app: AppHandle) -> Result<Option<effects::EffectSummary>, LibraryError> {
    let Some(deck) = pick(app, |dialog| dialog.add_filter("Glassdeck package", &[Deck::EXTENSION]).blocking_pick_file()).await? else {
        return Ok(None);
    };
    in_library(move |root| effects::import_effect(root, &deck).map(Some)).await
}

#[tauri::command]
#[specta::specta]
async fn import_background(app: AppHandle) -> Result<Option<backgrounds::BackgroundSummary>, LibraryError> {
    let Some(deck) = pick(app, |dialog| dialog.add_filter("Glassdeck package", &[Deck::EXTENSION]).blocking_pick_file()).await? else {
        return Ok(None);
    };
    in_library(move |root| backgrounds::import_background(root, &deck).map(Some)).await
}

#[tauri::command]
#[specta::specta]
async fn list_backgrounds() -> Result<backgrounds::BackgroundList, LibraryError> {
    in_library(backgrounds::list_backgrounds).await
}

#[tauri::command]
#[specta::specta]
async fn create_background(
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
async fn set_preview_time(stills: State<'_, stills::Stills>, id: String, at: f32) -> Result<BackgroundSummary, LibraryError> {
    let id = library::parse_id(&id)?;
    let saved = in_library(move |root| backgrounds::set_preview_time(root, &id, at)).await?;
    stills.request(saved.id.clone());
    Ok(saved)
}

/// Draws the package's still again in the background; a `StillUpdate` says when it's done.
#[tauri::command]
#[specta::specta]
fn request_still(stills: State<'_, stills::Stills>, id: String) {
    stills.request(id);
}

/// The built-in gradient's still, once drawn; it has no library folder or summary to carry it.
#[tauri::command]
#[specta::specta]
async fn built_in_still() -> Result<Option<stills::Still>, LibraryError> {
    in_library(|root| Ok(stills::built_in(root))).await
}

/// Runs every widget the theme places; their tiles arrive as `WidgetLayerUpdate`s.
#[tauri::command]
#[specta::specta]
async fn preview_widget_layer(layer: State<'_, WidgetLayer>, widgets: Vec<PlacedSource>, run: preview::PreviewRun) -> Result<(), LibraryError> {
    let widgets = in_library(move |root| {
        Ok(widgets.into_iter().map(|w| (library::parse_id(&w.package).and_then(|id| library::widget_folder(root, &id)).ok(), w)).collect::<Vec<_>>())
    })
    .await?;
    layer.send(widget_layer::Command::Show(run, widgets));
    Ok(())
}

#[tauri::command]
#[specta::specta]
fn stop_widget_layer(layer: State<'_, WidgetLayer>) {
    layer.send(widget_layer::Command::Stop);
}

#[tauri::command]
#[specta::specta]
fn canvas_template() -> Vec<SourceFile> {
    backgrounds::canvas_template()
}

/// Asks Media Foundation what a video file the user chose is, and allows it for playback in the app.
#[tauri::command]
#[specta::specta]
async fn video_facts(app: AppHandle, path: String) -> Result<VideoFacts, LibraryError> {
    let file = PathBuf::from(&path);
    let facts = in_library(move |_| videos::facts(&file)).await?;
    allow_file(&app, Path::new(&path))?;
    Ok(facts)
}

/// The frame at `seconds` of a video file, as a base64 JPEG.
#[tauri::command]
#[specta::specta]
async fn video_frame(path: String, seconds: f64) -> Result<String, LibraryError> {
    in_library(move |_| videos::source_frame(Path::new(&path), seconds)).await
}

/// A video background, with its converted file allowed for playback in the app.
#[tauri::command]
#[specta::specta]
async fn read_video(app: AppHandle, conversions: State<'_, Conversions>, id: String) -> Result<VideoBackground, LibraryError> {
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
async fn set_video_preview(id: String, seconds: f64) -> Result<String, LibraryError> {
    let id = library::parse_id(&id)?;
    in_library(move |root| videos::set_preview(root, &id, seconds)).await
}

#[tauri::command]
#[specta::specta]
async fn read_image(id: String) -> Result<images::ImageBackground, LibraryError> {
    let id = library::parse_id(&id)?;
    in_library(move |root| images::read_image(root, &id)).await
}

/// Puts a new picture in place of the background's, cropped and scaled to the panel; its still is redrawn.
#[tauri::command]
#[specta::specta]
async fn replace_image(stills: State<'_, stills::Stills>, id: String, source: String) -> Result<images::ImageBackground, LibraryError> {
    let id = library::parse_id(&id)?;
    let replaced = in_library(move |root| images::replace(root, &id, Path::new(&source))).await?;
    stills.request(replaced.background.id.clone());
    Ok(replaced)
}

/// Converts a new file into the background, cut as given.
#[tauri::command]
#[specta::specta]
async fn replace_video(app: AppHandle, conversions: State<'_, Conversions>, id: String, source: String, cut: VideoCut) -> Result<(), LibraryError> {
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
fn video_conversions(conversions: State<'_, Conversions>) -> std::collections::HashMap<String, ConversionState> {
    conversions.all()
}

#[tauri::command]
#[specta::specta]
async fn read_canvas(id: String) -> Result<CanvasSource, LibraryError> {
    let id = library::parse_id(&id)?;
    in_library(move |root| backgrounds::read_canvas(root, &id)).await
}

#[tauri::command]
#[specta::specta]
async fn save_canvas(stills: State<'_, stills::Stills>, id: String, edit: SourceEdit) -> Result<BackgroundSummary, LibraryError> {
    let id = library::parse_id(&id)?;
    let saved = in_library(move |root| backgrounds::save_canvas(root, &id, edit)).await?;
    stills.saved(saved.id.clone());
    Ok(saved)
}

/// Compiles the canvas as saved and type-checks its scripts.
#[tauri::command]
#[specta::specta]
async fn check_canvas(known: State<'_, lsp::PackageTypes>, id: String) -> Result<CanvasCheck, LibraryError> {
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
fn preview_canvas(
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
fn canvas_options(preview: State<'_, CanvasPreview>, values: serde_json::Map<String, serde_json::Value>) {
    preview.send(canvas_preview::Command::Options(values));
}

#[tauri::command]
#[specta::specta]
fn play_canvas(preview: State<'_, CanvasPreview>, playing: bool) {
    preview.send(canvas_preview::Command::Play(playing));
}

#[tauri::command]
#[specta::specta]
fn restart_canvas(preview: State<'_, CanvasPreview>) {
    preview.send(canvas_preview::Command::Restart);
}

/// A key of the layout going down or up, by its index, for the canvas being previewed.
#[tauri::command]
#[specta::specta]
fn press_canvas_key(preview: State<'_, CanvasPreview>, key: u16, down: bool) {
    preview.send(canvas_preview::Command::Key { key, down });
}

#[tauri::command]
#[specta::specta]
fn stop_canvas(preview: State<'_, CanvasPreview>) {
    preview.send(canvas_preview::Command::Stop);
}

/// A rectangle on the 1920x1080 panel, in panel pixels.
#[derive(Clone, Copy, Debug, Serialize, Type)]
struct PanelRect {
    x: f32,
    y: f32,
    w: f32,
    h: f32,
}

#[derive(Clone, Debug, Serialize, Type)]
struct PanelLayout {
    keys: Vec<PanelRect>,
    /// Each key's label from the keymap's base layer, in the same order as `keys`
    labels: Vec<String>,
    /// Each key's name in a layer file, or null for a key that switches layers
    slots: Vec<Option<String>>,
    widget_area: PanelRect,
}

/// Where the keys and the widget area sit on the panel, for the canvas preview's overlays.
#[tauri::command]
#[specta::specta]
fn panel_layout() -> PanelLayout {
    let layout = glassdeck_layout::Layout::new(glassdeck_layout::Variant::Ansi);
    let keymap = glassdeck_layout::keymap::Keymap::default_for(glassdeck_layout::Variant::Ansi);
    let rect = |r: &glassdeck_layout::Rect| PanelRect { x: r.x, y: r.y, w: r.width, h: r.height };
    PanelLayout {
        keys: layout.keys.iter().map(rect).collect(),
        labels: (0..layout.keys.len()).map(|key| keymap.label(0, key)).collect(),
        slots: key_layers::slot_names(&keymap),
        widget_area: rect(&layout.widget_area),
    }
}

/// Starts the language server an editor tab needs, working in the package's library folder.
#[tauri::command]
#[specta::specta]
async fn lsp_start(sessions: State<'_, lsp::Sessions>, types: State<'_, lsp::PackageTypes>, server: lsp::LspServer, id: String) -> Result<lsp::LspStarted, lsp::LspError> {
    let package = in_library(move |root| library::package_folder(root, &library::parse_id(&id)?)).await.map_err(|error| lsp::LspError::Library { error })?;
    let (id, folder) = (package.id, package.path);
    let native = native_libraries().map_err(|error| lsp::LspError::Library { error })?;
    let types = types.current(&id, &folder).map_err(|e| logged("reading a package's types", &e, lsp::LspError::Io))?;
    let launch = lsp::launch(server, &types, &folder, &native, &lsp::temporary_root())?;
    let settings = launch.settings.clone();
    let session = sessions.start(launch)?;
    Ok(lsp::LspStarted { session, root: lsp::file_uri(&folder), settings })
}

/// Sends one JSON-RPC message to a running language server.
#[tauri::command]
#[specta::specta]
async fn lsp_send(sessions: State<'_, lsp::Sessions>, session: lsp::LspSession, message: String) -> Result<(), lsp::LspError> {
    sessions.send(session, &message)
}

#[tauri::command]
#[specta::specta]
async fn lsp_stop(sessions: State<'_, lsp::Sessions>, session: lsp::LspSession) -> Result<(), lsp::LspError> {
    sessions.stop(session)
}

#[tauri::command]
#[specta::specta]
async fn create_widget(stills: State<'_, stills::Stills>, widget: NewWidget) -> Result<WidgetSummary, LibraryError> {
    let made = in_library(move |root| library::create_widget(root, widget)).await?;
    stills.request(made.id.clone());
    Ok(made)
}

/// Copies a widget or background; the copy's qualified id.
#[tauri::command]
#[specta::specta]
async fn duplicate_package(id: String) -> Result<String, LibraryError> {
    let id = library::parse_id(&id)?;
    in_library(move |root| library::duplicate_package(root, &id).map(|copy| copy.to_string())).await
}

#[tauri::command]
#[specta::specta]
async fn rename_package(id: String, title: String) -> Result<(), LibraryError> {
    let id = library::parse_id(&id)?;
    in_library(move |root| library::rename_package(root, &id, &title)).await
}

#[tauri::command]
#[specta::specta]
async fn delete_package(secrets: State<'_, Arc<ChosenSecrets>>, id: String) -> Result<(), LibraryError> {
    let id = library::parse_id(&id)?;
    let deleted = id.clone();
    in_library(move |root| library::delete_package(root, &deleted)).await?;
    secrets.forget(id.as_str()).map_err(library::failed("forgetting a package's secrets"))
}

#[tauri::command]
#[specta::specta]
async fn reveal_package(id: String) -> Result<(), LibraryError> {
    let id = library::parse_id(&id)?;
    in_library(move |root| {
        let folder = library::package_folder(root, &id)?.path;
        reveal_in_explorer(&folder).map_err(|e| library::failed("showing a package in Explorer")(e.into()))
    })
    .await
}

#[tauri::command]
#[specta::specta]
async fn read_widget(id: String) -> Result<WidgetSource, LibraryError> {
    let id = library::parse_id(&id)?;
    in_library(move |root| {
        library::widget_folder(root, &id)?;
        resources::forget_deleted(&library::deleted_folder(root, &id))?;
        library::read_widget(root, &id)
    })
    .await
}

async fn in_resources<T: Send + 'static>(id: String, call: impl FnOnce(&Path) -> Result<T, LibraryError> + Send + 'static) -> Result<T, LibraryError> {
    let id = library::parse_id(&id)?;
    in_library(move |root| call(&library::resources_folder(root, &id)?)).await
}

/// The widget's resources, each with its key in `script.resources`.
#[tauri::command]
#[specta::specta]
async fn list_resources(id: String) -> Result<resources::ResourceList, LibraryError> {
    in_resources(id, resources::list).await
}

/// A resource's text, such as an SVG's, which the gallery reads for its size.
#[tauri::command]
#[specta::specta]
async fn read_resource(id: String, half: resources::Half, path: String) -> Result<String, LibraryError> {
    let path = resources::resource_path(&path)?;
    in_resources(id, move |folder| resources::read_text(folder, half, &path)).await
}

/// Where a resource's file is, allowed for the webview to load as a picture.
#[tauri::command]
#[specta::specta]
async fn resource_file(app: AppHandle, id: String, half: resources::Half, path: String) -> Result<String, LibraryError> {
    let path = resources::resource_path(&path)?;
    let file = in_resources(id, move |folder| resources::file(folder, half, &path)).await?;
    allow_file(&app, &file)?;
    Ok(file.to_string_lossy().into_owned())
}

/// Lets the webview load `file` through the asset protocol, whose scope starts empty.
fn allow_file(app: &AppHandle, file: &Path) -> Result<(), LibraryError> {
    app.asset_protocol_scope().allow_file(file).map_err(|e| library::failed(&format!("allowing {} for the app to show", file.display()))(e.into()))
}

/// Copies files from disk into a folder of the half ("" for its top).
#[tauri::command]
#[specta::specta]
async fn add_resource_files(id: String, half: resources::Half, folder: String, sources: Vec<String>) -> Result<resources::ResourceList, LibraryError> {
    let folder = resources::folder_path(&folder)?;
    in_resources(id, move |widget| resources::add_files(widget, half, folder.as_ref(), &sources)).await
}

/// What the add-GIF dialog shows of the GIF at `source`, added to `folder`.
#[tauri::command]
#[specta::specta]
async fn gif_facts(app: AppHandle, id: String, half: resources::Half, folder: String, source: String) -> Result<sprites::GifFacts, LibraryError> {
    let folder = resources::folder_path(&folder)?;
    let file = PathBuf::from(&source);
    let facts = in_resources(id, move |widget| sprites::gif_facts(&resources::in_half(widget, half, folder.as_ref()), Path::new(&source))).await?;
    allow_file(&app, &file)?;
    Ok(facts)
}

/// Adds a GIF to `folder` as a sprite or as its first frame.
#[tauri::command]
#[specta::specta]
async fn add_gif(id: String, half: resources::Half, folder: String, source: String, how: sprites::GifAs) -> Result<resources::Renamed, LibraryError> {
    let folder = resources::folder_path(&folder)?;
    in_resources(id, move |widget| {
        let prefix = folder.as_ref().map_or(String::new(), |folder| format!("{}/", folder.as_str()));
        let path = sprites::add_gif(&resources::in_half(widget, half, folder.as_ref()), &prefix, Path::new(&source), how)?;
        Ok(resources::Renamed { path, list: resources::list(widget)? })
    })
    .await
}

/// Sets each frame's delay, in ms, of the sprite at `path`.
#[tauri::command]
#[specta::specta]
async fn set_sprite_timing(id: String, half: resources::Half, path: String, delays: Vec<u32>) -> Result<resources::ResourceList, LibraryError> {
    let path = resources::resource_path(&path)?;
    in_resources(id, move |widget| {
        sprites::set_timing(&resources::half_folder(widget, half), path.as_str(), &delays)?;
        resources::list(widget)
    })
    .await
}

/// Makes the PNG at `path` a sprite, cut as `cutting` says.
#[tauri::command]
#[specta::specta]
async fn use_as_sprite(id: String, half: resources::Half, path: String, cutting: sprites::Cutting) -> Result<resources::Renamed, LibraryError> {
    let path = resources::resource_path(&path)?;
    in_resources(id, move |widget| {
        let path = sprites::use_as_sprite(&resources::half_folder(widget, half), path.as_str(), cutting)?;
        Ok(resources::Renamed { path, list: resources::list(widget)? })
    })
    .await
}

/// Asks for files to add as resources; empty when the dialog is cancelled.
#[tauri::command]
#[specta::specta]
async fn pick_resource_files(app: AppHandle) -> Result<Vec<String>, LibraryError> {
    let picked = in_dialog(app, |dialog| dialog.blocking_pick_files()).await?.unwrap_or_default();
    Ok(picked.into_iter().map(|p| path_of(p).map(|p| p.display().to_string())).collect::<Result<_, _>>()?)
}

/// A new folder named `name`, made plain, in `parent` ("" for the half's top).
#[tauri::command]
#[specta::specta]
async fn make_resource_folder(id: String, half: resources::Half, parent: String, name: String) -> Result<resources::ResourceList, LibraryError> {
    let path = resources::resource_path(&joined(&parent, &resources::plain_name(&name)?))?;
    in_resources(id, move |folder| resources::make_folder(folder, half, &path)).await
}

/// Gives a file or folder a new name, made plain, in the same folder.
#[tauri::command]
#[specta::specta]
async fn rename_resource(id: String, half: resources::Half, path: String, name: String) -> Result<resources::Renamed, LibraryError> {
    let from = resources::resource_path(&path)?;
    let parent = path.rsplit_once('/').map_or("", |(parent, _)| parent);
    let plain = resources::plain_name(&name)?;
    let plain = if sprites::is_sheet(&path) && !sprites::is_sheet(&plain) { format!("{plain}.sprite.json") } else { plain };
    let to = resources::resource_path(&joined(parent, &plain))?;
    in_resources(id, move |folder| {
        let list = resources::move_to(folder, half, &from, half, &to)?;
        Ok(resources::Renamed { path: to.as_str().to_owned(), list })
    })
    .await
}

/// Moves a file or folder to `to`, in its half or the other one.
#[tauri::command]
#[specta::specta]
async fn move_resource(id: String, from_half: resources::Half, from: String, to_half: resources::Half, to: String) -> Result<resources::ResourceList, LibraryError> {
    let (from, to) = (resources::resource_path(&from)?, resources::resource_path(&to)?);
    in_resources(id, move |folder| resources::move_to(folder, from_half, &from, to_half, &to)).await
}

#[tauri::command]
#[specta::specta]
async fn delete_resource(id: String, half: resources::Half, path: String) -> Result<resources::DeletedResource, LibraryError> {
    let (id, path) = (library::parse_id(&id)?, resources::resource_path(&path)?);
    in_library(move |root| resources::delete(&library::resources_folder(root, &id)?, &library::deleted_folder(root, &id), half, &path)).await
}

#[tauri::command]
#[specta::specta]
async fn restore_resource(id: String, token: String) -> Result<resources::ResourceList, LibraryError> {
    let id = library::parse_id(&id)?;
    in_library(move |root| resources::restore(&library::resources_folder(root, &id)?, &library::deleted_folder(root, &id), &token)).await
}

fn joined(parent: &str, name: &str) -> String {
    if parent.is_empty() { name.to_owned() } else { format!("{parent}/{name}") }
}

#[tauri::command]
#[specta::specta]
async fn save_widget(stills: State<'_, stills::Stills>, id: String, edit: SourceEdit) -> Result<WidgetSummary, LibraryError> {
    let id = library::parse_id(&id)?;
    let saved = in_library(move |root| library::save_widget(root, &id, edit)).await?;
    stills.saved(saved.id.clone());
    Ok(saved)
}

/// The native libraries' folder a developer or a test run picks with `GLASSDECK_NATIVE`. A release build ignores it.
pub(crate) fn chosen_native_libraries() -> Option<PathBuf> {
    glassdeck_paths::dev_folder("GLASSDECK_NATIVE")
}

/// Where the native libraries are: `GLASSDECK_NATIVE` in a dev build, else `target/native` for a dev build, else beside this program.
fn native_libraries() -> Result<PathBuf, LibraryError> {
    if let Some(dir) = chosen_native_libraries() {
        return Ok(dir);
    }
    let exe = std::env::current_exe().map_err(|e| library::checker_unavailable(anyhow::Error::from(e).context("finding this program")))?;
    let beside = exe.parent().ok_or_else(|| library::checker_unavailable(anyhow::anyhow!("this program has no folder")))?;
    Ok(glassdeck_paths::cargo_target(beside).map_or_else(|| beside.to_path_buf(), |target| target.join("native")))
}

/// What checking a widget found, each problem as "name:line:column: message", and how many scripts it checked.
#[derive(Clone, Debug, Serialize, Type)]
struct WidgetCheck {
    problems: Vec<String>,
    checked: u32,
}

/// A problem in `bridge.luau`, at its place (1-based).
#[derive(Clone, Debug, serde::Serialize, specta::Type)]
pub struct MessageProblem {
    pub line: u32,
    pub column: u32,
    pub message: String,
}

/// Types what the package's halves hear from each other, from these scripts as the editor has them, so its
/// language servers know before a save; `bridge.luau`'s problems.
#[tauri::command]
#[specta::specta]
async fn refresh_half_types(
    known: State<'_, lsp::PackageTypes>,
    id: String,
    bridge: String,
    options: String,
) -> Result<Vec<MessageProblem>, LibraryError> {
    let package = in_library(move |root| library::package_folder(root, &library::parse_id(&id)?)).await?;
    let (id, folder) = (package.id, package.path);
    let [bridge, options] = [&bridge, &options].map(|s| Some(s.as_str()).filter(|s| !glassdeck_package::is_blank_script(s)));
    let halves = HalfTypes::of(bridge, options);
    let problems = halves.bridge_problems().iter().map(|p| MessageProblem { line: p.line, column: p.column, message: p.message.clone() }).collect();
    known.set_halves(id, &folder, halves).map_err(library::failed("keeping a package's half types"))?;
    Ok(problems)
}

/// A Luau script formatted the repo's way, for the editors to save.
#[tauri::command]
#[specta::specta]
fn format_luau(text: String) -> Result<String, format::FormatError> {
    format::format_luau(&text)
}

/// Type-checks the widget's `config.luau` and `host.luau` as saved, skipping blank ones.
#[tauri::command]
#[specta::specta]
async fn check_widget(known: State<'_, lsp::PackageTypes>, id: String) -> Result<WidgetCheck, LibraryError> {
    let id = library::parse_id(&id)?;
    let widget = id.clone();
    let checked = in_library(move |root| {
        let folder = library::widget_folder(root, &widget)?;
        let luau = glassdeck_luau_check::LuauChecker::load(&native_libraries()?).map_err(library::checker_unavailable)?;
        glassdeck_slang::pack::widget_problems(&luau, &folder).map_err(library::checker_unavailable)
    })
    .await?;
    known.set(id, checked.types);
    Ok(WidgetCheck { problems: checked.check.problems, checked: checked.check.checked.len() as u32 })
}

#[tauri::command]
#[specta::specta]
async fn widget_options(app: AppHandle, id: String, source: String, values: serde_json::Map<String, serde_json::Value>) -> OptionsPanel {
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
fn choose_secret(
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
fn waiting_secrets(secrets: State<'_, Arc<ChosenSecrets>>) -> Vec<String> {
    secrets.waiting_packages().into_iter().collect()
}

/// Starts the preview of a widget with the editor's unsaved scripts; frames arrive as `PreviewUpdate`s.
#[tauri::command]
#[specta::specta]
async fn preview_widget(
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
fn preview_resize(preview: State<'_, Preview>, size: Dims) {
    preview.send(preview::Command::Resize(size));
}

#[tauri::command]
#[specta::specta]
fn preview_options(preview: State<'_, Preview>, values: serde_json::Map<String, serde_json::Value>) {
    preview.send(preview::Command::Options(values));
}

#[tauri::command]
#[specta::specta]
fn stop_preview(preview: State<'_, Preview>, run: preview::PreviewRun) {
    preview.send(preview::Command::Stop(run));
}

async fn effect_source(effect: PreviewedEffect) -> Result<EffectSource, LibraryError> {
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
async fn preview_effect(preview: State<'_, EffectPreview>, run: preview::PreviewRun, effect: PreviewedEffect) -> Result<(), LibraryError> {
    let source = effect_source(effect).await?;
    preview.send(effect_preview::Command::Show { run, source });
    Ok(())
}

/// A key of the layout going down or up, by its index, for the previewed effect.
#[tauri::command]
#[specta::specta]
fn press_effect_key(preview: State<'_, EffectPreview>, key: u16, down: bool) {
    preview.send(effect_preview::Command::Key { key, down });
}

#[tauri::command]
#[specta::specta]
fn stop_effect_preview(preview: State<'_, EffectPreview>, run: preview::PreviewRun) {
    preview.send(effect_preview::Command::Stop(run));
}

/// A press of J, as a library card shows the effect. `None` if it draws nothing there then.
#[tauri::command]
#[specta::specta]
async fn effect_still(preview: State<'_, EffectPreview>, effect: PreviewedEffect) -> Result<Option<EffectPicture>, StillError> {
    let source = effect_source(effect).await.map_err(|error| StillError::Library { error })?;
    let (reply, answer) = std::sync::mpsc::sync_channel(1);
    preview.send(effect_preview::Command::Still { source, reply });
    let stopped = |reason: String| StillError::Failed { error: script_errors::located(&reason) };
    let drawn = tauri::async_runtime::spawn_blocking(move || answer.recv()).await.map_err(|e| stopped(e.to_string()))?;
    drawn.map_err(|_| stopped("the key effect preview has stopped".into()))?.map_err(|error| StillError::Failed { error })
}

/// Asks where to save, then packs the widget, key effect or background there. `None` when the dialog is cancelled.
#[tauri::command]
#[specta::specta]
async fn export_package(app: AppHandle, conversions: State<'_, Conversions>, id: String) -> Result<Option<String>, LibraryError> {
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

/// Asks for a video file to make a background from. `None` when the dialog is cancelled.
#[tauri::command]
#[specta::specta]
async fn pick_video(app: AppHandle) -> Result<Option<String>, LibraryError> {
    let picked = pick(app, |dialog| dialog.add_filter("Video", &VIDEO_EXTENSIONS).blocking_pick_file()).await?;
    Ok(picked.map(|p| p.display().to_string()))
}

/// Asks for a picture to make an image background from. `None` when the dialog is cancelled.
#[tauri::command]
#[specta::specta]
async fn pick_image(app: AppHandle) -> Result<Option<String>, LibraryError> {
    let picked = pick(app, |dialog| dialog.add_filter("Picture", &images::EXTENSIONS).blocking_pick_file()).await?;
    Ok(picked.map(|p| p.display().to_string()))
}

/// A picked picture as it will fill the panel, as a base64 JPEG.
#[tauri::command]
#[specta::specta]
async fn preview_image(path: String) -> Result<String, LibraryError> {
    tauri::async_runtime::spawn_blocking(move || images::preview(Path::new(&path)))
        .await
        .map_err(|e| library::failed("previewing a picture")(e.into()))?
}

/// What Media Foundation reads on Windows without extra codecs.
const VIDEO_EXTENSIONS: [&str; 6] = ["mp4", "m4v", "mov", "mkv", "webm", "wmv"];

/// Asks for a `.deck`, then unpacks it into the library. `None` when the dialog is cancelled.
#[tauri::command]
#[specta::specta]
async fn import_widget(app: AppHandle) -> Result<Option<WidgetSummary>, LibraryError> {
    let Some(deck) = pick(app, |dialog| dialog.add_filter("Glassdeck package", &[Deck::EXTENSION]).blocking_pick_file()).await? else {
        return Ok(None);
    };
    in_library(move |root| library::import_widget(root, &deck).map(Some)).await
}

/// A file dialog that couldn't be shown or gave a path that isn't a file's, as opposed to one that was cancelled.
struct PickFailed(anyhow::Error);

impl From<PickFailed> for LibraryError {
    fn from(PickFailed(why): PickFailed) -> Self {
        library::failed("picking a file")(why)
    }
}

impl From<PickFailed> for keyboard::KeyboardError {
    fn from(PickFailed(why): PickFailed) -> Self {
        logged("picking a file", &why, keyboard::KeyboardError::Failed)
    }
}

/// Shows a file dialog off the async runtime, which it would block.
async fn in_dialog<T: Send + 'static>(app: AppHandle, show: impl FnOnce(FileDialogBuilder<tauri::Wry>) -> T + Send + 'static) -> Result<T, PickFailed> {
    tauri::async_runtime::spawn_blocking(move || show(app.dialog().file())).await.map_err(|e| PickFailed(anyhow::Error::from(e).context("the file dialog")))
}

fn path_of(picked: FilePath) -> Result<PathBuf, PickFailed> {
    picked.into_path().map_err(|e| PickFailed(anyhow::Error::from(e).context("the picked file")))
}

/// The path picked in a file dialog, or `None` when it was cancelled.
async fn pick(app: AppHandle, show: impl FnOnce(FileDialogBuilder<tauri::Wry>) -> Option<FilePath> + Send + 'static) -> Result<Option<PathBuf>, PickFailed> {
    in_dialog(app, show).await?.map(path_of).transpose()
}

fn bindings() -> Builder<tauri::Wry> {
    Builder::<tauri::Wry>::new()
        .commands(collect_commands![
            settings,
            save_settings,
            quit_state,
            quit_app,
            keep_open,
            status,
            theme,
            streams,
            stream_snapshot,
            watch_stream,
            stop_watching,
            apply_theme,
            library_copies,
            list_widgets,
            create_widget,
            list_layers,
            save_layer,
            delete_layer,
            list_key_sets,
            create_key_set,
            read_key_set,
            save_key_set,
            draw_set_key,
            draw_placed_key,
            draw_set_keys,
            key_set_options,
            check_key_set,
            create_controller,
            read_controller,
            save_controller,
            check_controller,
            duplicate_package,
            rename_package,
            delete_package,
            reveal_package,
            list_backgrounds,
            create_background,
            canvas_template,
            preview_widget_layer,
            stop_widget_layer,
            video_facts,
            video_frame,
            read_video,
            set_video_preview,
            read_image,
            pick_image,
            preview_image,
            replace_image,
            replace_video,
            video_conversions,
            read_canvas,
            save_canvas,
            check_canvas,
            preview_canvas,
            canvas_options,
            play_canvas,
            restart_canvas,
            press_canvas_key,
            stop_canvas,
            panel_layout,
            export_package,
            pick_video,
            import_widget,
            read_widget,
            save_widget,
            list_effects,
            create_effect,
            read_effect,
            save_effect,
            check_effect,
            copy_ring,
            import_effect,
            import_background,
            preview_effect,
            press_effect_key,
            stop_effect_preview,
            effect_still,
            list_resources,
            read_resource,
            add_resource_files,
            pick_resource_files,
            make_resource_folder,
            rename_resource,
            move_resource,
            delete_resource,
            restore_resource,
            gif_facts,
            resource_file,
            add_gif,
            set_sprite_timing,
            use_as_sprite,
            check_widget,
            format_luau,
            refresh_half_types,
            widget_options,
            choose_secret,
            waiting_secrets,
            preview_widget,
            preview_resize,
            preview_options,
            stop_preview,
            lsp_start,
            lsp_send,
            lsp_stop,
            request_still,
            built_in_still,
            set_preview_time,
            keyboard,
            default_backups_folder,
            pick_backups_folder,
            keyboard_backups,
            backup_updates,
            back_up_keyboard,
            install_glassdeck,
            update_glassdeck,
            check_update_again,
            send_update_again,
            restore_flux_software,
            restart_key_scanner,
            key_travel,
            set_key_actuation,
            pick_backup,
            import_backup,
            export_backup,
            reveal_backup,
            reveal_app_log,
            save_keyboard_logs,
        ])
        .events(collect_events![GlassdeckdUpdate, PreviewUpdate, EffectPreviewUpdate, CanvasUpdate, VideoUpdate, WidgetLayerUpdate, lsp::LspMessage, lsp::LspExited, stills::StillUpdate, trial::PackageTried, keyboard::SetupUpdate, keyboard_update::UpdateProgress, QuitState])
        .constant("PANEL_SIZE", library::panel_size())
        .constant("WIDGET_AREA", library::widget_area())
        .constant("SMALLEST_WIDGET", library::SMALLEST_WIDGET)
        .constant("BUILT_IN_BACKGROUND", glassdeck_proto::BUILT_IN_BACKGROUND)
        .constant("BUILT_IN_EFFECT", glassdeck_proto::BUILT_IN_EFFECT)
        .constant("EFFECT_SCALE", glassdeck_gpu::key_effects::EFFECT_SCALE)
        .constant("EFFECT_ROOM_AROUND_KEY", glassdeck_gpu::key_effects::AROUND_KEY)
        .constant("IMAGE_EXTENSIONS", images::EXTENSIONS)
        .constant("VIDEO_EXTENSIONS", VIDEO_EXTENSIONS)
        .error_handling(ErrorHandlingMode::Result)
        // Option values are serde_json::Value, whose numbers JavaScript parses as doubles anyway.
        .dangerously_cast_bigints_to_number()
        .disable_serde_phases()
}

fn show_cant_start(why: &str) {
    eprintln!("error: {why}");
    let text = HSTRING::from(format!("Glassdeck can't start: {why}."));
    // SAFETY: both strings outlive the call, and it needs no window.
    unsafe { MessageBoxW(None, &text, w!("Glassdeck"), MB_OK | MB_ICONERROR) };
}

fn main() {
    let bindings = bindings();
    let secrets = Arc::new(ChosenSecrets::new(glassdeck_platform::secrets::system()));
    #[cfg(debug_assertions)]
    bindings.export(Typescript::default(), BINDINGS).expect("exporting TypeScript bindings");

    let data = match DataFolder::find() {
        Ok(data) => data,
        Err(e) => {
            show_cant_start(&e.to_string());
            std::process::exit(1);
        }
    };
    if !glassdeck_platform::log::has_output()
        && let Err(e) = glassdeck_platform::log::to_file(&data.logs().join(logged::APP_LOG))
    {
        show_cant_start(&format!("{e:#}"));
        std::process::exit(1);
    }
    match glassdeck_platform::preferences::locale() {
        Ok(locale) => glassdeck_luau::set_locale(locale),
        Err(e) => eprintln!("error: {e:#}; previews use the default locale"),
    }

    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_single_instance::init(|app, _args, _cwd| tray::show(app)))
        .on_window_event(|window, event| match event {
            tauri::WindowEvent::CloseRequested { api, .. } => {
                api.prevent_close();
                let app = window.app_handle();
                match app.state::<Settings>().on_close() {
                    OnClose::Tray => tray::hide(app),
                    OnClose::Quit => quit::ask(app),
                }
            }
            tauri::WindowEvent::Resized(_) => match window.is_minimized() {
                Ok(minimized) => tray::follow_minimized(window.app_handle(), minimized),
                Err(e) => eprintln!("reading whether the window is minimized: {e}"),
            },
            _ => {}
        })
        .manage(Settings::open(&data.app()))
        .manage(Quit::default())
        .manage(tray::Minimized::default())
        .manage(Glassdeckd::new(data.glassdeckd_log()))
        .manage(keyboard::Running::default())
        .manage(keyboard::BackupUpdates::default())
        .manage(keyboard::ListedBackups::default())
        .manage(key_actuations::KeyActuations::open(&data.app()))
        .manage(LibraryCopies::default())
        .manage(Arc::clone(&secrets))
        .invoke_handler(bindings.invoke_handler())
        .setup(move |app| {
            bindings.mount_events(app);
            tray::install(app.handle())?;
            keep_key_actuations(app.handle().clone());
            app.manage(Preview::start(app.handle().clone(), Arc::clone(&secrets)));
            app.manage(EffectPreview::start(app.handle().clone(), native_libraries().ok()));
            app.manage(Conversions::default());
            app.manage(WidgetLayer::start(app.handle().clone(), Arc::clone(&secrets)));
            app.manage(CanvasPreview::start(app.handle().clone(), native_libraries().ok(), Arc::clone(&secrets)));
            app.manage(stills::Stills::start(app.handle().clone(), native_libraries().ok()));
            if let Ok(root) = library::root() {
                let scope = app.asset_protocol_scope();
                for folder in [root.clone(), stills::thumbnails(&root)] {
                    if let Err(e) = scope.allow_directory(&folder, true) {
                        eprintln!("allowing stills in {}: {e}", folder.display());
                    }
                }
            }
            if let Err(e) = lsp::clear_temporary(&lsp::temporary_root()) {
                eprintln!("deleting the language servers' old files: {e}");
            }
            app.manage(lsp::PackageTypes::default());
            let lsp_events = app.handle().clone();
            app.manage(lsp::Sessions::new(move |output| {
                let emitted = match output {
                    lsp::Output::Message(message) => message.emit(&lsp_events),
                    lsp::Output::Exited(exited) => exited.emit(&lsp_events),
                };
                if let Err(e) = emitted {
                    eprintln!("emitting a language server event: {e}");
                }
            }));
            let handle = app.handle().clone();
            tauri::async_runtime::spawn(async move {
                handle.state::<Glassdeckd>().relay_events(handle.clone()).await;
            });
            // Last, as the window's commands need everything above.
            for window in &app.config().app.windows {
                tauri::WebviewWindowBuilder::from_config(app.handle(), window)?.data_directory(data.app().join("browser")).build()?;
            }
            Ok(())
        })
        .build(tauri::generate_context!())
        .expect("running the Glassdeck app")
        .run(|app, event| {
            if let tauri::RunEvent::Exit = event {
                app.state::<lsp::Sessions>().stop_all();
            }
        });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_path_with_a_quote_is_never_handed_to_explorer() {
        assert_eq!(select_argument(Path::new("C:\\my backups\\one.zip")).unwrap(), "/select,\"C:\\my backups\\one.zip\"");
        assert!(select_argument(Path::new("C:\\backups\\one.zip\" /e,C:\\Windows")).is_err());
    }

    #[test]
    fn committed_bindings_match_the_rust_types() {
        let fresh = std::env::temp_dir().join("glassdeck-desktop-bindings.ts");
        bindings().export(Typescript::default(), &fresh).expect("exporting TypeScript bindings");
        let committed = std::fs::read_to_string(BINDINGS).unwrap_or_default();
        let fresh = std::fs::read_to_string(&fresh).expect("reading the fresh bindings");
        assert!(committed == fresh, "src/bindings.ts is stale: run the app in debug once (pnpm tauri dev) and commit it");
    }

    /// Tauri refuses a command missing from build.rs's manifest or the capability ("not allowed"),
    /// which the mock frontend never shows.
    #[test]
    fn every_command_the_frontend_calls_is_allowed() {
        let bindings = std::fs::read_to_string(BINDINGS).expect("reading the bindings");
        let manifest = include_str!("../build.rs");
        let capability = include_str!("../capabilities/default.json");
        let called: Vec<&str> = bindings.split("__TAURI_INVOKE").filter(|call| call.starts_with('<') || call.starts_with("(\"")).filter_map(|call| call.split('"').nth(1)).collect();
        assert!(!called.is_empty(), "no commands found in the bindings");
        for command in called {
            assert!(manifest.contains(&format!("\"{command}\"")), "{command} is missing from build.rs's command manifest");
            let permission = format!("\"allow-{}\"", command.replace('_', "-"));
            assert!(capability.contains(&permission), "{permission} is missing from capabilities/default.json");
        }
    }
}
