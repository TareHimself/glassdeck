//! A source worker: glassdeckd starts itself as `glassdeckd source` for each source, so a crash in a
//! source or the GPU can't take glassdeckd down. The worker reads its request on stdin and streams to
//! glassdeckd over a localhost socket; glassdeckd writes a [`WorkerControl`] back for each request,
//! and the socket closing also asks it to stop.

use std::fmt;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{Shutdown, SocketAddr, TcpListener, TcpStream};
use std::os::windows::process::CommandExt;
use std::path::PathBuf;
use std::process::{Child, Command, ExitStatus, Stdio};
use std::sync::mpsc::{self, Sender};
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::thread;
use std::time::{Duration, Instant};

use anyhow::{Context, Result, bail, ensure};
use glassdeck_capture::pipeline::{self, StreamNote, StreamOut, request_keyframe, request_stop};
use glassdeck_capture::sources::{self, SourceRequest};
use glassdeck_proto::{CanvasFrame, Message};
use serde::{Deserialize, Serialize};

use crate::host_canvas::HostCanvasSource;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
enum WorkerControl {
    Stop = 0,
    Keyframe = 1,
    /// Followed by the frame's length as 4 bytes, little-endian, then the frame
    CanvasFrame = 2,
}

impl TryFrom<u8> for WorkerControl {
    type Error = anyhow::Error;

    fn try_from(byte: u8) -> Result<Self> {
        match byte {
            0 => Ok(Self::Stop),
            1 => Ok(Self::Keyframe),
            2 => Ok(Self::CanvasFrame),
            other => bail!("glassdeckd sent an unknown control byte {other}"),
        }
    }
}

/// Plays a worker's request into the stream it sends glassdeckd.
type Play = Box<dyn FnOnce(Box<dyn StreamOut>) -> Result<()>>;

/// What a worker plays.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum WorkerRequest {
    Source { request: SourceRequest },
    /// A canvas the host draws as the keyboard's background, from the frames its script sends
    HostCanvas { board: PathBuf },
}

impl fmt::Display for WorkerRequest {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Source { request } => write!(f, "{}", request.play),
            Self::HostCanvas { board } => write!(f, "canvas {}", board.display()),
        }
    }
}

/// How long a worker gets to end its stream cleanly before it's killed.
const STOP_GRACE: Duration = Duration::from_secs(10);
/// How long a new worker gets to connect back (CEF takes a few seconds to start).
const CONNECT_GRACE: Duration = Duration::from_secs(30);
const POLL: Duration = Duration::from_millis(20);
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

/// What glassdeckd writes to a new worker's stdin. The token goes here and not on the command line,
/// which other programs can read.
#[derive(Serialize, Deserialize)]
struct WorkerStart {
    token: String,
    request: WorkerRequest,
}

pub fn run(uplink: SocketAddr) -> Result<()> {
    let WorkerStart { token, request } = serde_json::from_reader(std::io::stdin()).context("reading what to start")?;
    let mut socket = TcpStream::connect(uplink).with_context(|| format!("connecting to glassdeckd at {uplink}"))?;
    socket.set_nodelay(true)?;
    socket.write_all(handshake(&token).as_bytes())?;
    let (frames, play): (_, Play) = match request {
        WorkerRequest::Source { request } => (None, Box::new(|out| play_source(request, out))),
        WorkerRequest::HostCanvas { board } => {
            let (frames, arriving) = mpsc::channel();
            let play = move |out| HostCanvasSource::open(&board, arriving).and_then(|source| pipeline::run_host_canvas(Box::new(source), out));
            (Some(frames), Box::new(play))
        }
    };
    let control = socket.try_clone()?;
    let control_failed = Arc::new(Mutex::new(None));
    let failed = Arc::clone(&control_failed);
    thread::Builder::new().name("control".into()).spawn(move || {
        if let Err(e) = follow_control(control, frames) {
            *failed.lock().expect("control poisoned") = Some(e);
        }
        request_stop();
    })?;
    let ending = socket.try_clone()?;
    let result = play(Box::new(SocketOut(socket)));
    // A clean close, so glassdeckd reads the end of the stream rather than a reset.
    let _ = ending.shutdown(Shutdown::Write);
    match control_failed.lock().expect("control poisoned").take() {
        Some(e) => Err(e),
        None => result,
    }
}

fn play_source(request: SourceRequest, out: Box<dyn StreamOut>) -> Result<()> {
    let mut notes = Vec::new();
    let source = sources::build(request, &mut notes);
    for note in notes {
        println!("{note}");
    }
    pipeline::run(source?, out)
}

/// Follows glassdeckd's requests until it asks to stop or closes the socket. `frames` takes a canvas's
/// frames, for a worker that draws one.
fn follow_control(mut control: TcpStream, frames: Option<Sender<CanvasFrame>>) -> Result<()> {
    let mut byte = [0u8; 1];
    while let Ok(1) = control.read(&mut byte) {
        match WorkerControl::try_from(byte[0])? {
            WorkerControl::Keyframe => request_keyframe(),
            WorkerControl::CanvasFrame => {
                let frame = read_frame(&mut control)?;
                let frames = frames.as_ref().context("glassdeckd sent a canvas frame to a worker that draws no canvas")?;
                if frames.send(frame).is_err() {
                    break;
                }
            }
            WorkerControl::Stop => break,
        }
    }
    Ok(())
}

fn read_frame(control: &mut TcpStream) -> Result<CanvasFrame> {
    let mut len = [0u8; 4];
    control.read_exact(&mut len).context("reading a canvas frame's length")?;
    let len = u32::from_le_bytes(len) as usize;
    ensure!(len <= CanvasFrame::MAX_LEN, "a canvas frame of {len} bytes is too long");
    let mut body = vec![0u8; len];
    control.read_exact(&mut body).context("reading a canvas frame")?;
    CanvasFrame::read(&body).context("the length of a canvas frame from glassdeckd doesn't match its data")
}

/// A control message carrying `frame`.
fn canvas_frame_bytes(frame: &CanvasFrame) -> Vec<u8> {
    let mut body = Vec::new();
    frame.write(&mut body);
    let len = u32::try_from(body.len()).expect("a canvas frame is at most CanvasFrame::MAX_LEN");
    [&[WorkerControl::CanvasFrame as u8][..], &len.to_le_bytes(), &body].concat()
}

/// What a worker sends first, so only the worker glassdeckd started can feed the Link.
pub fn handshake(token: &str) -> String {
    format!("{token}\n")
}

fn source_args(uplink: SocketAddr) -> [String; 3] {
    ["source".into(), "--uplink".into(), uplink.to_string()]
}

struct SocketOut(TcpStream);

impl StreamOut for SocketOut {
    fn send(&mut self, message: &Message) -> Result<()> {
        self.0.write_all(&message.encode()).context("sending to glassdeckd")
    }

    fn note(&mut self, note: &StreamNote) {
        println!("{note}");
    }
}

/// A worker process as glassdeckd sees it. `label` names it in the log ("Source 3", "Preview 1").
pub struct WorkerProcess {
    pub label: String,
    child: Mutex<Child>,
    /// Set once the worker connects back; control bytes go here.
    socket: Mutex<Option<TcpStream>>,
    last_error: Arc<Mutex<Option<String>>>,
}

impl WorkerProcess {
    /// Starts a worker for `request`; it connects back to the returned listener.
    pub fn spawn(label: String, request: &WorkerRequest, token: &str) -> Result<(Arc<Self>, TcpListener)> {
        let listener = TcpListener::bind("127.0.0.1:0").context("listening for the source worker")?;
        let address = listener.local_addr()?;
        let mut child = Command::new(std::env::current_exe()?)
            .args(source_args(address))
            .stdin(Stdio::piped())
            .stderr(Stdio::piped())
            .creation_flags(CREATE_NO_WINDOW)
            .spawn()
            .context("starting a source worker")?;
        let mut stdin = child.stdin.take().expect("stdin is piped");
        stdin.write_all(&serde_json::to_vec(&WorkerStart { token: token.to_owned(), request: request.clone() })?)?;
        drop(stdin);
        let last_error = forward_stderr(label.clone(), child.stderr.take().expect("stderr is piped"));
        println!("{label}: {request}");
        Ok((Arc::new(Self { label, child: Mutex::new(child), socket: Mutex::new(None), last_error }), listener))
    }

    /// Waits for the worker to connect back and prove it's ours; the socket then carries its stream.
    pub fn accept(&self, listener: TcpListener, token: &str) -> Result<TcpStream> {
        listener.set_nonblocking(true)?;
        let deadline = Instant::now() + CONNECT_GRACE;
        loop {
            match listener.accept() {
                Ok((mut socket, _)) => {
                    socket.set_nonblocking(false)?;
                    let expected = handshake(token);
                    let mut got = vec![0u8; expected.len()];
                    socket.read_exact(&mut got).context("reading the worker's handshake")?;
                    if got != expected.as_bytes() {
                        bail!("another program connected instead of the worker");
                    }
                    *self.socket.lock().expect("worker poisoned") = Some(socket.try_clone()?);
                    return Ok(socket);
                }
                Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {}
                Err(e) => return Err(e).context("accepting the source worker"),
            }
            if !self.running() {
                bail!("the worker exited before streaming");
            }
            if Instant::now() > deadline {
                bail!("the worker didn't connect within {} s", CONNECT_GRACE.as_secs());
            }
            thread::sleep(POLL);
        }
    }

    /// Hands the worker a frame of the canvas it draws. Fails once the worker has gone.
    pub fn send_canvas_frame(&self, frame: &CanvasFrame) -> Result<()> {
        let mut socket = self.socket.lock().expect("worker poisoned");
        let socket = socket.as_mut().context("the worker hasn't connected")?;
        socket.write_all(&canvas_frame_bytes(frame)).context("handing the worker a canvas frame")
    }

    pub fn ask_keyframe(&self) {
        if let Some(socket) = self.socket.lock().expect("worker poisoned").as_mut()
            && let Err(e) = socket.write_all(&[WorkerControl::Keyframe as u8])
        {
            eprintln!("{}: couldn't request a keyframe: {e}", self.label);
        }
    }

    /// Asks the worker to end its stream; a worker that hasn't connected yet, or can't be asked, is killed.
    pub fn ask_stop(&self) {
        let mut socket = self.socket.lock().expect("worker poisoned");
        let Some(socket) = socket.as_mut() else { return self.kill() };
        if let Err(e) = socket.write_all(&[WorkerControl::Stop as u8]) {
            eprintln!("{}: couldn't ask it to stop ({e}); killing it", self.label);
            self.kill();
        }
    }

    /// Asks the worker to stop, and kills it if it hasn't within the grace time.
    pub fn stop(&self) {
        self.ask_stop();
        let deadline = Instant::now() + STOP_GRACE;
        while Instant::now() < deadline {
            if !self.running() {
                println!("{} stopped", self.label);
                return;
            }
            thread::sleep(POLL);
        }
        eprintln!("{} didn't stop within {} s; killing it", self.label, STOP_GRACE.as_secs());
        self.kill();
    }

    pub fn kill(&self) {
        let _ = self.child.lock().expect("worker poisoned").kill();
    }

    pub fn wait(&self) -> ExitStatus {
        loop {
            if let Ok(Some(exit)) = self.child.lock().expect("worker poisoned").try_wait() {
                return exit;
            }
            thread::sleep(POLL);
        }
    }

    /// The worker's last `error:` line, which explains a failure.
    pub fn last_error(&self) -> Option<String> {
        self.last_error.lock().expect("worker poisoned").clone()
    }

    fn running(&self) -> bool {
        matches!(self.child.lock().expect("worker poisoned").try_wait(), Ok(None))
    }
}

/// The keyboard's frames of the canvas the host draws, on their way to the worker drawing it, while one
/// does. Frames wait in one slot, merged, so the Link never waits on a slow worker and no change is lost.
#[derive(Default)]
pub struct CanvasFrames(Mutex<Option<Arc<FrameFeed>>>);

impl CanvasFrames {
    /// A frame from the keyboard; with no worker drawing, nothing needs it.
    pub fn deliver(&self, frame: CanvasFrame) {
        if let Some(feed) = self.lock().as_ref() {
            feed.put(frame);
        }
    }

    /// Hands frames to `process` until the returned feed closes.
    pub fn feed(&self, process: Arc<WorkerProcess>) -> Result<Arc<FrameFeed>> {
        let feed = Arc::new(FrameFeed { waiting: Mutex::default(), arrived: Condvar::new() });
        let feeding = Arc::clone(&feed);
        thread::Builder::new().name(format!("{} frames", process.label.to_lowercase())).spawn(move || {
            while let Some(frame) = feeding.next() {
                if let Err(e) = process.send_canvas_frame(&frame) {
                    eprintln!("{}: {e:#}", process.label);
                    return;
                }
            }
        })?;
        *self.lock() = Some(Arc::clone(&feed));
        Ok(feed)
    }

    /// Frames stop going to `feed`'s worker.
    pub fn close(&self, feed: &Arc<FrameFeed>) {
        let mut current = self.lock();
        if current.as_ref().is_some_and(|current| Arc::ptr_eq(current, feed)) {
            *current = None;
        }
        drop(current);
        let mut waiting = feed.lock();
        waiting.closed = true;
        drop(waiting);
        feed.arrived.notify_all();
    }

    fn lock(&self) -> MutexGuard<'_, Option<Arc<FrameFeed>>> {
        self.0.lock().expect("canvas frames poisoned")
    }
}

pub struct FrameFeed {
    waiting: Mutex<Waiting>,
    arrived: Condvar,
}

#[derive(Default)]
struct Waiting {
    frame: Option<CanvasFrame>,
    closed: bool,
}

impl FrameFeed {
    fn put(&self, frame: CanvasFrame) {
        let mut waiting = self.lock();
        waiting.frame = Some(match waiting.frame.take() {
            Some(earlier) => earlier.then(frame),
            None => frame,
        });
        drop(waiting);
        self.arrived.notify_all();
    }

    /// Waits for a frame; `None` once the feed is closed.
    fn next(&self) -> Option<CanvasFrame> {
        let mut waiting = self.lock();
        loop {
            if waiting.closed {
                return None;
            }
            if let Some(frame) = waiting.frame.take() {
                return Some(frame);
            }
            waiting = self.arrived.wait(waiting).expect("canvas frames poisoned");
        }
    }

    fn lock(&self) -> MutexGuard<'_, Waiting> {
        self.waiting.lock().expect("canvas frames poisoned")
    }
}

/// The worker's output goes to glassdeckd's log, and its last error line explains a failure.
fn forward_stderr(label: String, stderr: impl Read + Send + 'static) -> Arc<Mutex<Option<String>>> {
    let last_error = Arc::new(Mutex::new(None));
    let kept = Arc::clone(&last_error);
    thread::spawn(move || {
        for line in BufReader::new(stderr).lines().map_while(Result::ok) {
            eprintln!("[{label}] {line}");
            if let Some(error) = line.strip_prefix("error: ") {
                *kept.lock().expect("worker poisoned") = Some(error.to_owned());
            }
        }
    });
    last_error
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_token_reaches_a_worker_on_stdin_and_never_on_its_command_line() {
        let token = "a-secret-token";
        let start = WorkerStart { token: token.into(), request: WorkerRequest::HostCanvas { board: "a.board".into() } };
        let stdin = serde_json::to_string(&start).unwrap();
        let read: WorkerStart = serde_json::from_str(&stdin).unwrap();
        assert_eq!((read.token.as_str(), read.request), (token, start.request));
        assert!(source_args("127.0.0.1:9".parse().unwrap()).iter().all(|arg| !arg.contains(token)));
    }

    #[test]
    fn only_known_control_bytes_are_read() {
        for control in [WorkerControl::Stop, WorkerControl::Keyframe, WorkerControl::CanvasFrame] {
            assert_eq!(WorkerControl::try_from(control as u8).unwrap(), control);
        }
        assert!(WorkerControl::try_from(3).is_err());
    }
}
