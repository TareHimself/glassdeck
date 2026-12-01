//! Updating Glassdeck on the keyboard, with the package that comes with the app. glassdeck-setup does
//! it, as it does for the CLI. Its stages reach the frontend as [`UpdateProgress`]es.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::SystemTime;

use anyhow::{Context, Result, bail};
use glassdeck_api::HostVersions;
use glassdeck_package::ApiVersion;
use glassdeck_package::keyboard_build::{BuildId, Versions};
use glassdeck_setup::Note;
use glassdeck_setup::bridge::{self, Bridge};
use glassdeck_setup::offer::{Change, Offer, offer};
use glassdeck_setup::update::{self, Event, Failure, Stage, Store, Update, UsbKeyboard, Waits};
use serde::{Deserialize, Serialize};
use specta::Type;
use tauri::AppHandle;
use tauri_specta::Event as _;

use crate::keyboard::{KeyboardError, Running, packages_dir};
use crate::quit::Busy;

const PACKAGE: &str = "glassdeck-bootstrap.ipk";

/// What the app can do about Glassdeck on the keyboard, as glassdeck-setup's [`Offer`].
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum GlassdeckOffer {
    Unfinished,
    UpToDate,
    Replug,
    Starting,
    AppIsOlder,
    GlassdeckdFirst,
    Update { change: UpdateChange },
    /// Why it can't tell, such as when the app has no package.
    Unknown { reason: String },
}

/// The update the user is shown, which they send back to accept it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(deny_unknown_fields)]
pub struct UpdateChange {
    pub from: Option<String>,
    pub to: String,
    pub versions_change: bool,
    pub apply_again: bool,
    pub can_go_back: bool,
}

impl From<Change> for UpdateChange {
    fn from(Change { from, to, versions_change, apply_again, can_go_back }: Change) -> Self {
        Self { from: from.map(String::from), to: to.into(), versions_change, apply_again, can_go_back }
    }
}

impl TryFrom<UpdateChange> for Change {
    type Error = anyhow::Error;

    fn try_from(UpdateChange { from, to, versions_change, apply_again, can_go_back }: UpdateChange) -> Result<Self> {
        Ok(Self { from: from.as_deref().map(BuildId::parse).transpose()?, to: BuildId::parse(&to)?, versions_change, apply_again, can_go_back })
    }
}

impl From<Offer> for GlassdeckOffer {
    fn from(offer: Offer) -> Self {
        match offer {
            Offer::Unfinished => Self::Unfinished,
            Offer::UpToDate | Offer::Replaced => Self::UpToDate,
            Offer::Replug => Self::Replug,
            Offer::Starting => Self::Starting,
            Offer::AppIsOlder => Self::AppIsOlder,
            Offer::GlassdeckdFirst => Self::GlassdeckdFirst,
            Offer::Update(change) => Self::Update { change: change.into() },
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum UpdateStage {
    Checking,
    Uploading,
    Starting,
    StayingUp,
}

impl From<Stage> for UpdateStage {
    fn from(stage: Stage) -> Self {
        match stage {
            Stage::Checking => Self::Checking,
            Stage::Uploading => Self::Uploading,
            Stage::Starting => Self::Starting,
            Stage::StayingUp => Self::StayingUp,
        }
    }
}

#[derive(Clone, Debug, Serialize, Type, tauri_specta::Event)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum UpdateProgress {
    Stage { stage: UpdateStage },
    /// How far the upload has got.
    Sent { text: String },
    Finished,
    Failed { stage: UpdateStage, nothing_changed: bool, reason: String },
}

/// The package that comes with the app, read again only when its file changes.
fn package() -> Result<Arc<Update>> {
    type Read = (PathBuf, SystemTime, u64, Arc<Update>);
    static LAST: Mutex<Option<Read>> = Mutex::new(None);
    let path = packages_dir()?.join(PACKAGE);
    let file = std::fs::metadata(&path).with_context(|| format!("finding the keyboard's package, {}", path.display()))?;
    let (modified, len) = (file.modified()?, file.len());
    let mut last = LAST.lock().unwrap_or_else(PoisonError::into_inner);
    if let Some((from, at, size, update)) = &*last
        && *from == path
        && *at == modified
        && *size == len
    {
        return Ok(Arc::clone(update));
    }
    let update = Arc::new(read_package(&path)?);
    *last = Some((path, modified, len, Arc::clone(&update)));
    Ok(update)
}

fn read_package(path: &Path) -> Result<Update> {
    let update = Update::read(path)?;
    if update.build().versions != Versions::CURRENT {
        bail!("the keyboard's package isn't from this version of the app");
    }
    Ok(update)
}

fn parse_versions(versions: &HostVersions) -> Result<Versions> {
    let HostVersions { link, board, canvas, murrine, api } = versions;
    Ok(Versions { link: *link, board: *board, canvas: *canvas, murrine: *murrine, api: ApiVersion::parse(api)? })
}

/// What the app can do, after recording an unconfirmed update that has since worked. Whoever calls
/// this has the turn.
pub fn look(bridge: &mut Bridge, glassdeckd: Option<&HostVersions>) -> GlassdeckOffer {
    let mut looked = || -> Result<Offer> {
        let reported = bridge::running(bridge)?;
        let store = Store::shared()?;
        update::settle(&store, &reported)?;
        offer(&store, package()?.build(), &reported, glassdeckd.map(parse_versions).transpose()?.as_ref())
    };
    looked().map_or_else(|e| GlassdeckOffer::Unknown { reason: format!("{e:#}") }, Into::into)
}

/// Starts the update the user accepted. How it goes arrives as [`UpdateProgress`]es.
pub fn start(app: AppHandle, running: Running, accepted: UpdateChange, glassdeckd: Option<HostVersions>, busy: Busy) -> Result<(), KeyboardError> {
    let accepted = Change::try_from(accepted).map_err(failed)?;
    let glassdeckd = glassdeckd.as_ref().map(parse_versions).transpose().map_err(failed)?;
    let package = package().map_err(failed)?;
    let store = Store::shared().map_err(failed)?;
    run(app, running, busy, move |on_event| {
        update::update_accepted(&mut UsbKeyboard::default(), &store, &package, &accepted, glassdeckd.as_ref(), Waits::default(), on_event)
    })
}

/// Carries on confirming the last update, without installing it again.
pub fn check_again(app: AppHandle, running: Running, busy: Busy) -> Result<(), KeyboardError> {
    let store = Store::shared().map_err(failed)?;
    run(app, running, busy, move |on_event| update::check_again(&mut UsbKeyboard::default(), &store, Waits::default(), on_event))
}

fn run(app: AppHandle, running: Running, busy: Busy, update: impl FnOnce(update::Events) -> Result<(), Failure> + Send + 'static) -> Result<(), KeyboardError> {
    let using = running.start()?;
    let emit = move |progress: UpdateProgress| {
        if let Err(e) = progress.emit(&app) {
            eprintln!("emitting an update's progress: {e}");
        }
    };
    std::thread::Builder::new()
        .name("keyboard update".into())
        .spawn(move || {
            let result = update(&mut |event| match event {
                Event::Stage(stage) => emit(UpdateProgress::Stage { stage: stage.into() }),
                Event::Note(Note::Progress(text)) => emit(UpdateProgress::Sent { text }),
                Event::Note(Note::Said(text)) => println!("keyboard update: {text}"),
            });
            // The frontend looks at the keyboard again once it's over.
            drop(using);
            let completed = result.is_ok();
            emit(ended(result));
            if completed {
                busy.completed();
            }
        })
        .map(|_| ())
        .map_err(|e| KeyboardError::Failed { reason: format!("starting the update: {e}") })
}

fn ended(result: Result<(), Failure>) -> UpdateProgress {
    match result {
        Ok(()) => UpdateProgress::Finished,
        Err(failure) => {
            eprintln!("error: updating the keyboard: {:#}", failure.why);
            UpdateProgress::Failed { stage: failure.at.into(), nothing_changed: failure.nothing_changed(), reason: format!("{:#}", failure.why) }
        }
    }
}

fn failed(e: anyhow::Error) -> KeyboardError {
    KeyboardError::Failed { reason: format!("{e:#}") }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_accepted_update_comes_back_as_it_was_shown() {
        let change = Change {
            from: Some(BuildId::parse("00000000000000aa").unwrap()),
            to: BuildId::parse("00000000000000bb").unwrap(),
            versions_change: true,
            apply_again: false,
            can_go_back: true,
        };
        let shown = UpdateChange::from(change.clone());
        assert_eq!(Change::try_from(shown.clone()).unwrap(), change);
        assert!(Change::try_from(UpdateChange { to: "../elsewhere".into(), ..shown }).is_err());
    }

    #[test]
    fn glassdeckds_versions_are_read_back() {
        let Versions { link, board, canvas, murrine, api } = Versions::CURRENT;
        let sent = HostVersions { link, board, canvas, murrine, api: api.to_string() };
        assert_eq!(parse_versions(&sent).unwrap(), Versions::CURRENT);
        assert!(parse_versions(&HostVersions { api: "new".into(), ..sent }).is_err());
    }
}
