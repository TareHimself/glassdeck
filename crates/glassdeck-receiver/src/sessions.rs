//! Where the host's sessions come from. The receiver takes them one at a time.

use std::net::TcpListener;
use std::sync::{Arc, Condvar, Mutex, MutexGuard};

use anyhow::{Context, Result};
use glassdeck_proto::connection::{Connection, TcpConnection};

/// A session, and where it's from.
pub type Accepted = (Arc<dyn Connection>, String);

pub trait Listener: Send {
    /// Waits for the next session.
    fn accept(&self) -> Result<Accepted>;
}

impl Listener for TcpListener {
    fn accept(&self) -> Result<Accepted> {
        let (stream, from) = TcpListener::accept(self).context("accepting connection")?;
        Ok((Arc::new(TcpConnection::new(stream)?), from.to_string()))
    }
}

/// USB's one session. The host starting another ends it, even before the receiver has taken it.
#[cfg_attr(not(target_os = "linux"), allow(dead_code, reason = "only the keyboard uses it, but its tests run anywhere"))]
#[derive(Default)]
pub struct UsbSessions {
    state: Mutex<State>,
    started: Condvar,
}

#[derive(Default)]
enum State {
    #[default]
    None,
    Waiting(Arc<dyn Connection>),
    Taken(Arc<dyn Connection>),
}

#[cfg_attr(not(target_os = "linux"), allow(dead_code, reason = "only the keyboard uses it, but its tests run anywhere"))]
impl UsbSessions {
    /// Closes the session, if there is one. Returns whether there was.
    pub fn end(&self) -> bool {
        let state = std::mem::take(&mut *self.lock());
        match state {
            State::None => false,
            State::Waiting(session) | State::Taken(session) => {
                session.close();
                true
            }
        }
    }

    /// Hands over a new session. The old one has to have ended first, so its data can't reach this one.
    pub fn start(&self, session: Arc<dyn Connection>) {
        let mut state = self.lock();
        assert!(matches!(*state, State::None), "a session started before the last one ended");
        *state = State::Waiting(session);
        drop(state);
        self.started.notify_one();
    }

    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().expect("the USB sessions' lock was poisoned")
    }
}

impl Listener for Arc<UsbSessions> {
    fn accept(&self) -> Result<Accepted> {
        let mut state = self.lock();
        loop {
            if let State::Waiting(session) = &*state {
                let session = Arc::clone(session);
                *state = State::Taken(Arc::clone(&session));
                return Ok((session, "USB".into()));
            }
            state = self.started.wait(state).expect("the USB sessions' lock was poisoned");
        }
    }
}

#[cfg(test)]
mod tests {
    use std::io;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::mpsc;
    use std::thread;
    use std::time::Duration;

    use super::*;

    #[derive(Default)]
    struct Fake {
        closed: AtomicBool,
    }

    impl Connection for Fake {
        fn read(&self, _: &mut [u8]) -> io::Result<usize> {
            Ok(0)
        }
        fn wait_for_room(&self) -> io::Result<()> {
            Ok(())
        }
        fn send(&self, _: &[u8]) -> io::Result<()> {
            Ok(())
        }
        fn close(&self) {
            self.closed.store(true, Ordering::Release);
        }
    }

    fn fake() -> (Arc<Fake>, Arc<dyn Connection>) {
        let fake = Arc::new(Fake::default());
        (Arc::clone(&fake), fake)
    }

    fn is(taken: &Accepted, expected: &Arc<Fake>) -> bool {
        std::ptr::addr_eq(Arc::as_ptr(&taken.0), Arc::as_ptr(expected))
    }

    #[test]
    fn a_waiting_receiver_gets_a_session_once() {
        let sessions = Arc::new(UsbSessions::default());
        let (taken, take) = mpsc::channel();
        let accepting = Arc::clone(&sessions);
        thread::spawn(move || {
            loop {
                taken.send(accepting.accept().unwrap()).unwrap();
            }
        });
        let (first, session) = fake();
        sessions.start(session);
        assert!(is(&take.recv_timeout(Duration::from_secs(5)).unwrap(), &first));
        assert!(take.recv_timeout(Duration::from_millis(100)).is_err(), "it was handed over twice");

        assert!(sessions.end());
        assert!(first.closed.load(Ordering::Acquire));
        assert!(!sessions.end(), "it had already ended");
    }

    #[test]
    fn quick_reconnects_only_keep_the_newest() {
        let sessions = Arc::new(UsbSessions::default());
        let mut earlier = Vec::new();
        for _ in 0..3 {
            let (fake, session) = fake();
            sessions.end();
            sessions.start(session);
            earlier.push(fake);
        }
        let newest = earlier.pop().unwrap();
        assert!(is(&sessions.accept().unwrap(), &newest));
        assert!(!newest.closed.load(Ordering::Acquire));
        assert!(earlier.iter().all(|fake| fake.closed.load(Ordering::Acquire)));
    }

    #[test]
    fn a_disconnect_ends_a_session_nobody_has_taken() {
        let sessions = Arc::new(UsbSessions::default());
        let (unplugged, session) = fake();
        sessions.start(session);
        assert!(sessions.end());
        assert!(unplugged.closed.load(Ordering::Acquire));
        let (next, session) = fake();
        sessions.start(session);
        assert!(is(&sessions.accept().unwrap(), &next));
    }

    #[test]
    #[should_panic(expected = "before the last one ended")]
    fn a_session_cant_start_over_another() {
        let sessions = UsbSessions::default();
        sessions.start(fake().1);
        sessions.start(fake().1);
    }
}
