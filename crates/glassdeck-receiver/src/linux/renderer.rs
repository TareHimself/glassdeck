//! Renderers on the keyboard itself (glassdeck-gpu): separate processes that
//! draw into their own scanout buffers and present them over the compositor socket.

use std::collections::HashMap;
use std::io::IoSliceMut;
use std::mem::MaybeUninit;
use std::os::fd::{AsRawFd, OwnedFd};
use std::os::unix::process::{CommandExt, ExitStatusExt};
use std::process::Command;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use anyhow::{Context, Result, anyhow, bail};
use glassdeck_gpu::job::{Display, Job};
use glassdeck_gpu::state::ScriptCrashed;
use glassdeck_proto::compositor::{BufferId, FromCompositor, KeyChange, MAX_MESSAGE_LEN, ToCompositor};
use rustix::io::Errno;
use rustix::net::{AddressFamily, RecvAncillaryBuffer, RecvAncillaryMessage, RecvFlags, SendFlags, Shutdown, SocketFlags, SocketType};
use rustix::process::{Pid, Signal, kill_process, kill_process_group};

use super::Picture;
use super::compositor::{Registrar, SharedBuffer};
use crate::script_log::PackageLog;
use crate::effect_feed::EffectFeed;
use crate::mailbox::{Mailbox, ShownFrame, Timing};
use crate::upstream::{FrameSent, Upstream};

/// The renderer finds its end of the socket here, as its job says.
pub(super) const RENDERER_SOCKET_FD: i32 = 3;
/// Our end is moved above the standard descriptors, so placing the child's end at 3 never overwrites it.
const FIRST_SPARE_FD: i32 = 10;
/// The unprivileged user renderers run as; it may use the GPU and display, nothing else of ours.
pub const RENDERER_USER: &str = "glassdeck-renderer";

/// Where a renderer's pictures go, or for a canvas the host draws, its frames.
pub enum Shows {
    Background(Arc<Mailbox>),
    KeyEffects(Arc<EffectFeed>),
    ToHost(Arc<Upstream>),
}

/// How a renderer reaches the display. Renderers turn what they draw themselves, as they draw it,
/// so the display shows it as it is.
pub fn display(registrar: &Registrar) -> Display {
    Display { compositor_fd: RENDERER_SOCKET_FD, panel_rotation: registrar.rotation() }
}

/// A Rust panic's exit code
const PANICKED: i32 = 101;
const SIGKILL: i32 = 9;
const SIGTERM: i32 = 15;

/// Whether a process that ended with this exit code or signal crashed. The system can send SIGKILL when
/// it's out of memory, and SIGTERM only asks it to stop.
fn is_crash(code: Option<i32>, signal: Option<i32>) -> bool {
    match signal {
        Some(signal) => !matches!(signal, SIGKILL | SIGTERM),
        None => code == Some(PANICKED),
    }
}

/// The renderer user's uid and gid, from /etc/passwd (the keyboard has no runuser).
fn renderer_account() -> Result<(u32, u32)> {
    let passwd = std::fs::read_to_string("/etc/passwd").context("reading /etc/passwd")?;
    account(&passwd, RENDERER_USER).with_context(|| format!("no {RENDERER_USER} user in /etc/passwd"))
}

/// `user`'s uid and gid in an /etc/passwd text.
fn account(passwd: &str, user: &str) -> Option<(u32, u32)> {
    passwd.lines().find_map(|line| {
        let mut fields = line.split(':');
        (fields.next()? == user).then_some(())?;
        let uid = fields.nth(1)?.parse().ok()?;
        let gid = fields.next()?.parse().ok()?;
        Some((uid, gid))
    })
}
/// How long a renderer gets to exit after SIGTERM before it's killed.
const STOP_GRACE: Duration = Duration::from_secs(2);
const STOP_POLL: Duration = Duration::from_millis(10);

/// A renderer's picture on its way to the screen; dropping it hands the buffer back to the renderer.
pub struct SharedPicture {
    pub buffer: Arc<SharedBuffer>,
    id: BufferId,
    socket: Arc<OwnedFd>,
}

impl Drop for SharedPicture {
    fn drop(&mut self) {
        match send(&self.socket, &FromCompositor::Released(self.id)) {
            Ok(()) | Err(RendererGone) => {}
        }
    }
}

impl SharedPicture {
    /// Tells the renderer this picture reached the screen at the vblank `at` (CLOCK_MONOTONIC), and that
    /// vblanks come `every` apart, so it can time its frames to them.
    pub fn shown(&self, at: Duration, every: Duration) {
        let shown = FromCompositor::Shown { at_ns: at.as_nanos() as u64, every_ns: every.as_nanos() as u64 };
        match send(&self.socket, &shown) {
            Ok(()) | Err(RendererGone) => {}
        }
    }
}

/// The renderer closed its end; its buffers no longer need handing back.
struct RendererGone;

fn send(socket: &OwnedFd, message: &FromCompositor) -> Result<(), RendererGone> {
    match rustix::net::send(socket, &message.encode(), SendFlags::NOSIGNAL) {
        Ok(_) => Ok(()),
        Err(Errno::PIPE | Errno::CONNRESET | Errno::NOTCONN) => Err(RendererGone),
        Err(e) => {
            eprintln!("error: answering a renderer: {e}");
            Err(RendererGone)
        }
    }
}

/// Sends key presses to a renderer while it runs. Once it has stopped they go nowhere: its own
/// `stopped` reports how it ended.
#[derive(Clone, Debug, Default)]
pub struct KeySink {
    socket: std::sync::Weak<OwnedFd>,
}

impl KeySink {
    pub fn send_key(&self, change: KeyChange) -> Result<()> {
        let Some(socket) = self.socket.upgrade() else { return Ok(()) };
        match send(&socket, &FromCompositor::Key(change)) {
            Ok(()) | Err(RendererGone) => Ok(()),
        }
    }
}

pub struct RendererProcess {
    label: &'static str,
    stop: Arc<AtomicBool>,
    socket: Arc<OwnedFd>,
    /// The renderer, which leads its own process group
    renderer: Pid,
    thread: JoinHandle<()>,
}

impl RendererProcess {
    /// Runs `program` for `job` as the renderer user, with the socket where [`display`] says.
    /// `log` takes what its script prints. `stopped` runs if it ends by itself, never after `stop`.
    pub fn start(
        label: &'static str,
        program: &str,
        job: &Job,
        registrar: Registrar,
        shows: Shows,
        log: PackageLog,
        stopped: impl FnOnce(anyhow::Error) + Send + 'static,
    ) -> Result<Self> {
        let (ours, theirs) = rustix::net::socketpair(AddressFamily::UNIX, SocketType::SEQPACKET, SocketFlags::CLOEXEC, None)
            .context("creating the compositor socket")?;
        let theirs = rustix::io::fcntl_dupfd_cloexec(&theirs, FIRST_SPARE_FD)?;
        let theirs_raw = theirs.as_raw_fd();
        let (uid, gid) = renderer_account()?;
        let mut command = Command::new(program);
        command.args(job.args());
        command.env(glassdeck_luau::LOCALE_VARIABLE, glassdeck_luau::current_locale().encode());
        // std drops every supplementary group when it sets the uid, leaving the user's own group.
        command.uid(uid).gid(gid);
        // Its own process group, so a last-resort SIGKILL takes anything it started along with it.
        command.process_group(0);
        // SAFETY: dup2 is async-signal-safe, and nothing else runs between fork and exec.
        unsafe {
            command.pre_exec(move || match dup2(theirs_raw, RENDERER_SOCKET_FD) {
                -1 => Err(std::io::Error::last_os_error()),
                _ => Ok(()),
            });
        }
        let mut child = command.spawn().with_context(|| format!("starting {label}"))?;
        let renderer = Pid::from_child(&child);
        drop(theirs);
        println!("{label} started (pid {})", child.id());

        let stop = Arc::new(AtomicBool::new(false));
        let socket = Arc::new(ours);
        let thread = {
            let (stop, socket) = (Arc::clone(&stop), Arc::clone(&socket));
            thread::Builder::new().name(label.into()).spawn(move || {
                let served = serve(label, &socket, &registrar, &shows, &log);
                let status = child.wait();
                if stop.load(Ordering::Relaxed) {
                    return;
                }
                let error = match (served, status) {
                    (Err(e), _) if e.is::<ScriptCrashed>() => e,
                    (_, Ok(status)) if is_crash(status.code(), status.signal()) => anyhow!("{label} crashed ({status})"),
                    (Err(e), _) => e,
                    (Ok(()), Ok(status)) => anyhow!("{label} exited ({status})"),
                    (Ok(()), Err(e)) => anyhow!("couldn't read how {label} ended: {e}"),
                };
                stopped(error);
            })?
        };
        Ok(Self { label, stop, socket, renderer, thread })
    }

    /// Data for the renderer's script (glassdeck-gpu); refused if it's larger than one message holds.
    pub fn deliver(&self, payload: &[u8]) -> Result<()> {
        let message = FromCompositor::data(payload.to_vec()).map_err(|e| anyhow!("{e}"))?;
        send(&self.socket, &message).map_err(|RendererGone| anyhow!("{} closed its connection", self.label))
    }

    /// A message from its host half, for its script; refused if it's larger than one message holds.
    pub fn deliver_message(&self, message: u16, payload: &[u8]) -> Result<()> {
        let message = FromCompositor::script_message(message, payload.to_vec()).map_err(|e| anyhow!("{e}"))?;
        send(&self.socket, &message).map_err(|RendererGone| anyhow!("{} closed its connection", self.label))
    }

    /// Asks a canvas the host draws to put every input in its next frame.
    pub fn send_everything(&self) -> Result<()> {
        send(&self.socket, &FromCompositor::SendEverything).map_err(|RendererGone| anyhow!("{} closed its connection", self.label))
    }

    /// A key went down or up, for a key effect renderer.
    pub fn send_key(&self, change: KeyChange) -> Result<()> {
        send(&self.socket, &FromCompositor::Key(change)).map_err(|RendererGone| anyhow!("{} closed its connection", self.label))
    }

    /// Where keys go for as long as the renderer runs.
    pub fn key_sink(&self) -> KeySink {
        KeySink { socket: Arc::downgrade(&self.socket) }
    }

    /// Whether it ended by itself; whatever ended it was reported then.
    pub fn has_ended(&self) -> bool {
        self.thread.is_finished()
    }

    /// Asks the renderer to exit, and kills its process group if it hasn't within `STOP_GRACE`.
    pub fn stop(self) {
        self.stop.store(true, Ordering::Relaxed);
        self.signal(kill_process(self.renderer, Signal::TERM));
        if let Err(e) = rustix::net::shutdown(&*self.socket, Shutdown::Both) {
            eprintln!("error: closing {}'s compositor socket: {e}", self.label);
        }
        let deadline = Instant::now() + STOP_GRACE;
        while !self.thread.is_finished() && Instant::now() < deadline {
            thread::sleep(STOP_POLL);
        }
        if !self.thread.is_finished() {
            eprintln!("{} ignored SIGTERM for {STOP_GRACE:?}; killing it", self.label);
            self.signal(kill_process_group(self.renderer, Signal::KILL));
        }
        if self.thread.join().is_err() {
            eprintln!("error: the {} thread panicked", self.label);
        }
    }

    /// A process that already exited by itself has nothing left to signal, which is fine.
    fn signal(&self, sent: rustix::io::Result<()>) {
        match sent {
            Ok(()) | Err(Errno::SRCH) => {}
            Err(e) => eprintln!("error: signalling {}: {e}", self.label),
        }
    }
}

unsafe extern "C" {
    fn dup2(old: i32, new: i32) -> i32;
}

/// Serves one renderer until it closes the socket.
fn serve(
    label: &str,
    socket: &Arc<OwnedFd>,
    registrar: &Registrar,
    shows: &Shows,
    log: &PackageLog,
) -> Result<()> {
    let mut buffers: HashMap<BufferId, Arc<SharedBuffer>> = HashMap::new();
    let mut next_id: BufferId = 1;
    let mut bytes = [0u8; MAX_MESSAGE_LEN];
    let mut space = [MaybeUninit::uninit(); rustix::cmsg_space!(ScmRights(1))];
    loop {
        let mut control = RecvAncillaryBuffer::new(&mut space);
        let received = rustix::net::recvmsg(&**socket, &mut [IoSliceMut::new(&mut bytes)], &mut control, RecvFlags::CMSG_CLOEXEC)
            .with_context(|| format!("reading from {label}"))?;
        if received.bytes == 0 {
            return Ok(());
        }
        let mut fds: Vec<OwnedFd> = control
            .drain()
            .flat_map(|message| match message {
                RecvAncillaryMessage::ScmRights(fds) => fds.collect(),
                _ => Vec::new(),
            })
            .collect();
        match ToCompositor::decode(&bytes[..received.bytes])? {
            ToCompositor::Register(layout) => {
                let fd = fds.pop().with_context(|| format!("{label} registered a buffer, but didn't send it"))?;
                match registrar.register(&fd, layout) {
                    Ok(buffer) => {
                        let id = next_id;
                        next_id += 1;
                        buffers.insert(id, Arc::new(buffer));
                        send(socket, &FromCompositor::Registered(id)).map_err(|RendererGone| anyhow!("{label} closed its connection"))?;
                    }
                    Err(e) => {
                        let reason = format!("{e:#}");
                        let _ = send(socket, &FromCompositor::Refused { reason: reason.clone() });
                        bail!("refused a {label} buffer: {reason}");
                    }
                }
            }
            ToCompositor::Present(id) => {
                let buffer = Arc::clone(buffers.get(&id).with_context(|| format!("{label} presented unknown buffer {id}"))?);
                let picture = Picture::Shared(SharedPicture { buffer, id, socket: Arc::clone(socket) });
                match shows {
                    Shows::Background(mailbox) => mailbox.put(ShownFrame { picture, timing: Timing::Paced { late_us: 0 } }),
                    Shows::KeyEffects(feed) => feed.show(picture),
                    Shows::ToHost(_) => bail!("{label} presented a picture of a canvas the host draws"),
                }
            }
            ToCompositor::ScriptCrashed { error } => return Err(ScriptCrashed(error).into()),
            ToCompositor::Failed { error } => bail!("{error}"),
            ToCompositor::ScriptPrinted { text } => log.print(text),
            ToCompositor::Clear => match shows {
                Shows::KeyEffects(feed) => feed.off(),
                Shows::Background(_) | Shows::ToHost(_) => bail!("{label} cleared the background, which only the key effect layer can do"),
            },
            ToCompositor::CanvasFrame(frame) => match shows {
                Shows::ToHost(upstream) => {
                    if upstream.canvas_frame(frame) == FrameSent::Dropped {
                        send(socket, &FromCompositor::SendEverything).map_err(|RendererGone| anyhow!("{label} closed its connection"))?;
                    }
                }
                Shows::Background(_) | Shows::KeyEffects(_) => bail!("{label} sent a frame for the host, but it draws its own"),
            },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn crashes_are_told_from_stops() {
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

    #[test]
    fn finds_the_renderer_users_ids() {
        let passwd = "root:x:0:0:root:/root:/bin/bash\nglassdeck-renderer:x:1000:28:Linux User,,,:/home/glassdeck-renderer:/bin/false\n";
        assert_eq!(account(passwd, "glassdeck-renderer"), Some((1000, 28)));
        assert_eq!(account(passwd, "glassdeck"), None);
        assert_eq!(account("glassdeck-renderer:x:oops:28::/:/bin/false", "glassdeck-renderer"), None);
    }
}
