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
use glassdeck_layout::Variant;
use glassdeck_package::Board;
use glassdeck_proto::ScriptKind;

use crate::blocked::BlockedPackages;
use crate::handover::{self, Fed, Handover};
use crate::local::LocalBackground;
use crate::mailbox::{FeedId, Mailboxes};
use crate::platform::{BuiltInCanvas, Registrar};
use crate::screen::{BackgroundName, Effect, Event, Screen, Selection, step};
use crate::local::BackgroundKeys;
use crate::whole_file;

/// The keyboard's own record of the chosen background, in its state folder
const RECENT_FILE: &str = "background";

pub type SharedDirector = Arc<Mutex<Director>>;

struct Stopped {
    feed: FeedId,
    error: anyhow::Error,
}

/// What the director runs.
enum Source {
    /// A background playing here, and the board it was started from, which may have been replaced since
    Background { name: BackgroundName, background: LocalBackground, board: Arc<Board> },
    BuiltIn(BuiltInCanvas),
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

impl Fed for Playing {
    fn feed(&self) -> FeedId {
        self.feed
    }
}

pub struct Director {
    screen: Screen,
    /// What's on screen, or was last, which runs until what replaces it has a picture up, and what's
    /// starting to take its place
    playing: Handover<Playing>,
    /// The selected background's latest data from the host, handed to it again whenever it starts.
    background_data: Option<Vec<u8>>,
    /// The selected canvas's latest value of each `KeyboardState`, by message number, handed over like `background_data`.
    background_states: BTreeMap<u16, Vec<u8>>,
    packages: PathBuf,
    /// Where the keyboard keeps its own state: the chosen background, here
    state: PathBuf,
    blocked: Arc<BlockedPackages>,
    registrar: Registrar,
    mailboxes: Arc<Mailboxes>,
    layout: Variant,
    background_keys: Arc<BackgroundKeys>,
    stopped: Sender<Stopped>,
}

impl Director {
    /// `on_screen` hears each feed whose first picture has gone up, replacing what was there.
    pub fn start(
        packages: PathBuf,
        state: PathBuf,
        blocked: Arc<BlockedPackages>,
        registrar: Registrar,
        mailboxes: Arc<Mailboxes>,
        layout: Variant,
        background_keys: Arc<BackgroundKeys>,
        on_screen: Receiver<FeedId>,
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
            playing: Handover::default(),
            background_data: None,
            background_states: BTreeMap::new(),
            packages,
            state,
            blocked,
            registrar,
            mailboxes,
            layout,
            background_keys,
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
        self.playing.latest().and_then(Playing::background)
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
    pub fn script_message(&mut self, kind: ScriptKind, message: u16, payload: Vec<u8>) -> Result<()> {
        if let Some(background) = self.selected() {
            background.deliver_message(message, &payload)?;
        }
        if kind == ScriptKind::KeyboardState {
            self.background_states.insert(message, payload);
        }
        Ok(())
    }

    /// A package file was replaced. A background running from it starts again from the new one, and
    /// takes over from the old one once it has a picture.
    pub fn board_replaced(&mut self, file_name: &str) -> Result<()> {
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
        let error = self.blocked.error(board)?;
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
        let Some(playing) = self.playing.iter().find(|playing| playing.feed == report.feed) else { return Ok(()) };
        let stopped = match &playing.source {
            Source::Background { name, board, .. } => {
                eprintln!("error: the local background stopped: {:#}", report.error);
                if let (Some(ScriptCrashed(error)), Some(package)) = (report.error.downcast_ref(), board.unpromised()) {
                    self.blocked.crashed(&package, error);
                }
                Some(name.clone())
            }
            Source::BuiltIn(_) => {
                eprintln!("error: the built-in canvas stopped: {:#}", report.error);
                None
            }
        };
        self.follow(handover::Event::Stopped(report.feed));
        // What's being replaced anyway needs nothing in its place.
        if self.playing.incoming().is_some() {
            return Ok(());
        }
        match (stopped, &self.screen) {
            (Some(name), Screen::Local(owner)) if *owner == name => self.handle(Event::BackgroundStopped),
            // A stream or another choice owns the screen now.
            (Some(_), _) => Ok(()),
            (None, _) => {
                self.mailboxes.stop_waiting();
                Ok(())
            }
        }
    }

    /// What a background or canvas runs if it stops by itself.
    fn report_for(&self, feed: FeedId) -> impl FnOnce(anyhow::Error) + Send + 'static {
        let stopped = self.stopped.clone();
        // Only fails once the watch thread is gone, at shutdown, when nobody needs the report.
        move |error| drop(stopped.send(Stopped { feed, error }))
    }

    /// Starts `name` to take over the screen. If it's already on screen, that's kept, unless it has to restart.
    fn start_background(&mut self, name: &BackgroundName, restart: Restart) -> Result<()> {
        if restart == Restart::IfNotRunning {
            if self.playing.incoming().is_some_and(|incoming| incoming.is_background(name)) {
                return Ok(());
            }
            if let Some(shown) = self.playing.shown().filter(|shown| shown.is_background(name)) {
                self.mailboxes.expect(shown.feed);
                self.abandon();
                return Ok(());
            }
        }
        self.abandon();
        let path = self.packages.join(name.file_name());
        let board = Arc::new(Board::open(&path)?);
        if let Some(error) = self.blocked.error(&board) {
            bail!("it isn't run, because it crashed before: {error}");
        }
        let mailbox = self.mailboxes.open();
        let feed = mailbox.feed();
        let report = self.report_for(feed);
        self.mailboxes.expect(feed);
        let background = LocalBackground::start(&path, Arc::clone(&board), self.registrar.clone(), mailbox, self.layout, report)?;
        self.background_keys.follow(background.key_sink());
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
            self.mailboxes.expect(shown.feed);
            self.abandon();
            return Ok(());
        }
        self.abandon();
        let mailbox = self.mailboxes.open();
        let feed = mailbox.feed();
        let report = self.report_for(feed);
        self.mailboxes.expect(feed);
        match BuiltInCanvas::start(self.registrar.clone(), mailbox, self.layout, report) {
            Ok(canvas) => {
                self.follow(handover::Event::Expect(Playing { feed, started: Instant::now(), source: Source::BuiltIn(canvas) }));
            }
            Err(e) => {
                eprintln!("error: showing the built-in canvas: {e:#}");
                self.mailboxes.stop_waiting();
            }
        }
        Ok(())
    }

    /// Stops whatever was starting.
    fn abandon(&mut self) {
        self.follow(handover::Event::Cancel);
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
                Effect::ShowBuiltIn => self.start_built_in()?,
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

fn read_recent(state: &Path) -> Result<Option<Selection>> {
    match fs::read_to_string(state.join(RECENT_FILE)) {
        Ok(text) => Selection::parse(text.trim()).map(Some),
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e).context("reading the remembered background"),
    }
}

fn write_recent(state: &Path, selection: &Selection) -> Result<()> {
    whole_file::write(&state.join(RECENT_FILE), selection.as_str().as_bytes()).context("remembering the background")
}

