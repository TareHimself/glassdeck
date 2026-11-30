//! Carries out the screen table: starts and stops local backgrounds and the built-in canvas, and remembers the chosen background.

use std::collections::BTreeMap;
use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Sender};
use std::sync::{Arc, Mutex};
use std::thread;

use anyhow::{Context, Result, bail, ensure};
use glassdeck_gpu::state::ScriptCrashed;
use glassdeck_package::Board;
use glassdeck_proto::Kind;

use crate::blocked::BlockedPackages;
use crate::gpu_driver::{Crashed, DriverChoice, InUse};
use crate::local::LocalBackground;
use crate::mailbox::Mailbox;
use crate::platform::{FallbackCanvas, Registrar};
use crate::screen::{Effect, Event, Screen, Selection, step};
use crate::upstream::Upstream;

/// Lives in the background folder; background names can't start with a dot, so it never collides with one.
/// The keyboard's own record of the chosen background, in its state folder
const RECENT_FILE: &str = "background";

pub type SharedDirector = Arc<Mutex<Director>>;

#[derive(Clone, Copy)]
enum Runner {
    Background,
    Fallback,
}

struct Stopped {
    runner: Runner,
    generation: u64,
    drawn_with: InUse,
    error: anyhow::Error,
}

/// A background playing here, and the board it was started from, which may have been replaced since.
struct Running {
    background: LocalBackground,
    board: Board,
}

pub struct Director {
    screen: Screen,
    running: Option<Running>,
    /// The built-in canvas. `None` while the screen shows it means its renderer died; that's logged,
    /// and the screen stays black until something else owns it.
    fallback: Option<FallbackCanvas>,
    /// The selected background's latest data from the host, handed to it again whenever it starts.
    background_data: Option<Vec<u8>>,
    /// The selected canvas's latest value of each `KeyboardState`, by message number, handed over like `background_data`.
    background_states: BTreeMap<u16, Vec<u8>>,
    /// Counts starts, so a report from a background or canvas that was since replaced is ignored.
    generation: u64,
    packages: PathBuf,
    /// Where the keyboard keeps its own state: the chosen background, here
    state: PathBuf,
    blocked: Arc<BlockedPackages>,
    /// What every canvas and image starts with, the built-in canvas too
    gpu_driver: Arc<DriverChoice>,
    registrar: Registrar,
    mailbox: Arc<Mailbox>,
    upstream: Arc<Upstream>,
    stopped: Sender<Stopped>,
}

impl Director {
    pub fn start(
        packages: PathBuf,
        state: PathBuf,
        blocked: Arc<BlockedPackages>,
        gpu_driver: Arc<DriverChoice>,
        registrar: Registrar,
        mailbox: Arc<Mailbox>,
        upstream: Arc<Upstream>,
    ) -> Result<SharedDirector> {
        fs::create_dir_all(&packages).with_context(|| format!("creating the packages folder {}", packages.display()))?;
        fs::create_dir_all(&state).with_context(|| format!("creating the state folder {}", state.display()))?;
        let remembered = read_recent(&state).unwrap_or_else(|e| {
            eprintln!("error: forgetting the remembered background: {e:#}");
            None
        });
        let (screen, effects) = Screen::at_boot(remembered);
        let (stopped, reports) = mpsc::channel::<Stopped>();
        let director = Arc::new(Mutex::new(Self {
            screen,
            running: None,
            fallback: None,
            background_data: None,
            background_states: BTreeMap::new(),
            generation: 0,
            packages,
            state,
            blocked,
            gpu_driver,
            registrar,
            mailbox,
            upstream,
            stopped,
        }));
        lock(&director).apply(effects)?;

        let watched = Arc::clone(&director);
        thread::Builder::new().name("background watch".into()).spawn(move || {
            for report in reports {
                if let Err(e) = lock(&watched).stopped_by_itself(report) {
                    eprintln!("error: {e:#}");
                }
            }
        })?;
        Ok(director)
    }

    pub fn handle(&mut self, event: Event) -> Result<()> {
        let (next, effects) = step(self.screen.clone(), event)?;
        self.screen = next;
        self.apply(effects)
    }

    /// A background chosen from the host: the built-in canvas, or a package already in the packages folder.
    pub fn select(&mut self, name: &str) -> Result<()> {
        let selection = Selection::parse(name)?;
        let Selection::File(background) = selection else {
            println!("Background selected: the built-in canvas");
            return self.handle(Event::BackgroundSelected(Selection::BuiltIn));
        };
        let path = self.packages.join(background.file_name());
        ensure!(path.is_file(), "{} is not in the packages folder {}", background, self.packages.display());
        println!("Background selected: {background}");
        self.background_data = None;
        self.background_states.clear();
        self.handle(Event::BackgroundSelected(Selection::File(background)))
    }

    /// What the selected canvas's host half sent: kept, and handed to the canvas if it's running.
    pub fn background_data(&mut self, payload: Vec<u8>) -> Result<()> {
        if let Some(running) = &self.running {
            running.background.deliver(&payload)?;
        }
        self.background_data = Some(payload);
        Ok(())
    }

    /// A message from the selected canvas's host half: handed to the canvas if it's running, and a
    /// state kept for whenever it starts again.
    pub fn script_message(&mut self, kind: Kind, message: u16, payload: Vec<u8>) -> Result<()> {
        if let Some(running) = &self.running {
            running.background.deliver_message(message, &payload)?;
        }
        if kind == Kind::KeyboardState {
            self.background_states.insert(message, payload);
        }
        Ok(())
    }

    /// A large file started or finished arriving.
    pub fn install(&mut self, started: bool) -> Result<()> {
        self.handle(if started { Event::InstallStarted } else { Event::InstallEnded })
    }

    /// Stops the background if its package is blocked now. The built-in canvas shows instead.
    pub fn stop_blocked(&mut self) -> Result<()> {
        let blocked = self.running.as_ref().and_then(|running| self.blocked.error(&running.board));
        let Some((error, running)) = blocked.and_then(|error| Some((error, self.running.take()?))) else { return Ok(()) };
        eprintln!("error: {} is stopped, because it crashed: {error}", running.board.id());
        running.background.stop();
        self.handle(Event::BackgroundStopped)
    }

    fn stopped_by_itself(&mut self, report: Stopped) -> Result<()> {
        if report.generation != self.generation {
            return Ok(());
        }
        match report.runner {
            Runner::Background => {
                let Some(Running { background, board }) = self.running.take() else { return Ok(()) };
                eprintln!("error: the local background stopped: {:#}", report.error);
                if let (Some(ScriptCrashed(error)), Some(package)) = (report.error.downcast_ref(), board.unpromised()) {
                    self.blocked.crashed(&package, error);
                }
                let start_again = background.uses_gpu_driver() && should_start_again(&report);
                background.stop();
                match &self.screen {
                    Screen::Local(name) if start_again => {
                        let again = Effect::Start(name.clone());
                        self.apply(vec![again])
                    }
                    _ => self.handle(Event::BackgroundStopped),
                }
            }
            Runner::Fallback => {
                let Some(canvas) = self.fallback.take() else { return Ok(()) };
                eprintln!("error: the built-in canvas stopped: {:#}", report.error);
                canvas.stop();
                if should_start_again(&report) { self.apply(vec![Effect::ShowFallback]) } else { Ok(()) }
            }
        }
    }

    /// What a background or canvas runs if it stops by itself.
    fn report_for(&mut self, runner: Runner, drawn_with: InUse) -> impl FnOnce(anyhow::Error) + Send + 'static {
        self.generation += 1;
        let generation = self.generation;
        let stopped = self.stopped.clone();
        // Only fails once the watch thread is gone, at shutdown, when nobody needs the report.
        move |error| drop(stopped.send(Stopped { runner, generation, drawn_with, error }))
    }

    fn play(&mut self, file: &str) -> Result<()> {
        let path = self.packages.join(file);
        let board = Board::open(&path)?;
        if let Some(error) = self.blocked.error(&board) {
            bail!("it isn't run, because it crashed before: {error}");
        }
        let driver = self.gpu_driver.in_use();
        let report = self.report_for(Runner::Background, driver.clone());
        let background =
            LocalBackground::start(&path, driver, self.registrar.clone(), Arc::clone(&self.mailbox), Arc::clone(&self.upstream), report)?;
        if let Some(payload) = &self.background_data
            && let Err(e) = background.deliver(payload)
        {
            eprintln!("error: handing {} its data: {e:#}", board.id());
        }
        for (message, payload) in &self.background_states {
            if let Err(e) = background.deliver_message(*message, payload) {
                eprintln!("error: handing {} message {message}: {e:#}", board.id());
            }
        }
        self.running = Some(Running { background, board });
        Ok(())
    }

    fn apply(&mut self, effects: Vec<Effect>) -> Result<()> {
        let mut failed_start = None;
        for effect in effects {
            match effect {
                Effect::Stop => match self.running.take() {
                    Some(running) => running.background.stop(),
                    None => bail!("asked to stop a background while none was running"),
                },
                Effect::Remember(selection) => write_recent(&self.state, &selection)?,
                Effect::Start(background) => {
                    if let Err(e) = self.play(&background.file_name()) {
                        failed_start = Some(e.context(format!("starting {background}")));
                    }
                }
                Effect::ShowFallback => {
                    ensure!(self.fallback.is_none(), "asked to show the built-in canvas while it was showing");
                    let driver = self.gpu_driver.in_use();
                    let report = self.report_for(Runner::Fallback, driver.clone());
                    match FallbackCanvas::start(driver, self.registrar.clone(), Arc::clone(&self.mailbox), report) {
                        Ok(canvas) => self.fallback = Some(canvas),
                        Err(e) => eprintln!("error: showing the built-in canvas: {e:#}"),
                    }
                }
                Effect::HideFallback => {
                    if let Some(canvas) = self.fallback.take() {
                        canvas.stop();
                    }
                }
            }
        }
        match failed_start {
            Some(e) => {
                eprintln!("error: {e:#}");
                self.handle(Event::BackgroundStopped)
            }
            None => Ok(()),
        }
    }
}

/// Whether a canvas or image that stopped by itself should start again, with ARM's driver. If it
/// crashed with Murrine, this records that. An error of its own, such as its script's, would only repeat.
fn should_start_again(report: &Stopped) -> bool {
    if let Some(Crashed(how)) = report.error.downcast_ref() {
        report.drawn_with.failed(how);
    }
    report.drawn_with.is_out_of_date()
}

pub fn lock(director: &SharedDirector) -> std::sync::MutexGuard<'_, Director> {
    director.lock().expect("director poisoned")
}

fn read_recent(state: &Path) -> Result<Option<Selection>> {
    match fs::read_to_string(state.join(RECENT_FILE)) {
        Ok(text) => Selection::parse(text.trim()).map(Some),
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e).context("reading the remembered background"),
    }
}

fn write_recent(state: &Path, selection: &Selection) -> Result<()> {
    let staging = state.join(format!("{RECENT_FILE}.tmp"));
    fs::write(&staging, selection.as_str()).context("remembering the background")?;
    fs::rename(&staging, state.join(RECENT_FILE)).context("remembering the background")
}

#[cfg(test)]
mod tests {
    use anyhow::anyhow;

    use super::*;
    use crate::gpu_driver::{Files, GpuDriver};

    fn stopped(choice: &Arc<DriverChoice>, error: anyhow::Error) -> Stopped {
        Stopped { runner: Runner::Background, generation: 1, drawn_with: choice.in_use(), error }
    }

    fn crash() -> anyhow::Error {
        Crashed("glassdeck-gpu crashed".into()).into()
    }

    #[test]
    fn only_what_lost_our_driver_starts_again() {
        let folder = std::env::temp_dir().join(format!("glassdeck-director-{}", std::process::id()));
        let _ = fs::remove_dir_all(&folder);
        let choose = |name: &str| {
            let files = Files { record: folder.join(name), log: folder.join("log"), diagnostics: String::new };
            DriverChoice::murrine_unless_it_failed("a".into(), files).unwrap()
        };

        let choice = choose("script");
        assert!(!should_start_again(&stopped(&choice, anyhow!("its script failed"))));
        assert_eq!(choice.now(), GpuDriver::Murrine, "a canvas's own error isn't Murrine's failure");

        let choice = choose("crash");
        let (crashed, other) = (stopped(&choice, crash()), stopped(&choice, anyhow!("ARM's driver couldn't take over")));
        assert!(should_start_again(&crashed));
        assert_eq!(choice.now(), GpuDriver::Arms);
        assert!(should_start_again(&other), "Murrine had failed while it was using it");
        assert!(!should_start_again(&stopped(&choice, crash())), "there's nothing after ARM's");
        assert!(!should_start_again(&stopped(&DriverChoice::arms(), crash())));
        fs::remove_dir_all(&folder).unwrap();
    }
}
