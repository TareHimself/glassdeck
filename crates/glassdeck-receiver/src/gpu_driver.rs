//! Chooses between our own GPU driver and ARM's. Each time the keyboard starts, ours is used until it
//! fails once. ARM's is used from then until the keyboard next starts, even if the receiver restarts. A
//! different receiver tries ours again too (or this one once its file is touched, as the
//! glassdeck-retry-mali package does).

use std::fs::{self, OpenOptions};
use std::io::{ErrorKind, Write};
use std::path::PathBuf;
use std::sync::{Arc, Mutex, PoisonError};

use anyhow::{Context, Result, bail};
use serde::{Deserialize, Serialize};

const STOPPED: &str = "the receiver stopped by itself while it could use our driver";

#[derive(Clone, Copy, Debug, PartialEq, Eq, clap::ValueEnum)]
pub enum GpuDriver {
    Arms,
    /// Our own, or ARM's once ours has failed
    Ours,
}

/// What's happened with our driver since the keyboard started. `build` tells one installed receiver from another.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "state", rename_all = "snake_case", deny_unknown_fields)]
enum Record {
    /// Using our driver
    Running { build: String },
    /// Our driver failed, so this build uses ARM's.
    Failed { build: String, why: String },
}

impl Record {
    fn build(&self) -> &str {
        match self {
            Self::Running { build } | Self::Failed { build, .. } => build,
        }
    }
}

#[derive(Clone, Debug)]
enum Event {
    /// The receiver started, and would use our driver.
    Started { build: String },
    Failed(String),
}

/// | Record                   | Started | Failed  |
/// |--------------------------|---------|---------|
/// | none                     | Running | refused |
/// | another build's          | Running | -       |
/// | Running                  | Failed  | Failed  |
/// | Failed                   | Failed  | refused |
fn step(record: Option<Record>, event: Event) -> Result<Record> {
    let record = match (record, event) {
        (None, Event::Started { build }) => Record::Running { build },
        (Some(record), Event::Started { build }) if record.build() != build => Record::Running { build },
        (Some(Record::Running { build }), Event::Started { .. }) => Record::Failed { build, why: STOPPED.into() },
        (Some(failed @ Record::Failed { .. }), Event::Started { .. }) => failed,
        (Some(Record::Running { build }), Event::Failed(why)) => Record::Failed { build, why },
        (record, event) => bail!("{event:?} can't follow {record:?}"),
    };
    Ok(record)
}

/// Where the record and log are.
pub struct Files {
    /// Must be somewhere that's cleared when the keyboard starts, but not when the receiver does.
    pub record: PathBuf,
    /// Each failure is added here, with what `diagnostics` says. Must be somewhere a restart keeps.
    pub log: PathBuf,
    /// What else to log, such as the time and the kernel's last messages
    pub diagnostics: fn() -> String,
}

impl Files {
    fn read(&self) -> Result<Option<Record>> {
        match fs::read(&self.record) {
            Ok(json) => serde_json::from_slice(&json).map(Some).with_context(|| format!("reading {}", self.record.display())),
            Err(e) if e.kind() == ErrorKind::NotFound => Ok(None),
            Err(e) => Err(e).with_context(|| format!("reading {}", self.record.display())),
        }
    }

    fn write(&self, record: &Record) -> Result<()> {
        let folder = self.record.parent().context("the GPU driver's record has no folder")?;
        fs::create_dir_all(folder).with_context(|| format!("creating {}", folder.display()))?;
        let staging = self.record.with_extension("tmp");
        fs::write(&staging, serde_json::to_vec(record)?).with_context(|| format!("writing {}", staging.display()))?;
        fs::rename(&staging, &self.record).with_context(|| format!("moving {} into place", self.record.display()))
    }

    fn log(&self, build: &str, why: &str) -> Result<()> {
        eprintln!("error: our own GPU driver failed, so ARM's is used until the keyboard restarts: {why}");
        let path = &self.log;
        let entry = format!(
            "===== Our own GPU driver failed, so ARM's is used until the keyboard restarts\n\
             why: {why}\nreceiver: {build}\n{}\n\n",
            (self.diagnostics)()
        );
        let mut file = OpenOptions::new().create(true).append(true).open(path).with_context(|| format!("opening {}", path.display()))?;
        file.write_all(entry.as_bytes()).and_then(|()| file.sync_all()).with_context(|| format!("writing {}", path.display()))
    }
}

enum Choice {
    Arms,
    Ours { record: Record, files: Files },
}

/// Which driver to use now. It can only change from ours to ARM's.
pub struct DriverChoice(Mutex<Choice>);

impl DriverChoice {
    pub fn arms() -> Arc<Self> {
        Arc::new(Self(Mutex::new(Choice::Arms)))
    }

    /// Our driver, unless it failed with this `build` since the keyboard started. Must come before our
    /// driver is used. If the record can't be read or saved, this is an error, as without one a crash
    /// could repeat each time the receiver restarts.
    pub fn ours_unless_it_failed(build: String, files: Files) -> Result<Arc<Self>> {
        let before = files.read()?;
        let record = step(before.clone(), Event::Started { build })?;
        if before.as_ref() != Some(&record) {
            files.write(&record)?;
        }
        let choice = match &record {
            Record::Failed { why, .. } if before.as_ref() == Some(&record) => {
                eprintln!("error: using ARM's GPU driver, until the keyboard restarts, as our own failed: {why}");
                Choice::Arms
            }
            Record::Failed { build, why } => {
                report(files.log(build, why));
                Choice::Arms
            }
            Record::Running { .. } => {
                println!("Using our own GPU driver, or ARM's if it fails");
                Choice::Ours { record, files }
            }
        };
        Ok(Arc::new(Self(Mutex::new(choice))))
    }

    pub fn now(&self) -> GpuDriver {
        match &*self.lock() {
            Choice::Arms => GpuDriver::Arms,
            Choice::Ours { .. } => GpuDriver::Ours,
        }
    }

    /// The driver to use now, for whatever uses it to report failures of.
    pub fn in_use(self: &Arc<Self>) -> InUse {
        InUse { driver: self.now(), choice: Arc::clone(self) }
    }

    /// ARM's is used from now on even if this can't be saved. Only the first failure is recorded.
    fn failed(&self, why: &str) {
        let mut choice = self.lock();
        let Choice::Ours { record, files } = std::mem::replace(&mut *choice, Choice::Arms) else {
            eprintln!("error: our own GPU driver failed somewhere else too, so ARM's takes over there: {why}");
            return;
        };
        let build = record.build().to_owned();
        report(step(Some(record), Event::Failed(why.into())).and_then(|failed| files.write(&failed)));
        report(files.log(&build, why));
    }

    /// Each change replaces the whole choice, so it's still good if a thread panicked while it had the lock.
    fn lock(&self) -> std::sync::MutexGuard<'_, Choice> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// The driver something was started with.
#[derive(Clone)]
pub struct InUse {
    driver: GpuDriver,
    choice: Arc<DriverChoice>,
}

impl InUse {
    pub fn driver(&self) -> GpuDriver {
        self.driver
    }

    /// Records that our driver failed. ARM's failures aren't recorded, as there's nothing left to use.
    pub fn failed(&self, why: &str) {
        if self.driver == GpuDriver::Ours {
            self.choice.failed(why);
        }
    }

    /// Whether what used it should start again: it had our driver, which has since failed.
    pub fn is_out_of_date(&self) -> bool {
        self.driver == GpuDriver::Ours && self.choice.now() == GpuDriver::Arms
    }
}

/// Why a renderer process ended, if it crashed instead of stopping with an error of its own, such as a
/// canvas's script failing.
#[derive(Debug)]
pub struct Crashed(pub String);

impl std::fmt::Display for Crashed {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for Crashed {}

/// A Rust panic's exit code
const PANICKED: i32 = 101;
const SIGKILL: i32 = 9;
const SIGTERM: i32 = 15;

/// Whether a process that ended with this exit code or signal crashed. The system can send SIGKILL when
/// it's out of memory, and SIGTERM only asks it to stop.
pub fn is_crash(code: Option<i32>, signal: Option<i32>) -> bool {
    match signal {
        Some(signal) => !matches!(signal, SIGKILL | SIGTERM),
        None => code == Some(PANICKED),
    }
}

fn report(result: Result<()>) {
    if let Err(e) = result {
        eprintln!("error: recording that our own GPU driver failed: {e:#}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn running(build: &str) -> Record {
        Record::Running { build: build.into() }
    }

    fn failed(build: &str, why: &str) -> Record {
        Record::Failed { build: build.into(), why: why.into() }
    }

    #[test]
    fn every_move_is_in_the_table() {
        let started = |build: &str| Event::Started { build: build.into() };
        let breaks = || Event::Failed("broke".into());
        let moves = [
            (None, started("a"), Some(running("a"))),
            (None, breaks(), None),
            (Some(running("a")), started("a"), Some(failed("a", STOPPED))),
            (Some(running("a")), started("b"), Some(running("b"))),
            (Some(running("a")), breaks(), Some(failed("a", "broke"))),
            (Some(failed("a", "before")), started("a"), Some(failed("a", "before"))),
            (Some(failed("a", "before")), started("b"), Some(running("b"))),
            (Some(failed("a", "before")), breaks(), None),
        ];
        for (record, event, expected) in moves {
            let name = format!("{record:?} then {event:?}");
            assert_eq!(step(record, event).ok(), expected, "{name}");
        }
    }

    struct Keyboard(PathBuf);

    impl Keyboard {
        fn new(name: &str) -> Self {
            let folder = std::env::temp_dir().join(format!("glassdeck-gpu-driver-{name}-{}", std::process::id()));
            let _ = fs::remove_dir_all(&folder);
            fs::create_dir_all(&folder).unwrap();
            Self(folder)
        }

        fn files(&self) -> Files {
            Files { record: self.0.join("run/gpu-driver.json"), log: self.0.join("gpu-driver.log"), diagnostics: || "the kernel said so".into() }
        }

        fn start(&self, build: &str) -> Arc<DriverChoice> {
            DriverChoice::ours_unless_it_failed(build.into(), self.files()).unwrap()
        }

        fn restart_the_keyboard(&self) {
            fs::remove_dir_all(self.0.join("run")).unwrap();
        }

        fn log(&self) -> String {
            fs::read_to_string(self.0.join("gpu-driver.log")).unwrap_or_default()
        }
    }

    impl Drop for Keyboard {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn restarting_the_keyboard_is_never_a_failure() {
        let keyboard = Keyboard::new("restarted");
        for _ in 0..4 {
            assert_eq!(keyboard.start("a").now(), GpuDriver::Ours);
            keyboard.restart_the_keyboard();
        }
        assert_eq!(keyboard.log(), "");
    }

    #[test]
    fn a_failure_lasts_until_the_keyboard_restarts() {
        let keyboard = Keyboard::new("failure");
        for failures in 1..=2 {
            let choice = keyboard.start("a");
            let (widgets, canvas) = (choice.in_use(), choice.in_use());
            assert!(!canvas.is_out_of_date());
            widgets.failed("a job faulted");
            assert_eq!(choice.now(), GpuDriver::Arms);
            assert!(canvas.is_out_of_date());
            assert!(!choice.in_use().is_out_of_date());
            for _ in 0..3 {
                assert_eq!(keyboard.start("a").now(), GpuDriver::Arms, "only the receiver restarted");
            }
            let log = keyboard.log();
            assert!(log.contains("why: a job faulted\nreceiver: a\nthe kernel said so"), "{log}");
            assert_eq!(log.matches("=====").count(), failures, "{log}");
            keyboard.restart_the_keyboard();
        }
        assert_eq!(keyboard.start("a").now(), GpuDriver::Ours);
        assert_eq!(keyboard.log().matches("=====").count(), 2, "the log is kept");
    }

    #[test]
    fn a_receiver_that_stops_by_itself_is_a_failure_until_the_keyboard_restarts() {
        let keyboard = Keyboard::new("stopped");
        assert_eq!(keyboard.start("a").now(), GpuDriver::Ours);
        assert_eq!(keyboard.start("a").now(), GpuDriver::Arms);
        assert!(keyboard.log().contains(STOPPED));
        keyboard.restart_the_keyboard();
        assert_eq!(keyboard.start("a").now(), GpuDriver::Ours);
    }

    #[test]
    fn only_the_first_failure_is_kept() {
        let keyboard = Keyboard::new("first");
        let choice = keyboard.start("a");
        let (first, second) = (choice.in_use(), choice.in_use());
        first.failed("first");
        second.failed("second");
        assert_eq!(keyboard.files().read().unwrap(), Some(failed("a", "first")));
        assert!(!keyboard.log().contains("second"));
    }

    #[test]
    fn another_receiver_tries_our_driver_again() {
        let keyboard = Keyboard::new("installed");
        keyboard.start("a").in_use().failed("broke");
        assert_eq!(keyboard.start("a").now(), GpuDriver::Arms);
        assert_eq!(keyboard.start("b").now(), GpuDriver::Ours);
    }

    #[test]
    fn arms_driver_failing_is_not_recorded() {
        let keyboard = Keyboard::new("arms");
        let choice = keyboard.start("a");
        choice.in_use().failed("broke");
        choice.in_use().failed("ARM's broke too");
        assert!(!keyboard.log().contains("too"));
        let arms = DriverChoice::arms();
        arms.in_use().failed("broke");
        assert!(!arms.in_use().is_out_of_date());
    }

    #[test]
    fn a_record_that_cant_be_read_or_saved_is_an_error() {
        let keyboard = Keyboard::new("unreadable");
        keyboard.start("a");
        for bad in ["", "{}", r#"{"state":"failed","build":"a"}"#] {
            fs::write(keyboard.files().record, bad).unwrap();
            assert!(DriverChoice::ours_unless_it_failed("a".into(), keyboard.files()).is_err(), "{bad:?}");
        }
        let blocked = Keyboard::new("blocked");
        fs::write(blocked.0.join("run"), "a file, not a folder").unwrap();
        assert!(DriverChoice::ours_unless_it_failed("a".into(), blocked.files()).is_err());
    }

    #[test]
    fn a_failure_that_cant_be_saved_still_switches() {
        let keyboard = Keyboard::new("unsaved");
        let choice = keyboard.start("a");
        fs::remove_dir_all(keyboard.0.join("run")).unwrap();
        fs::write(keyboard.0.join("run"), "a file, not a folder").unwrap();
        choice.in_use().failed("broke");
        assert_eq!(choice.now(), GpuDriver::Arms);
        assert!(keyboard.log().contains("broke"));
    }

    #[test]
    fn only_crashes_are_crashes() {
        const SIGABRT: i32 = 6;
        const SIGSEGV: i32 = 11;
        for (code, signal, crash) in [
            (Some(0), None, false),
            (Some(1), None, false),
            (Some(PANICKED), None, true),
            (None, Some(SIGSEGV), true),
            (None, Some(SIGABRT), true),
            (None, Some(SIGKILL), false),
            (None, Some(SIGTERM), false),
        ] {
            assert_eq!(is_crash(code, signal), crash, "{code:?} {signal:?}");
        }
    }
}
