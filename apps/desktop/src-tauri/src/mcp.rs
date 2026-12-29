//! What an AI can ask the running app through `glassdeck mcp`.

mod keyboard;
mod packages;
mod script_api;
mod script_log;
mod server;
#[cfg(test)]
mod tests;

use anyhow::{Result, anyhow};
use glassdeck_api::ScriptLog;
use glassdeck_mcp::Call;
use glassdeck_paths::DataFolder;
use serde::Serialize;
use serde_json::Value;
use specta::Type;
use tauri::{AppHandle, Manager};
use tauri_specta::Event;

use crate::check::{Folders, check};
use crate::glassdeckd::{Glassdeckd, GlassdeckdError};
use crate::native::native_libraries;
use crate::controller_test::test_controller;
use crate::picture::{keyboard_picture, picture, run};
use crate::projects::{self, AppliedSetup, ItemId, RunningApp};
use script_log::applied_log;
use crate::stills::Stills;
use crate::videos::Conversions;

/// An import put these packages and layers in the library.
#[derive(Clone, Debug, Serialize, Type, Event)]
pub struct LibraryChanged {
    pub ids: Vec<String>,
}

impl RunningApp for AppHandle {
    fn check_idle(&self, id: &ItemId) -> Result<()> {
        self.state::<Conversions>().check_done(id.as_str()).map_err(|_| anyhow!("Glassdeck is still converting the video of {id}. Try again when it's done"))
    }

    fn applied(&self) -> Result<AppliedSetup> {
        let glassdeckd = self.state::<Glassdeckd>();
        let answers = async {
            let (theme, status) = (glassdeckd.theme().await?, glassdeckd.status().await?);
            Ok(AppliedSetup { theme, copies: status.applied, problem: status.theme_problem })
        };
        tauri::async_runtime::block_on(answers).map_err(|e| not_known("what the keyboard shows", &e))
    }

    fn script_log(&self) -> Result<ScriptLog> {
        tauri::async_runtime::block_on(self.state::<Glassdeckd>().script_log()).map_err(|e| not_known("what the applied scripts printed", &e))
    }

    fn library_changed(&self, ids: &[ItemId]) {
        for id in ids.iter().filter(|id| matches!(id, ItemId::Package(_))) {
            self.state::<Stills>().request(id.as_str().to_owned());
        }
        if let Err(e) = (LibraryChanged { ids: ids.iter().map(|id| id.as_str().to_owned()).collect() }).emit(self) {
            eprintln!("emitting what an import changed: {e}");
        }
    }
}

/// What an AI is told when glassdeckd doesn't answer.
fn not_known(what: &str, why: &GlassdeckdError) -> anyhow::Error {
    let why = match why {
        GlassdeckdError::NotRunning => "glassdeckd isn't running".to_owned(),
        other => format!("glassdeckd didn't answer as it should ({other:?})"),
    };
    anyhow!("{why}, so {what} isn't known")
}

/// Starts answering in the background. The app works without this, so a failure only goes to the log.
pub fn start(app: AppHandle, data: &DataFolder) {
    // `native_libraries` logs why it fails.
    let Ok(native) = native_libraries() else { return };
    let folders = Folders { library: data.library(), native, scratch: std::env::temp_dir().join(format!("glassdeck-mcp-{}", std::process::id())) };
    let file = data.mcp();
    tauri::async_runtime::spawn(async move {
        if let Err(e) = server::serve(Answers { folders, app: Box::new(app) }, &file).await {
            eprintln!("error: answering `glassdeck mcp`: {e:#}");
        }
    });
}

/// What the tools work on.
struct Answers {
    folders: Folders,
    app: Box<dyn RunningApp>,
}

fn answer(call: &Call, Answers { folders, app }: &Answers) -> Result<Value> {
    Ok(match call {
        Call::List {} => serde_json::to_value(packages::list(&folders.library)?),
        Call::Read { id } => serde_json::to_value(packages::read(&folders.library, id)?),
        Call::ApiTypes { kind } => serde_json::to_value(script_api::api_types(*kind, &folders.scratch)?),
        Call::Check { target } => serde_json::to_value(check(target, folders)?),
        Call::Make { folder, kind, title, id } => serde_json::to_value(projects::make(folder, *kind, title, id.as_deref(), folders)?),
        Call::Copy { folder, ids } => serde_json::to_value(projects::copy(folder, ids, &folders.library, app.as_ref())?),
        Call::Keyboard {} => serde_json::to_value(keyboard::applied_keyboard(&folders.library, app.as_ref())?),
        Call::Picture(asked) => serde_json::to_value(picture(asked, folders)?),
        Call::KeyboardPicture(asked) => serde_json::to_value(keyboard_picture(asked, folders, app.as_ref())?),
        Call::Run(asked) => serde_json::to_value(run(asked, folders)?),
        Call::TestController(asked) => serde_json::to_value(test_controller(asked, folders, app.as_ref())?),
        Call::ScriptLog {} => serde_json::to_value(applied_log(app.as_ref())?),
        Call::Import { folder, replace } => serde_json::to_value(projects::import(folder, replace, folders, app.as_ref())?),
    }?)
}
