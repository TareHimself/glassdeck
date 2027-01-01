//! The commands the frontend calls, by what they're about, and what they share.

pub mod app;
pub mod backgrounds;
pub mod effects;
pub mod key_layers;
pub mod keyboard;
pub mod packages;
pub mod resources;
pub mod scripts;
pub mod theme;

use crate::logged::logged;
use crate::library::LibraryError;
use std::path::{Path, PathBuf};
use tauri::{AppHandle, Manager};
use tauri_plugin_dialog::{DialogExt, FileDialogBuilder, FilePath};

/// Runs a library call off the async runtime, with the library's folder.
pub(crate) async fn in_library<T: Send + 'static>(call: impl FnOnce(&Path) -> Result<T, LibraryError> + Send + 'static) -> Result<T, LibraryError> {
    tauri::async_runtime::spawn_blocking(move || call(&crate::library::root()?))
        .await
        .map_err(crate::library::internal("running a library call"))?
}

/// A file dialog that couldn't be shown or gave a path that isn't a file's, as opposed to one that was cancelled.
pub(crate) struct PickFailed(anyhow::Error);

impl From<PickFailed> for LibraryError {
    fn from(PickFailed(why): PickFailed) -> Self {
        crate::library::failed(crate::library::LibraryTask::PickFile)(why)
    }
}

impl From<PickFailed> for crate::keyboard::KeyboardError {
    fn from(PickFailed(why): PickFailed) -> Self {
        logged("picking a file", &why, crate::keyboard::KeyboardError::Failed)
    }
}

/// Shows a file dialog off the async runtime, which it would block.
pub(crate) async fn in_dialog<T: Send + 'static>(app: AppHandle, show: impl FnOnce(FileDialogBuilder<tauri::Wry>) -> T + Send + 'static) -> Result<T, PickFailed> {
    tauri::async_runtime::spawn_blocking(move || show(app.dialog().file())).await.map_err(|e| PickFailed(anyhow::Error::from(e).context("the file dialog")))
}

pub(crate) fn path_of(picked: FilePath) -> Result<PathBuf, PickFailed> {
    picked.into_path().map_err(|e| PickFailed(anyhow::Error::from(e).context("the picked file")))
}

/// The path picked in a file dialog, or `None` when it was cancelled.
pub(crate) async fn pick(app: AppHandle, show: impl FnOnce(FileDialogBuilder<tauri::Wry>) -> Option<FilePath> + Send + 'static) -> Result<Option<PathBuf>, PickFailed> {
    in_dialog(app, show).await?.map(path_of).transpose()
}

/// Explorer's argument to select `path`. A `"` would end the quoted path and start another argument; no Windows path has one.
pub(crate) fn select_argument(path: &Path) -> std::io::Result<String> {
    let path = path.display().to_string();
    if path.contains('"') {
        return Err(std::io::Error::new(std::io::ErrorKind::InvalidInput, format!("{path:?} isn't a valid path, because it has a quote in it")));
    }
    Ok(format!("/select,\"{path}\""))
}

/// Opens Explorer with `path` selected. Explorer only reads `/select,"path"`, which `Command::arg` can't write: it
/// quotes the whole argument once the path has a space.
#[cfg(windows)]
pub(crate) fn reveal_in_explorer(path: &Path) -> std::io::Result<()> {
    use std::os::windows::process::CommandExt;
    std::process::Command::new("explorer").raw_arg(select_argument(path)?).spawn().map(|_| ())
}

#[cfg(not(windows))]
pub(crate) fn reveal_in_explorer(_path: &Path) -> std::io::Result<()> {
    Err(std::io::Error::new(std::io::ErrorKind::Unsupported, "Explorer is only on Windows"))
}

/// Lets the webview load `file` through the asset protocol, whose scope starts empty.
pub(crate) fn allow_file(app: &AppHandle, file: &Path) -> Result<(), LibraryError> {
    app.asset_protocol_scope().allow_file(file).map_err(crate::library::internal(&format!("allowing {} for the app to show", file.display())))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_path_with_a_quote_is_never_handed_to_explorer() {
        assert_eq!(select_argument(Path::new("C:\\my backups\\one.zip")).unwrap(), "/select,\"C:\\my backups\\one.zip\"");
        assert!(select_argument(Path::new("C:\\backups\\one.zip\" /e,C:\\Windows")).is_err());
    }
}
