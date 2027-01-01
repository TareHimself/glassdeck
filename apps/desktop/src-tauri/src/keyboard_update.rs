//! Updating Glassdeck on the keyboard, with the package that comes with the app. glassdeck-setup does
//! it, as it does for the CLI. Its stages reach the frontend as [`UpdateProgress`]es.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::SystemTime;

use anyhow::{Context, Result};
use glassdeck_api::HostVersions;
use glassdeck_package::keyboard_build::{Build, BuildApi, BuildId, BuildLink, Versions};
use glassdeck_setup::Note;
use glassdeck_setup::bridge::{self, Bridge, Reported};
use glassdeck_setup::offer::{Change, Offer, offer};
use glassdeck_setup::update::{self, Event, Failure, Stage, Store, Update, UsbKeyboard, Waits};
use serde::{Deserialize, Serialize};
use specta::Type;
use tauri::AppHandle;
use tauri_specta::Event as _;

use crate::keyboard::{KeyboardError, Running, failed, packages_dir};
use crate::logged::logged;
use crate::quit::Busy;

const PACKAGE: &str = "glassdeck-bootstrap.ipk";

/// Glassdeck on the keyboard, and what the app can do about it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type)]
pub struct InstalledGlassdeck {
    /// `None` if the keyboard can't say.
    pub build: Option<GlassdeckBuild>,
    pub offer: GlassdeckOffer,
}

/// A build of Glassdeck for the keyboard, as the page shows it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type)]
pub struct GlassdeckBuild {
    pub id: String,
    pub commit: String,
}

fn installed(reported: &Reported) -> Option<GlassdeckBuild> {
    match reported {
        Reported::Running(running) => Some(GlassdeckBuild { id: running.build.id.clone().into(), commit: running.build.commit.clone() }),
        Reported::Nothing | Reported::Unreadable(_) => None,
    }
}

/// What the app can do about Glassdeck on the keyboard, as glassdeck-setup's [`Offer`].
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum GlassdeckOffer {
    Unfinished { on_another_build: bool },
    UpToDate,
    Replug,
    Starting,
    AppIsOlder,
    /// glassdeckd hasn't said its versions, as while it starts.
    GlassdeckdUnknown,
    GlassdeckdFirst,
    /// `commit` is what `change.to` was built from.
    Update { change: UpdateChange, commit: String },
    /// The package that comes with the app isn't there, or can't be read.
    PackageMissing,
    /// The package that comes with the app was built for another version of it.
    PackageFromOtherVersion,
    /// The keyboard or the update store didn't answer; the log says why.
    CantCheck,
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

impl GlassdeckOffer {
    fn new(offer: Offer, package: &Build) -> Self {
        match offer {
            Offer::Unfinished { on_another_build } => Self::Unfinished { on_another_build },
            Offer::UpToDate => Self::UpToDate,
            Offer::Replug => Self::Replug,
            Offer::Starting => Self::Starting,
            Offer::AppIsOlder | Offer::Replaced => Self::AppIsOlder,
            Offer::GlassdeckdUnknown => Self::GlassdeckdUnknown,
            Offer::GlassdeckdFirst => Self::GlassdeckdFirst,
            Offer::Update(change) => Self::Update { change: change.into(), commit: package.commit.clone() },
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
    Failed { stage: UpdateStage, nothing_changed: bool },
}

/// Why the package that comes with the app can't be used.
enum PackageProblem {
    Missing(anyhow::Error),
    FromOtherVersion,
}

/// The package that comes with the app, read again only when its file changes.
fn package() -> Result<Arc<Update>, PackageProblem> {
    let path = packages_dir().map_err(PackageProblem::Missing)?.join(PACKAGE);
    let update = read_if_changed(&path).map_err(PackageProblem::Missing)?;
    if update.build().versions != Versions::CURRENT {
        return Err(PackageProblem::FromOtherVersion);
    }
    Ok(update)
}

fn read_if_changed(path: &Path) -> Result<Arc<Update>> {
    type Read = (PathBuf, SystemTime, u64, Arc<Update>);
    static LAST: Mutex<Option<Read>> = Mutex::new(None);
    let file = std::fs::metadata(path).with_context(|| format!("finding the keyboard's package, {}", path.display()))?;
    let (modified, len) = (file.modified()?, file.len());
    let mut last = LAST.lock().unwrap_or_else(PoisonError::into_inner);
    if let Some((from, at, size, update)) = &*last
        && from == path
        && *at == modified
        && *size == len
    {
        return Ok(Arc::clone(update));
    }
    let update = Arc::new(Update::read(path)?);
    *last = Some((path.to_owned(), modified, len, Arc::clone(&update)));
    Ok(update)
}

/// What the offer says when the package can't be used, after logging why.
fn offer_without(problem: PackageProblem) -> GlassdeckOffer {
    match problem {
        PackageProblem::Missing(e) => logged("checking for a keyboard update", &e, GlassdeckOffer::PackageMissing),
        PackageProblem::FromOtherVersion => GlassdeckOffer::PackageFromOtherVersion,
    }
}

fn refused(problem: PackageProblem) -> KeyboardError {
    match problem {
        PackageProblem::Missing(e) => logged("starting a keyboard update", &e, KeyboardError::PackagesMissing),
        PackageProblem::FromOtherVersion => KeyboardError::PackagesMissing,
    }
}

fn parse_versions(versions: &HostVersions) -> Result<Versions> {
    let HostVersions { link, board, canvas, murrine, api } = versions;
    let link = glassdeck_proto::LinkVersion::parse(link).with_context(|| format!("glassdeckd's Link version must be written as release+wire, not {link:?}"))?;
    Ok(Versions { link: BuildLink::Released(link), board: *board, canvas: *canvas, murrine: *murrine, api: BuildApi::parse(api)? })
}

/// What the app can do, after recording an unconfirmed update that has since worked. Whoever calls
/// this has the turn.
pub fn look(bridge: &mut Bridge, glassdeckd: Option<&HostVersions>) -> InstalledGlassdeck {
    let reported = bridge::running(bridge);
    let build = reported.as_ref().ok().and_then(installed);
    let offer = match reported {
        Ok(reported) => look_for_update(&reported, glassdeckd),
        Err(e) => logged("asking the keyboard what it runs", &e, GlassdeckOffer::CantCheck),
    };
    InstalledGlassdeck { build, offer }
}

fn look_for_update(reported: &Reported, glassdeckd: Option<&HostVersions>) -> GlassdeckOffer {
    let package = match package() {
        Ok(package) => package,
        Err(problem) => return offer_without(problem),
    };
    let offered = || -> Result<Offer> {
        let store = Store::shared()?;
        update::settle(&store, reported)?;
        offer(&store, package.build(), reported, glassdeckd.map(parse_versions).transpose()?.as_ref())
    };
    match offered() {
        Ok(offer) => GlassdeckOffer::new(offer, package.build()),
        Err(e) => logged("checking for a keyboard update", &e, GlassdeckOffer::CantCheck),
    }
}

/// Starts the update the user accepted. How it goes arrives as [`UpdateProgress`]es.
pub fn start(app: AppHandle, running: Running, accepted: UpdateChange, glassdeckd: Option<HostVersions>, busy: Busy) -> Result<(), KeyboardError> {
    let accepted = Change::try_from(accepted).map_err(failed("reading the accepted update"))?;
    let glassdeckd = glassdeckd.as_ref().map(parse_versions).transpose().map_err(failed("reading glassdeckd's versions"))?;
    let package = package().map_err(refused)?;
    let store = Store::shared().map_err(failed("opening the keyboard update store"))?;
    run(app, running, busy, move |on_event| {
        update::update_accepted(&mut UsbKeyboard::default(), &store, &package, &accepted, glassdeckd.as_ref(), Waits::default(), on_event)
    })
}

/// Carries on confirming the last update, without installing it again.
pub fn check_again(app: AppHandle, running: Running, busy: Busy) -> Result<(), KeyboardError> {
    let store = Store::shared().map_err(failed("opening the keyboard update store"))?;
    run(app, running, busy, move |on_event| update::check_again(&mut UsbKeyboard::default(), &store, Waits::default(), on_event))
}

/// Installs the last update again, for an upload that never got there.
pub fn send_again(app: AppHandle, running: Running, busy: Busy) -> Result<(), KeyboardError> {
    let store = Store::shared().map_err(failed("opening the keyboard update store"))?;
    run(app, running, busy, move |on_event| update::send_again(&mut UsbKeyboard::default(), &store, Waits::default(), on_event))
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
        .map_err(|e| logged("starting the update", &e.into(), KeyboardError::Failed))
}

fn ended(result: Result<(), Failure>) -> UpdateProgress {
    match result {
        Ok(()) => UpdateProgress::Finished,
        Err(failure) => {
            let failed = UpdateProgress::Failed { stage: failure.at.into(), nothing_changed: failure.nothing_changed() };
            logged("updating the keyboard", &failure.why, failed)
        }
    }
}

#[cfg(test)]
mod tests {
    use glassdeck_package::keyboard_build::{RunState, Running as RunningBuild};

    use super::*;

    fn build(id: &str, commit: &str) -> Build {
        let id = BuildId::parse(id).unwrap();
        Build { startup: id.clone(), id, commit: commit.into(), versions: Versions::CURRENT }
    }

    #[test]
    fn the_installed_build_is_only_known_if_the_keyboard_says() {
        let running = RunningBuild {
            build: build("00000000000000aa", "0123456789ab-changed"),
            run: "run".into(),
            state: RunState::Up,
            started_with: BuildId::parse("00000000000000cc").unwrap(),
        };
        let told = GlassdeckBuild { id: "00000000000000aa".into(), commit: "0123456789ab-changed".into() };
        assert_eq!(installed(&Reported::Running(running)), Some(told));
        assert_eq!(installed(&Reported::Nothing), None);
        assert_eq!(installed(&Reported::Unreadable("newer".into())), None);
    }

    #[test]
    fn an_update_comes_with_the_new_builds_commit() {
        let change = Change {
            from: Some(BuildId::parse("00000000000000aa").unwrap()),
            to: BuildId::parse("00000000000000bb").unwrap(),
            versions_change: false,
            apply_again: false,
            can_go_back: true,
        };
        let offered = GlassdeckOffer::new(Offer::Update(change.clone()), &build("00000000000000bb", "ba9876543210"));
        assert_eq!(offered, GlassdeckOffer::Update { change: change.into(), commit: "ba9876543210".into() });
    }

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
        let sent = HostVersions { link: link.to_string(), board, canvas, murrine, api: api.to_string() };
        assert_eq!(parse_versions(&sent).unwrap(), Versions::CURRENT);
        assert!(parse_versions(&HostVersions { api: "new".into(), ..sent.clone() }).is_err());
        assert!(parse_versions(&HostVersions { link: "18.0".into(), ..sent }).is_err(), "glassdeckd is never an older Link");
    }
}
