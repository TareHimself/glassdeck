//! The USB function's I/O: writes the descriptors to the FunctionFS mount, answers ep0's events, and
//! starts and ends the PC's sessions on the two endpoints.

use std::fs::{File, OpenOptions};
use std::io::{self, Read, Write};
use std::os::unix::fs::OpenOptionsExt;
use std::path::Path;
use std::sync::Arc;
use std::thread;
use std::time::Duration;

use anyhow::{Context, Result, bail};
use glassdeck_proto::connection::Connection;
use glassdeck_proto::usb::{IN_FLIGHT, ReceivePipe, SendPipe, TRANSFER, UsbConnection};
use rustix::io::Errno;

use super::aio::Transfers;
use crate::sessions::UsbSessions;
use crate::usb_link::{EVENT_LEN, Effect, Event, decode_event, descriptors, effects, strings};

/// FunctionFS answers a deliberate stall with EL2HLT.
const STALLED: Errno = Errno::L2HLT;
/// Another event arrived before a request was answered. The event is read next.
const REQUEST_CANCELLED: Errno = Errno::IDRM;

/// Sets the function up and starts its thread. `function` is the FunctionFS mount; the launcher binds
/// the USB controller once ep1 appears, which happens when the descriptors are accepted.
pub fn start_usb_link(function: &Path) -> Result<Arc<UsbSessions>> {
    let ep0_path = function.join("ep0");
    let mut ep0 = OpenOptions::new().read(true).write(true).open(&ep0_path).with_context(|| format!("opening {}", ep0_path.display()))?;
    write_whole(&mut ep0, &descriptors(), "the USB descriptors")?;
    write_whole(&mut ep0, &strings(), "the USB strings")?;
    let endpoints = Endpoints {
        from_pc: open_endpoint(&function.join("ep1"), OpenOptions::new().read(true))?,
        to_pc: open_endpoint(&function.join("ep2"), OpenOptions::new().write(true))?,
    };
    let sessions = Arc::<UsbSessions>::default();
    println!("USB link: ready at {}", function.display());

    let starting = Arc::clone(&sessions);
    thread::Builder::new().name("usb-ep0".into()).spawn(move || {
        if let Err(e) = control(ep0, &endpoints, &starting) {
            eprintln!("error: the USB link's control endpoint: {e:#}");
        }
    })?;
    Ok(sessions)
}

/// FunctionFS takes each blob in one write.
fn write_whole(ep0: &mut File, blob: &[u8], what: &str) -> Result<()> {
    let written = ep0.write(blob).with_context(|| format!("writing {what}"))?;
    if written != blob.len() {
        bail!("FunctionFS took {written} of the {} bytes of {what}", blob.len());
    }
    Ok(())
}

struct Endpoints {
    from_pc: Arc<File>,
    to_pc: Arc<File>,
}

/// Non-blocking, so starting a transfer while USB is off fails instead of waiting for it.
fn open_endpoint(path: &Path, options: &mut OpenOptions) -> Result<Arc<File>> {
    let file = options.custom_flags(libc::O_NONBLOCK).open(path).with_context(|| format!("opening {}", path.display()))?;
    Ok(Arc::new(file))
}

impl Endpoints {
    fn start_session(&self) -> Result<Arc<dyn Connection>> {
        let to_pc = Transfers::new(Arc::clone(&self.to_pc), IN_FLIGHT).context("setting up sends to the PC")?;
        let from_pc = Transfers::new(Arc::clone(&self.from_pc), IN_FLIGHT).context("setting up reads from the PC")?;
        let session = UsbConnection::start(Box::new(ToPc(to_pc)), Box::new(FromPc(from_pc))).context("starting to read from the PC")?;
        Ok(Arc::new(session))
    }
}

struct ToPc(Transfers);

impl SendPipe for ToPc {
    fn submit(&mut self, bytes: &[u8]) -> io::Result<()> {
        self.0.write(bytes.to_vec())
    }

    fn pending(&self) -> usize {
        self.0.pending()
    }

    fn wait(&mut self, timeout: Duration) -> Option<io::Result<()>> {
        self.0.wait(timeout).map(|done| match done? {
            (buffer, sent) if sent == buffer.len() => Ok(()),
            (buffer, sent) => Err(io::Error::other(format!("only {sent} of a transfer's {} bytes were sent", buffer.len()))),
        })
    }

    fn cancel(&mut self) {
        self.0.cancel();
    }
}

struct FromPc(Transfers);

impl ReceivePipe for FromPc {
    fn submit(&mut self) -> io::Result<()> {
        self.0.read_into(vec![0; TRANSFER])
    }

    fn wait(&mut self, timeout: Duration) -> Option<io::Result<Vec<u8>>> {
        self.0.wait(timeout).map(|done| {
            let (mut buffer, arrived) = done?;
            buffer.truncate(arrived);
            Ok(buffer)
        })
    }

    fn cancel(&mut self) {
        self.0.cancel();
    }
}

fn control(mut ep0: File, endpoints: &Endpoints, sessions: &UsbSessions) -> Result<()> {
    let mut buffer = [0u8; EVENT_LEN * 4];
    loop {
        let read = match ep0.read(&mut buffer) {
            Ok(read) => read,
            Err(e) if e.kind() == io::ErrorKind::Interrupted || Errno::from_io_error(&e) == Some(REQUEST_CANCELLED) => continue,
            Err(e) => return Err(e).context("reading ep0"),
        };
        if read % EVENT_LEN != 0 {
            bail!("ep0 gave {read} bytes, not whole events");
        }
        for chunk in buffer[..read].chunks_exact(EVENT_LEN) {
            let event = decode_event(chunk.try_into().expect("chunks_exact"))?;
            // The PC gives up on a request it doesn't get an answer to, and tries again.
            if let Err(e) = handle(&event, &ep0, endpoints, sessions) {
                eprintln!("error: answering {event:?} over USB: {e:#}");
                sessions.end();
            }
        }
    }
}

fn handle(event: &Event, ep0: &File, endpoints: &Endpoints, sessions: &UsbSessions) -> Result<()> {
    for &effect in effects(event) {
        match effect {
            Effect::EndSession => {
                if sessions.end() {
                    println!("USB link: session ended");
                }
            }
            Effect::StartSession => match endpoints.start_session() {
                Ok(session) => {
                    sessions.start(session);
                    println!("USB link: session started");
                }
                Err(e) => {
                    stall(event, ep0)?;
                    return Err(e);
                }
            },
            Effect::Ack => {
                rustix::io::read(ep0, &mut [0u8; 0][..]).context("acknowledging a request on ep0")?;
            }
            Effect::Stall => {
                stall(event, ep0)?;
                println!("USB link: refused request {event:?}");
            }
        }
    }
    Ok(())
}

fn stall(event: &Event, ep0: &File) -> Result<()> {
    let Event::Setup(setup) = event else { bail!("only a request can be stalled") };
    let stalled = if setup.device_to_host() { rustix::io::read(ep0, &mut [0u8; 0][..]) } else { rustix::io::write(ep0, &[]) };
    match stalled {
        Err(e) if e == STALLED => Ok(()),
        Ok(_) => Ok(()),
        Err(e) => Err(e).context("stalling a request on ep0"),
    }
}
