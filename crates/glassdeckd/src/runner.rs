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
use glassdeck_api::{Ended, StreamState, StreamStatus};
use glassdeck_capture::sources::SourceRequest;
use tokio::sync::mpsc;
use glassdeck_proto::Message;

use crate::attached::{Attachments, Tapped};
use crate::feeds::Feeds;
use crate::streams::{Playing, StreamName};
use crate::link::{LinkDown, Room, Uplink};
use crate::worker::WorkerProcess;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RunnerState {
    Idle,
    Running { playing: Playing, worker: u64 },
    /// The Link dropped mid-stream; this starts again once the keyboard is back.
    WaitingForLink { playing: Playing },
    /// A large file is going to the keyboard, which shows its own background meanwhile; this starts
    /// again when the upload is answered.
    PausedForUpload { playing: Playing },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Outcome {
    Finished,
    Failed(String),
    LinkLost,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RunnerEvent {
    Start(Playing),
    Stop,
    WorkerEnded { worker: u64, outcome: Outcome },
    LinkUp,
    PauseForUpload,
    ResumeAfterUpload,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RunnerEffect {
    Spawn { worker: u64, playing: Playing },
    StopWorker(u64),
    Ended { worker: u64, outcome: Outcome },
}

/// Every move between runner states goes through here; the test walks the table. `next_worker`
/// numbers a worker this move would start.
pub fn step(state: RunnerState, event: RunnerEvent, next_worker: u64) -> (RunnerState, Vec<RunnerEffect>) {
    use RunnerEffect::{Ended, Spawn, StopWorker};
    use RunnerState::{Idle, PausedForUpload, Running, WaitingForLink};
    let spawn = |playing: Playing| (Running { playing: playing.clone(), worker: next_worker }, Spawn { worker: next_worker, playing });
    match (state, event) {
        (PausedForUpload { .. }, RunnerEvent::Start(playing)) => (PausedForUpload { playing }, vec![]),
        (Running { playing, worker }, RunnerEvent::PauseForUpload) => (PausedForUpload { playing }, vec![StopWorker(worker)]),
        (PausedForUpload { playing }, RunnerEvent::ResumeAfterUpload) => {
            let (state, effect) = spawn(playing);
            (state, vec![effect])
        }
        (state, RunnerEvent::PauseForUpload | RunnerEvent::ResumeAfterUpload) => (state, vec![]),
        (Idle | WaitingForLink { .. }, RunnerEvent::Start(playing)) => {
            let (state, effect) = spawn(playing);
            (state, vec![effect])
        }
        (Running { worker, .. }, RunnerEvent::Start(playing)) => {
            let (state, effect) = spawn(playing);
            (state, vec![StopWorker(worker), effect])
        }
        (Running { worker, .. }, RunnerEvent::Stop) => (Idle, vec![StopWorker(worker)]),
        (Idle | WaitingForLink { .. } | PausedForUpload { .. }, RunnerEvent::Stop) => (Idle, vec![]),
        (Running { playing, worker }, RunnerEvent::WorkerEnded { worker: ended, outcome }) if ended == worker => match outcome {
            Outcome::LinkLost => (WaitingForLink { playing }, vec![Ended { worker, outcome: Outcome::LinkLost }]),
            outcome => (Idle, vec![Ended { worker, outcome }]),
        },
        (WaitingForLink { playing }, RunnerEvent::LinkUp) => {
            let (state, effect) = spawn(playing);
            (state, vec![effect])
        }
        (state, RunnerEvent::WorkerEnded { .. } | RunnerEvent::LinkUp) => (state, vec![]),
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
    status: StreamStatus,
    /// The last start or stop the runner acted on
    choice: Choice,
    /// What that started, or `None` for a stop
    chosen: Option<Playing>,
    /// Whether it ended by failing
    failed: bool,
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
        match self.status.state {
            StreamState::Running => self.status.streaming.then_some(Reached::Streaming),
            StreamState::WaitingForKeyboard => Some(Reached::WaitingForKeyboard),
            StreamState::PausedForUpload => Some(Reached::PausedForUpload),
            StreamState::Idle => {
                let ended = self.status.last_ended.as_ref().expect("what was started is only idle once it has ended");
                Some(Reached::Ended(ended.said.clone()))
            }
        }
    }

    fn stopped(&self, choice: Choice) -> bool {
        self.choice > choice || (self.choice == choice && self.status.state == StreamState::Idle)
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
        let before = board.status.clone();
        change(&mut board);
        self.changed.notify_all();
        if board.status != before {
            (self.publish)(&board.status);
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
    pub fn start(
        uplink: Arc<Uplink>,
        token: String,
        events: Sender<RunnerEvent>,
        inbox: Receiver<RunnerEvent>,
        status: Arc<StatusBoard>,
        feeds: Arc<Feeds>,
        attachments: Arc<Attachments>,
    ) -> Result<Self> {
        let runner = Self { events: events.clone(), status: Arc::clone(&status), sent: Arc::default() };
        let looped = events.clone();
        thread::Builder::new()
            .name("sources".into())
            .spawn(move || Loop { uplink, token, status, events: looped, feeds, attachments, running: HashMap::new() }.run(inbox))?;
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
        self.status.lock().status.clone()
    }

    /// The last start, if it's still starting or running.
    pub fn current(&self) -> Option<Choice> {
        let sent = self.sent.lock().expect("runner poisoned");
        let board = self.status.lock();
        (sent.starts && (board.choice < sent.choice || board.status.worker.is_some())).then_some(sent.choice)
    }

    /// Whether nothing is playing or waiting to, once it has acted on everything sent.
    pub fn idle(&self) -> bool {
        let sent = self.sent.lock().expect("runner poisoned");
        let board = self.status.lock();
        if board.choice < sent.choice { !sent.starts } else { board.status.state == StreamState::Idle }
    }

    pub fn failed(&self) -> bool {
        self.status.lock().failed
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
        let mut state = RunnerState::Idle;
        let mut next_worker = 1;
        for event in inbox {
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
            let (next, effects) = step(state, event, next_worker);
            state = next;
            for effect in effects {
                match effect {
                    RunnerEffect::Spawn { worker, playing } => {
                        next_worker = worker + 1;
                        let spawned = match playing {
                            Playing::Source(request) => self.spawn(worker, request),
                            Playing::Attached(name) => self.relay_attached(worker, &name),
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
                    RunnerEffect::Ended { worker, outcome } => {
                        let failed = matches!(outcome, Outcome::Failed(_));
                        let said = match outcome {
                            Outcome::Finished => "finished".to_owned(),
                            Outcome::Failed(why) => format!("failed: {why}"),
                            Outcome::LinkLost => "cut off: the keyboard disconnected; it starts again when it's back".to_owned(),
                        };
                        println!("Source {worker} {said}");
                        self.status.update(|board| {
                            board.status.last_ended = Some(Ended { worker, said });
                            board.failed = failed;
                        });
                    }
                }
            }
            self.show(&state, choice);
        }
    }

    /// `choice` is what a start or stop chose, when that's what led here.
    fn show(&self, state: &RunnerState, choice: Option<Option<Playing>>) {
        let (state, playing, worker) = match state {
            RunnerState::Idle => (StreamState::Idle, None, None),
            RunnerState::Running { playing, worker } => (StreamState::Running, Some(playing.to_string()), Some(*worker)),
            RunnerState::WaitingForLink { playing } => (StreamState::WaitingForKeyboard, Some(playing.to_string()), None),
            RunnerState::PausedForUpload { playing } => (StreamState::PausedForUpload, Some(playing.to_string()), None),
        };
        self.status.update(|board| {
            if let Some(chosen) = choice {
                (board.choice, board.chosen, board.failed) = (board.choice + 1, chosen, false);
            }
            let status = &mut board.status;
            if status.worker != worker {
                status.streaming = false;
            }
            (status.state, status.playing, status.worker) = (state, playing, worker);
        });
    }

    fn spawn(&mut self, id: u64, request: SourceRequest) -> Result<()> {
        let (process, listener) = WorkerProcess::spawn(format!("Source {id}"), &request, &self.token)?;
        self.running.insert(id, Running::Worker(Arc::clone(&process)));
        let (uplink, status, events, token, feeds) =
            (Arc::clone(&self.uplink), Arc::clone(&self.status), self.events.clone(), self.token.clone(), Arc::clone(&self.feeds));
        thread::Builder::new().name(format!("source {id}")).spawn(move || {
            let outcome = forward(id, &process, listener, &token, &request, &uplink, &status, &feeds);
            let _ = events.send(RunnerEvent::WorkerEnded { worker: id, outcome });
        })?;
        Ok(())
    }

    fn relay_attached(&mut self, id: u64, name: &StreamName) -> Result<()> {
        let (tapped, frames) = self.attachments.tap_link(name).with_context(|| format!("no stream {name} is attached"))?;
        let stopped = Arc::new(AtomicBool::new(false));
        let (uplink, status, events, ending) = (Arc::clone(&self.uplink), Arc::clone(&self.status), self.events.clone(), Arc::clone(&stopped));
        let cut = self.attachments.cut_reasons(&tapped);
        let relay = thread::Builder::new().name(format!("attached {id}")).spawn(move || {
            let outcome = forward_attached(id, frames, &ending, &uplink, &status, cut);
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
    status: &StatusBoard,
    cut_reason: impl FnOnce() -> Option<String>,
) -> Outcome {
    let mut open = None;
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
        if uplink.push_stream(message).is_err() {
            return Outcome::LinkLost;
        }
        if starts {
            status.update(|board| {
                if board.status.worker == Some(id) {
                    board.status.streaming = true;
                }
            });
        }
    }
    if let Some(stream_id) = open
        && uplink.push_stream(Message::StreamEnd { stream_id }).is_err()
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
    request: &SourceRequest,
    uplink: &Uplink,
    status: &StatusBoard,
    feeds: &Arc<Feeds>,
) -> Outcome {
    let socket = match process.accept(listener, token) {
        Ok(socket) => socket,
        Err(e) => {
            process.kill();
            return Outcome::Failed(format!("{e:#}"));
        }
    };
    feeds.keyboard_started(process, request);
    let link_lost = relay(id, socket, process, uplink, status, feeds);
    let exit = process.wait();
    match (link_lost, exit.success()) {
        (true, _) => Outcome::LinkLost,
        (false, true) => Outcome::Finished,
        (false, false) => Outcome::Failed(process.last_error().unwrap_or_else(|| format!("the worker exited with {exit}"))),
    }
}

/// How the Link is keeping up with a monitor's frames.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Pace {
    KeepingUp,
    /// Skipping frames, as the next one it can use is a keyframe
    Behind,
    /// Caught up, and waiting for the keyframe it asked for
    KeyframeAsked,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Take {
    Send,
    Skip,
    SkipAndAskKeyframe,
}

/// What happens to each frame; the test walks the table.
fn step_pace(pace: Pace, keyframe: bool, room: Room) -> (Pace, Take) {
    use Pace::{Behind, KeepingUp, KeyframeAsked};
    match (pace, keyframe, room) {
        (KeepingUp, _, Room::Full) | (_, true, Room::Full) => (Behind, Take::Skip),
        (KeepingUp, _, _) | (_, true, _) => (KeepingUp, Take::Send),
        (Behind, false, Room::Empty) => (KeyframeAsked, Take::SkipAndAskKeyframe),
        (Behind | KeyframeAsked, false, _) => (pace, Take::Skip),
    }
}

/// The Link's side of a monitor's stream. It never waits for the Link, as viewers share the frames.
struct LinkFeed<'a> {
    uplink: &'a Uplink,
    pace: Pace,
}

impl LinkFeed<'_> {
    fn offer(&mut self, message: Message, ask_keyframe: impl FnOnce()) -> Result<(), LinkDown> {
        let take = match &message {
            Message::Frame(frame) => {
                let (next, take) = step_pace(self.pace, frame.keyframe, self.uplink.stream_room()?);
                self.pace = next;
                take
            }
            _ => Take::Send,
        };
        match take {
            Take::Send => self.uplink.push_stream_now(message),
            Take::Skip => Ok(()),
            Take::SkipAndAskKeyframe => {
                ask_keyframe();
                Ok(())
            }
        }
    }
}

/// Hands the worker's messages to the Link and its viewers until the worker ends. Returns whether the
/// Link dropped mid-stream; then the worker is asked to stop and the rest only goes to viewers.
fn relay(id: u64, mut socket: TcpStream, process: &Arc<WorkerProcess>, uplink: &Uplink, status: &StatusBoard, feeds: &Feeds) -> bool {
    let mut link_lost = false;
    let mut link = LinkFeed { uplink, pace: Pace::KeepingUp };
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
            status.update(|board| {
                if board.status.worker == Some(id) {
                    board.status.streaming = true;
                }
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::RunnerEffect::{Ended, Spawn, StopWorker};
    use super::RunnerState::{Idle, PausedForUpload, Running, WaitingForLink};
    use super::*;
    use glassdeck_capture::sources::{Play, SourceRequest};

    #[test]
    fn walks_the_whole_pace_table() {
        use Pace::{Behind, KeepingUp, KeyframeAsked};
        use Take::{Send, Skip, SkipAndAskKeyframe};
        let on_keyframe = [(KeepingUp, Send), (KeepingUp, Send), (Behind, Skip)];
        let table = [
            (KeepingUp, [(KeepingUp, Send), (KeepingUp, Send), (Behind, Skip)]),
            (Behind, [(KeyframeAsked, SkipAndAskKeyframe), (Behind, Skip), (Behind, Skip)]),
            (KeyframeAsked, [(KeyframeAsked, Skip), (KeyframeAsked, Skip), (KeyframeAsked, Skip)]),
        ];
        for (from, otherwise) in table {
            for (at, room) in [Room::Empty, Room::Some, Room::Full].into_iter().enumerate() {
                assert_eq!(step_pace(from, false, room), otherwise[at], "{from:?}, {room:?}");
                assert_eq!(step_pace(from, true, room), on_keyframe[at], "{from:?} on a keyframe, {room:?}");
            }
        }
    }

    fn frame_numbers(messages: &[Message]) -> Vec<u32> {
        messages.iter().filter_map(|m| if let Message::Frame(frame) = m { Some(frame.seq) } else { None }).collect()
    }

    #[test]
    fn a_link_that_isnt_sending_never_holds_up_a_monitors_frames() {
        let frame = |seq, keyframe| Message::Frame(glassdeck_proto::Frame { stream_id: 1, seq, time_us: 0, keyframe, payload: vec![] });
        let (done, finished) = std::sync::mpsc::channel();
        thread::spawn(move || {
            let uplink = Uplink::new(|_| {}, || {}, |_, _| {}, |_| {});
            uplink.connect_for_test();
            let mut link = LinkFeed { uplink: &uplink, pace: Pace::KeepingUp };
            for seq in 0..100 {
                link.offer(frame(seq, seq % 10 == 0), || panic!("a keyframe wouldn't fit")).unwrap();
            }
            link.offer(Message::StreamEnd { stream_id: 1 }, || {}).unwrap();
            let stalled = uplink.take_stream_for_test();
            assert!(matches!(stalled.last(), Some(Message::StreamEnd { .. })), "the end is never skipped");
            let mut asked = 0;
            for (seq, keyframe) in [(101, false), (102, false), (103, true), (104, false)] {
                link.offer(frame(seq, keyframe), || asked += 1).unwrap();
            }
            done.send((frame_numbers(&stalled), asked, frame_numbers(&uplink.take_stream_for_test()))).unwrap();
        });
        let (stalled, asked, after) = finished.recv_timeout(Duration::from_secs(5)).expect("it waited for the Link");
        assert_eq!(stalled, (0..16).collect::<Vec<u32>>());
        assert_eq!((asked, after), (1, vec![103, 104]), "it asks once, and goes on from the keyframe");
    }

    #[test]
    fn each_start_only_hears_about_itself() {
        let (a, b) = (request("a"), request("b"));
        let board = |choice, chosen: &Playing, state, streaming| Board {
            status: StreamStatus { state, streaming, last_ended: Some(glassdeck_api::Ended { worker: 1, said: "finished".into() }), ..StreamStatus::default() },
            choice,
            chosen: Some(chosen.clone()),
            failed: false,
        };
        assert_eq!(board(1, &a, StreamState::Running, true).reached(2, &b), None, "an earlier stream isn't this one");
        assert_eq!(board(1, &a, StreamState::Idle, false).reached(2, &a), None);
        assert_eq!(board(2, &b, StreamState::Running, false).reached(2, &b), None);
        assert_eq!(board(2, &b, StreamState::Running, true).reached(2, &b), Some(Reached::Streaming));
        assert_eq!(board(2, &b, StreamState::WaitingForKeyboard, false).reached(2, &b), Some(Reached::WaitingForKeyboard));
        assert_eq!(board(2, &b, StreamState::PausedForUpload, false).reached(2, &b), Some(Reached::PausedForUpload));
        assert_eq!(board(2, &b, StreamState::Idle, false).reached(2, &b), Some(Reached::Ended("finished".into())));
        assert_eq!(board(3, &a, StreamState::Running, true).reached(2, &b), Some(Reached::Replaced));
        assert_eq!(board(3, &b, StreamState::Running, true).reached(2, &b), Some(Reached::Streaming), "the same one, started again");
        assert!(!board(1, &a, StreamState::Idle, false).stopped(2) && !board(2, &a, StreamState::Running, false).stopped(2));
        assert!(board(2, &a, StreamState::Idle, false).stopped(2) && board(3, &a, StreamState::Running, true).stopped(2));
    }

    fn request(name: &str) -> Playing {
        Playing::Source(SourceRequest { play: Play::File { path: name.into(), looping: false }, seconds: None })
    }

    #[test]
    fn walks_the_whole_transition_table() {
        let (a, b) = (request("a"), request("b"));
        let running = Running { playing: a.clone(), worker: 1 };
        let waiting = WaitingForLink { playing: a.clone() };
        let paused = PausedForUpload { playing: a.clone() };
        let ended = |worker, outcome| RunnerEvent::WorkerEnded { worker, outcome };
        let table = vec![
            (Idle, RunnerEvent::Start(b.clone()), Running { playing: b.clone(), worker: 9 }, vec![Spawn { worker: 9, playing: b.clone() }]),
            (running.clone(), RunnerEvent::Start(b.clone()), Running { playing: b.clone(), worker: 9 }, vec![StopWorker(1), Spawn { worker: 9, playing: b.clone() }]),
            (waiting.clone(), RunnerEvent::Start(b.clone()), Running { playing: b.clone(), worker: 9 }, vec![Spawn { worker: 9, playing: b.clone() }]),
            (Idle, RunnerEvent::Stop, Idle, vec![]),
            (running.clone(), RunnerEvent::Stop, Idle, vec![StopWorker(1)]),
            (waiting.clone(), RunnerEvent::Stop, Idle, vec![]),
            (running.clone(), ended(1, Outcome::Finished), Idle, vec![Ended { worker: 1, outcome: Outcome::Finished }]),
            (running.clone(), ended(1, Outcome::Failed("x".into())), Idle, vec![Ended { worker: 1, outcome: Outcome::Failed("x".into()) }]),
            (running.clone(), ended(1, Outcome::LinkLost), waiting.clone(), vec![Ended { worker: 1, outcome: Outcome::LinkLost }]),
            (running.clone(), ended(2, Outcome::Finished), running.clone(), vec![]),
            (Idle, ended(1, Outcome::Finished), Idle, vec![]),
            (waiting.clone(), RunnerEvent::LinkUp, Running { playing: a.clone(), worker: 9 }, vec![Spawn { worker: 9, playing: a.clone() }]),
            (running.clone(), RunnerEvent::LinkUp, running.clone(), vec![]),
            (Idle, RunnerEvent::LinkUp, Idle, vec![]),
            (running.clone(), RunnerEvent::PauseForUpload, paused.clone(), vec![StopWorker(1)]),
            (Idle, RunnerEvent::PauseForUpload, Idle, vec![]),
            (waiting.clone(), RunnerEvent::PauseForUpload, waiting.clone(), vec![]),
            (paused.clone(), RunnerEvent::PauseForUpload, paused.clone(), vec![]),
            (paused.clone(), RunnerEvent::ResumeAfterUpload, Running { playing: a.clone(), worker: 9 }, vec![Spawn { worker: 9, playing: a.clone() }]),
            (Idle, RunnerEvent::ResumeAfterUpload, Idle, vec![]),
            (running.clone(), RunnerEvent::ResumeAfterUpload, running.clone(), vec![]),
            (waiting.clone(), RunnerEvent::ResumeAfterUpload, waiting.clone(), vec![]),
            (paused.clone(), RunnerEvent::Start(b.clone()), PausedForUpload { playing: b.clone() }, vec![]),
            (paused.clone(), RunnerEvent::Stop, Idle, vec![]),
            (paused.clone(), ended(1, Outcome::Finished), paused.clone(), vec![]),
            (paused.clone(), RunnerEvent::LinkUp, paused.clone(), vec![]),
        ];
        for (from, event, to, effects) in table {
            assert_eq!(step(from.clone(), event.clone(), 9), (to, effects), "from {from:?} on {event:?}");
        }
    }
}
