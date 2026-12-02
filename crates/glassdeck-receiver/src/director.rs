//! Carries out the screen table: starts local backgrounds and the built-in canvas, and remembers the chosen
//! background. Whatever is on screen keeps running until what replaces it has a picture up, so a switch never
//! freezes or goes black.

use std::collections::BTreeMap;
use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Instant;

use anyhow::{Context, Result, bail, ensure};
use glassdeck_gpu::state::ScriptCrashed;
use glassdeck_package::Board;
use glassdeck_proto::Kind;

use crate::blocked::BlockedPackages;
use crate::gpu_driver::{Crashed, DriverChoice, InUse};
use crate::local::LocalBackground;
use crate::mailbox::{FeedId, Mailboxes};
use crate::platform::{FallbackCanvas, Registrar};
use crate::screen::{BackgroundName, Effect, Event, Screen, Selection, step};
use crate::switching::ScreenNews;
use crate::upstream::Upstream;

/// The keyboard's own record of the chosen background, in its state folder
const RECENT_FILE: &str = "background";

pub type SharedDirector = Arc<Mutex<Director>>;

struct Stopped {
    feed: FeedId,
    drawn_with: InUse,
    error: anyhow::Error,
}

/// What the director runs.
enum Source {
    /// A background playing here, and the board it was started from, which may have been replaced since
    Background { name: BackgroundName, background: LocalBackground, board: Board },
    BuiltIn(FallbackCanvas),
}

/// A source, the feed its pictures come in, and when it started.
struct Playing {
    feed: FeedId,
    started: Instant,
    source: Source,
}

impl Playing {
    fn is_background(&self, wanted: &BackgroundName) -> bool {
        matches!(&self.source, Source::Background { name, .. } if name == wanted)
    }

    fn background(&self) -> Option<&LocalBackground> {
        match &self.source {
            Source::Background { background, .. } => Some(background),
            Source::BuiltIn(_) => None,
        }
    }

    fn describe(&self) -> String {
        match &self.source {
            Source::Background { name, .. } => name.to_string(),
            Source::BuiltIn(_) => "the built-in canvas".into(),
        }
    }

    fn stop(self) {
        match self.source {
            Source::Background { background, .. } => background.stop(),
            Source::BuiltIn(canvas) => canvas.stop(),
        }
    }
}

pub struct Director {
    screen: Screen,
    /// What's on screen, or was last: it runs until what replaces it has a picture up.
    shown: Option<Playing>,
    /// Started, and waiting for its first picture to take over the screen.
    incoming: Option<Playing>,
    /// The selected background's latest data from the host, handed to it again whenever it starts.
    background_data: Option<Vec<u8>>,
    /// The selected canvas's latest value of each `KeyboardState`, by message number, handed over like `background_data`.
    background_states: BTreeMap<u16, Vec<u8>>,
    packages: PathBuf,
    /// Where the keyboard keeps its own state: the chosen background, here
    state: PathBuf,
    blocked: Arc<BlockedPackages>,
    /// What every canvas and image starts with, the built-in canvas too
    gpu_driver: Arc<DriverChoice>,
    registrar: Registrar,
    mailboxes: Arc<Mailboxes>,
    upstream: Arc<Upstream>,
    stopped: Sender<Stopped>,
}

impl Director {
    /// `on_screen` hears each feed's first picture, and when it took over the screen.
    pub fn start(
        packages: PathBuf,
        state: PathBuf,
        blocked: Arc<BlockedPackages>,
        gpu_driver: Arc<DriverChoice>,
        registrar: Registrar,
        mailboxes: Arc<Mailboxes>,
        upstream: Arc<Upstream>,
        on_screen: Receiver<ScreenNews>,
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
            shown: None,
            incoming: None,
            background_data: None,
            background_states: BTreeMap::new(),
            packages,
            state,
            blocked,
            gpu_driver,
            registrar,
            mailboxes,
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
        let watched = Arc::clone(&director);
        thread::Builder::new().name("screen watch".into()).spawn(move || {
            for news in on_screen {
                lock(&watched).on_screen(news);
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

    /// The selected background: the one coming, or else the one on screen.
    fn selected(&self) -> Option<&LocalBackground> {
        self.incoming.as_ref().or(self.shown.as_ref()).and_then(Playing::background)
    }

    /// What the selected canvas's host half sent: kept, and handed to the canvas if it's running.
    pub fn background_data(&mut self, payload: Vec<u8>) -> Result<()> {
        if let Some(background) = self.selected() {
            background.deliver(&payload)?;
        }
        self.background_data = Some(payload);
        Ok(())
    }

    /// A message from the selected canvas's host half: handed to the canvas if it's running, and a
    /// state kept for whenever it starts again.
    pub fn script_message(&mut self, kind: Kind, message: u16, payload: Vec<u8>) -> Result<()> {
        if let Some(background) = self.selected() {
            background.deliver_message(message, &payload)?;
        }
        if kind == Kind::KeyboardState {
            self.background_states.insert(message, payload);
        }
        Ok(())
    }

    /// A package file was replaced. A background running from it starts again from the new one, and
    /// takes over from the old one once it has a picture.
    pub fn board_replaced(&mut self, file_name: &str) -> Result<()> {
        let running = [&self.incoming, &self.shown].into_iter().flatten().find_map(|playing| match &playing.source {
            Source::Background { name, .. } if name.file_name() == file_name => Some(name.clone()),
            _ => None,
        });
        match running {
            Some(name) if matches!(&self.screen, Screen::Local(owner) if *owner == name) => self.start_background(&name, Restart::Always),
            _ => Ok(()),
        }
    }

    /// Stops a background whose package is blocked now. The built-in canvas shows instead.
    pub fn stop_blocked(&mut self) -> Result<()> {
        let blocked = |playing: &Option<Playing>| match playing.as_ref().map(|playing| &playing.source) {
            Some(Source::Background { board, .. }) => self.blocked.error(board),
            _ => None,
        };
        if let Some(error) = blocked(&self.incoming) {
            let incoming = self.incoming.take().expect("it was just looked at");
            eprintln!("error: {} is stopped, because it crashed: {error}", incoming.describe());
            incoming.stop();
            return self.handle(Event::BackgroundStopped);
        }
        if let Some(error) = blocked(&self.shown) {
            let shown = self.shown.take().expect("it was just looked at");
            eprintln!("error: {} is stopped, because it crashed: {error}", shown.describe());
            shown.stop();
            if self.incoming.is_none() {
                return self.handle(Event::BackgroundStopped);
            }
        }
        Ok(())
    }

    /// A feed's first picture went up, or it took over the screen. If it's the one coming, it's what's
    /// shown now; any other is a stream's, which replaces whatever was shown.
    fn on_screen(&mut self, news: ScreenNews) {
        let feed = match news {
            ScreenNews::FirstPicture(feed) => {
                if let Some(incoming) = self.incoming.as_ref().filter(|incoming| incoming.feed == feed) {
                    println!("First picture: {}, {} ms after it started", incoming.describe(), incoming.started.elapsed().as_millis());
                }
                return;
            }
            ScreenNews::Owner(feed) => feed,
        };
        if self.shown.as_ref().is_some_and(|shown| shown.feed == feed) {
            return;
        }
        let replacement = self.incoming.take_if(|incoming| incoming.feed == feed);
        if let Some(playing) = &replacement {
            println!("On screen: {}, {} ms after it started", playing.describe(), playing.started.elapsed().as_millis());
        }
        if let Some(replaced) = std::mem::replace(&mut self.shown, replacement) {
            replaced.stop();
        }
    }

    fn stopped_by_itself(&mut self, report: Stopped) -> Result<()> {
        let playing = if self.incoming.as_ref().is_some_and(|incoming| incoming.feed == report.feed) {
            self.incoming.take()
        } else if self.shown.as_ref().is_some_and(|shown| shown.feed == report.feed) {
            self.shown.take()
        } else {
            None
        };
        let Some(playing) = playing else { return Ok(()) };
        // What's being replaced anyway needs nothing in its place.
        let owned_the_screen = self.incoming.is_none();
        let start_again = match &playing.source {
            Source::Background { background, board, .. } => {
                eprintln!("error: the local background stopped: {:#}", report.error);
                if let (Some(ScriptCrashed(error)), Some(package)) = (report.error.downcast_ref(), board.unpromised()) {
                    self.blocked.crashed(&package, error);
                }
                background.uses_gpu_driver() && should_start_again(&report)
            }
            Source::BuiltIn(_) => {
                eprintln!("error: the built-in canvas stopped: {:#}", report.error);
                should_start_again(&report)
            }
        };
        let again = match &playing.source {
            Source::Background { name, .. } => Some(name.clone()),
            Source::BuiltIn(_) => None,
        };
        playing.stop();
        if !owned_the_screen {
            return Ok(());
        }
        match (again, &self.screen) {
            (Some(name), Screen::Local(owner)) if *owner == name => {
                if start_again { self.start_background(&name, Restart::Always) } else { self.handle(Event::BackgroundStopped) }
            }
            // A stream or another choice owns the screen now.
            (Some(_), _) => Ok(()),
            (None, Screen::Fallback { .. }) if start_again => self.start_built_in(),
            (None, _) => {
                self.mailboxes.stop_waiting();
                Ok(())
            }
        }
    }

    /// What a background or canvas runs if it stops by itself.
    fn report_for(&self, feed: FeedId, drawn_with: InUse) -> impl FnOnce(anyhow::Error) + Send + 'static {
        let stopped = self.stopped.clone();
        // Only fails once the watch thread is gone, at shutdown, when nobody needs the report.
        move |error| drop(stopped.send(Stopped { feed, drawn_with, error }))
    }

    /// Starts `name` to take over the screen. If it's already on screen, that's kept, unless it has to restart.
    fn start_background(&mut self, name: &BackgroundName, restart: Restart) -> Result<()> {
        if restart == Restart::IfNotRunning {
            if self.incoming.as_ref().is_some_and(|incoming| incoming.is_background(name)) {
                return Ok(());
            }
            if let Some(shown) = self.shown.as_ref().filter(|shown| shown.is_background(name)) {
                self.mailboxes.expect(shown.feed);
                self.abandon();
                return Ok(());
            }
        }
        self.abandon();
        let path = self.packages.join(name.file_name());
        let board = Board::open(&path)?;
        if let Some(error) = self.blocked.error(&board) {
            bail!("it isn't run, because it crashed before: {error}");
        }
        let mailbox = self.mailboxes.open();
        let feed = mailbox.feed();
        let driver = self.gpu_driver.in_use();
        let report = self.report_for(feed, driver.clone());
        self.mailboxes.expect(feed);
        let background = LocalBackground::start(&path, driver, self.registrar.clone(), mailbox, Arc::clone(&self.upstream), report)?;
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
        self.incoming = Some(Playing { feed, started: Instant::now(), source: Source::Background { name: name.clone(), background, board } });
        Ok(())
    }

    /// Starts the built-in canvas to take over the screen, unless it's on screen already.
    fn start_built_in(&mut self) -> Result<()> {
        if self.incoming.as_ref().is_some_and(|incoming| matches!(incoming.source, Source::BuiltIn(_))) {
            return Ok(());
        }
        if let Some(shown) = self.shown.as_ref().filter(|shown| matches!(shown.source, Source::BuiltIn(_))) {
            self.mailboxes.expect(shown.feed);
            self.abandon();
            return Ok(());
        }
        self.abandon();
        let mailbox = self.mailboxes.open();
        let feed = mailbox.feed();
        let driver = self.gpu_driver.in_use();
        let report = self.report_for(feed, driver.clone());
        self.mailboxes.expect(feed);
        match FallbackCanvas::start(driver, self.registrar.clone(), mailbox, report) {
            Ok(canvas) => self.incoming = Some(Playing { feed, started: Instant::now(), source: Source::BuiltIn(canvas) }),
            Err(e) => {
                eprintln!("error: showing the built-in canvas: {e:#}");
                self.mailboxes.stop_waiting();
            }
        }
        Ok(())
    }

    /// Stops whatever was starting.
    fn abandon(&mut self) {
        if let Some(incoming) = self.incoming.take() {
            incoming.stop();
        }
    }

    fn apply(&mut self, effects: Vec<Effect>) -> Result<()> {
        let mut failed_start = None;
        for effect in effects {
            match effect {
                Effect::Remember(selection) => write_recent(&self.state, &selection)?,
                Effect::Start(background) => {
                    if let Err(e) = self.start_background(&background, Restart::IfNotRunning) {
                        failed_start = Some(e.context(format!("starting {background}")));
                    }
                }
                Effect::ShowFallback => self.start_built_in()?,
                Effect::Abandon => self.abandon(),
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

#[derive(Clone, Copy, PartialEq, Eq)]
enum Restart {
    /// A new run, even of what's on screen: its file changed, or it failed
    Always,
    IfNotRunning,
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
        Stopped { feed: FeedId::for_test(1), drawn_with: choice.in_use(), error }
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
