//! Commands for the keyboard: what's on it, updates, backups and actuation points.

use std::path::{Path, PathBuf};

use anyhow::Context as _;
use tauri::{AppHandle, Manager, State};

use crate::glassdeckd::Glassdeckd;
use crate::key_actuations;
use crate::keyboard;
use crate::keyboard_update;
use crate::logged::logged;
use crate::quit::{Busy, Task};
use crate::texts;
use super::{pick, reveal_in_explorer};

/// The keyboard as both its chips and glassdeckd see it.
#[tauri::command]
#[specta::specta]
pub async fn keyboard(glassdeckd: State<'_, Glassdeckd>, running: State<'_, keyboard::Running>) -> Result<keyboard::Keyboard, keyboard::KeyboardError> {
    let (status, running) = (glassdeckd.status().await.ok(), running.inner().clone());
    in_keyboard("looking at the keyboard", move || keyboard::look(&running, status.as_ref())).await
}

/// Updates Glassdeck on the keyboard if `change` is still what's offered; progress arrives as
/// `UpdateProgress`es.
#[tauri::command]
#[specta::specta]
pub async fn update_glassdeck(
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
pub async fn check_update_again(app: AppHandle, running: State<'_, keyboard::Running>) -> Result<(), keyboard::KeyboardError> {
    let busy = Busy::start(&app, Task::KeyboardUpdate);
    let running = running.inner().clone();
    in_keyboard("checking the update", move || keyboard_update::check_again(app, running, busy)).await
}

/// Installs the last update again, when the keyboard still runs another build; progress arrives as
/// `UpdateProgress`es.
#[tauri::command]
#[specta::specta]
pub async fn send_update_again(app: AppHandle, running: State<'_, keyboard::Running>) -> Result<(), keyboard::KeyboardError> {
    let busy = Busy::start(&app, Task::KeyboardUpdate);
    let running = running.inner().clone();
    in_keyboard("sending the update again", move || keyboard_update::send_again(app, running, busy)).await
}

#[tauri::command]
#[specta::specta]
pub fn default_backups_folder() -> Result<String, keyboard::KeyboardError> {
    keyboard::default_backups().map(|p| p.display().to_string())
}

/// Asks for a folder to keep keyboard backups in. `None` when the dialog is cancelled.
#[tauri::command]
#[specta::specta]
pub async fn pick_backups_folder(app: AppHandle) -> Result<Option<String>, keyboard::KeyboardError> {
    let picked = pick(app, |dialog| dialog.blocking_pick_folder()).await?;
    Ok(picked.map(|p| p.display().to_string()))
}

#[tauri::command]
#[specta::specta]
pub async fn keyboard_backups(listed: State<'_, keyboard::ListedBackups>, folder: String) -> Result<Vec<keyboard::BackupSummary>, keyboard::KeyboardError> {
    let backups = in_keyboard("listing the backups", move || keyboard::list(Path::new(&folder))).await?;
    listed.replace(&backups);
    Ok(backups)
}

/// Starts backing up the keyboard into `folder`; progress arrives as `SetupUpdate`s.
#[tauri::command]
#[specta::specta]
pub async fn back_up_keyboard(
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
pub fn backup_updates(updates: State<'_, keyboard::BackupUpdates>) -> Vec<keyboard::SetupUpdate> {
    updates.so_far()
}

#[tauri::command]
#[specta::specta]
pub fn install_glassdeck() -> Result<(), keyboard::KeyboardError> {
    Err(keyboard::KeyboardError::InstallNotReady)
}

/// Checks the backup a restore would use in full; restoring itself isn't built yet.
#[tauri::command]
#[specta::specta]
pub async fn restore_flux_software(backup: String) -> Result<(), keyboard::KeyboardError> {
    in_keyboard("checking the backup", move || keyboard::check_for_restore(Path::new(&backup))).await?;
    Err(keyboard::KeyboardError::RestoreNotReady)
}

/// Restarts the key scanner from its boot ROM, and waits for its firmware to answer.
#[tauri::command]
#[specta::specta]
pub async fn restart_key_scanner(running: State<'_, keyboard::Running>) -> Result<(), keyboard::KeyboardError> {
    let running = running.inner().clone();
    in_keyboard("restarting the key scanner", move || keyboard::restart_scanner(&running)).await
}

/// Each key's travel, read from the key scanner's RAM.
#[tauri::command]
#[specta::specta]
pub async fn key_travel(running: State<'_, keyboard::Running>) -> Result<keyboard::TravelRead, keyboard::KeyboardError> {
    let running = running.inner().clone();
    in_keyboard("reading key travel", move || keyboard::key_travel(&running)).await
}

/// Moves a key's actuation point, in the key scanner's RAM, or back to the keymap's with `None`.
#[tauri::command]
#[specta::specta]
pub async fn set_key_actuation(app: AppHandle, key: u8, to: Option<u16>) -> Result<(), keyboard::KeyboardError> {
    in_keyboard("moving the actuation point", move || {
        keyboard::set_key_actuation(&app.state::<keyboard::Running>(), &app.state::<key_actuations::KeyActuations>(), key, to)
    })
    .await
}

/// Asks for a backup made elsewhere: a zip, or with `folder`, a backup folder. `None` when the
/// dialog is cancelled.
#[tauri::command]
#[specta::specta]
pub async fn pick_backup(app: AppHandle, folder: bool) -> Result<Option<String>, keyboard::KeyboardError> {
    let picked = pick(app, move |dialog| if folder { dialog.blocking_pick_folder() } else { dialog.add_filter(texts::BACKUP_FILES, &["zip"]).blocking_pick_file() }).await?;
    Ok(picked.map(|p| p.display().to_string()))
}

/// Checks a backup made elsewhere and adds it to `folder`. `serial` is the plugged-in keyboard's,
/// if one is: a backup of another keyboard is refused then.
#[tauri::command]
#[specta::specta]
pub async fn import_backup(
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
pub async fn export_backup(app: AppHandle, file: String) -> Result<Option<String>, keyboard::KeyboardError> {
    let source = PathBuf::from(&file);
    let name = source.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let Some(target) = pick(app, move |dialog| dialog.set_file_name(&name).add_filter(texts::BACKUP_FILES, &["zip"]).blocking_save_file()).await? else {
        return Ok(None);
    };
    in_keyboard("exporting the backup", move || {
        std::fs::copy(&source, &target).with_context(|| format!("copying {} to {}", source.display(), target.display())).map_err(keyboard::failed("exporting the backup"))?;
        Ok(Some(target.display().to_string()))
    })
    .await
}

/// Downloads Glassdeck's logs from the keyboard into a zip the user picks. `None` when the dialog is cancelled.
#[tauri::command]
#[specta::specta]
pub async fn save_keyboard_logs(app: AppHandle, running: State<'_, keyboard::Running>) -> Result<Option<String>, keyboard::KeyboardError> {
    let name = format!("glassdeck-keyboard-logs-{}.zip", chrono::Local::now().format("%Y-%m-%d-%H%M"));
    let Some(target) = pick(app, move |dialog| dialog.set_file_name(&name).add_filter(texts::ZIP_FILES, &["zip"]).blocking_save_file()).await? else {
        return Ok(None);
    };
    let running = running.inner().clone();
    in_keyboard("saving the keyboard's logs", move || {
        keyboard::save_logs(&running, &target)?;
        Ok(Some(target.display().to_string()))
    })
    .await
}

pub(crate) const KEEP_KEY_ACTUATIONS_EVERY: std::time::Duration = std::time::Duration::from_secs(3);

/// Sends moved actuation points the key scanner lost, for as long as the app runs.
pub(crate) fn keep_key_actuations(app: AppHandle) {
    std::thread::spawn(move || {
        loop {
            std::thread::sleep(KEEP_KEY_ACTUATIONS_EVERY);
            // What fails is logged where it happens, and the next round tries again
            let _ = keyboard::keep_key_actuations(&app.state::<keyboard::Running>(), &app.state::<key_actuations::KeyActuations>());
        }
    });
}

/// Runs a keyboard call off the async runtime; `doing` names it if the call can't finish.
pub(crate) async fn in_keyboard<T: Send + 'static>(doing: &str, call: impl FnOnce() -> Result<T, keyboard::KeyboardError> + Send + 'static) -> Result<T, keyboard::KeyboardError> {
    tauri::async_runtime::spawn_blocking(call)
        .await
        .map_err(|e| logged(doing, &e.into(), keyboard::KeyboardError::Failed))?
}

/// Shows the backup's zip selected in Explorer.
#[tauri::command]
#[specta::specta]
pub fn reveal_backup(listed: State<'_, keyboard::ListedBackups>, file: String) -> Result<(), keyboard::KeyboardError> {
    let backup = listed.find(&file)?;
    reveal_in_explorer(&backup).map_err(|e| logged("showing the backup in Explorer", &e.into(), keyboard::KeyboardError::Failed))
}
