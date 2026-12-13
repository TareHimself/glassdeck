//! At most one source at a time on the keyboard, each in its own worker process. Starting another
//! switches to it; a source cut off by the Link going down starts again when the keyboard is back.

use std::collections::HashMap;
use std::net::{TcpListener, TcpStream};
use std::sync::mpsc::{Receiver, Sender};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::thread;
use std::time::{Duration, Instant};

use anyhow::{Context, Result};
use glassdeck_api::{KeyboardLink, StreamStatus};
use tokio::sync::mpsc;
use glassdeck_proto::Message;

use crate::attached::{Attachments, Tapped};
use crate::feeds::Feeds;
use crate::streams::{HostCanvas, Playing, StreamName};
use crate::link::{LinkFeed, StreamSession, Uplink};
use crate::worker::{CanvasFrames, WorkerProcess, WorkerRequest};

/// What the runner plays: one stream, or else the theme's canvas as the keyboard's background, which
/// isn't a stream and never shows in the status.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RunnerState {
    /// No stream plays; the background may.
    Idle { background: Background },
    Starting { playing: Playing, worker: u64 },
    Streaming { playing: Playing, worker: u64 },
    /// The Link dropped mid-stream; this starts again once the keyboard is back.
    WaitingForKeyboard { playing: Playing },
    /// A large file is going to the keyboard, which shows its own background meanwhile; this starts
    /// again when the upload is answered.
    PausedForUpload { playing: Playing },
    /// What it played finished or failed by itself; the background may play now.
    Ended { worker: u64, outcome: Outcome, background: Background },
}

impl Default for RunnerState {
    fn default() -> Self {
        Self::Idle { background: Background::Off }
    }
}

/// Where the theme's canvas got to, while no stream plays. Which canvas it is lives with the runner.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Background {
    Off,
    Drawing { worker: u64 },
    WaitingForKeyboard,
    PausedForUpload,
}

impl RunnerState {
    fn plays_no_stream(&self) -> bool {
        matches!(self, Self::Idle { .. } | Self::Ended { .. })
    }

    fn waits_for_keyboard(&self) -> bool {
        matches!(
            self,
            Self::WaitingForKeyboard { .. }
                | Self::Idle { background: Background::WaitingForKeyboard }
                | Self::Ended { background: Background::WaitingForKeyboard, .. }
        )
    }

    fn status(&self) -> StreamStatus {
        match self {
            Self::Idle { .. } => StreamStatus::Idle,
            Self::Starting { playing, worker } => StreamStatus::Starting { playing: playing.to_string(), worker: *worker },
            Self::Streaming { playing, worker } => StreamStatus::Streaming { playing: playing.to_string(), worker: *worker },
            Self::WaitingForKeyboard { playing } => StreamStatus::WaitingForKeyboard { playing: playing.to_string() },
            Self::PausedForUpload { playing } => StreamStatus::PausedForUpload { playing: playing.to_string() },
            Self::Ended { worker, outcome, .. } => StreamStatus::Ended { worker: *worker, said: outcome.said() },
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Outcome {
    Finished,
    Failed(String),
    LinkLost,
}

impl Outcome {
    fn said(&self) -> String {
        match self {
            Self::Finished => "finished".to_owned(),
            Self::Failed(why) => format!("failed: {why}"),
            Self::LinkLost => "cut off: the keyboard disconnected; it starts again when it's back".to_owned(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RunnerEvent {
    Start(Playing),
    Stop,
    /// A worker's stream is on the Link
    StreamStarted { worker: u64 },
    /// The canvas the host draws as the keyboard's background, which plays whenever no stream does
    SetBackground(Option<HostCanvas>),
    WorkerEnded { worker: u64, outcome: Outcome },
    LinkUp,
    PauseForUpload,
    ResumeAfterUpload,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RunnerEffect {
    Spawn { worker: u64, playing: Playing },
    StopWorker(u64),
    /// Says how a stream's worker ended
    Report { worker: u64, outcome: Outcome },
    /// Says how the background's worker ended; nobody waits on it, as nobody started it as a stream.
    BackgroundEnded { worker: u64, outcome: Outcome },
}

/// Every move between runner states goes through here; the test walks the table. `next_worker`
/// numbers a worker this move would start. `background` is the theme's canvas, which the host draws
/// whenever no stream plays; `SetBackground` brings the next one.
pub fn step(state: RunnerState, event: RunnerEvent, next_worker: u64, background: Option<&HostCanvas>) -> (RunnerState, Vec<RunnerEffect>) {
    use RunnerEffect::{Report, Spawn, StopWorker};
    use RunnerState::{Ended, Idle, PausedForUpload, Starting, Streaming, WaitingForKeyboard};
    let spawn = |playing: Playing| (Starting { playing: playing.clone(), worker: next_worker }, vec![Spawn { worker: next_worker, playing }]);
    let after = |first: RunnerEffect, (state, effects): (RunnerState, Vec<RunnerEffect>)| (state, [vec![first], effects].concat());
    let held = |waiting: Background| if background.is_some() { waiting } else { Background::Off };
    match (state, event) {
        (PausedForUpload { .. }, RunnerEvent::Start(playing)) => (PausedForUpload { playing }, vec![]),
        (Starting { playing, worker } | Streaming { playing, worker }, RunnerEvent::PauseForUpload) => (PausedForUpload { playing }, vec![StopWorker(worker)]),
        (PausedForUpload { playing }, RunnerEvent::ResumeAfterUpload) => spawn(playing),
        (WaitingForKeyboard { .. }, RunnerEvent::Start(playing)) => spawn(playing),
        (Starting { worker, .. } | Streaming { worker, .. }, RunnerEvent::Start(playing)) => after(StopWorker(worker), spawn(playing)),
        (Starting { worker, .. } | Streaming { worker, .. }, RunnerEvent::Stop) => {
            let (background, effects) = draw(background, next_worker);
            (Idle { background }, [vec![StopWorker(worker)], effects].concat())
        }
        (WaitingForKeyboard { .. }, RunnerEvent::Stop) => (Idle { background: held(Background::WaitingForKeyboard) }, vec![]),
        (PausedForUpload { .. }, RunnerEvent::Stop) => (Idle { background: held(Background::PausedForUpload) }, vec![]),
        (Starting { playing, worker }, RunnerEvent::StreamStarted { worker: started }) if started == worker => (Streaming { playing, worker }, vec![]),
        (Starting { playing, worker } | Streaming { playing, worker }, RunnerEvent::WorkerEnded { worker: ended, outcome }) if ended == worker => {
            let report = Report { worker, outcome: outcome.clone() };
            match outcome {
                Outcome::LinkLost => (WaitingForKeyboard { playing }, vec![report]),
                outcome => {
                    let (background, effects) = draw(background, next_worker);
                    (Ended { worker, outcome, background }, [vec![report], effects].concat())
                }
            }
        }
        (WaitingForKeyboard { playing }, RunnerEvent::LinkUp) => spawn(playing),
        // A stream plays; a new background waits for it to end.
        (
            state @ (Starting { .. } | Streaming { .. } | WaitingForKeyboard { .. } | PausedForUpload { .. }),
            RunnerEvent::StreamStarted { .. }
            | RunnerEvent::WorkerEnded { .. }
            | RunnerEvent::LinkUp
            | RunnerEvent::PauseForUpload
            | RunnerEvent::ResumeAfterUpload
            | RunnerEvent::SetBackground(_),
        ) => (state, vec![]),
        (Idle { background: held } | Ended { background: held, .. }, RunnerEvent::Start(playing)) => match held {
            Background::Drawing { worker } => after(StopWorker(worker), spawn(playing)),
            Background::PausedForUpload => (PausedForUpload { playing }, vec![]),
            Background::Off | Background::WaitingForKeyboard => spawn(playing),
        },
        // Stopping stops a stream; the background plays until the theme changes it.
        (Idle { background: held } | Ended { background: held, .. }, RunnerEvent::Stop) => (Idle { background: held }, vec![]),
        (Idle { background: held }, event) => {
            let (background, effects) = step_background(held, event, next_worker, background);
            (Idle { background }, effects)
        }
        (Ended { worker, outcome, background: held }, event) => {
            let (background, effects) = step_background(held, event, next_worker, background);
            (Ended { worker, outcome, background }, effects)
        }
    }
}

/// How the background moves while no stream plays. `background` is the theme's canvas before the move.
fn step_background(held: Background, event: RunnerEvent, next_worker: u64, background: Option<&HostCanvas>) -> (Background, Vec<RunnerEffect>) {
    use Background::{Drawing, Off, PausedForUpload, WaitingForKeyboard};
    use RunnerEffect::{BackgroundEnded, StopWorker};
    match (held, event) {
        (Drawing { worker }, RunnerEvent::WorkerEnded { worker: ended, outcome }) if ended == worker => match outcome {
            Outcome::LinkLost => (WaitingForKeyboard, vec![BackgroundEnded { worker, outcome: Outcome::LinkLost }]),
            outcome => (Off, vec![BackgroundEnded { worker, outcome }]),
        },
        (Drawing { worker }, RunnerEvent::PauseForUpload) => (PausedForUpload, vec![StopWorker(worker)]),
        (WaitingForKeyboard, RunnerEvent::LinkUp) | (PausedForUpload, RunnerEvent::ResumeAfterUpload) => draw(background, next_worker),
        (Drawing { worker }, RunnerEvent::SetBackground(new)) if new.as_ref() == background => (Drawing { worker }, vec![]),
        (Drawing { worker }, RunnerEvent::SetBackground(new)) => {
            let (held, effects) = draw(new.as_ref(), next_worker);
            (held, [vec![StopWorker(worker)], effects].concat())
        }
        (Off, RunnerEvent::SetBackground(new)) => draw(new.as_ref(), next_worker),
        (held @ (WaitingForKeyboard | PausedForUpload), RunnerEvent::SetBackground(new)) => match new {
            Some(_) => (held, vec![]),
            None => (Off, vec![]),
        },
        (
            held,
            RunnerEvent::Start(_)
            | RunnerEvent::Stop
            | RunnerEvent::StreamStarted { .. }
            | RunnerEvent::WorkerEnded { .. }
            | RunnerEvent::LinkUp
            | RunnerEvent::PauseForUpload
            | RunnerEvent::ResumeAfterUpload,
        ) => (held, vec![]),
    }
}

/// Starts drawing the theme's canvas, if it has one.
fn draw(background: Option<&HostCanvas>, worker: u64) -> (Background, Vec<RunnerEffect>) {
    match background {
        Some(canvas) => (Background::Drawing { worker }, vec![RunnerEffect::Spawn { worker, playing: Playing::Canvas(canvas.clone()) }]),
        None => (Background::Off, vec![]),
    }
}

/// Numbers each start and stop, in the order they're sent.
pub type Choice = u64;

/// Where a started stream got to.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Reached {
    Streaming,
    WaitingForKeyboard,
    PausedForUpload,
    Ended(String),
    /// Something else was started since, or everything was stopped
    Replaced,
}

#[derive(Default)]
struct Board {
    state: RunnerState,
    /// The last start or stop the runner acted on
    choice: Choice,
    /// What that started, or `None` for a stop
    chosen: Option<Playing>,
}

impl Board {
    /// `None` while it's still starting. Starting the same thing again doesn't replace it.
    fn reached(&self, choice: Choice, playing: &Playing) -> Option<Reached> {
        if self.choice < choice {
            return None;
        }
        if self.choice > choice && self.chosen.as_ref() != Some(playing) {
            return Some(Reached::Replaced);
        }
        match &self.state {
            RunnerState::Starting { .. } => None,
            RunnerState::Streaming { .. } => Some(Reached::Streaming),
            RunnerState::WaitingForKeyboard { .. } => Some(Reached::WaitingForKeyboard),
            RunnerState::PausedForUpload { .. } => Some(Reached::PausedForUpload),
            RunnerState::Ended { outcome, .. } => Some(Reached::Ended(outcome.said())),
            RunnerState::Idle { .. } => Some(Reached::Replaced),
        }
    }

    fn stopped(&self, choice: Choice) -> bool {
        self.choice > choice || (self.choice == choice && self.state.plays_no_stream())
    }
}

/// The runner's status, which waiters block on and every change of is published.
pub struct StatusBoard {
    board: Mutex<Board>,
    changed: Condvar,
    publish: Box<dyn Fn(&StreamStatus) + Send + Sync>,
}

impl StatusBoard {
    pub fn new(publish: impl Fn(&StreamStatus) + Send + Sync + 'static) -> Self {
        Self { board: Mutex::default(), changed: Condvar::new(), publish: Box::new(publish) }
    }

    fn lock(&self) -> MutexGuard<'_, Board> {
        self.board.lock().expect("status poisoned")
    }

    fn update(&self, change: impl FnOnce(&mut Board)) {
        let mut board = self.lock();
        let before = board.state.status();
        change(&mut board);
        self.changed.notify_all();
        let after = board.state.status();
        if after != before {
            (self.publish)(&after);
        }
    }

    /// Waits until `check` finds what it looks for, or `limit` passes.
    fn wait_for<T>(&self, limit: Duration, check: impl Fn(&Board) -> Option<T>) -> Option<T> {
        let deadline = Instant::now() + limit;
        let mut board = self.lock();
        loop {
            if let Some(found) = check(&board) {
                return Some(found);
            }
            let left = deadline.checked_duration_since(Instant::now())?;
            board = self.changed.wait_timeout(board, left).expect("status poisoned").0;
        }
    }
}

#[derive(Clone)]
pub struct Runner {
    events: Sender<RunnerEvent>,
    status: Arc<StatusBoard>,
    sent: Arc<Mutex<Sent>>,
}

/// The last start or stop sent, which the runner may not have acted on yet.
#[derive(Default)]
struct Sent {
    choice: Choice,
    starts: bool,
}

impl Runner {
    /// `events` and `inbox` are one channel, made by the caller so the Link can report LinkUp into it.
    #[allow(clippy::too_many_arguments)]
    pub fn start(
        uplink: Arc<Uplink>,
        token: String,
        events: Sender<RunnerEvent>,
        inbox: Receiver<RunnerEvent>,
        status: Arc<StatusBoard>,
        feeds: Arc<Feeds>,
        attachments: Arc<Attachments>,
        canvas_frames: Arc<CanvasFrames>,
    ) -> Result<Self> {
        let runner = Self { events: events.clone(), status: Arc::clone(&status), sent: Arc::default() };
        let looped = events.clone();
        thread::Builder::new().name("sources".into()).spawn(move || {
            Loop { uplink, token, status, events: looped, feeds, attachments, canvas_frames, background: None, running: HashMap::new() }.run(inbox)
        })?;
        Ok(runner)
    }

    pub fn play(&self, playing: Playing) -> Result<Choice> {
        self.choose(RunnerEvent::Start(playing), true)
    }

    pub fn stop(&self) -> Result<Choice> {
        self.choose(RunnerEvent::Stop, false)
    }

    pub fn pause_for_upload(&self) -> Result<()> {
        self.send(RunnerEvent::PauseForUpload)
    }

    pub fn resume_after_upload(&self) -> Result<()> {
        self.send(RunnerEvent::ResumeAfterUpload)
    }

    /// The canvas the host draws as the keyboard's background, or none when the keyboard plays its own.
    pub fn set_background(&self, background: Option<HostCanvas>) -> Result<()> {
        self.send(RunnerEvent::SetBackground(background))
    }

    fn choose(&self, event: RunnerEvent, starts: bool) -> Result<Choice> {
        let mut sent = self.sent.lock().expect("runner poisoned");
        self.send(event)?;
        *sent = Sent { choice: sent.choice + 1, starts };
        Ok(sent.choice)
    }

    fn send(&self, event: RunnerEvent) -> Result<()> {
        self.events.send(event).context("the source runner has stopped")
    }

    pub fn status(&self) -> StreamStatus {
        self.status.lock().state.status()
    }

    /// The last start, if it's still starting or running.
    pub fn current(&self) -> Option<Choice> {
        let sent = self.sent.lock().expect("runner poisoned");
        let board = self.status.lock();
        let running = matches!(board.state, RunnerState::Starting { .. } | RunnerState::Streaming { .. });
        (sent.starts && (board.choice < sent.choice || running)).then_some(sent.choice)
    }

    /// Whether nothing is playing or waiting to, once it has acted on everything sent.
    pub fn idle(&self) -> bool {
        let sent = self.sent.lock().expect("runner poisoned");
        let board = self.status.lock();
        if board.choice < sent.choice { !sent.starts } else { board.state.plays_no_stream() }
    }

    /// Whether what the last start played ended by failing.
    pub fn failed(&self) -> bool {
        matches!(self.status.lock().state, RunnerState::Ended { outcome: Outcome::Failed(_), .. })
    }

    /// Waits for a start to get somewhere; `None` if it's still starting after `limit`.
    pub fn wait_until_reached(&self, choice: Choice, playing: &Playing, limit: Duration) -> Option<Reached> {
        self.status.wait_for(limit, |board| board.reached(choice, playing))
    }

    /// Waits for a stop, or for what replaced it; false if it's still stopping after `limit`.
    pub fn wait_until_stopped(&self, choice: Choice, limit: Duration) -> bool {
        self.status.wait_for(limit, |board| board.stopped(choice).then_some(())).is_some()
    }
}

struct Loop {
    uplink: Arc<Uplink>,
    token: String,
    status: Arc<StatusBoard>,
    events: Sender<RunnerEvent>,
    feeds: Arc<Feeds>,
    attachments: Arc<Attachments>,
    canvas_frames: Arc<CanvasFrames>,
    /// The canvas the host draws whenever nothing else plays
    background: Option<HostCanvas>,
    running: HashMap<u64, Running>,
}

/// What the runner has started for one `Spawn`.
enum Running {
    Worker(Arc<WorkerProcess>),
    /// The keyboard's watch on an attached stream, and the thread relaying it to the Link
    Attached { tapped: Option<Tapped>, stopped: Arc<AtomicBool>, relay: Option<thread::JoinHandle<()>> },
}

impl Running {
    /// Returns once its last message is on the Link, so the next stream can't be cut by its end.
    fn stop(&mut self) {
        match self {
            Self::Worker(process) => process.stop(),
            Self::Attached { tapped, stopped, relay } => {
                stopped.store(true, Ordering::Relaxed);
                drop(tapped.take());
                if let Some(relay) = relay.take() {
                    let _ = relay.join();
                }
            }
        }
    }
}

impl Loop {
    fn run(mut self, inbox: Receiver<RunnerEvent>) {
        let mut state = RunnerState::default();
        let mut next_worker = 1;
        for event in inbox {
            state = self.handle(state, event, &mut next_worker);
            if state.waits_for_keyboard() && self.uplink.link() == KeyboardLink::Connected {
                // Its LinkUp came while it was still running, before it found the Link down, so it
                // won't come again.
                state = self.handle(state, RunnerEvent::LinkUp, &mut next_worker);
            }
        }
    }

    fn handle(&mut self, state: RunnerState, event: RunnerEvent, next_worker: &mut u64) -> RunnerState {
        if let RunnerEvent::WorkerEnded { worker, .. } = event
            && let Some(Running::Worker(process)) = self.running.remove(&worker)
        {
            self.feeds.keyboard_ended(&process);
        }
        let choice = match &event {
            RunnerEvent::Start(playing) => Some(Some(playing.clone())),
            RunnerEvent::Stop => Some(None),
            _ => None,
        };
        let background = match &event {
            RunnerEvent::SetBackground(next) => next.clone(),
            _ => self.background.clone(),
        };
        let (state, effects) = step(state, event, *next_worker, self.background.as_ref());
        self.background = background;
        for effect in effects {
            match effect {
                RunnerEffect::Spawn { worker, playing } => {
                    *next_worker = worker + 1;
                    let spawned = match playing {
                        Playing::Source(request) => self.spawn(worker, WorkerRequest::Source { request }),
                        Playing::Attached(name) => self.relay_attached(worker, &name),
                        Playing::Canvas(canvas) => self.spawn(worker, WorkerRequest::HostCanvas { board: canvas.board }),
                    };
                    if let Err(e) = spawned {
                        let _ = self.events.send(RunnerEvent::WorkerEnded { worker, outcome: Outcome::Failed(format!("{e:#}")) });
                    }
                }
                RunnerEffect::StopWorker(worker) => {
                    if let Some(running) = self.running.get_mut(&worker) {
                        running.stop();
                    }
                }
                RunnerEffect::Report { worker, outcome } => println!("Source {worker} {}", outcome.said()),
                RunnerEffect::BackgroundEnded { worker, outcome } => match outcome {
                    Outcome::Finished => println!("Background {worker} finished"),
                    Outcome::Failed(why) => eprintln!("error: background {worker} failed: {why}"),
                    Outcome::LinkLost => println!("Background {worker} cut off: it starts again when the keyboard is back"),
                },
            }
        }
        self.show(&state, choice);
        state
    }

    /// `choice` is what a start or stop chose, when that's what led here.
    fn show(&self, state: &RunnerState, choice: Option<Option<Playing>>) {
        self.status.update(|board| {
            if let Some(chosen) = choice {
                (board.choice, board.chosen) = (board.choice + 1, chosen);
            }
            board.state = state.clone();
        });
    }

    fn spawn(&mut self, id: u64, request: WorkerRequest) -> Result<()> {
        let label = match request {
            WorkerRequest::Source { .. } => format!("Source {id}"),
            WorkerRequest::HostCanvas { .. } => format!("Background {id}"),
        };
        let (process, listener) = WorkerProcess::spawn(label, &request, &self.token)?;
        self.running.insert(id, Running::Worker(Arc::clone(&process)));
        let (uplink, events, token) = (Arc::clone(&self.uplink), self.events.clone(), self.token.clone());
        let (feeds, canvas_frames) = (Arc::clone(&self.feeds), Arc::clone(&self.canvas_frames));
        thread::Builder::new().name(format!("source {id}")).spawn(move || {
            let outcome = forward(id, &process, listener, &token, &request, &uplink, &events, &feeds, &canvas_frames);
            let _ = events.send(RunnerEvent::WorkerEnded { worker: id, outcome });
        })?;
        Ok(())
    }

    fn relay_attached(&mut self, id: u64, name: &StreamName) -> Result<()> {
        let (tapped, frames) = self.attachments.tap_link(name).with_context(|| format!("no stream {name} is attached"))?;
        let stopped = Arc::new(AtomicBool::new(false));
        let (uplink, events, ending) = (Arc::clone(&self.uplink), self.events.clone(), Arc::clone(&stopped));
        let cut = self.attachments.cut_reasons(&tapped);
        let relay = thread::Builder::new().name(format!("attached {id}")).spawn(move || {
            let outcome = forward_attached(id, frames, &ending, &uplink, &events, cut);
            let _ = events.send(RunnerEvent::WorkerEnded { worker: id, outcome });
        })?;
        self.running.insert(id, Running::Attached { tapped: Some(tapped), stopped, relay: Some(relay) });
        Ok(())
    }
}

/// Hands an attached stream's messages to the Link until the runner stops it or the stream stops
/// feeding the keyboard. A stream left open on the Link is ended there.
fn forward_attached(
    id: u64,
    mut frames: mpsc::Receiver<Message>,
    stopped: &AtomicBool,
    uplink: &Uplink,
    events: &Sender<RunnerEvent>,
    cut_reason: impl FnOnce() -> Option<String>,
) -> Outcome {
    let (mut open, mut stream) = (None, StreamSession::default());
    while let Some(message) = frames.blocking_recv() {
        let starts = match &message {
            Message::StreamStart(info) => {
                open = Some(info.stream_id);
                true
            }
            Message::StreamEnd { .. } => {
                open = None;
                false
            }
            _ => false,
        };
        if uplink.push_stream(message, &mut stream).is_err() {
            return Outcome::LinkLost;
        }
        if starts {
            let _ = events.send(RunnerEvent::StreamStarted { worker: id });
        }
    }
    if let Some(stream_id) = open
        && uplink.push_stream(Message::StreamEnd { stream_id }, &mut stream).is_err()
    {
        return Outcome::LinkLost;
    }
    match stopped.load(Ordering::Relaxed) {
        true => Outcome::Finished,
        false => Outcome::Failed(cut_reason().unwrap_or_else(|| "it stopped feeding the keyboard".to_owned())),
    }
}

#[allow(clippy::too_many_arguments)]
fn forward(
    id: u64,
    process: &Arc<WorkerProcess>,
    listener: TcpListener,
    token: &str,
    request: &WorkerRequest,
    uplink: &Uplink,
    events: &Sender<RunnerEvent>,
    feeds: &Arc<Feeds>,
    canvas_frames: &CanvasFrames,
) -> Outcome {
    let socket = match process.accept(listener, token) {
        Ok(socket) => socket,
        Err(e) => {
            process.kill();
            return Outcome::Failed(format!("{e:#}"));
        }
    };
    let frames = match request {
        WorkerRequest::Source { request } => {
            feeds.keyboard_started(process, request);
            None
        }
        WorkerRequest::HostCanvas { .. } => match canvas_frames.feed(Arc::clone(process)) {
            Ok(feed) => Some(feed),
            Err(e) => {
                process.kill();
                return Outcome::Failed(format!("{e:#}"));
            }
        },
    };
    let link_lost = relay(id, socket, process, uplink, events, feeds);
    if let Some(feed) = &frames {
        canvas_frames.close(feed);
    }
    let exit = process.wait();
    match (link_lost, exit.success()) {
        (true, _) => Outcome::LinkLost,
        (false, true) => Outcome::Finished,
        (false, false) => Outcome::Failed(process.last_error().unwrap_or_else(|| format!("the worker exited with {exit}"))),
    }
}

/// Hands the worker's messages to the Link and its viewers until the worker ends. Returns whether the
/// Link dropped mid-stream; then the worker is asked to stop and the rest only goes to viewers.
fn relay(id: u64, mut socket: TcpStream, process: &Arc<WorkerProcess>, uplink: &Uplink, events: &Sender<RunnerEvent>, feeds: &Feeds) -> bool {
    let mut link_lost = false;
    let mut link = LinkFeed::new(uplink);
    loop {
        let message = match Message::read_from(&mut socket) {
            Ok(Some(message)) => message,
            Ok(None) => return link_lost,
            Err(e) => {
                eprintln!("Source {id}: reading from the worker: {e}");
                return link_lost;
            }
        };
        feeds.publish(process, &message);
        if link_lost {
            continue;
        }
        let starts = matches!(message, Message::StreamStart(_));
        if link.offer(message, || process.ask_keyframe()).is_err() {
            link_lost = true;
            process.ask_stop();
            continue;
        }
        if starts {
            let _ = events.send(RunnerEvent::StreamStarted { worker: id });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::RunnerEffect::{BackgroundEnded, Report, Spawn, StopWorker};
    use super::RunnerState::{Ended, Idle, PausedForUpload, Starting, Streaming, WaitingForKeyboard};
    use super::*;
    use glassdeck_capture::sources::{Play, SourceRequest};

    #[test]
    fn each_start_only_hears_about_itself() {
        let (a, b) = (request("a"), request("b"));
        let board = |choice, chosen: &Playing, state| Board { state, choice, chosen: Some(chosen.clone()) };
        let starting = |playing: &Playing| Starting { playing: playing.clone(), worker: 1 };
        let streaming = |playing: &Playing| Streaming { playing: playing.clone(), worker: 1 };
        let finished = Ended { worker: 1, outcome: Outcome::Finished, background: Background::Off };
        assert_eq!(board(1, &a, streaming(&a)).reached(2, &b), None, "an earlier stream isn't this one");
        assert_eq!(board(1, &a, finished.clone()).reached(2, &a), None);
        assert_eq!(board(2, &b, starting(&b)).reached(2, &b), None);
        assert_eq!(board(2, &b, streaming(&b)).reached(2, &b), Some(Reached::Streaming));
        assert_eq!(board(2, &b, WaitingForKeyboard { playing: b.clone() }).reached(2, &b), Some(Reached::WaitingForKeyboard));
        assert_eq!(board(2, &b, PausedForUpload { playing: b.clone() }).reached(2, &b), Some(Reached::PausedForUpload));
        assert_eq!(board(2, &b, finished.clone()).reached(2, &b), Some(Reached::Ended("finished".into())));
        assert_eq!(board(3, &a, streaming(&a)).reached(2, &b), Some(Reached::Replaced));
        assert_eq!(board(3, &b, streaming(&b)).reached(2, &b), Some(Reached::Streaming), "the same one, started again");
        assert!(!board(1, &a, RunnerState::default()).stopped(2) && !board(2, &a, starting(&a)).stopped(2));
        assert!(board(2, &a, RunnerState::default()).stopped(2) && board(2, &a, finished).stopped(2) && board(3, &a, streaming(&a)).stopped(2));
    }

    #[test]
    fn the_status_names_what_it_plays() {
        let a = Playing::Attached(crate::streams::StreamName::parse("a").unwrap());
        assert_eq!(Starting { playing: a.clone(), worker: 2 }.status(), StreamStatus::Starting { playing: "attached stream a".into(), worker: 2 });
        assert_eq!(WaitingForKeyboard { playing: a }.status(), StreamStatus::WaitingForKeyboard { playing: "attached stream a".into() });
        let failed = Ended { worker: 2, outcome: Outcome::Failed("no monitor".into()), background: Background::Drawing { worker: 3 } };
        assert_eq!(failed.status(), StreamStatus::Ended { worker: 2, said: "failed: no monitor".into() });
        assert_eq!(Idle { background: Background::Drawing { worker: 3 } }.status(), StreamStatus::Idle, "the background isn't a stream");
    }

    fn request(name: &str) -> Playing {
        Playing::Source(SourceRequest { play: Play::File { path: name.into(), looping: false }, seconds: None })
    }

    #[test]
    fn walks_the_whole_transition_table() {
        let (a, b) = (request("a"), request("b"));
        let starting = Starting { playing: a.clone(), worker: 1 };
        let streaming = Streaming { playing: a.clone(), worker: 1 };
        let waiting = WaitingForKeyboard { playing: a.clone() };
        let paused = PausedForUpload { playing: a.clone() };
        let finished = Ended { worker: 1, outcome: Outcome::Finished, background: Background::Off };
        let failed = Ended { worker: 1, outcome: Outcome::Failed("x".into()), background: Background::Off };
        let idle = RunnerState::default();
        let ended = |worker, outcome| RunnerEvent::WorkerEnded { worker, outcome };
        let started = |worker| RunnerEvent::StreamStarted { worker };
        let report = |outcome| vec![Report { worker: 1, outcome }];
        let starts_b = Starting { playing: b.clone(), worker: 9 };
        let spawns_b = || vec![Spawn { worker: 9, playing: b.clone() }];
        let table = vec![
            (idle.clone(), RunnerEvent::Start(b.clone()), starts_b.clone(), spawns_b()),
            (starting.clone(), RunnerEvent::Start(b.clone()), starts_b.clone(), vec![StopWorker(1), Spawn { worker: 9, playing: b.clone() }]),
            (streaming.clone(), RunnerEvent::Start(b.clone()), starts_b.clone(), vec![StopWorker(1), Spawn { worker: 9, playing: b.clone() }]),
            (waiting.clone(), RunnerEvent::Start(b.clone()), starts_b.clone(), spawns_b()),
            (finished.clone(), RunnerEvent::Start(b.clone()), starts_b.clone(), spawns_b()),
            (idle.clone(), RunnerEvent::Stop, idle.clone(), vec![]),
            (starting.clone(), RunnerEvent::Stop, idle.clone(), vec![StopWorker(1)]),
            (streaming.clone(), RunnerEvent::Stop, idle.clone(), vec![StopWorker(1)]),
            (waiting.clone(), RunnerEvent::Stop, idle.clone(), vec![]),
            (finished.clone(), RunnerEvent::Stop, idle.clone(), vec![]),
            (starting.clone(), started(1), streaming.clone(), vec![]),
            (starting.clone(), started(2), starting.clone(), vec![]),
            (streaming.clone(), started(1), streaming.clone(), vec![]),
            (idle.clone(), started(1), idle.clone(), vec![]),
            (waiting.clone(), started(1), waiting.clone(), vec![]),
            (paused.clone(), started(1), paused.clone(), vec![]),
            (finished.clone(), started(1), finished.clone(), vec![]),
            (starting.clone(), ended(1, Outcome::Finished), finished.clone(), report(Outcome::Finished)),
            (streaming.clone(), ended(1, Outcome::Finished), finished.clone(), report(Outcome::Finished)),
            (streaming.clone(), ended(1, Outcome::Failed("x".into())), failed.clone(), report(Outcome::Failed("x".into()))),
            (starting.clone(), ended(1, Outcome::LinkLost), waiting.clone(), report(Outcome::LinkLost)),
            (streaming.clone(), ended(1, Outcome::LinkLost), waiting.clone(), report(Outcome::LinkLost)),
            (streaming.clone(), ended(2, Outcome::Finished), streaming.clone(), vec![]),
            (idle.clone(), ended(1, Outcome::Finished), idle.clone(), vec![]),
            (failed.clone(), ended(1, Outcome::Finished), failed.clone(), vec![]),
            (waiting.clone(), RunnerEvent::LinkUp, Starting { playing: a.clone(), worker: 9 }, vec![Spawn { worker: 9, playing: a.clone() }]),
            (streaming.clone(), RunnerEvent::LinkUp, streaming.clone(), vec![]),
            (idle.clone(), RunnerEvent::LinkUp, idle.clone(), vec![]),
            (finished.clone(), RunnerEvent::LinkUp, finished.clone(), vec![]),
            (starting.clone(), RunnerEvent::PauseForUpload, paused.clone(), vec![StopWorker(1)]),
            (streaming.clone(), RunnerEvent::PauseForUpload, paused.clone(), vec![StopWorker(1)]),
            (idle.clone(), RunnerEvent::PauseForUpload, idle.clone(), vec![]),
            (waiting.clone(), RunnerEvent::PauseForUpload, waiting.clone(), vec![]),
            (paused.clone(), RunnerEvent::PauseForUpload, paused.clone(), vec![]),
            (finished.clone(), RunnerEvent::PauseForUpload, finished.clone(), vec![]),
            (paused.clone(), RunnerEvent::ResumeAfterUpload, Starting { playing: a.clone(), worker: 9 }, vec![Spawn { worker: 9, playing: a.clone() }]),
            (idle.clone(), RunnerEvent::ResumeAfterUpload, idle.clone(), vec![]),
            (streaming.clone(), RunnerEvent::ResumeAfterUpload, streaming.clone(), vec![]),
            (waiting.clone(), RunnerEvent::ResumeAfterUpload, waiting.clone(), vec![]),
            (finished.clone(), RunnerEvent::ResumeAfterUpload, finished.clone(), vec![]),
            (paused.clone(), RunnerEvent::Start(b.clone()), PausedForUpload { playing: b.clone() }, vec![]),
            (paused.clone(), RunnerEvent::Stop, idle.clone(), vec![]),
            (paused.clone(), ended(1, Outcome::Finished), paused.clone(), vec![]),
            (paused.clone(), RunnerEvent::LinkUp, paused.clone(), vec![]),
        ];
        for (from, event, to, effects) in table {
            assert_eq!(step(from.clone(), event.clone(), 9, None), (to, effects), "from {from:?} on {event:?}");
        }
    }

    #[test]
    fn the_background_plays_whenever_no_stream_does() {
        use Background::{Drawing, Off};
        let (a, c, d) = (request("a"), HostCanvas { board: "c.board".into(), digest: 1 }, HostCanvas { board: "d.board".into(), digest: 2 });
        let idle = |background| Idle { background };
        let streaming = Streaming { playing: a.clone(), worker: 1 };
        let spawn = |canvas: &HostCanvas| Spawn { worker: 9, playing: Playing::Canvas(canvas.clone()) };
        let ended = |worker, outcome| RunnerEvent::WorkerEnded { worker, outcome };
        let set = |canvas: Option<&HostCanvas>| RunnerEvent::SetBackground(canvas.cloned());
        let failed = || Outcome::Failed("x".into());
        let finished_with = |background| Ended { worker: 1, outcome: Outcome::Finished, background };
        let table = vec![
            (idle(Off), set(Some(&c)), idle(Drawing { worker: 9 }), vec![spawn(&c)]),
            (idle(Off), set(None), idle(Off), vec![]),
            (idle(Drawing { worker: 1 }), set(Some(&c)), idle(Drawing { worker: 1 }), vec![]),
            (idle(Drawing { worker: 1 }), set(Some(&d)), idle(Drawing { worker: 9 }), vec![StopWorker(1), spawn(&d)]),
            (idle(Drawing { worker: 1 }), set(None), idle(Off), vec![StopWorker(1)]),
            (streaming.clone(), set(Some(&d)), streaming.clone(), vec![]),
            (idle(Background::WaitingForKeyboard), set(Some(&d)), idle(Background::WaitingForKeyboard), vec![]),
            (idle(Background::WaitingForKeyboard), set(None), idle(Off), vec![]),
            (idle(Background::PausedForUpload), set(Some(&d)), idle(Background::PausedForUpload), vec![]),
            (PausedForUpload { playing: a.clone() }, set(Some(&d)), PausedForUpload { playing: a.clone() }, vec![]),
            (idle(Drawing { worker: 1 }), RunnerEvent::Start(a.clone()), Starting { playing: a.clone(), worker: 9 }, vec![StopWorker(1), Spawn { worker: 9, playing: a.clone() }]),
            (idle(Background::PausedForUpload), RunnerEvent::Start(a.clone()), PausedForUpload { playing: a.clone() }, vec![]),
            (idle(Background::WaitingForKeyboard), RunnerEvent::Start(a.clone()), Starting { playing: a.clone(), worker: 9 }, vec![Spawn { worker: 9, playing: a.clone() }]),
            (idle(Drawing { worker: 1 }), RunnerEvent::Stop, idle(Drawing { worker: 1 }), vec![]),
            (finished_with(Drawing { worker: 2 }), RunnerEvent::Stop, idle(Drawing { worker: 2 }), vec![]),
            (streaming.clone(), RunnerEvent::Stop, idle(Drawing { worker: 9 }), vec![StopWorker(1), spawn(&c)]),
            (WaitingForKeyboard { playing: a.clone() }, RunnerEvent::Stop, idle(Background::WaitingForKeyboard), vec![]),
            (PausedForUpload { playing: a.clone() }, RunnerEvent::Stop, idle(Background::PausedForUpload), vec![]),
            (streaming.clone(), ended(1, Outcome::Finished), finished_with(Drawing { worker: 9 }), vec![Report { worker: 1, outcome: Outcome::Finished }, spawn(&c)]),
            (
                streaming.clone(),
                ended(1, failed()),
                Ended { worker: 1, outcome: failed(), background: Drawing { worker: 9 } },
                vec![Report { worker: 1, outcome: failed() }, spawn(&c)],
            ),
            (streaming.clone(), ended(1, Outcome::LinkLost), WaitingForKeyboard { playing: a.clone() }, vec![Report { worker: 1, outcome: Outcome::LinkLost }]),
            (idle(Drawing { worker: 1 }), ended(1, failed()), idle(Off), vec![BackgroundEnded { worker: 1, outcome: failed() }]),
            (idle(Drawing { worker: 1 }), ended(1, Outcome::LinkLost), idle(Background::WaitingForKeyboard), vec![BackgroundEnded { worker: 1, outcome: Outcome::LinkLost }]),
            (finished_with(Drawing { worker: 2 }), ended(2, failed()), finished_with(Off), vec![BackgroundEnded { worker: 2, outcome: failed() }]),
            (idle(Drawing { worker: 1 }), ended(2, failed()), idle(Drawing { worker: 1 }), vec![]),
            (idle(Drawing { worker: 1 }), RunnerEvent::StreamStarted { worker: 1 }, idle(Drawing { worker: 1 }), vec![]),
            (idle(Background::WaitingForKeyboard), RunnerEvent::LinkUp, idle(Drawing { worker: 9 }), vec![spawn(&c)]),
            (idle(Off), RunnerEvent::LinkUp, idle(Off), vec![]),
            (idle(Drawing { worker: 1 }), RunnerEvent::PauseForUpload, idle(Background::PausedForUpload), vec![StopWorker(1)]),
            (idle(Background::PausedForUpload), RunnerEvent::ResumeAfterUpload, idle(Drawing { worker: 9 }), vec![spawn(&c)]),
        ];
        for (from, event, to, effects) in table {
            assert_eq!(step(from.clone(), event.clone(), 9, Some(&c)), (to, effects), "from {from:?} on {event:?}");
        }
        assert!(idle(Background::WaitingForKeyboard).waits_for_keyboard() && finished_with(Background::WaitingForKeyboard).waits_for_keyboard());
        assert!(!idle(Drawing { worker: 1 }).waits_for_keyboard());
    }
}
