//! What the keyboard sends the host. Anything on the keyboard can add to it without waiting for the
//! host to read; one thread sends it.

use std::collections::VecDeque;
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::{io, thread};

use anyhow::{Result, bail};
use glassdeck_proto::connection::Connection;
use glassdeck_proto::{CanvasFrame, Message, ScriptKind, ScriptTarget};

/// The most that can wait. Past this the host has stopped reading, so the session is closed.
const MOST_WAITING: usize = 4 * 1024 * 1024;
/// A canvas frame is dropped instead once this much waits, so a slow link never closes the session.
const MOST_WAITING_FOR_A_FRAME: usize = 256 * 1024;

/// Whether a frame for the host went on its way. A dropped frame's changes never reach the host, so the
/// next frame has to carry every input.
#[must_use]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FrameSent {
    Queued,
    Dropped,
}

#[derive(Default)]
pub struct Upstream {
    outbox: Mutex<Outbox>,
    changed: Condvar,
}

/// One session's messages, encoded. A new session starts with none.
#[derive(Default)]
struct Outbox {
    session: Option<Arc<dyn Connection>>,
    /// These go first, as a wait makes the host's clock check less accurate.
    clock_replies: VecDeque<Vec<u8>>,
    others: VecDeque<Vec<u8>>,
    bytes: usize,
}

impl Outbox {
    fn is_for(&self, session: &Arc<dyn Connection>) -> bool {
        self.session.as_ref().is_some_and(|current| Arc::ptr_eq(current, session))
    }

    fn is_empty(&self) -> bool {
        self.clock_replies.is_empty() && self.others.is_empty()
    }

    fn take_next(&mut self) -> Option<Vec<u8>> {
        let message = self.clock_replies.pop_front().or_else(|| self.others.pop_front())?;
        self.bytes -= message.len();
        Some(message)
    }
}

impl Upstream {
    /// Starts the thread that sends.
    pub fn start() -> io::Result<Arc<Self>> {
        let upstream = Arc::new(Self::default());
        let sending = Arc::clone(&upstream);
        thread::Builder::new().name("send".into()).spawn(move || sending.send_forever())?;
        Ok(upstream)
    }

    pub fn connected(&self, session: Arc<dyn Connection>) {
        *self.lock() = Outbox { session: Some(session), ..Outbox::default() };
    }

    pub fn disconnected(&self) {
        *self.lock() = Outbox::default();
    }

    /// Queues an answer the host is waiting on; fails with no host connected.
    pub fn send(&self, message: &Message) -> Result<()> {
        let bytes = message.encode();
        let mut outbox = self.lock();
        let Some(session) = outbox.session.clone() else { bail!("no host is connected") };
        if outbox.bytes + bytes.len() > MOST_WAITING {
            *outbox = Outbox::default();
            drop(outbox);
            session.close();
            bail!("the host has stopped reading, so its session was closed");
        }
        outbox.bytes += bytes.len();
        match message {
            Message::ClockReply { .. } => outbox.clock_replies.push_back(bytes),
            _ => outbox.others.push_back(bytes),
        }
        drop(outbox);
        self.changed.notify_one();
        Ok(())
    }

    /// A keyboard script's `HostEvent`. With no host connected there's nobody to tell, so it's dropped,
    /// as glassdeckd drops events while the keyboard is away.
    pub fn script_message(&self, from: ScriptTarget, message: u16, payload: Vec<u8>) {
        if self.lock().session.is_none() {
            return;
        }
        let message = Message::ScriptMessage { to: from, kind: ScriptKind::HostEvent, message, payload };
        if let Err(e) = self.send(&message) {
            eprintln!("error: sending a script message to the host: {e:#}");
        }
    }

    /// A frame of the canvas the host draws. With no host connected, or the host behind, it's dropped.
    pub fn canvas_frame(&self, frame: CanvasFrame) -> FrameSent {
        let outbox = self.lock();
        if outbox.session.is_none() || outbox.bytes > MOST_WAITING_FOR_A_FRAME {
            return FrameSent::Dropped;
        }
        drop(outbox);
        match self.send(&Message::CanvasFrame(frame)) {
            Ok(()) => FrameSent::Queued,
            Err(e) => {
                eprintln!("error: sending a canvas frame to the host: {e:#}");
                FrameSent::Dropped
            }
        }
    }

    fn send_forever(&self) -> ! {
        loop {
            let session = self.wait_for_messages();
            if let Err(e) = self.send_next(&session) {
                self.give_up_on(&session, &e);
            }
        }
    }

    /// Waits for something to send, and returns the session to send it on.
    fn wait_for_messages(&self) -> Arc<dyn Connection> {
        let mut outbox = self.lock();
        loop {
            if let Some(session) = &outbox.session
                && !outbox.is_empty()
            {
                return Arc::clone(session);
            }
            outbox = self.changed.wait(outbox).expect("upstream poisoned");
        }
    }

    /// Picks the message only once there's room, so a clock reply that arrives meanwhile goes first.
    fn send_next(&self, session: &Arc<dyn Connection>) -> io::Result<()> {
        session.wait_for_room()?;
        let mut outbox = self.lock();
        let message = if outbox.is_for(session) { outbox.take_next() } else { None };
        drop(outbox);
        message.map_or(Ok(()), |bytes| session.send(&bytes))
    }

    fn give_up_on(&self, session: &Arc<dyn Connection>, e: &io::Error) {
        let mut outbox = self.lock();
        if outbox.is_for(session) {
            eprintln!("error: writing to the host: {e}");
            *outbox = Outbox::default();
        }
        drop(outbox);
        session.close();
    }

    fn lock(&self) -> MutexGuard<'_, Outbox> {
        self.outbox.lock().expect("upstream poisoned")
    }
}

#[cfg(test)]
mod tests {
    use std::sync::mpsc;
    use std::time::Duration;

    use super::*;

    const SOON: Duration = Duration::from_secs(5);

    /// A session that has no room until it's given some.
    struct Fake {
        room: Mutex<mpsc::Receiver<io::Result<()>>>,
        sent: mpsc::Sender<Vec<u8>>,
        closed: Mutex<bool>,
    }

    impl Connection for Fake {
        fn read(&self, _: &mut [u8]) -> io::Result<usize> {
            unreachable!("only sending is tested")
        }
        fn wait_for_room(&self) -> io::Result<()> {
            self.room.lock().unwrap().recv().unwrap_or_else(|_| Err(io::ErrorKind::NotConnected.into()))
        }
        fn send(&self, bytes: &[u8]) -> io::Result<()> {
            self.sent.send(bytes.to_vec()).unwrap();
            Ok(())
        }
        fn close(&self) {
            *self.closed.lock().unwrap() = true;
        }
    }

    struct Session {
        fake: Arc<Fake>,
        room: mpsc::Sender<io::Result<()>>,
        sent: mpsc::Receiver<Vec<u8>>,
    }

    impl Session {
        fn connect(upstream: &Upstream) -> Self {
            let ((room, has_room), (sent, sends)) = (mpsc::channel(), mpsc::channel());
            let fake = Arc::new(Fake { room: Mutex::new(has_room), sent, closed: Mutex::new(false) });
            upstream.connected(Arc::clone(&fake) as Arc<dyn Connection>);
            Self { fake, room, sent: sends }
        }

        fn next(&self) -> Message {
            self.room.send(Ok(())).unwrap();
            let bytes = self.sent.recv_timeout(SOON).expect("nothing was sent");
            Message::read_from(&mut &bytes[..]).unwrap().unwrap()
        }

        fn is_closed(&self) -> bool {
            *self.fake.closed.lock().unwrap()
        }
    }

    fn event(number: u16) -> Message {
        Message::ScriptMessage { to: ScriptTarget::Background, kind: ScriptKind::HostEvent, message: number, payload: vec![] }
    }

    fn big() -> Message {
        Message::ScriptMessage { to: ScriptTarget::Background, kind: ScriptKind::HostEvent, message: 0, payload: vec![0; 60_000] }
    }

    #[test]
    fn clock_replies_go_first_and_the_rest_stay_in_order() {
        let upstream = Upstream::start().unwrap();
        let session = Session::connect(&upstream);
        upstream.send(&event(1)).unwrap();
        upstream.send(&event(2)).unwrap();
        thread::sleep(Duration::from_millis(50));
        let reply = Message::ClockReply { probe_sent_us: 5, received_us: 6 };
        upstream.send(&reply).unwrap();
        assert_eq!(session.next(), reply, "it's picked only once there's room");
        assert_eq!(session.next(), event(1));
        assert_eq!(session.next(), event(2));
    }

    #[test]
    fn nothing_waits_for_a_host_thats_stopped_reading_and_a_full_queue_closes_it() {
        let upstream = Upstream::start().unwrap();
        let session = Session::connect(&upstream);
        let (done, finished) = mpsc::channel();
        let filling = Arc::clone(&upstream);
        thread::spawn(move || {
            let queued = (0..).take_while(|_| filling.send(&big()).is_ok()).count();
            done.send(queued).unwrap();
        });
        let queued = finished.recv_timeout(SOON).expect("a full queue made it wait");
        assert!((60..=70).contains(&queued), "{queued} messages of 60 KB fit in 4 MiB");
        assert!(session.is_closed());
        assert!(upstream.send(&event(1)).unwrap_err().to_string().contains("no host"));
    }

    #[test]
    fn canvas_frames_are_dropped_instead_of_closing_a_slow_session() {
        let upstream = Upstream::start().unwrap();
        let frame = || CanvasFrame { seconds: 1.0, delta: 0.5, index: 2, inputs: vec![] };
        assert_eq!(upstream.canvas_frame(frame()), FrameSent::Dropped, "no host is connected");
        let session = Session::connect(&upstream);
        assert_eq!(upstream.canvas_frame(frame()), FrameSent::Queued);
        while upstream.lock().bytes <= MOST_WAITING_FOR_A_FRAME {
            upstream.send(&big()).unwrap();
        }
        assert_eq!(upstream.canvas_frame(frame()), FrameSent::Dropped);
        assert!(!session.is_closed());
        assert_eq!(session.next(), Message::CanvasFrame(frame()));
    }

    #[test]
    fn a_new_session_never_gets_the_old_ones_messages() {
        let upstream = Upstream::start().unwrap();
        let old = Session::connect(&upstream);
        upstream.send(&event(1)).unwrap();
        upstream.send(&Message::ClockReply { probe_sent_us: 1, received_us: 2 }).unwrap();
        thread::sleep(Duration::from_millis(50));
        let new = Session::connect(&upstream);
        upstream.send(&event(7)).unwrap();
        old.room.send(Ok(())).unwrap();
        assert_eq!(new.next(), event(7));
        assert!(old.sent.recv_timeout(Duration::from_millis(100)).is_err());
        assert!(!new.is_closed());
    }

    #[test]
    fn an_old_sessions_failure_doesnt_end_the_new_one() {
        let upstream = Upstream::start().unwrap();
        let old = Session::connect(&upstream);
        upstream.send(&event(1)).unwrap();
        thread::sleep(Duration::from_millis(50));
        let new = Session::connect(&upstream);
        upstream.send(&event(7)).unwrap();
        old.room.send(Err(io::ErrorKind::BrokenPipe.into())).unwrap();
        assert_eq!(new.next(), event(7));
        assert!(old.is_closed() && !new.is_closed());
    }

    #[test]
    fn a_failed_send_closes_its_session_and_stops_queueing() {
        let upstream = Upstream::start().unwrap();
        let session = Session::connect(&upstream);
        upstream.send(&event(1)).unwrap();
        session.room.send(Err(io::ErrorKind::BrokenPipe.into())).unwrap();
        let until = std::time::Instant::now() + SOON;
        while !session.is_closed() {
            assert!(std::time::Instant::now() < until, "its session stayed open");
            thread::sleep(Duration::from_millis(5));
        }
        assert!(upstream.send(&event(2)).is_err());
        upstream.script_message(ScriptTarget::Background, 1, vec![]);
    }

    #[test]
    fn with_no_host_an_answer_fails_and_a_script_event_is_dropped() {
        let upstream = Upstream::start().unwrap();
        assert!(upstream.send(&event(1)).is_err());
        upstream.script_message(ScriptTarget::Background, 1, vec![]);
        let session = Session::connect(&upstream);
        upstream.disconnected();
        assert!(upstream.send(&event(1)).is_err());
        assert!(session.sent.recv_timeout(Duration::from_millis(50)).is_err());
    }
}
