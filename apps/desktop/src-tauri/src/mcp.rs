//! What an AI can ask the running app through `glassdeck mcp`.

mod packages;
mod script_api;
mod server;
#[cfg(test)]
mod tests;

use anyhow::Result;
use glassdeck_mcp::Call;
use glassdeck_paths::DataFolder;
use serde_json::Value;

use crate::check::{Folders, check};
use crate::native::native_libraries;

/// Starts answering in the background. The app works without this, so a failure only goes to the log.
pub fn start(data: &DataFolder) {
    // `native_libraries` logs why it fails.
    let Ok(native) = native_libraries() else { return };
    let folders = Folders { library: data.library(), native, scratch: std::env::temp_dir().join(format!("glassdeck-mcp-{}", std::process::id())) };
    let file = data.mcp();
    tauri::async_runtime::spawn(async move {
        if let Err(e) = server::serve(folders, &file).await {
            eprintln!("error: answering `glassdeck mcp`: {e:#}");
        }
    });
}

fn answer(call: &Call, folders: &Folders) -> Result<Value> {
    Ok(match call {
        Call::List {} => serde_json::to_value(packages::list(&folders.library)?),
        Call::Read { id } => serde_json::to_value(packages::read(&folders.library, id)?),
        Call::ApiTypes { kind } => serde_json::to_value(script_api::api_types(*kind, &folders.scratch)?),
        Call::Check { target } => serde_json::to_value(check(target, folders)?),
    }?)
}
