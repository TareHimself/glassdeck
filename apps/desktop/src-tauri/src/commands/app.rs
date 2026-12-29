//! The app's own commands: its settings, quitting and its log.

use anyhow::anyhow;
use glassdeck_paths::DataFolder;
use tauri::{AppHandle, Manager, State};

use crate::apply_request::{self, ApplyQuestion, OpenQuestion, PressAnswer, Pressed};
use crate::library;
use crate::logged::{self, logged};
use crate::quit::{self, Quit, QuitState};
use crate::settings::{AppSettings, Settings, SettingsError};
use crate::mcp::folders;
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

/// What an AI asks the user to apply, if anything, for a page that has just loaded. A new one arrives as an
/// `ApplyQuestion`.
#[tauri::command]
#[specta::specta]
pub fn open_apply_question(open: State<'_, OpenQuestion>) -> Option<ApplyQuestion> {
    open.page_loaded()
}

/// What the user pressed in the dialog of the question `id`, for the AI that waits.
#[tauri::command]
#[specta::specta]
pub async fn press_in_apply_question(app: AppHandle, id: u32, pressed: Pressed) -> PressAnswer {
    let pressing = app.clone();
    let folders = || library::data().and_then(|data| folders(&data)).map_err(|e| anyhow!("the app's folders couldn't be opened ({e:?})"));
    let answer = tauri::async_runtime::spawn_blocking(move || apply_request::press(id, pressed, folders, &pressing));
    answer.await.unwrap_or_else(|e| {
        eprintln!("error: answering an AI that asks to apply: {e}");
        PressAnswer { taken: false, open: app.state::<OpenQuestion>().shown() }
    })
}

/// Shows the app's log selected in Explorer.
#[tauri::command]
#[specta::specta]
pub fn reveal_app_log() -> Result<(), logged::AppLogError> {
    let data = DataFolder::find().map_err(|e| logged("finding the app's folder", &e.into(), logged::AppLogError::Failed))?;
    let file = logged::app_log(&data.logs())?;
    reveal_in_explorer(&file).map_err(|e| logged("showing the app log in Explorer", &e.into(), logged::AppLogError::Failed))
}
