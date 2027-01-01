//! Our end of the receiver's compositor socket (glassdeck-proto's `compositor` module).

use std::cell::RefCell;
use std::collections::VecDeque;
use std::io::{IoSlice, IoSliceMut};
use std::mem::MaybeUninit;
use std::os::fd::{BorrowedFd, FromRawFd, OwnedFd};
use std::time::Duration;

use anyhow::{Context, Result, bail};
use glassdeck_proto::CanvasFrame;
use glassdeck_proto::compositor::{BufferId, BufferLayout, FromCompositor, MAX_MESSAGE_LEN, ToCompositor};
use rustix::io::Errno;
use rustix::net::{RecvAncillaryBuffer, RecvFlags, SendAncillaryBuffer, SendAncillaryMessage, SendFlags};

pub struct Compositor {
    socket: OwnedFd,
    /// Data and messages that arrived while we waited for a registration answer, for `receive` to hand on first.
    pending: RefCell<VecDeque<FromCompositor>>,
}

pub enum Received {
    Message(FromCompositor),
    /// Nothing waiting, when not asked to wait.
    Nothing,
    /// The receiver closed the socket: it wants us gone.
    Closed,
}

impl Compositor {
    /// # Safety
    /// `fd` must be the open compositor socket the receiver handed us, owned by nothing else.
    pub unsafe fn from_fd(fd: i32) -> Self {
        // SAFETY: as the caller promised.
        Self { socket: unsafe { OwnedFd::from_raw_fd(fd) }, pending: RefCell::default() }
    }

    pub fn register(&self, dma_buf: BorrowedFd<'_>, layout: BufferLayout) -> Result<BufferId> {
        let bytes = ToCompositor::Register(layout).encode();
        let fds = [dma_buf];
        let mut space = [MaybeUninit::uninit(); rustix::cmsg_space!(ScmRights(1))];
        let mut control = SendAncillaryBuffer::new(&mut space);
        control.push(SendAncillaryMessage::ScmRights(&fds));
        rustix::net::sendmsg(&self.socket, &[IoSlice::new(&bytes)], &mut control, SendFlags::NOSIGNAL).context("registering a buffer")?;
        loop {
            match self.read(true)? {
                Received::Message(FromCompositor::Registered(id)) => return Ok(id),
                Received::Message(message @ (FromCompositor::Data(_) | FromCompositor::ScriptMessage { .. } | FromCompositor::Key(_) | FromCompositor::SendEverything)) => {
                    self.pending.borrow_mut().push_back(message);
                }
                Received::Message(FromCompositor::Refused { reason }) => bail!("the receiver rejected the buffer: {reason}"),
                Received::Message(FromCompositor::Released(id)) => bail!("the receiver released buffer {id} before any was shown"),
                Received::Message(FromCompositor::Shown { .. }) => bail!("the receiver showed a buffer before any was presented"),
                Received::Nothing | Received::Closed => bail!("the receiver closed the connection during registration"),
            }
        }
    }

    /// Says there's nothing to show, so the layer comes off the screen until the next `present`.
    pub fn clear(&self) -> Result<()> {
        rustix::net::send(&self.socket, &ToCompositor::Clear.encode(), SendFlags::NOSIGNAL).context("clearing")?;
        Ok(())
    }

    pub fn present(&self, id: BufferId) -> Result<()> {
        rustix::net::send(&self.socket, &ToCompositor::Present(id).encode(), SendFlags::NOSIGNAL).context("presenting")?;
        Ok(())
    }

    /// A frame for the host to draw, of a canvas that runs on the host.
    pub fn send_frame(&self, frame: CanvasFrame) -> Result<()> {
        rustix::net::send(&self.socket, &ToCompositor::CanvasFrame(frame).encode(), SendFlags::NOSIGNAL).context("sending a frame for the host")?;
        Ok(())
    }

    /// Says that the canvas's script crashed, just before this process stops.
    pub fn script_crashed(&self, error: &str) {
        self.tell(&ToCompositor::ScriptCrashed { error: error.to_owned() });
    }

    /// Says why this process is about to stop, when its script didn't crash.
    pub fn failed(&self, error: &str) {
        self.tell(&ToCompositor::Failed { error: error.to_owned() });
    }

    pub fn script_printed(&self, text: String) {
        self.tell(&ToCompositor::ScriptPrinted { text });
    }

    fn tell(&self, message: &ToCompositor) {
        if let Err(e) = rustix::net::send(&self.socket, &message.encode(), SendFlags::NOSIGNAL) {
            eprintln!("error: telling the receiver {message:?}: {e}");
        }
    }

    pub fn receive(&self, wait: bool) -> Result<Received> {
        if let Some(message) = self.pending.borrow_mut().pop_front() {
            return Ok(Received::Message(message));
        }
        self.read(wait)
    }

    /// As `receive`, but waits at most `timeout` for a message.
    pub fn receive_within(&self, timeout: Duration) -> Result<Received> {
        if let Some(message) = self.pending.borrow_mut().pop_front() {
            return Ok(Received::Message(message));
        }
        let timeout = rustix::event::Timespec::try_from(timeout).context("the wait is too long")?;
        let mut fds = [rustix::event::PollFd::new(&self.socket, rustix::event::PollFlags::IN)];
        match rustix::event::poll(&mut fds, Some(&timeout)) {
            Ok(0) | Err(Errno::INTR) => Ok(Received::Nothing),
            Ok(_) => self.read(false),
            Err(e) => Err(e).context("waiting for the receiver"),
        }
    }

    fn read(&self, wait: bool) -> Result<Received> {
        let mut bytes = [0u8; MAX_MESSAGE_LEN];
        let mut space = [MaybeUninit::uninit(); rustix::cmsg_space!(ScmRights(1))];
        let mut control = RecvAncillaryBuffer::new(&mut space);
        let flags = if wait { RecvFlags::CMSG_CLOEXEC } else { RecvFlags::CMSG_CLOEXEC | RecvFlags::DONTWAIT };
        match rustix::net::recvmsg(&self.socket, &mut [IoSliceMut::new(&mut bytes)], &mut control, flags) {
            Ok(received) if received.bytes == 0 => Ok(Received::Closed),
            Ok(received) => Ok(Received::Message(FromCompositor::decode(&bytes[..received.bytes])?)),
            Err(Errno::AGAIN) => Ok(Received::Nothing),
            Err(Errno::CONNRESET) => Ok(Received::Closed),
            Err(e) => Err(e).context("reading from the receiver"),
        }
    }
}
