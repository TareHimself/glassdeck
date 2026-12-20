//! The app's own commands: its settings, quitting and its log.

use glassdeck_paths::DataFolder;
use tauri::{AppHandle, State};

use crate::logged::{self, logged};
use crate::quit::{self, Quit, QuitState};
use crate::settings::{AppSettings, Settings, SettingsError};
use super::reveal_in_explorer;

#[tauri::command]
#[specta::specta]
pub fn settings(settings: State<'_, Settings>) -> Result<AppSettings, SettingsError> {
    settings.get()
}

#[tauri::command]
#[specta::specta]
pub fn save_settings(settings: State<'_, Settings>, changed: AppSettings) -> Result<(), SettingsError> {
    settings.save(changed)
}

/// What to show about quitting. Changes arrive as `QuitState`s.
#[tauri::command]
#[specta::specta]
pub fn quit_state(quit: State<'_, Quit>) -> QuitState {
    quit.state()
}

#[tauri::command]
#[specta::specta]
pub fn quit_app(app: AppHandle) {
    quit::ask(&app);
}

#[tauri::command]
#[specta::specta]
pub fn keep_open(app: AppHandle) {
    quit::keep_open(&app);
}

/// Shows the app's log selected in Explorer.
#[tauri::command]
#[specta::specta]
pub fn reveal_app_log() -> Result<(), logged::AppLogError> {
    let data = DataFolder::find().map_err(|e| logged("finding the app's folder", &e.into(), logged::AppLogError::Failed))?;
    let file = logged::app_log(&data.logs())?;
    reveal_in_explorer(&file).map_err(|e| logged("showing the app log in Explorer", &e.into(), logged::AppLogError::Failed))
}
