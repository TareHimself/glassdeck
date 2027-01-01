//! Carries out the screen table: starts local backgrounds, the built-in canvas and the scripts of canvases
//! the host draws, and remembers the chosen background. Whatever is on screen keeps running until what
//! replaces it has a picture up, so a switch never freezes or goes black.

use std::collections::BTreeMap;
use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use anyhow::{Context, Result, bail, ensure};
use glassdeck_gpu::state::ScriptCrashed;
use glassdeck_layout::Variant;
use glassdeck_package::{Board, Content};
use glassdeck_proto::{BUILT_IN_BACKGROUND, ScriptKind};

use crate::blocked::BlockedPackages;
use crate::handover::{self, Fed, Handover};
use crate::local::LocalBackground;
use crate::mailbox::{FeedId, Mailbox, Mailboxes};
use crate::platform::{BuiltInCanvas, HostCanvasScript, Registrar};
use crate::screen::{BackgroundName, Effect, Event, RunsOn, Screen, Selection, step};
use crate::script_log::{PackageLog, ScriptLog};
use crate::unfinished_start::Start;
use crate::local::BackgroundKeys;
use crate::upstream::Upstream;
use crate::whole_file;

/// The keyboard's own record of the chosen background, in its state folder
const RECENT_FILE: &str = "background";
/// The host's pictures count as stopped once none has come for this long, and the built-in canvas shows.
const HOST_SILENCE: Duration = Duration::from_millis(500);
const HOST_WATCH_EVERY: Duration = Duration::from_millis(100);

pub type SharedDirector = Arc<Mutex<Director>>;

struct Stopped {
    what: Stopper,
    error: anyhow::Error,
}

/// What stopped by itself: a feed's source, or one run of the script of a canvas the host draws.
#[derive(Clone, Copy)]
enum Stopper {
    Feed(FeedId),
    Script(u64),
}

/// What the director runs.
enum Source {
    /// A background playing here, and the board it was started from, which may have been replaced since
    Background { name: BackgroundName, background: LocalBackground, board: Arc<Board> },
    BuiltIn(BuiltInCanvas),
    /// The host's pictures of the canvas it draws. Their stream belongs to the Link session.
    Host(BackgroundName),
}

/// The script of a canvas the host draws, which run of it this is, and the board it was started from.
struct HostScript {
    run: u64,
    name: BackgroundName,
    script: HostCanvasScript,
    board: Board,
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
            Source::BuiltIn(_) | Source::Host(_) => None,
        }
    }

    fn describe(&self) -> String {
        match &self.source {
            Source::Background { name, .. } => name.to_string(),
            Source::BuiltIn(_) => "the built-in canvas".into(),
            Source::Host(name) => format!("the host's pictures of {name}"),
        }
    }

    fn stop(self) {
        match self.source {
            Source::Background { background, .. } => background.stop(),
            Source::BuiltIn(canvas) => canvas.stop(),
            Source::Host(_) => {}
        }
    }
}

impl Fed for Playing {
    fn feed(&self) -> FeedId {
        self.feed
    }
}

/// The parts of the receiver the director works with.
pub struct Parts {
    pub packages: PathBuf,
    /// Where the keyboard keeps its own state: the chosen background, here
    pub state: PathBuf,
    pub blocked: Arc<BlockedPackages>,
    pub registrar: Registrar,
    pub mailboxes: Arc<Mailboxes>,
    pub layout: Variant,
    pub background_keys: Arc<BackgroundKeys>,
    pub upstream: Arc<Upstream>,
    pub script_log: Arc<ScriptLog>,
}

pub struct Director {
    parts: Parts,
    screen: Screen,
    /// What's on screen, or was last, which runs until what replaces it has a picture up, and what's
    /// starting to take its place
    playing: Handover<Playing>,
    /// The selected background's latest data from the host, handed to it again whenever it starts.
    background_data: Option<Vec<u8>>,
    /// The selected canvas's latest value of each `KeyboardState`, by message number, handed over like `background_data`.
    background_states: BTreeMap<u16, Vec<u8>>,
    /// The script of the chosen canvas, while the host draws it.
    script: Option<HostScript>,
    script_runs: u64,
    /// The host's pictures of the canvas it draws, from when their stream begins until it ends.
    host_pictures: Option<Arc<Mailbox>>,
    stopped: Sender<Stopped>,
}

impl Director {
    /// `on_screen` hears each feed whose first picture has gone up, replacing what was there.
    pub fn start(parts: Parts, on_screen: Receiver<FeedId>, start: Start) -> Result<SharedDirector> {
        fs::create_dir_all(&parts.packages).with_context(|| format!("creating the packages folder {}", parts.packages.display()))?;
        fs::create_dir_all(&parts.state).with_context(|| format!("creating the state folder {}", parts.state.display()))?;
        let remembered = match start {
            Start::Remembered => read_recent(&parts.state).unwrap_or_else(|e| {
                eprintln!("error: reading the saved background: {e:#}; starting with the built-in one");
                None
            }),
            Start::Bare => None,
        };
        let (screen, effects) = Screen::at_boot(remembered);
        let (stopped, reports) = mpsc::channel::<Stopped>();
        let director = Arc::new(Mutex::new(Self {
            parts,
            screen,
            playing: Handover::default(),
            background_data: None,
            background_states: BTreeMap::new(),
            script: None,
            script_runs: 0,
            host_pictures: None,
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
            for feed in on_screen {
                lock(&watched).on_screen(feed);
            }
        })?;
        let watched = Arc::clone(&director);
        thread::Builder::new().name("host watch".into()).spawn(move || {
            loop {
                thread::sleep(HOST_WATCH_EVERY);
                if let Err(e) = lock(&watched).watch_host(Instant::now()) {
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

    /// A background chosen from the host: the built-in canvas, or a package already in the packages folder,
    /// played here or drawn by the host.
    pub fn select(&mut self, name: &str, runs_on: RunsOn) -> Result<()> {
        let selection = Selection::parse(name, runs_on)?;
        let Selection::File(chosen) = &selection else {
            println!("Background selected: the built-in canvas");
            return self.handle(Event::BackgroundSelected(selection));
        };
        let path = self.parts.packages.join(chosen.name.file_name());
        ensure!(path.is_file(), "{} is not in the packages folder {}", chosen.name, self.parts.packages.display());
        println!("Background selected: {selection}");
        self.background_data = None;
        self.background_states.clear();
        self.handle(Event::BackgroundSelected(selection))
    }

    /// The sender's connection closed: the host's pictures, which came over it, stopped with it, and a
    /// stream it left open ends.
    pub fn sender_gone(&mut self) -> Result<()> {
        self.host_pictures_ended()?;
        self.handle(Event::SenderGone)
    }

    /// The host began a stream of its pictures of the canvas it draws. It starts from nothing, so the
    /// script's next frame carries every input.
    pub fn host_pictures_began(&mut self, pictures: Arc<Mailbox>) {
        if let Some(HostScript { name, script, .. }) = &self.script
            && let Err(e) = script.send_everything()
        {
            eprintln!("error: getting every input from the script of {name}: {e:#}");
        }
        self.host_pictures = Some(pictures);
    }

    /// The host's pictures stopped: their stream ended, or the Link dropped.
    pub fn host_pictures_ended(&mut self) -> Result<()> {
        self.host_pictures = None;
        self.watch_host(Instant::now())
    }

    /// Tells the screen table when the host's pictures start coming, and when they stop.
    fn watch_host(&mut self, now: Instant) -> Result<()> {
        let &Screen::Host { drawing, .. } = &self.screen else { return Ok(()) };
        let last = self.host_pictures.as_ref().and_then(|pictures| pictures.last_put());
        let coming = last.is_some_and(|at| now.duration_since(at) < HOST_SILENCE);
        match (drawing, coming) {
            (false, true) => self.handle(Event::HostDrawing),
            (true, false) => self.handle(Event::HostStopped),
            _ => Ok(()),
        }
    }

    /// The selected background: the one coming, or else the one on screen.
    fn selected(&self) -> Option<&LocalBackground> {
        self.playing.latest().and_then(Playing::background)
    }

    /// What the selected canvas's host half sent: kept, and handed to the canvas if it's running.
    pub fn background_data(&mut self, payload: Vec<u8>) -> Result<()> {
        if let Some(background) = self.selected() {
            background.deliver(&payload)?;
        }
        if let Some(HostScript { script, .. }) = &self.script {
            script.deliver(&payload)?;
        }
        self.background_data = Some(payload);
        Ok(())
    }

    /// A message from the selected canvas's host half: handed to the canvas if it's running, and a
    /// state kept for whenever it starts again.
    pub fn script_message(&mut self, kind: ScriptKind, message: u16, payload: Vec<u8>) -> Result<()> {
        if let Some(background) = self.selected() {
            background.deliver_message(message, &payload)?;
        }
        if let Some(HostScript { script, .. }) = &self.script {
            script.deliver_message(message, &payload)?;
        }
        if kind == ScriptKind::KeyboardState {
            self.background_states.insert(message, payload);
        }
        Ok(())
    }

    /// A package file was replaced. A background running from it starts again from the new one, and
    /// takes over from the old one once it has a picture. A script the host draws for starts again too.
    pub fn board_replaced(&mut self, file_name: &str) -> Result<()> {
        if let Screen::Host { background, .. } = &self.screen
            && background.file_name() == file_name
        {
            let name = background.clone();
            return self.apply(vec![Effect::StartScript(name)]);
        }
        let running = self.playing.iter().find_map(|playing| match &playing.source {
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
        if let Some(HostScript { name, board, .. }) = &self.script
            && let Some(error) = self.parts.blocked.error(board)
        {
            eprintln!("error: the script of {name} is stopped, because it crashed: {error}");
            let owned_the_screen = matches!(&self.screen, Screen::Host { background, .. } if background == name);
            self.stop_script();
            if owned_the_screen {
                return self.handle(Event::BackgroundStopped);
            }
        }
        if let Some((feed, error)) = self.blocked_error(self.playing.incoming()) {
            eprintln!("error: {error}");
            self.follow(handover::Event::Stopped(feed));
            return self.handle(Event::BackgroundStopped);
        }
        if let Some((feed, error)) = self.blocked_error(self.playing.shown()) {
            eprintln!("error: {error}");
            self.follow(handover::Event::Stopped(feed));
            if self.playing.incoming().is_none() {
                return self.handle(Event::BackgroundStopped);
            }
        }
        Ok(())
    }

    /// `playing`'s feed and why it has to stop, if it's a background whose package is blocked now.
    fn blocked_error(&self, playing: Option<&Playing>) -> Option<(FeedId, String)> {
        let playing = playing?;
        let Source::Background { board, .. } = &playing.source else { return None };
        let error = self.parts.blocked.error(board)?;
        Some((playing.feed, format!("{} is stopped, because it crashed: {error}", playing.describe())))
    }

    /// `feed`'s first picture is up in place of what was there, which can stop now. If it was coming,
    /// it's what's shown; any other feed is a stream's.
    fn on_screen(&mut self, feed: FeedId) {
        if self.follow(handover::Event::TookOver(feed)) == Some(handover::Effect::Up)
            && let Some(playing) = self.playing.shown()
        {
            println!("On screen: {}, {} ms after it started", playing.describe(), playing.started.elapsed().as_millis());
        }
    }

    /// Moves the handover on, and stops whatever it lets go.
    fn follow(&mut self, event: handover::Event<Playing>) -> Option<handover::Effect> {
        let step = handover::step(std::mem::take(&mut self.playing), event);
        self.playing = step.handover;
        for playing in step.let_go {
            playing.stop();
        }
        step.effect
    }

    fn stopped_by_itself(&mut self, report: Stopped) -> Result<()> {
        match report.what {
            Stopper::Feed(feed) => self.feed_stopped(feed, report.error),
            Stopper::Script(run) => self.script_stopped(run, report.error),
        }
    }

    /// The script of a canvas the host draws stopped. The host's pictures are kept: choosing the canvas
    /// again shows them, as the host still draws it.
    fn script_stopped(&mut self, run: u64, error: anyhow::Error) -> Result<()> {
        let Some(HostScript { name, script, board, .. }) = self.script.take_if(|script| script.run == run) else { return Ok(()) };
        eprintln!("error: the script of {name} stopped: {error:#}");
        self.log_of(&name).error(format!("{error:#}"));
        if let (Some(ScriptCrashed(crash)), Some(package)) = (error.downcast_ref(), board.unpromised()) {
            self.parts.blocked.crashed(&package, crash);
        }
        script.stop();
        match &self.screen {
            Screen::Host { background, .. } if *background == name => self.handle(Event::BackgroundStopped),
            _ => Ok(()),
        }
    }

    fn feed_stopped(&mut self, feed: FeedId, error: anyhow::Error) -> Result<()> {
        let Some(playing) = self.playing.iter().find(|playing| playing.feed == feed) else { return Ok(()) };
        let stopped = match &playing.source {
            Source::Background { name, board, .. } => {
                eprintln!("error: the local background stopped: {error:#}");
                self.log_of(name).error(format!("{error:#}"));
                if let (Some(ScriptCrashed(crash)), Some(package)) = (error.downcast_ref(), board.unpromised()) {
                    self.parts.blocked.crashed(&package, crash);
                }
                Some(name.clone())
            }
            Source::BuiltIn(_) | Source::Host(_) => {
                eprintln!("error: {} stopped: {error:#}", playing.describe());
                None
            }
        };
        self.follow(handover::Event::Stopped(feed));
        // What's being replaced anyway needs nothing in its place.
        if self.playing.incoming().is_some() {
            return Ok(());
        }
        match (stopped, &self.screen) {
            (Some(name), Screen::Local(owner)) if *owner == name => self.handle(Event::BackgroundStopped),
            // A stream or another choice owns the screen now.
            (Some(_), _) => Ok(()),
            (None, _) => {
                self.parts.mailboxes.stop_waiting();
                Ok(())
            }
        }
    }

    fn log_of(&self, background: &BackgroundName) -> PackageLog {
        self.parts.script_log.of_board(background.as_str(), Some(&self.parts.packages.join(background.file_name())))
    }

    /// What a background, canvas or script runs if it stops by itself.
    fn report_for(&self, what: Stopper) -> impl FnOnce(anyhow::Error) + Send + 'static {
        let stopped = self.stopped.clone();
        // Only fails once the watch thread is gone, at shutdown, when nobody needs the report.
        move |error| drop(stopped.send(Stopped { what, error }))
    }

    /// Starts `name` to take over the screen. If it's already on screen, that's kept, unless it has to restart.
    fn start_background(&mut self, name: &BackgroundName, restart: Restart) -> Result<()> {
        let started = self.take_over_with(name, restart);
        started.inspect_err(|e| self.log_of(name).error(format!("{e:#}")))
    }

    fn take_over_with(&mut self, name: &BackgroundName, restart: Restart) -> Result<()> {
        if restart == Restart::IfNotRunning {
            if self.playing.incoming().is_some_and(|incoming| incoming.is_background(name)) {
                return Ok(());
            }
            if let Some(shown) = self.playing.shown().filter(|shown| shown.is_background(name)) {
                self.parts.mailboxes.expect(shown.feed);
                self.abandon();
                return Ok(());
            }
        }
        self.abandon();
        let path = self.parts.packages.join(name.file_name());
        let board = Arc::new(Board::open(&path)?);
        if let Some(error) = self.parts.blocked.error(&board) {
            bail!("it doesn't run, because it crashed before: {error}");
        }
        let mailbox = self.parts.mailboxes.open();
        let feed = mailbox.feed();
        let report = self.report_for(Stopper::Feed(feed));
        self.parts.mailboxes.expect(feed);
        let background = LocalBackground::start(&path, Arc::clone(&board), self.parts.registrar.clone(), mailbox, self.parts.layout, self.log_of(name), report)?;
        self.parts.background_keys.follow(background.key_sink());
        if let Some(payload) = &self.background_data
            && let Err(e) = background.deliver(payload)
        {
            eprintln!("error: sending {} its data: {e:#}", board.id());
        }
        for (message, payload) in &self.background_states {
            if let Err(e) = background.deliver_message(*message, payload) {
                eprintln!("error: sending {} message {message}: {e:#}", board.id());
            }
        }
        self.follow(handover::Event::Expect(Playing {
            feed,
            started: Instant::now(),
            source: Source::Background { name: name.clone(), background, board },
        }));
        Ok(())
    }

    /// Starts the built-in canvas to take over the screen, unless it's on screen already.
    fn start_built_in(&mut self) -> Result<()> {
        if self.playing.incoming().is_some_and(|incoming| matches!(incoming.source, Source::BuiltIn(_))) {
            return Ok(());
        }
        if let Some(shown) = self.playing.shown().filter(|shown| matches!(shown.source, Source::BuiltIn(_))) {
            self.parts.mailboxes.expect(shown.feed);
            self.abandon();
            return Ok(());
        }
        self.abandon();
        let mailbox = self.parts.mailboxes.open();
        let feed = mailbox.feed();
        let report = self.report_for(Stopper::Feed(feed));
        self.parts.mailboxes.expect(feed);
        match BuiltInCanvas::start(self.parts.registrar.clone(), mailbox, self.parts.layout, self.parts.script_log.of(BUILT_IN_BACKGROUND), report) {
            Ok(canvas) => {
                self.follow(handover::Event::Expect(Playing { feed, started: Instant::now(), source: Source::BuiltIn(canvas) }));
            }
            Err(e) => {
                eprintln!("error: showing the built-in canvas: {e:#}");
                self.parts.mailboxes.stop_waiting();
            }
        }
        Ok(())
    }

    /// Runs the script of `name`, a canvas the host draws, in place of any other.
    fn start_script(&mut self, name: &BackgroundName) -> Result<()> {
        let started = self.replace_script(name);
        started.inspect_err(|e| self.log_of(name).error(format!("{e:#}")))
    }

    fn replace_script(&mut self, name: &BackgroundName) -> Result<()> {
        self.stop_script();
        let path = self.parts.packages.join(name.file_name());
        let board = Board::open(&path)?;
        ensure!(matches!(board.manifest().kind, glassdeck_package::Kind::Background(Content::Canvas(_))), "only a canvas can be drawn on the host");
        if let Some(error) = self.parts.blocked.error(&board) {
            bail!("it doesn't run, because it crashed before: {error}");
        }
        self.script_runs += 1;
        let run = self.script_runs;
        let report = self.report_for(Stopper::Script(run));
        let log = self.log_of(name);
        let script = HostCanvasScript::start(&path, self.parts.registrar.clone(), Arc::clone(&self.parts.upstream), self.parts.layout, log, report)?;
        self.parts.background_keys.follow(script.key_sink());
        if let Some(payload) = &self.background_data
            && let Err(e) = script.deliver(payload)
        {
            eprintln!("error: sending {} its data: {e:#}", board.id());
        }
        for (message, payload) in &self.background_states {
            if let Err(e) = script.deliver_message(*message, payload) {
                eprintln!("error: sending {} message {message}: {e:#}", board.id());
            }
        }
        self.script = Some(HostScript { run, name: name.clone(), script, board });
        Ok(())
    }

    fn stop_script(&mut self) {
        if let Some(HostScript { script, .. }) = self.script.take() {
            script.stop();
        }
    }

    /// Shows the host's pictures once the next one comes, unless they're on screen already.
    fn show_host(&mut self) {
        let (Some(pictures), Screen::Host { background, .. }) = (&self.host_pictures, &self.screen) else { return };
        let (feed, name) = (pictures.feed(), background.clone());
        if self.playing.incoming().is_some_and(|incoming| incoming.feed == feed) {
            return;
        }
        self.parts.mailboxes.expect(feed);
        self.follow(handover::Event::Expect(Playing { feed, started: Instant::now(), source: Source::Host(name) }));
    }

    /// Stops whatever was starting.
    fn abandon(&mut self) {
        self.follow(handover::Event::Cancel);
    }

    fn apply(&mut self, effects: Vec<Effect>) -> Result<()> {
        let mut failed_start = None;
        for effect in effects {
            match effect {
                Effect::Remember(selection) => write_recent(&self.parts.state, &selection)?,
                Effect::Start(background) => {
                    if let Err(e) = self.start_background(&background, Restart::IfNotRunning) {
                        failed_start = Some(e.context(format!("starting {background}")));
                    }
                }
                Effect::StartScript(background) => {
                    if let Err(e) = self.start_script(&background) {
                        failed_start = Some(e.context(format!("starting the script of {background}")));
                    }
                }
                Effect::StopScript => {
                    self.stop_script();
                    // They were of that choice; the next choice's come in a stream of their own.
                    self.host_pictures = None;
                }
                Effect::ShowBuiltIn => self.start_built_in()?,
                Effect::ShowHost => self.show_host(),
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

pub fn lock(director: &SharedDirector) -> std::sync::MutexGuard<'_, Director> {
    director.lock().expect("director poisoned")
}

/// The remembered background's board file, if it's a package.
pub fn remembered_board(state: &Path) -> Result<Option<String>> {
    Ok(match read_recent(state)? {
        Some(Selection::File(chosen)) => Some(chosen.name.file_name()),
        Some(Selection::BuiltIn) | None => None,
    })
}

fn read_recent(state: &Path) -> Result<Option<Selection>> {
    match fs::read_to_string(state.join(RECENT_FILE)) {
        Ok(text) => Selection::read_remembered(&text).map(Some),
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e).context("reading the saved background"),
    }
}

fn write_recent(state: &Path, selection: &Selection) -> Result<()> {
    whole_file::write(&state.join(RECENT_FILE), selection.remembered().as_bytes()).context("saving the background")
}

