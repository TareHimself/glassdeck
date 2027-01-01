use std::fmt;
use std::net::{SocketAddr, TcpStream};
use std::sync::Arc;
use std::sync::mpsc::{self, Receiver, RecvTimeoutError};
use std::thread;
use std::time::Duration;

use anyhow::{Context, Result, anyhow, bail};
use glassdeck_proto::connection::{Connection, Reading, TcpConnection};
use glassdeck_proto::{LinkVersion, Message, ProtoError, VERSION, unix_micros};

mod simulated;

use crate::clock::{ClockSample, best_sample};
pub use simulated::Throttled;

const CLOCK_PROBES: usize = 8;
const CONNECT_TIMEOUT: Duration = Duration::from_secs(2);
const REPLY_TIMEOUT: Duration = Duration::from_secs(2);

/// The receiver speaks another Link, so nothing it sends can be read. `None` for a Link from before
/// receivers said which one they speak.
#[derive(Debug)]
pub struct IncompatibleReceiver {
    pub version: Option<LinkVersion>,
}

impl fmt::Display for IncompatibleReceiver {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.version {
            Some(version) => write!(f, "the receiver uses Link {version}, but this sender uses {VERSION}"),
            None => write!(f, "the receiver uses an older Link, but this sender uses {VERSION}"),
        }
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
    /// nothing more can be read, by when the session is closed, with the error if it broke. If this fails, `on_message` hears nothing.
    pub fn open(
        connection: Arc<dyn Connection>,
        on_message: impl Fn(Message) + Send + Sync + 'static,
        on_end: impl FnOnce(Result<()>) + Send + 'static,
    ) -> Result<Self> {
        let (replies, clock_replies) = mpsc::channel();
        let (read_first, first) = mpsc::channel();
        let (accept, accepted) = mpsc::channel();
        let on_message = Arc::new(on_message);
        let link = Self { connection: Arc::clone(&connection), clock_replies };
        let hears = Arc::clone(&on_message);
        thread::Builder::new().name("link-read".into()).spawn(move || {
            let _ = read_first.send(first_message(&*connection));
            let read = if accepted.recv().is_ok() { read_loop(&*connection, &replies, &*hears) } else { Ok(()) };
            connection.close();
            on_end(read);
        })?;
        let first = match first.recv_timeout(REPLY_TIMEOUT) {
            Ok(first) => first?,
            Err(_) => return Err(anyhow!("the receiver didn't send its list of packages within {REPLY_TIMEOUT:?}")),
        };
        on_message(first);
        accept.send(()).context("the Link's reader has stopped")?;
        Ok(link)
    }

    /// Whether the receiver still answers within `timeout`, as USB doesn't say when it stops. Only
    /// between streams: the receiver refuses a probe during one.
    pub fn check(&self, timeout: Duration) -> Result<()> {
        self.probe(timeout).map(|_| ())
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
            samples.push(self.probe(REPLY_TIMEOUT)?);
        }
        Ok(best_sample(&samples).expect("at least one probe"))
    }

    /// Sends one clock probe and waits for its reply. After a failure the session has to be closed, so
    /// a late reply is never taken for another probe's.
    fn probe(&self, timeout: Duration) -> Result<ClockSample> {
        let sent_us = unix_micros();
        self.send(&Message::ClockProbe { sent_us })?;
        let reply = self.clock_replies.recv_timeout(timeout);
        let returned_us = unix_micros();
        match reply {
            Ok(Message::ClockReply { probe_sent_us, received_us }) if probe_sent_us == sent_us => {
                Ok(ClockSample { sent_us, received_us, returned_us })
            }
            Ok(other) => bail!("expected the reply to probe {sent_us}, got {other:?}"),
            Err(RecvTimeoutError::Timeout) => bail!("the receiver didn't answer within {timeout:?}"),
            Err(RecvTimeoutError::Disconnected) => bail!("the receiver closed the connection instead of answering"),
        }
    }
}

/// The reader thread shares the session, so dropping the Link has to close it; otherwise the receiver
/// would keep serving a session nobody sends on.
impl Drop for Link {
    fn drop(&mut self) {
        self.connection.close();
    }
}

/// As soon as it accepts, the receiver says which Link it speaks, then what it holds; this is the latter.
fn first_message(connection: &dyn Connection) -> Result<Message> {
    match Message::read_from(&mut Reading(connection)) {
        Ok(Some(Message::Hello { version })) if version.wire == VERSION.wire => {}
        Ok(Some(Message::Hello { version })) => return Err(IncompatibleReceiver { version: Some(version) }.into()),
        Ok(Some(other)) => bail!("the receiver sent {other:?} first instead of its Link version"),
        Ok(None) => bail!("the receiver closed the connection before it sent its Link version"),
        Err(ProtoError::NotThisLink(_)) => return Err(IncompatibleReceiver { version: None }.into()),
        Err(e) => return Err(anyhow::Error::new(e).context("reading the receiver's Link version")),
    }
    match Message::read_from(&mut Reading(connection)) {
        Ok(Some(message)) => Ok(message),
        Ok(None) => bail!("the receiver closed the connection before it sent its list of packages"),
        Err(e) => Err(anyhow::Error::new(e).context("reading the receiver's list of packages")),
    }
}

/// Ends when the session does, or with a message the receiver shouldn't send.
fn read_loop(connection: &dyn Connection, clock_replies: &mpsc::Sender<Message>, on_message: &impl Fn(Message)) -> Result<()> {
    loop {
        match Message::read_from(&mut Reading(connection)) {
            Ok(Some(reply @ Message::ClockReply { .. })) => {
                if clock_replies.send(reply).is_err() {
                    return Ok(());
                }
            }
            Ok(Some(message)) => on_message(message),
            Ok(None) => return Ok(()),
            Err(e) => return Err(anyhow::Error::new(e).context("reading from the receiver")),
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

    /// A receiver that accepts once and sends `first`.
    fn receiver_sending(first: Vec<u8>) -> SocketAddr {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let at = listener.local_addr().unwrap();
        thread::spawn(move || {
            let (mut socket, _) = listener.accept().unwrap();
            socket.write_all(&first).unwrap();
            thread::sleep(Duration::from_millis(200));
        });
        at
    }

    /// What a receiver speaking `version` says first: which Link, then what it holds.
    fn greeting(version: LinkVersion) -> Vec<u8> {
        [Message::Hello { version }.encode(), Message::Inventory { packages: Vec::new() }.encode()].concat()
    }

    fn receiver_speaking(version: LinkVersion) -> SocketAddr {
        receiver_sending(greeting(version))
    }

    fn open(to: SocketAddr, on_message: impl Fn(Message) + Send + Sync + 'static) -> Result<Link> {
        Link::open(connect_tcp(to)?, on_message, |_| {})
    }

    #[test]
    fn a_receiver_that_says_nothing_is_given_up_on() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let (ended, end) = mpsc::channel();
        let connection = connect_tcp(listener.local_addr().unwrap()).unwrap();
        let error = Link::open(connection, |_| {}, move |_| ended.send(()).unwrap()).err().expect("given up on");
        assert!(error.to_string().contains("didn't send its list of packages"), "{error}");
        end.recv_timeout(Duration::from_secs(5)).expect("its reader should stop too");
    }

    /// Says what it holds, then lets `then` use the socket.
    fn receiver_that(then: impl FnOnce(TcpStream) + Send + 'static) -> Arc<dyn Connection> {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let connection = connect_tcp(listener.local_addr().unwrap()).unwrap();
        thread::spawn(move || {
            let (mut socket, _) = listener.accept().unwrap();
            socket.write_all(&greeting(VERSION)).unwrap();
            then(socket);
        });
        connection
    }

    #[test]
    fn a_receiver_is_checked_with_one_answered_probe() {
        let connection = receiver_that(|mut socket| {
            while let Ok(Some(Message::ClockProbe { sent_us })) = Message::read_from(&mut socket) {
                socket.write_all(&Message::ClockReply { probe_sent_us: sent_us, received_us: 1 }.encode()).unwrap();
            }
        });
        let link = Link::open(connection, |_| {}, |_| {}).unwrap();
        for _ in 0..3 {
            link.check(Duration::from_secs(5)).unwrap();
        }
        link.sync_clock().expect("no reply was left over");
    }

    #[test]
    fn a_receiver_that_reads_but_never_answers_fails_its_check() {
        let connection = receiver_that(|mut socket| while let Ok(Some(_)) = Message::read_from(&mut socket) {});
        let link = Link::open(connection, |_| {}, |_| {}).unwrap();
        let error = link.check(Duration::from_millis(100)).unwrap_err();
        assert!(error.to_string().contains("didn't answer"), "{error}");
    }

    #[test]
    fn a_bad_message_closes_the_session_even_while_a_send_is_stuck() {
        let (stuck, is_stuck) = mpsc::channel::<()>();
        let connection = receiver_that(move |mut socket| {
            is_stuck.recv().unwrap();
            let mut unknown = Message::StreamEnd { stream_id: 1 }.encode();
            unknown[1] = 0xFF;
            socket.write_all(&unknown).unwrap();
            thread::sleep(Duration::from_secs(20));
        });
        let (ended, end) = mpsc::channel();
        let link = Link::open(Arc::clone(&connection), |_| {}, move |read| ended.send(read).unwrap()).unwrap();
        let (failed, failure) = mpsc::channel();
        thread::spawn(move || {
            let piece = vec![0; 1_000_000];
            while connection.send(&piece).is_ok() {}
            failed.send(()).unwrap();
        });
        thread::sleep(Duration::from_millis(300));
        assert!(failure.try_recv().is_err(), "it should be waiting for the receiver to read");
        stuck.send(()).unwrap();
        failure.recv_timeout(Duration::from_secs(5)).expect("the send stayed stuck");
        let error = end.recv_timeout(Duration::from_secs(5)).unwrap().unwrap_err();
        assert!(error.to_string().contains("reading from the receiver"), "{error:#}");
        drop(link);
    }

    /// A session whose first message only arrives once it's being closed.
    struct TooLate {
        inner: Arc<dyn Connection>,
        closing: std::sync::atomic::AtomicBool,
    }

    impl Connection for TooLate {
        fn read(&self, buffer: &mut [u8]) -> std::io::Result<usize> {
            while !self.closing.load(std::sync::atomic::Ordering::Acquire) {
                thread::sleep(Duration::from_millis(5));
            }
            self.inner.read(buffer)
        }
        fn wait_for_room(&self) -> std::io::Result<()> {
            Ok(())
        }
        fn send(&self, _: &[u8]) -> std::io::Result<()> {
            Ok(())
        }
        fn close(&self) {
            self.closing.store(true, std::sync::atomic::Ordering::Release);
        }
    }

    #[test]
    fn a_first_message_that_comes_too_late_isnt_heard() {
        let inner = receiver_that(|_socket| thread::sleep(Duration::from_secs(5)));
        let late = Arc::new(TooLate { inner, closing: false.into() });
        let ((heard, hears), (ended, end)) = (mpsc::channel(), mpsc::channel());
        let opened = Link::open(late, move |m| heard.send(m).unwrap(), move |_| ended.send(()).unwrap());
        assert!(opened.is_err());
        end.recv_timeout(Duration::from_secs(5)).expect("its reader should stop");
        assert!(hears.try_recv().is_err(), "a Link that failed to open was told what the receiver holds");
    }

    #[test]
    fn the_owner_hears_when_the_session_ends_without_sending_anything() {
        let (ended, end) = mpsc::channel();
        let connection = connect_tcp(receiver_speaking(VERSION)).unwrap();
        let _link = Link::open(connection, |_| {}, move |_| ended.send(()).unwrap()).unwrap();
        end.recv_timeout(Duration::from_secs(5)).expect("the receiver closed its end");
    }

    #[test]
    fn a_receiver_on_another_wire_is_named_as_incompatible_even_on_the_same_release() {
        let other = LinkVersion { wire: VERSION.wire ^ 1, ..VERSION };
        let error = open(receiver_speaking(other), |_| {}).err().expect("refused");
        let incompatible = error.downcast_ref::<IncompatibleReceiver>().expect("an IncompatibleReceiver");
        assert_eq!(incompatible.version, Some(other));
    }

    #[test]
    fn a_receiver_from_before_hello_is_incompatible_with_no_version() {
        let mut older = Message::Inventory { packages: Vec::new() }.encode();
        older[0] = 18;
        let error = open(receiver_sending(older), |_| {}).err().expect("refused");
        let incompatible = error.downcast_ref::<IncompatibleReceiver>().expect("an IncompatibleReceiver");
        assert_eq!(incompatible.version, None);
    }

    #[test]
    fn a_receiver_on_the_same_wire_is_compatible_whatever_its_release() {
        let (seen, saw) = mpsc::channel();
        let released = LinkVersion { release: [9, 9, 9], ..VERSION };
        let link = open(receiver_speaking(released), move |m| seen.send(m).unwrap()).unwrap();
        assert!(matches!(saw.recv().unwrap(), Message::Inventory { .. }));
        drop(link);
    }

    #[test]
    fn a_matching_receiver_hands_over_what_it_holds() {
        let (seen, saw) = mpsc::channel();
        let link = open(receiver_speaking(VERSION), move |m| seen.send(m).unwrap()).unwrap();
        assert!(matches!(saw.recv().unwrap(), Message::Inventory { .. }));
        drop(link);
    }
}
