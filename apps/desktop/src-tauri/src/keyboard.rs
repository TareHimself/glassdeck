//! The keyboard itself: what it runs (Flux's own software or Glassdeck), and backing it up with
//! glassdeck-setup before Glassdeck goes on. Setup's steps reach the frontend as [`SetupUpdate`]s.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};
use std::sync::atomic::{AtomicBool, Ordering};

use anyhow::{Context as _, anyhow};
use glassdeck_api::{KeyboardLink, Status};
use glassdeck_scanner_proto::usb::{ActuationOverride, OverrideDepth};
use glassdeck_setup::bridge::{self, Bridge, Package};
use glassdeck_setup::archive::Contents;
use glassdeck_setup::backups::{self, BackedUp, Saved};
use glassdeck_setup::setup::{Event, Packages, Step};
use glassdeck_setup::turn::Turn;
use glassdeck_setup::scanner::GLASSDECK_FIRMWARE;
use glassdeck_setup::{Note, scanner};
use serde::Serialize;
use specta::Type;
use tauri::AppHandle;
use tauri_specta::Event as _;

use crate::awake::Awake;
use crate::key_actuations::{self, KeyActuations};
use crate::keyboard_update::{self, InstalledGlassdeck};
use crate::logged::logged;
use crate::quit::Busy;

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
    Flux { scanner: Scanner, computer: Computer },
    Glassdeck {
        scanner: Scanner,
        computer: Option<Computer>,
        /// `None` if its computer didn't answer, or says Glassdeck's boot guard isn't there.
        glassdeck: Option<InstalledGlassdeck>,
    },
    /// The key scanner answers but the keyboard's computer doesn't, so what it starts can't be told.
    Unknown { serial: Option<String>, firmware: String },
}

/// The key scanner by what it's doing.
#[derive(Clone, Debug, Serialize, Type)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum Scanner {
    /// Its firmware answers. `serial` is its USB serial, which names the keyboard's backup folder.
    Running { firmware: String, serial: Option<String>, last_crash: Option<Crash> },
    /// In the RP2040's boot ROM, so typing doesn't work.
    InBootRom { read: BootRomRead },
    /// Not on USB, or its firmware doesn't answer.
    Missing,
}

impl Scanner {
    /// Only Glassdeck's firmware names itself so, or stops in its boot ROM after crashing.
    fn is_glassdecks(&self) -> bool {
        match self {
            Self::Running { firmware, .. } => firmware.starts_with(GLASSDECK_FIRMWARE),
            Self::InBootRom { read: BootRomRead::Stopped { .. } } => true,
            Self::InBootRom { .. } | Self::Missing => false,
        }
    }
}

impl From<scanner::Found> for Scanner {
    fn from(found: scanner::Found) -> Self {
        match found {
            scanner::Found::Running(identity) => Self::Running {
                firmware: identity.firmware,
                serial: identity.usb_serial,
                last_crash: identity.last_crash.map(Crash::from),
            },
            scanner::Found::InBootRom(read) => Self::InBootRom { read: read.into() },
            scanner::Found::Missing => Self::Missing,
        }
    }
}

/// What the key scanner's crash sector says while it's in its boot ROM.
#[derive(Clone, Debug, Serialize, Type)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum BootRomRead {
    /// It crashed `crashes` times in a row and stopped.
    Stopped { crashes: u32, last_crash: Option<Crash> },
    /// There for something else, such as a flash that didn't finish.
    Waiting { last_crash: Option<Crash> },
    /// Windows has no driver for the boot ROM, so it can't be read or restarted.
    DriverMissing,
    Failed,
}

impl From<scanner::BootRomRead> for BootRomRead {
    fn from(read: scanner::BootRomRead) -> Self {
        match read {
            scanner::BootRomRead::Stopped { crashes, last_crash } => Self::Stopped { crashes, last_crash: last_crash.map(Crash::from) },
            scanner::BootRomRead::Waiting { last_crash } => Self::Waiting { last_crash: last_crash.map(Crash::from) },
            scanner::BootRomRead::DriverMissing => Self::DriverMissing,
            scanner::BootRomRead::Failed(e) => logged("reading the key scanner's boot ROM", &e, Self::Failed),
        }
    }
}

/// A crash the key scanner recorded. `id` is the same for the same record, so a dismissed crash
/// stays dismissed.
#[derive(Clone, Debug, Serialize, Type)]
pub struct Crash {
    pub id: String,
    /// One sentence, such as "Panicked at src/main.rs:120:9, 12 s after starting, build ea909cb".
    pub what: String,
}

impl From<scanner::LastCrash> for Crash {
    fn from(crash: scanner::LastCrash) -> Self {
        let text = crash.to_string();
        let mut chars = text.chars();
        let what = chars.next().map_or_else(String::new, |first| first.to_uppercase().chain(chars).collect());
        Self { id: format!("{:016x}", crash.id), what }
    }
}

/// What the keyboard's computer says: its versions, and Glassdeck when its boot guard is there.
struct Answered {
    computer: Computer,
    glassdeck: Option<InstalledGlassdeck>,
}

/// Glassdeck when anything shows it: a Link that answers at all (even with another version), the
/// computer's boot guard, or the key scanner. A Link that doesn't answer shows nothing, since
/// glassdeckd may just not be running; only the computer saying it has no guard means Flux.
/// `link` is `None` when glassdeckd couldn't be asked.
fn told(scanner: Scanner, answered: Option<Answered>, link: Option<KeyboardLink>) -> Keyboard {
    let link_answers = matches!(link, Some(KeyboardLink::Connected | KeyboardLink::Incompatible { .. }));
    let shows_glassdeck = link_answers || scanner.is_glassdecks();
    match answered {
        Some(Answered { computer, glassdeck: None }) if !shows_glassdeck => Keyboard::Flux { scanner, computer },
        Some(Answered { computer, glassdeck }) => Keyboard::Glassdeck { scanner, computer: Some(computer), glassdeck },
        None if shows_glassdeck => Keyboard::Glassdeck { scanner, computer: None, glassdeck: None },
        None => match scanner {
            Scanner::Running { firmware, serial, .. } => Keyboard::Unknown { serial, firmware },
            Scanner::InBootRom { .. } | Scanner::Missing => Keyboard::Absent,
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
    let found = scanner::find().map_err(failed("looking for the key scanner"))?;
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
    Ok(told(found.into(), answered, link))
}

/// Restarts the key scanner from its boot ROM into the image it has, and waits for it to answer.
pub fn restart_scanner(running: &Running) -> Result<(), KeyboardError> {
    let _using = running.start()?;
    scanner::leave_boot_rom().map_err(failed("restarting the key scanner"))
}

/// When a key lets go, in key travel units.
#[derive(Clone, Copy, Debug, Serialize, Type)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Release {
    /// Below this travel.
    At { travel: u16 },
    /// Rapid trigger: this far back up from its deepest point.
    Sensitivity { distance: u16 },
}

/// One key's travel, in the units the keymap's actuation depths use.
#[derive(Clone, Copy, Debug, Serialize, Type)]
pub struct KeyTravel {
    pub travel: u16,
    /// The deepest travel since the last read.
    pub peak: u16,
    pub actuation: u16,
    /// What `actuation` is when the user hasn't moved it.
    pub keymap_actuation: u16,
    pub release: Release,
    pub pressed: bool,
    /// The user moved `actuation` from the keymap's point.
    pub overridden: bool,
}

impl From<glassdeck_scanner_proto::usb::KeyTravel> for KeyTravel {
    fn from(key: glassdeck_scanner_proto::usb::KeyTravel) -> Self {
        use glassdeck_scanner_proto::usb::Release as Wire;
        Self {
            travel: key.travel,
            peak: key.peak,
            actuation: key.actuation,
            keymap_actuation: key.keymap_actuation,
            release: match key.release {
                Wire::At(travel) => Release::At { travel },
                Wire::Sensitivity(distance) => Release::Sensitivity { distance },
            },
            pressed: key.pressed,
            overridden: key.overridden,
        }
    }
}

#[derive(Clone, Debug, Serialize, Type)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum TravelRead {
    /// In the order of `PanelLayout::keys`.
    Keys { keys: Vec<KeyTravel>, actuation_mode: u32 },
    NotReported { firmware: String },
}

const READING_TRAVEL: &str = "reading the keys' travel";
const SETTING_ACTUATION: &str = "moving an actuation point";
const KEEPING_ACTUATION: &str = "sending moved actuation points again";

/// Reads each key's travel from the key scanner's RAM.
pub fn key_travel(running: &Running) -> Result<TravelRead, KeyboardError> {
    let _looking = running.looking.lock().unwrap_or_else(PoisonError::into_inner);
    if running.is_running() {
        return Err(KeyboardError::Busy);
    }
    let _turn = take_turn()?;
    Ok(match scanner::key_travel().map_err(failed(READING_TRAVEL))? {
        scanner::TravelRead::Keys { keys, actuation_mode } => {
            TravelRead::Keys { keys: keys.into_iter().map(KeyTravel::from).collect(), actuation_mode }
        }
        scanner::TravelRead::NotReported { firmware } => TravelRead::NotReported { firmware },
    })
}

/// Moves `key`'s actuation point to `to`, or back to the keymap's with `None`. It's saved first,
/// so the app sends it again if the key scanner can't take it now.
pub fn set_key_actuation(running: &Running, kept: &KeyActuations, key: u8, to: Option<u16>) -> Result<(), KeyboardError> {
    let to = match to {
        Some(depth) => Some(OverrideDepth::new(depth).ok_or_else(|| failed(SETTING_ACTUATION)(anyhow!("an actuation point must be at least {}", OverrideDepth::MIN)))?),
        None => None,
    };
    kept.save(key, to).map_err(|reason| failed(SETTING_ACTUATION)(anyhow!(reason)))?;
    let _looking = running.looking.lock().unwrap_or_else(PoisonError::into_inner);
    if running.is_running() {
        return Err(KeyboardError::Busy);
    }
    let _turn = take_turn()?;
    match scanner::set_key_actuations(&[ActuationOverride { key, to }]).map_err(failed(SETTING_ACTUATION))? {
        scanner::ActuationsSet::Set => Ok(()),
        scanner::ActuationsSet::NotSupported { firmware } => Err(KeyboardError::CantMoveActuation { firmware }),
    }
}

/// Sends the actuation points the key scanner lost, as after it restarts. Does nothing while the
/// keyboard is busy or nothing is moved.
pub fn keep_key_actuations(running: &Running, kept: &KeyActuations) -> Result<(), KeyboardError> {
    let moved = kept.get().map_err(|reason| failed(KEEPING_ACTUATION)(anyhow!(reason)))?;
    if moved.is_empty() {
        return Ok(());
    }
    let _looking = running.looking.lock().unwrap_or_else(PoisonError::into_inner);
    if running.is_running() {
        return Ok(());
    }
    let Some(_turn) = Turn::try_take().map_err(failed(KEEPING_ACTUATION))? else {
        return Ok(());
    };
    let scanner::TravelRead::Keys { keys, .. } = scanner::key_travel().map_err(failed(KEEPING_ACTUATION))? else {
        return Ok(());
    };
    let changes = key_actuations::out_of_step(&moved, &keys);
    if changes.is_empty() {
        return Ok(());
    }
    match scanner::set_key_actuations(&changes).map_err(failed(KEEPING_ACTUATION))? {
        scanner::ActuationsSet::Set => Ok(()),
        scanner::ActuationsSet::NotSupported { firmware } => Err(KeyboardError::CantMoveActuation { firmware }),
    }
}

fn take_turn() -> Result<Turn, KeyboardError> {
    Turn::try_take().map_err(failed("checking that no other program uses the keyboard"))?.ok_or(KeyboardError::InUse)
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

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type, tauri_specta::Event)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum SetupUpdate {
    Started { step: SetupStep },
    /// Something that happened, or with `progress`, how far a transfer has got.
    Note { step: SetupStep, text: String, progress: bool },
    /// What the user has to do before the backup can go on; the run has stopped.
    NeedsYou { step: SetupStep, todo: Vec<String> },
    Finished { step: SetupStep },
    Failed { step: SetupStep },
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
            // start_backup logs the whole failure when the run ends.
            Event::Failed(step, _) => Self::Failed { step: step.into() },
        }
    }
}

/// The updates of the last backup run that say where it is, for a window that missed some. Kept
/// until the next run starts.
#[derive(Clone, Default)]
pub struct BackupUpdates(Arc<Mutex<Vec<SetupUpdate>>>);

impl BackupUpdates {
    pub fn so_far(&self) -> Vec<SetupUpdate> {
        self.lock().clone()
    }

    fn start(&self) {
        self.lock().clear();
    }

    fn record(&self, update: &SetupUpdate) {
        let mut updates = self.lock();
        *updates = recorded(std::mem::take(&mut updates), update);
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Vec<SetupUpdate>> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// `updates` with `update`. Only the latest progress of a transfer is kept, and no other notes, since
/// they don't change where the run is.
fn recorded(mut updates: Vec<SetupUpdate>, update: &SetupUpdate) -> Vec<SetupUpdate> {
    match update {
        SetupUpdate::Note { progress: false, .. } => return updates,
        SetupUpdate::Note { progress: true, .. } => {
            if matches!(updates.last(), Some(SetupUpdate::Note { .. })) {
                updates.pop();
            }
        }
        _ => {}
    }
    updates.push(update.clone());
    updates
}

#[derive(Clone, Debug, Serialize, Type)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum KeyboardError {
    /// This app is already backing it up or updating it.
    Busy,
    /// Another Glassdeck program is using it.
    InUse,
    /// The keyboard packages that come with the app aren't there, or can't be read.
    PackagesMissing,
    InstallNotReady,
    /// The backup checked out, but restoring it isn't built yet.
    RestoreNotReady,
    /// The key scanner's firmware has no way to move actuation points.
    CantMoveActuation { firmware: String },
    /// What failed is in the log.
    Failed,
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
    /// to finish. The PC is kept awake for as long.
    pub fn start(&self) -> Result<Using, KeyboardError> {
        self.start_with(take_turn, Awake::hold)
    }

    fn start_with(&self, take_turn: impl FnOnce() -> Result<Turn, KeyboardError>, keep_awake: impl FnOnce() -> Awake) -> Result<Using, KeyboardError> {
        if self.busy.swap(true, Ordering::SeqCst) {
            return Err(KeyboardError::Busy);
        }
        let _looking = self.looking.lock().unwrap_or_else(PoisonError::into_inner);
        match take_turn() {
            Ok(turn) => Ok(Using { busy: Arc::clone(&self.busy), turn: Some(turn), _awake: keep_awake() }),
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
    /// The PC may sleep again once the keyboard is free.
    _awake: Awake,
}

impl Drop for Using {
    fn drop(&mut self) {
        // The turn goes first, so it's free for whatever starts next.
        self.turn = None;
        self.busy.store(false, Ordering::SeqCst);
    }
}

pub fn failed(doing: &str) -> impl FnOnce(anyhow::Error) -> KeyboardError + '_ {
    move |e| logged(doing, &e, KeyboardError::Failed)
}

pub fn default_backups() -> Result<PathBuf, KeyboardError> {
    backups::default_folder().map_err(failed("finding the default backups folder"))
}

/// The keyboard packages setup installs: `GLASSDECK_PACKAGES` in a dev build, else `target/packages` for a dev
/// build, else `packages` next to this program.
pub fn packages_dir() -> anyhow::Result<PathBuf> {
    if let Some(dir) = glassdeck_paths::dev_folder("GLASSDECK_PACKAGES") {
        return Ok(dir);
    }
    let exe = std::env::current_exe().context("finding this program")?;
    let beside = exe.parent().context("this program has no folder")?;
    Ok(glassdeck_paths::cargo_target(beside).unwrap_or(beside).join("packages"))
}

fn read_packages() -> Result<Packages, KeyboardError> {
    let missing = |e| logged("finding the keyboard packages", &e, KeyboardError::PackagesMissing);
    let dir = packages_dir().map_err(missing)?;
    let read = |name: &str| Package::read(&dir.join(name)).with_context(|| format!("reading {name} in {}", dir.display())).map_err(missing);
    Ok(Packages { probe: read("glassdeck-probe.ipk")?, backup: read("glassdeck-backup.ipk")? })
}

/// Starts the backup on its own thread; its steps arrive as [`SetupUpdate`]s, ending with
/// [`SetupUpdate::Ended`].
pub fn start_backup(app: AppHandle, running: Running, updates: BackupUpdates, folder: PathBuf, busy: Busy) -> Result<(), KeyboardError> {
    let packages = read_packages()?;
    let using = running.start()?;
    updates.start();
    let emit = move |app: &AppHandle, update: SetupUpdate| {
        // Recorded first, so a window that asks after hearing it finds it there.
        updates.record(&update);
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
                Err(e) => logged("backing up the keyboard", e, ()),
            }
            drop(using);
            emit(&app, SetupUpdate::Ended);
            if matches!(result, Ok(BackedUp::Saved(_))) {
                busy.completed();
            }
        })
        .map(|_| ())
        .map_err(|e| logged("starting the backup", &e.into(), KeyboardError::Failed))
}

/// Downloads Glassdeck's logs from the keyboard into `zip`, one file per log. A log that isn't there is left out.
pub fn save_logs(running: &Running, zip: &Path) -> Result<(), KeyboardError> {
    let _using = running.start()?;
    let logs = Bridge::open().and_then(|mut b| bridge::logs(&mut b, usize::MAX)).map_err(failed("downloading the keyboard's logs"))?;
    let zipped = zipped_logs(&logs).context("zipping the keyboard's logs").map_err(failed("saving the keyboard's logs"))?;
    glassdeck_paths::write_atomically(zip, &zipped).map_err(|e| logged("saving the keyboard's logs", &e.into(), KeyboardError::Failed))
}

fn zipped_logs(logs: &[bridge::LogTail]) -> anyhow::Result<Vec<u8>> {
    let mut zip = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    for log in logs {
        let Some((lines, _)) = &log.tail else { continue };
        let name = log.path.rsplit_once('/').map_or(log.path, |(_, name)| name);
        zip.start_file(name, zip::write::SimpleFileOptions::default())?;
        std::io::Write::write_all(&mut zip, lines.join("\n").as_bytes())?;
    }
    Ok(zip.finish()?.into_inner())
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

/// The backups the window was last given, which are the only files it may ask to be shown.
#[derive(Default)]
pub struct ListedBackups(Mutex<Vec<String>>);

impl ListedBackups {
    pub fn replace(&self, listed: &[BackupSummary]) {
        *self.lock() = listed.iter().map(|backup| backup.file.clone()).collect();
    }

    pub fn add(&self, backup: &BackupSummary) {
        self.lock().push(backup.file.clone());
    }

    /// `file` as a backup the window was given that is still there.
    pub fn find(&self, file: &str) -> Result<PathBuf, KeyboardError> {
        let found = listed_backup(&self.lock(), file).map_err(failed("finding the backup to show"))?;
        if !found.is_file() {
            return Err(failed("finding the backup to show")(anyhow!("{} is no longer there", found.display())));
        }
        Ok(found)
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Vec<String>> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

fn listed_backup(listed: &[String], file: &str) -> anyhow::Result<PathBuf> {
    listed.iter().find(|one| *one == file).map(PathBuf::from).ok_or_else(|| anyhow!("{file:?} isn't a backup the window was given"))
}

/// Every backup in `store`, newest first. One that can't be read is reported, not listed.
pub fn list(store: &Path) -> Result<Vec<BackupSummary>, KeyboardError> {
    let listing = backups::list(store).map_err(failed("listing the backups"))?;
    for (file, why) in &listing.unreadable {
        eprintln!("error: {} isn't a saved backup: {why:#}", file.display());
    }
    Ok(listing.saved.into_iter().map(BackupSummary::from).collect())
}

/// What checking a backup has to say is only about its own temporary folder.
fn log_note(note: Note) {
    let (Note::Said(text) | Note::Progress(text)) = note;
    eprintln!("{text}");
}

pub fn import(store: &Path, picked: &Path, keyboard_serial: Option<&str>) -> Result<BackupSummary, KeyboardError> {
    backups::import(store, picked, keyboard_serial, &mut log_note).map(BackupSummary::from).map_err(failed("importing a backup"))
}

/// Checks the backup a restore would use.
pub fn check_for_restore(backup: &Path) -> Result<Contents, KeyboardError> {
    backups::check(backup, &mut log_note).map_err(failed("checking the backup for a restore"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_one_thing_runs_and_a_failed_start_doesnt_leave_it_busy() {
        let running = Running::default();
        let never_awake = || -> Awake { panic!("nothing started, so the PC isn't kept awake") };
        assert!(matches!(running.start_with(|| Err(KeyboardError::InUse), never_awake), Err(KeyboardError::InUse)));
        assert!(!running.is_running());
        running.busy.store(true, Ordering::SeqCst);
        assert!(matches!(running.start_with(|| panic!("it doesn't take a turn"), never_awake), Err(KeyboardError::Busy)));
        drop(Using { busy: Arc::clone(&running.busy), turn: None, _awake: Awake::until(|| {}) });
        assert!(!running.is_running());
    }

    #[test]
    fn the_pc_is_kept_awake_exactly_while_the_keyboard_is_taken() {
        let running = Running::default();
        let asleep = Arc::new(AtomicBool::new(false));
        let may_sleep = Arc::clone(&asleep);
        running.busy.store(true, Ordering::SeqCst);
        let using = Using { busy: Arc::clone(&running.busy), turn: None, _awake: Awake::until(move || may_sleep.store(true, Ordering::SeqCst)) };
        assert!(running.is_running() && !asleep.load(Ordering::SeqCst));
        drop(using);
        assert!(!running.is_running() && asleep.load(Ordering::SeqCst));
    }

    #[test]
    fn a_backup_runs_updates_keep_where_it_is_and_only_the_latest_progress() {
        let step = SetupStep::ScannerBackup;
        let progress = |text: &str| SetupUpdate::Note { step, text: text.into(), progress: true };
        let said = SetupUpdate::Note { step, text: "found it".into(), progress: false };
        let heard = [SetupUpdate::Started { step }, said, progress("1 / 16 MiB"), progress("2 / 16 MiB"), SetupUpdate::Finished { step }, SetupUpdate::Ended];
        let kept = heard.iter().fold(Vec::new(), recorded);
        assert_eq!(kept, [SetupUpdate::Started { step }, progress("2 / 16 MiB"), SetupUpdate::Finished { step }, SetupUpdate::Ended]);
    }

    #[test]
    fn a_new_backup_run_forgets_the_last_ones_updates() {
        let updates = BackupUpdates::default();
        updates.record(&SetupUpdate::Started { step: SetupStep::Probe });
        updates.record(&SetupUpdate::Ended);
        assert_eq!(updates.so_far().len(), 2, "kept after the run, for a window that loads later");
        updates.start();
        assert!(updates.so_far().is_empty());
    }

    #[test]
    fn only_a_backup_the_window_was_given_can_be_shown() {
        let listed = ["C:\\backups\\E66 2026-11-27 21.04.zip".to_string()];
        assert_eq!(listed_backup(&listed, &listed[0]).unwrap(), PathBuf::from(&listed[0]));
        for other in ["C:\\Windows\\notepad.exe", "C:\\backups\\one.zip\" /e,C:\\Windows", "C:\\backups", ""] {
            assert!(listed_backup(&listed, other).is_err(), "{other}");
        }
        let gone = ListedBackups::default();
        gone.add(&BackupSummary { serial: "E66".into(), file: listed[0].clone(), created: 0, firmware: "1.4.9.D".into(), display: None, bytes: 0 });
        assert!(gone.find(&listed[0]).is_err(), "the file isn't there");
    }

    fn scanned(firmware: &str) -> Scanner {
        Scanner::Running { firmware: firmware.into(), serial: None, last_crash: None }
    }

    fn stock() -> Scanner {
        scanned("1.4.9.D")
    }

    fn in_boot_rom(read: BootRomRead) -> Scanner {
        Scanner::InBootRom { read }
    }

    /// The computer answering, with Glassdeck's boot guard there or not.
    fn answered(guard: bool) -> Option<Answered> {
        let computer = Computer { bridge: "1.4.8".into(), display: "1.4.19".into(), free_bytes: 0 };
        let glassdeck = guard.then_some(InstalledGlassdeck { build: None, offer: keyboard_update::GlassdeckOffer::CantCheck });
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
        assert_eq!(software(told(Scanner::Missing, None, Some(KeyboardLink::Connected))), "glassdeck");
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
            assert_eq!(software(told(Scanner::Missing, None, link)), "absent");
        }
    }

    #[test]
    fn a_scanner_stopped_after_crashing_shows_glassdeck_and_one_waiting_in_its_boot_rom_says_nothing() {
        let stopped = || in_boot_rom(BootRomRead::Stopped { crashes: 3, last_crash: None });
        let waiting = || in_boot_rom(BootRomRead::Waiting { last_crash: None });
        assert_eq!(software(told(stopped(), answered(false), None)), "glassdeck");
        assert_eq!(software(told(stopped(), None, None)), "glassdeck");
        assert_eq!(software(told(waiting(), answered(false), None)), "flux");
        assert_eq!(software(told(waiting(), None, None)), "absent");
        assert_eq!(software(told(in_boot_rom(BootRomRead::DriverMissing), answered(true), None)), "glassdeck");
    }

    #[test]
    fn each_log_on_the_keyboard_is_its_own_file_and_missing_ones_are_left_out() {
        let logs = [
            bridge::LogTail { path: "/home/root/glassdeck/launch.log", tail: Some((vec!["one".into(), "two".into()], 2)) },
            bridge::LogTail { path: "/home/root/glassdeck/crash.log", tail: None },
        ];
        let mut zip = zip::ZipArchive::new(std::io::Cursor::new(zipped_logs(&logs).unwrap())).unwrap();
        assert_eq!(zip.len(), 1);
        let text = std::io::read_to_string(zip.by_name("launch.log").unwrap()).unwrap();
        assert_eq!(text, "one\ntwo");
    }

    #[test]
    fn a_crash_reads_as_a_sentence_with_an_id_for_its_record() {
        use glassdeck_scanner_proto::crash::{Commit, CrashKind, CrashRecord, ParseError, Stage};
        use glassdeck_setup::scanner::LastCrash;
        let hang = CrashRecord { commit: Commit::head("ea909cb"), uptime_ms: 61_000, kind: CrashKind::Hang { stage: Stage::Hid } };
        let read = Crash::from(LastCrash { id: 0xAB, record: Ok(hang) });
        assert_eq!(read.id, "00000000000000ab");
        assert_eq!(read.what, "Stopped responding in its hid stage, 61 s after starting, build ea909cb");
        let damaged = Crash::from(LastCrash { id: 1, record: Err(ParseError::Checksum) });
        assert_eq!(damaged.what, "Crashed, but the record of it is damaged: the crash record's checksum doesn't match");
    }
}
