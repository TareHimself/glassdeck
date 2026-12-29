//! What an AI can ask the running app through `glassdeck mcp`.

mod keyboard;
mod packages;
mod script_api;
mod script_log;
mod server;
#[cfg(test)]
mod tests;

use std::collections::BTreeSet;

use anyhow::{Result, anyhow};
use glassdeck_api::{KeyboardLink, ScriptLog, Theme};
use glassdeck_mcp::Call;
use glassdeck_paths::DataFolder;
use serde::Serialize;
use serde_json::Value;
use specta::Type;
use tauri::{AppHandle, Manager};
use tauri_specta::Event;

use crate::apply_request::{ApplyQuestion, OpenQuestion, ask_to_apply};
use crate::check::{Folders, check};
use crate::glassdeckd::{Glassdeckd, GlassdeckdError};
use crate::keyboard::{Keyboard, KeyboardError, Running, look};
use crate::native::native_libraries;
use crate::boards::{Workshop, build_ahead};
use crate::commands::theme::outbox;
use crate::controller_test::test_controller;
use crate::copies::LibraryCopies;
use crate::library::{LibraryError, data};
use crate::picture::{keyboard_picture, picture, run};
use crate::projects::{self, AppliedSetup, ItemId, RunningApp};
use script_log::applied_log;
use crate::stills::Stills;
use crate::tray;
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

    fn check_can_apply(&self) -> Result<()> {
        let status = tauri::async_runtime::block_on(self.state::<Glassdeckd>().status()).ok();
        why_not_apply(&look(&self.state::<Running>(), status.as_ref())).map_or(Ok(()), |why| Err(anyhow!(why)))
    }

    fn keyboard_link(&self) -> Result<KeyboardLink> {
        let status = tauri::async_runtime::block_on(self.state::<Glassdeckd>().status());
        status.map(|status| status.link.connection).map_err(|e| not_known("whether the keyboard is connected", &e))
    }

    fn build(&self, theme: &Theme, packages: &BTreeSet<String>) -> Result<()> {
        let folders = data().and_then(|data| Ok((data.library(), outbox()?, native_libraries()?)));
        let (library, outbox, native) = folders.map_err(|e| anyhow!("the app's folders couldn't be opened ({e:?})"))?;
        let workshop = Workshop::open(&library, outbox, native, self.state::<LibraryCopies>().inner().clone());
        build_ahead(theme, packages, workshop.map_err(|e| anyhow!("what builds for the keyboard couldn't start ({e:?})"))?)
    }

    fn open_question(&self) -> &OpenQuestion {
        self.state::<OpenQuestion>().inner()
    }

    fn show_question(&self, question: &ApplyQuestion) {
        if let Err(e) = question.emit(self) {
            eprintln!("emitting what an AI asks to apply: {e}");
        }
        tray::show(self);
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

/// A keyboard that isn't there, or that a look couldn't read, may still take it, so only the user's click tells.
fn why_not_apply(keyboard: &Result<Keyboard, KeyboardError>) -> Option<&'static str> {
    match keyboard {
        Ok(Keyboard::Flux { .. }) => Some("Glassdeck isn't set up on the keyboard yet. The user does that on the Keyboard page of the app"),
        Err(KeyboardError::Busy | KeyboardError::InUse) => Some("the keyboard is being updated or backed up. Ask again when that's done"),
        _ => None,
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

/// What the tools read and build in.
pub fn folders(data: &DataFolder) -> Result<Folders, LibraryError> {
    Ok(Folders { library: data.library(), native: native_libraries()?, scratch: std::env::temp_dir().join(format!("glassdeck-mcp-{}", std::process::id())) })
}

/// Starts answering in the background. The app works without this, so a failure only goes to the log.
pub fn start(app: AppHandle, data: &DataFolder) {
    // `native_libraries` logs why it fails.
    let Ok(folders) = folders(data) else { return };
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
        Call::AskToApply(asked) => serde_json::to_value(ask_to_apply(asked, folders, app.as_ref())?),
        Call::Import { folder, replace } => serde_json::to_value(projects::import(folder, replace, folders, app.as_ref())?),
    }?)
}
