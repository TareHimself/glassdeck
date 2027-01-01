//! Checking, formatting and language servers for a package's scripts.

use std::path::Path;

use glassdeck_luau_check::LuauChecker;
use glassdeck_package::PackageType;
use glassdeck_slang::pack::{self, CheckedScripts};
use glassdeck_slang::types::HalfTypes;
use serde::Serialize;
use specta::Type;
use tauri::State;

use crate::format;
use crate::library::{self, LibraryError};
use crate::logged::logged;
use crate::lsp;
use crate::native::native_libraries;
use super::in_library;

/// Starts the language server an editor tab needs, working in the package's library folder.
#[tauri::command]
#[specta::specta]
pub async fn lsp_start(sessions: State<'_, lsp::Sessions>, types: State<'_, lsp::PackageTypes>, server: lsp::LspServer, id: String) -> Result<lsp::LspStarted, lsp::LspError> {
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
pub async fn lsp_send(sessions: State<'_, lsp::Sessions>, session: lsp::LspSession, message: String) -> Result<(), lsp::LspError> {
    sessions.send(session, &message)
}

#[tauri::command]
#[specta::specta]
pub async fn lsp_stop(sessions: State<'_, lsp::Sessions>, session: lsp::LspSession) -> Result<(), lsp::LspError> {
    sessions.stop(session)
}

/// What checking a widget found, each problem as "name:line:column: message", and how many scripts it checked.
#[derive(Clone, Debug, Serialize, Type)]
pub struct WidgetCheck {
    pub problems: Vec<String>,
    pub checked: u32,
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
pub async fn refresh_half_types(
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
    known.set_halves(id, &folder, halves).map_err(library::internal("saving the types for a package's scripts"))?;
    Ok(problems)
}

/// A Luau script formatted the repo's way, for the editors to save.
#[tauri::command]
#[specta::specta]
pub fn format_luau(text: String) -> Result<String, format::FormatError> {
    format::format_luau(&text)
}

/// Type-checks the widget's `config.luau` and `host.luau` as saved, skipping blank ones.
#[tauri::command]
#[specta::specta]
pub async fn check_widget(known: State<'_, lsp::PackageTypes>, id: String) -> Result<WidgetCheck, LibraryError> {
    check_scripts(&known, &id, PackageType::Widget, pack::widget_problems).await
}

/// luau-check over a key set's scripts, typed as a key set's.
#[tauri::command]
#[specta::specta]
pub async fn check_key_set(known: State<'_, lsp::PackageTypes>, id: String) -> Result<WidgetCheck, LibraryError> {
    check_scripts(&known, &id, PackageType::KeySet, pack::key_set_problems).await
}

/// luau-check over a layer's scripts, typed by its sub-layers' names.
#[tauri::command]
#[specta::specta]
pub async fn check_layer(known: State<'_, lsp::PackageTypes>, id: String) -> Result<WidgetCheck, LibraryError> {
    check_scripts(&known, &id, PackageType::Layer, pack::layer_problems).await
}

/// luau-check over a controller's scripts, typed as a controller's.
#[tauri::command]
#[specta::specta]
pub async fn check_controller(known: State<'_, lsp::PackageTypes>, id: String) -> Result<WidgetCheck, LibraryError> {
    check_scripts(&known, &id, PackageType::Controller, pack::controller_problems).await
}

/// Checks a package's saved scripts, and tells its language servers the types it was checked with.
async fn check_scripts(
    known: &lsp::PackageTypes,
    id: &str,
    kind: PackageType,
    problems: fn(&LuauChecker, &Path) -> anyhow::Result<CheckedScripts>,
) -> Result<WidgetCheck, LibraryError> {
    let id = library::parse_id(id)?;
    let package = id.clone();
    let checked = in_library(move |root| {
        let folder = library::typed_folder(root, &package, kind)?;
        let luau = LuauChecker::load(&native_libraries()?).map_err(library::checker_unavailable)?;
        problems(&luau, &folder).map_err(library::checker_unavailable)
    })
    .await?;
    known.set(id, checked.types);
    Ok(WidgetCheck { problems: checked.check.lines(), checked: checked.check.checked.len() as u32 })
}
