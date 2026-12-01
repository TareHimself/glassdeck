use std::fmt;
use std::net::{SocketAddr, TcpStream};
use std::sync::Arc;
use std::sync::mpsc::{self, Receiver, RecvTimeoutError};
use std::thread;
use std::time::Duration;

use anyhow::{Context, Result, anyhow, bail};
use glassdeck_proto::connection::{Connection, Reading, TcpConnection};
use glassdeck_proto::{Message, ProtoError, VERSION, unix_micros};

mod simulated;

use crate::clock::{ClockSample, best_sample};
pub use simulated::Throttled;

const CLOCK_PROBES: usize = 8;
const CONNECT_TIMEOUT: Duration = Duration::from_secs(2);
const REPLY_TIMEOUT: Duration = Duration::from_secs(2);

/// The receiver speaks another version of the protocol, so nothing it sends can be read.
#[derive(Debug)]
pub struct IncompatibleReceiver {
    pub version: u8,
}

impl fmt::Display for IncompatibleReceiver {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "the receiver speaks protocol version {}, and this sender speaks {VERSION}", self.version)
    }
}

impl std::error::Error for IncompatibleReceiver {}

pub fn connect_tcp(to: SocketAddr) -> Result<Arc<dyn Connection>> {
    let stream = TcpStream::connect_timeout(&to, CONNECT_TIMEOUT).with_context(|| format!("connecting to receiver at {to}"))?;
    Ok(Arc::new(TcpConnection::new(stream)?))
}

/// The sender's end of the Link: the protocol over one session. A reader thread takes everything the
/// receiver sends: clock replies come back to `sync_clock`, and anything else goes to the `on_message`
/// given to `open`.
pub struct Link {
    connection: Arc<dyn Connection>,
    clock_replies: Receiver<Message>,
}

impl Link {
    /// Waits for the receiver to say what it holds, which `on_message` hears first. `on_end` hears when
    /// nothing more can be read.
    pub fn open(
        connection: Arc<dyn Connection>,
        on_message: impl Fn(Message) + Send + 'static,
        on_end: impl FnOnce() + Send + 'static,
    ) -> Result<Self> {
        let (replies, clock_replies) = mpsc::channel();
        let (opened, opening) = mpsc::channel();
        let link = Self { connection: Arc::clone(&connection), clock_replies };
        thread::Builder::new().name("link-read".into()).spawn(move || {
            let first = first_message(&*connection).map(&on_message);
            let ok = first.is_ok();
            let _ = opened.send(first);
            if ok {
                read_loop(&*connection, &replies, &on_message);
            }
            on_end();
        })?;
        match opening.recv_timeout(REPLY_TIMEOUT) {
            Ok(first) => first.map(|()| link),
            Err(_) => Err(anyhow!("the receiver didn't say what it holds within {REPLY_TIMEOUT:?}")),
        }
    }

    /// Waits until the session can take more, so whatever is most urgent by then can go next.
    pub fn wait_for_room(&self) -> Result<()> {
        self.connection.wait_for_room().context("waiting to send to the receiver")
    }

    pub fn send(&self, message: &Message) -> Result<()> {
        self.connection.send(&message.encode()).context("sending to receiver")
    }

    /// Probes the receiver's clock before a live stream; the result goes in `Mode::Live`.
    pub fn sync_clock(&self) -> Result<ClockSample> {
        let mut samples = Vec::with_capacity(CLOCK_PROBES);
        for _ in 0..CLOCK_PROBES {
            let sent_us = unix_micros();
            self.connection.send(&Message::ClockProbe { sent_us }.encode()).context("sending a clock probe")?;
            let reply = self.clock_replies.recv_timeout(REPLY_TIMEOUT);
            let returned_us = unix_micros();
            match reply {
                Ok(Message::ClockReply { probe_sent_us, received_us }) if probe_sent_us == sent_us => {
                    samples.push(ClockSample { sent_us, received_us, returned_us });
                }
                Ok(other) => bail!("expected the reply to probe {sent_us}, got {other:?}"),
                Err(RecvTimeoutError::Timeout) => bail!("no clock reply within {REPLY_TIMEOUT:?}"),
                Err(RecvTimeoutError::Disconnected) => bail!("receiver closed the connection during clock sync"),
            }
        }
        Ok(best_sample(&samples).expect("at least one probe"))
    }
}

/// The reader thread shares the session, so dropping the Link has to close it; otherwise the receiver
/// would keep serving a session nobody sends on.
impl Drop for Link {
    fn drop(&mut self) {
        self.connection.close();
    }
}

/// The receiver says what it holds as soon as it accepts, so its first message also shows which
/// version of the protocol it speaks.
fn first_message(connection: &dyn Connection) -> Result<Message> {
    match Message::read_from(&mut Reading(connection)) {
        Ok(Some(message)) => Ok(message),
        Ok(None) => bail!("the receiver closed the connection before saying what it holds"),
        Err(ProtoError::UnsupportedVersion(version)) => Err(IncompatibleReceiver { version }.into()),
        Err(e) => Err(anyhow::Error::new(e).context("reading what the receiver holds")),
    }
}

/// Ends when the session does, or with a message the receiver shouldn't send.
fn read_loop(connection: &dyn Connection, clock_replies: &mpsc::Sender<Message>, on_message: &impl Fn(Message)) {
    loop {
        match Message::read_from(&mut Reading(connection)) {
            Ok(Some(reply @ Message::ClockReply { .. })) => {
                if clock_replies.send(reply).is_err() {
                    return;
                }
            }
            Ok(Some(message)) => on_message(message),
            Ok(None) => return,
            Err(e) => {
                eprintln!("Link: reading from the receiver failed ({e}); closing the connection");
                return;
            }
        }
    }
}

pub fn new_stream_id() -> u32 {
    unix_micros() as u32
}

#[cfg(test)]
mod tests {
    use std::io::Write;
    use std::net::TcpListener;

    use super::*;

    /// A receiver that accepts once and says what it holds, in the protocol `version`.
    fn receiver_speaking(version: u8) -> SocketAddr {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let at = listener.local_addr().unwrap();
        thread::spawn(move || {
            let (mut socket, _) = listener.accept().unwrap();
            let mut inventory = Message::Inventory { packages: Vec::new() }.encode();
            inventory[0] = version;
            socket.write_all(&inventory).unwrap();
            thread::sleep(Duration::from_millis(200));
        });
        at
    }

    fn open(to: SocketAddr, on_message: impl Fn(Message) + Send + 'static) -> Result<Link> {
        Link::open(connect_tcp(to)?, on_message, || {})
    }

    #[test]
    fn a_receiver_that_says_nothing_is_given_up_on() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let (ended, end) = mpsc::channel();
        let connection = connect_tcp(listener.local_addr().unwrap()).unwrap();
        let error = Link::open(connection, |_| {}, move || ended.send(()).unwrap()).err().expect("given up on");
        assert!(error.to_string().contains("didn't say what it holds"), "{error}");
        end.recv_timeout(Duration::from_secs(5)).expect("its reader should stop too");
    }

    #[test]
    fn the_owner_hears_when_the_session_ends_without_sending_anything() {
        let (ended, end) = mpsc::channel();
        let connection = connect_tcp(receiver_speaking(VERSION)).unwrap();
        let _link = Link::open(connection, |_| {}, move || ended.send(()).unwrap()).unwrap();
        end.recv_timeout(Duration::from_secs(5)).expect("the receiver closed its end");
    }

    #[test]
    fn an_older_receiver_is_named_as_incompatible() {
        let error = open(receiver_speaking(VERSION - 1), |_| {}).err().expect("refused");
        let incompatible = error.downcast_ref::<IncompatibleReceiver>().expect("an IncompatibleReceiver");
        assert_eq!(incompatible.version, VERSION - 1);
    }

    #[test]
    fn a_matching_receiver_hands_over_what_it_holds() {
        let (seen, saw) = mpsc::channel();
        let link = open(receiver_speaking(VERSION), move |m| seen.send(m).unwrap()).unwrap();
        assert!(matches!(saw.recv().unwrap(), Message::Inventory { .. }));
        drop(link);
    }
}
