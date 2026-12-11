//! The keyboard itself: what it runs (Flux's own software or Glassdeck), and backing it up with
//! glassdeck-setup before Glassdeck goes on. Setup's steps reach the frontend as [`SetupUpdate`]s.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};
use std::sync::atomic::{AtomicBool, Ordering};

use anyhow::Context as _;
use glassdeck_api::{KeyboardLink, Status};
use glassdeck_setup::bridge::{self, Bridge, Package};
use glassdeck_setup::archive::Contents;
use glassdeck_setup::backups::{self, BackedUp, Saved};
use glassdeck_setup::setup::{Event, Packages, Step};
use glassdeck_setup::turn::Turn;
use glassdeck_setup::{Note, scanner};
use serde::Serialize;
use specta::Type;
use tauri::AppHandle;
use tauri_specta::Event as _;

use crate::keyboard_update::{self, InstalledGlassdeck};
use crate::quit::Busy;

const GLASSDECK_FIRMWARE: &str = "glassdeck-scanner ";

/// What the stock bridge on the keyboard's computer reports.
#[derive(Clone, Debug, Serialize, Type)]
pub struct Computer {
    pub bridge: String,
    pub display: String,
    pub free_bytes: u64,
}

/// The keyboard by what it runs, as far as the host can tell. `serial` is the key scanner's USB
/// serial, which names the keyboard's backup folder.
#[derive(Clone, Debug, Serialize, Type)]
#[serde(tag = "software", rename_all = "snake_case")]
pub enum Keyboard {
    /// No keyboard is plugged in, or neither chip answers.
    Absent,
    /// Flux's own firmware and display software: Glassdeck isn't on it yet.
    Flux { serial: Option<String>, firmware: Option<String>, computer: Computer },
    Glassdeck {
        serial: Option<String>,
        firmware: Option<String>,
        computer: Option<Computer>,
        /// `None` if its computer didn't answer, or says Glassdeck's boot guard isn't there.
        glassdeck: Option<InstalledGlassdeck>,
    },
    /// The key scanner answers but the keyboard's computer doesn't, so what it starts can't be told.
    Unknown { serial: Option<String>, firmware: String },
}

/// What the key scanner says about itself.
struct Scanned {
    firmware: String,
    serial: Option<String>,
}

/// What the keyboard's computer says: its versions, and Glassdeck when its boot guard is there.
struct Answered {
    computer: Computer,
    glassdeck: Option<InstalledGlassdeck>,
}

/// Glassdeck when anything shows it: a Link that answers at all (even with another version), the
/// computer's boot guard, or the key scanner's firmware. A Link that doesn't answer shows nothing,
/// since glassdeckd may just not be running; only the computer saying it has no guard means Flux.
/// `link` is `None` when glassdeckd couldn't be asked.
fn told(scanned: Option<Scanned>, answered: Option<Answered>, link: Option<KeyboardLink>) -> Keyboard {
    let link_answers = matches!(link, Some(KeyboardLink::Connected | KeyboardLink::Incompatible { .. }));
    let scanner_is_ours = scanned.as_ref().is_some_and(|s| s.firmware.starts_with(GLASSDECK_FIRMWARE));
    let shows_glassdeck = link_answers || scanner_is_ours;
    let (serial, firmware) = scanned.map_or((None, None), |s| (s.serial, Some(s.firmware)));
    match answered {
        Some(Answered { computer, glassdeck: None }) if !shows_glassdeck => Keyboard::Flux { serial, firmware, computer },
        Some(Answered { computer, glassdeck }) => Keyboard::Glassdeck { serial, firmware, computer: Some(computer), glassdeck },
        None if shows_glassdeck => Keyboard::Glassdeck { serial, firmware, computer: None, glassdeck: None },
        None => match firmware {
            Some(firmware) => Keyboard::Unknown { serial, firmware },
            None => Keyboard::Absent,
        },
    }
}

/// Asks both chips over USB. A chip that doesn't answer is left out rather than failing the rest.
/// `glassdeckd` is its status, or `None` when it couldn't be asked.
pub fn look(running: &Running, glassdeckd: Option<&Status>) -> Result<Keyboard, KeyboardError> {
    let _looking = running.looking.lock().unwrap_or_else(PoisonError::into_inner);
    if running.is_running() {
        return Err(KeyboardError::Busy);
    }
    let _turn = take_turn()?;
    let link = glassdeckd.map(|status| status.link.connection.clone());
    let scanned = scanner::identify().ok().map(|i| Scanned { firmware: i.firmware, serial: i.usb_serial });
    let answered = Bridge::open()
        .and_then(|mut b| {
            let (versions, installed) = (bridge::versions(&mut b)?, bridge::glassdeck_installed(&mut b)?);
            let glassdeck = installed.then(|| keyboard_update::look(&mut b, glassdeckd.map(|status| &status.versions)));
            let computer = Computer {
                bridge: versions.bridge,
                display: versions.display,
                free_bytes: versions.free_bytes,
            };
            Ok(Answered { computer, glassdeck })
        })
        .ok();
    Ok(told(scanned, answered, link))
}

fn take_turn() -> Result<Turn, KeyboardError> {
    Turn::try_take().map_err(failed)?.ok_or(KeyboardError::InUse)
}

/// Setup's steps as the frontend names them.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum SetupStep {
    ScannerFound,
    ScannerDriver,
    ScannerBackup,
    BridgeFound,
    Probe,
    LinuxBackup,
}

impl From<Step> for SetupStep {
    fn from(step: Step) -> Self {
        match step {
            Step::ScannerFound => Self::ScannerFound,
            Step::ScannerDriver => Self::ScannerDriver,
            Step::ScannerBackup => Self::ScannerBackup,
            Step::BridgeFound => Self::BridgeFound,
            Step::Probe => Self::Probe,
            Step::LinuxBackup => Self::LinuxBackup,
        }
    }
}

#[derive(Clone, Debug, Serialize, Type, tauri_specta::Event)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum SetupUpdate {
    Started { step: SetupStep },
    /// Something that happened, or with `progress`, how far a transfer has got.
    Note { step: SetupStep, text: String, progress: bool },
    /// What the user has to do before the backup can go on; the run has stopped.
    NeedsYou { step: SetupStep, todo: Vec<String> },
    Finished { step: SetupStep },
    Failed { step: SetupStep, reason: String },
    /// Every step is done and the backup is saved, checked, as this zip.
    BackedUp { file: String },
    /// The run is over, however it ended.
    Ended,
}

impl From<Event> for SetupUpdate {
    fn from(event: Event) -> Self {
        match event {
            Event::Started(step) => Self::Started { step: step.into() },
            Event::Progress(step, Note::Said(text)) => Self::Note { step: step.into(), text, progress: false },
            Event::Progress(step, Note::Progress(text)) => Self::Note { step: step.into(), text, progress: true },
            Event::NeedsYou(step, todo) => Self::NeedsYou { step: step.into(), todo },
            Event::Finished(step) => Self::Finished { step: step.into() },
            Event::Failed(step, reason) => Self::Failed { step: step.into(), reason },
        }
    }
}

#[derive(Clone, Debug, Serialize, Type)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum KeyboardError {
    /// This app is already backing it up or updating it.
    Busy,
    /// Another Glassdeck program is using it.
    InUse,
    /// Not possible yet, and why.
    Unavailable { reason: String },
    Failed { reason: String },
}

/// Whether a backup or update is running; only one may talk to the keyboard at a time.
#[derive(Clone, Default)]
pub struct Running {
    busy: Arc<AtomicBool>,
    /// Held while this app looks at the keyboard, which uses its turn. Starting anything waits for it.
    looking: Arc<Mutex<()>>,
}

impl Running {
    fn is_running(&self) -> bool {
        self.busy.load(Ordering::SeqCst)
    }

    /// Takes the keyboard for a backup or update, until what it returns is dropped. Waits for a look
    /// to finish.
    pub fn start(&self) -> Result<Using, KeyboardError> {
        self.start_with(take_turn)
    }

    fn start_with(&self, take_turn: impl FnOnce() -> Result<Turn, KeyboardError>) -> Result<Using, KeyboardError> {
        if self.busy.swap(true, Ordering::SeqCst) {
            return Err(KeyboardError::Busy);
        }
        let _looking = self.looking.lock().unwrap_or_else(PoisonError::into_inner);
        match take_turn() {
            Ok(turn) => Ok(Using { busy: Arc::clone(&self.busy), turn: Some(turn) }),
            Err(e) => {
                self.busy.store(false, Ordering::SeqCst);
                Err(e)
            }
        }
    }
}

pub struct Using {
    busy: Arc<AtomicBool>,
    turn: Option<Turn>,
}

impl Drop for Using {
    fn drop(&mut self) {
        // The turn goes first, so it's free for whatever starts next.
        self.turn = None;
        self.busy.store(false, Ordering::SeqCst);
    }
}

fn failed(e: anyhow::Error) -> KeyboardError {
    KeyboardError::Failed { reason: format!("{e:#}") }
}

pub fn default_backups() -> Result<PathBuf, KeyboardError> {
    backups::default_folder().map_err(failed)
}

/// The keyboard packages setup installs: `GLASSDECK_PACKAGES`, else `packages` next to this
/// program, or in a dev build the workspace's `target/packages`.
pub fn packages_dir() -> anyhow::Result<PathBuf> {
    if let Some(dir) = std::env::var_os("GLASSDECK_PACKAGES") {
        return Ok(PathBuf::from(dir));
    }
    let exe = std::env::current_exe().context("finding this program")?;
    let beside = exe.parent().context("this program has no folder")?;
    let dev = beside.join("..").join("packages");
    Ok(if dev.is_dir() { dev } else { beside.join("packages") })
}

fn read_packages() -> Result<Packages, KeyboardError> {
    let dir = packages_dir().map_err(failed)?;
    let read = |name: &str| {
        Package::read(&dir.join(name)).map_err(|e| KeyboardError::Unavailable { reason: format!("{name} isn't in {}: {e:#}", dir.display()) })
    };
    Ok(Packages { probe: read("glassdeck-probe.ipk")?, backup: read("glassdeck-backup.ipk")? })
}

/// Starts the backup on its own thread; its steps arrive as [`SetupUpdate`]s, ending with
/// [`SetupUpdate::Ended`].
pub fn start_backup(app: AppHandle, running: Running, folder: PathBuf, busy: Busy) -> Result<(), KeyboardError> {
    let packages = read_packages()?;
    let using = running.start()?;
    let emit = move |app: &AppHandle, update: SetupUpdate| {
        if let Err(e) = update.emit(app) {
            eprintln!("emitting a setup update: {e}");
        }
    };
    std::thread::Builder::new()
        .name("keyboard backup".into())
        .spawn(move || {
            let result = backups::back_up(&folder, &packages, &mut |event| emit(&app, event.into()));
            match &result {
                Ok(BackedUp::Saved(saved)) => emit(&app, SetupUpdate::BackedUp { file: saved.file.display().to_string() }),
                Ok(BackedUp::WaitingOnYou) => {}
                // The frontend has already been told, as a Failed update.
                Err(e) => eprintln!("error: backing up the keyboard: {e:#}"),
            }
            drop(using);
            emit(&app, SetupUpdate::Ended);
            if matches!(result, Ok(BackedUp::Saved(_))) {
                busy.completed();
            }
        })
        .map(|_| ())
        .map_err(|e| KeyboardError::Failed { reason: format!("starting the backup: {e}") })
}

/// One saved backup: a zip in the backups folder.
#[derive(Clone, Debug, Serialize, Type)]
pub struct BackupSummary {
    pub serial: String,
    pub file: String,
    /// Seconds since 1970 when it was made.
    pub created: u64,
    pub firmware: String,
    /// The display software on the keyboard's computer when it was backed up.
    pub display: Option<String>,
    pub bytes: u64,
}

impl From<Saved> for BackupSummary {
    fn from(Saved { file, contents }: Saved) -> Self {
        Self {
            serial: contents.serial.into(),
            created: contents.created,
            firmware: contents.scanner_firmware,
            display: contents.linux.map(|l| l.display),
            bytes: fs::metadata(&file).map_or(0, |m| m.len()),
            file: file.display().to_string(),
        }
    }
}

/// Every backup in `store`, newest first. One that can't be read is reported, not listed.
pub fn list(store: &Path) -> Result<Vec<BackupSummary>, KeyboardError> {
    let listing = backups::list(store).map_err(failed)?;
    for (file, why) in &listing.unreadable {
        eprintln!("error: {} isn't a saved backup: {why:#}", file.display());
    }
    Ok(listing.saved.into_iter().map(BackupSummary::from).collect())
}

pub fn import(store: &Path, picked: &Path, keyboard_serial: Option<&str>) -> Result<BackupSummary, KeyboardError> {
    backups::import(store, picked, keyboard_serial).map(BackupSummary::from).map_err(failed)
}

/// Checks the backup a restore would use.
pub fn check_for_restore(backup: &Path) -> Result<Contents, KeyboardError> {
    backups::check(backup).map_err(failed)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_one_thing_runs_and_a_failed_start_doesnt_leave_it_busy() {
        let running = Running::default();
        assert!(matches!(running.start_with(|| Err(KeyboardError::InUse)), Err(KeyboardError::InUse)));
        assert!(!running.is_running());
        running.busy.store(true, Ordering::SeqCst);
        assert!(matches!(running.start_with(|| panic!("it doesn't take a turn")), Err(KeyboardError::Busy)));
        drop(Using { busy: Arc::clone(&running.busy), turn: None });
        assert!(!running.is_running());
    }

    fn scanned(firmware: &str) -> Option<Scanned> {
        Some(Scanned { firmware: firmware.into(), serial: None })
    }

    fn stock() -> Option<Scanned> {
        scanned("1.4.9.D")
    }

    /// The computer answering, with Glassdeck's boot guard there or not.
    fn answered(guard: bool) -> Option<Answered> {
        let computer = Computer { bridge: "1.4.8".into(), display: "1.4.19".into(), free_bytes: 0 };
        let glassdeck = guard.then(|| InstalledGlassdeck { build: None, offer: keyboard_update::GlassdeckOffer::Unknown { reason: "not asked".into() } });
        Some(Answered { computer, glassdeck })
    }

    fn software(keyboard: Keyboard) -> &'static str {
        match keyboard {
            Keyboard::Absent => "absent",
            Keyboard::Flux { .. } => "flux",
            Keyboard::Glassdeck { .. } => "glassdeck",
            Keyboard::Unknown { .. } => "unknown",
        }
    }

    #[test]
    fn a_link_that_answers_means_glassdeck() {
        assert_eq!(software(told(None, None, Some(KeyboardLink::Connected))), "glassdeck");
        let incompatible = KeyboardLink::Incompatible { keyboard: None, host: "0.1.0+1a2b3c4d".into(), behind: glassdeck_api::Behind::Keyboard };
        assert_eq!(software(told(stock(), answered(false), Some(incompatible))), "glassdeck");
    }

    #[test]
    fn glassdeckd_being_away_says_nothing_about_the_keyboard() {
        for link in [None, Some(KeyboardLink::Unreachable)] {
            assert_eq!(software(told(stock(), answered(true), link.clone())), "glassdeck", "the guard is there");
            assert_eq!(software(told(stock(), answered(false), link.clone())), "flux", "the computer says there's no guard");
            assert_eq!(software(told(stock(), None, link.clone())), "unknown", "the computer didn't answer");
            assert_eq!(software(told(scanned("glassdeck-scanner 0.0.1"), None, link.clone())), "glassdeck");
            assert_eq!(software(told(None, None, link)), "absent");
        }
    }
}
