//! What carries the Link between the host and the keyboard: one session's bytes, in order.

use std::io::{self, Read, Write};
use std::net::{Shutdown, TcpStream};
use std::sync::atomic::{AtomicBool, Ordering};

/// One session. Its reader, its sender and whoever closes it can be different threads.
pub trait Connection: Send + Sync {
    /// 0 once the session has ended.
    fn read(&self, buffer: &mut [u8]) -> io::Result<usize>;

    /// Waits until it can take more. Pick what to send after this, so nothing more urgent has to wait
    /// behind it.
    fn wait_for_room(&self) -> io::Result<()>;

    /// Takes all of `bytes`, which may still be on their way when it returns.
    fn send(&self, bytes: &[u8]) -> io::Result<()>;

    /// Ends the session. Anything waiting in the other calls returns, and nothing is still being
    /// transferred once this does.
    fn close(&self);
}

pub(crate) fn ended() -> io::Error {
    io::Error::new(io::ErrorKind::NotConnected, "the session has ended")
}

/// Reads a session's messages with `Message::read_from`.
pub struct Reading<'a>(pub &'a dyn Connection);

impl Read for Reading<'_> {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        self.0.read(buffer)
    }
}

pub struct TcpConnection {
    stream: TcpStream,
    closed: AtomicBool,
}

impl TcpConnection {
    pub fn new(stream: TcpStream) -> io::Result<Self> {
        stream.set_nodelay(true)?;
        Ok(Self { stream, closed: AtomicBool::new(false) })
    }

    fn check_open(&self) -> io::Result<()> {
        if self.closed.load(Ordering::Acquire) { Err(ended()) } else { Ok(()) }
    }
}

impl Connection for TcpConnection {
    fn read(&self, buffer: &mut [u8]) -> io::Result<usize> {
        match (&self.stream).read(buffer) {
            // Windows reports our own shutdown as an error.
            Err(_) if self.check_open().is_err() => Ok(0),
            read => read,
        }
    }

    /// The socket makes `send` wait instead.
    fn wait_for_room(&self) -> io::Result<()> {
        self.check_open()
    }

    fn send(&self, bytes: &[u8]) -> io::Result<()> {
        self.check_open()?;
        (&self.stream).write_all(bytes)
    }

    fn close(&self) {
        if !self.closed.swap(true, Ordering::AcqRel) {
            // It fails if the other side has already gone, which ends the session too.
            let _ = self.stream.shutdown(Shutdown::Both);
            #[cfg(windows)]
            wake_waiting_calls(&self.stream);
        }
    }
}

/// Windows doesn't wake a waiting read or write on shutdown until the other side answers. Calls that
/// start after the shutdown fail by themselves.
#[cfg(windows)]
fn wake_waiting_calls(stream: &TcpStream) {
    use std::ffi::c_void;
    use std::os::windows::io::AsRawSocket;

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn CancelIoEx(file: *mut c_void, overlapped: *mut c_void) -> i32;
    }
    // SAFETY: the socket stays open while it's borrowed. It fails if nothing is waiting, which is fine.
    unsafe { CancelIoEx(stream.as_raw_socket() as *mut c_void, std::ptr::null_mut()) };
}

impl Drop for TcpConnection {
    fn drop(&mut self) {
        self.close();
    }
}

/// What every `Connection` has to do. Each one's tests run these on both ends of a session.
#[cfg(test)]
pub(crate) mod checks {
    use std::sync::Arc;
    use std::sync::mpsc;
    use std::thread;
    use std::time::Duration;

    use super::*;

    pub type Pair = (Arc<dyn Connection>, Arc<dyn Connection>);

    const SOON: Duration = Duration::from_secs(5);

    fn pattern(len: usize, seed: usize) -> Vec<u8> {
        (0..len).map(|at| (at * 31 + at / 251 + seed * 7) as u8).collect()
    }

    /// Runs `work` on its own thread, and fails the test if it isn't done soon.
    pub fn in_time<T: Send + 'static>(what: &str, work: impl FnOnce() -> T + Send + 'static) -> T {
        let (done, finished) = mpsc::channel();
        thread::spawn(move || done.send(work()));
        finished.recv_timeout(SOON).unwrap_or_else(|_| panic!("{what} got stuck"))
    }

    fn read_exactly(from: &Arc<dyn Connection>, len: usize) -> Vec<u8> {
        let from = Arc::clone(from);
        in_time(&format!("reading {len} bytes"), move || {
            let mut bytes = vec![0; len];
            Reading(&*from).read_exact(&mut bytes).unwrap();
            bytes
        })
    }

    /// Each one has to arrive by itself, without anything sent after it.
    pub fn every_size_arrives_by_itself((a, b): Pair) {
        const KIB_64: usize = 64 * 1024;
        for len in [1, 63, 64, 65, 128, 511, 512, 513, 576, 1024, KIB_64 - 512, KIB_64 - 64, KIB_64 - 1, KIB_64, KIB_64 + 1, KIB_64 + 512, 2 * KIB_64, 1_000_000] {
            for (seed, (from, to)) in [(&a, &b), (&b, &a)].into_iter().enumerate() {
                let (sender, sent) = (Arc::clone(from), pattern(len, seed));
                let expected = sent.clone();
                let sending = thread::spawn(move || sender.send(&sent));
                assert!(read_exactly(to, len) == expected, "{len} bytes arrived changed");
                sending.join().unwrap().unwrap();
            }
        }
    }

    pub fn both_ways_at_once_stay_in_order((a, b): Pair) {
        let sizes = [3, 70_000, 512, 1, 200_000, 64 * 1024, 4096, 999];
        let mut senders = Vec::new();
        for (seed, from) in [&a, &b].into_iter().enumerate() {
            let from = Arc::clone(from);
            senders.push(thread::spawn(move || {
                for (at, len) in sizes.into_iter().cycle().take(40).enumerate() {
                    from.wait_for_room().unwrap();
                    from.send(&pattern(len, seed * 100 + at)).unwrap();
                }
            }));
        }
        let readers = [(0, b), (1, a)].map(|(seed, to)| {
            thread::spawn(move || {
                for (at, len) in sizes.into_iter().cycle().take(40).enumerate() {
                    let mut bytes = vec![0; len];
                    Reading(&*to).read_exact(&mut bytes).unwrap();
                    assert!(bytes == pattern(len, seed * 100 + at), "message {at} arrived changed or out of order");
                }
            })
        });
        in_time("sending both ways", move || {
            for thread in senders.into_iter().chain(readers) {
                thread.join().unwrap();
            }
        });
    }

    pub fn closing_wakes_a_waiting_read((a, _b): Pair) {
        let reading = Arc::clone(&a);
        let reader = thread::spawn(move || reading.read(&mut [0; 16]));
        thread::sleep(Duration::from_millis(100));
        in_time("closing", move || a.close());
        assert_eq!(in_time("the read", move || reader.join().unwrap()).unwrap(), 0);
    }

    pub fn closing_wakes_a_stuck_send((a, _nobody_reads): Pair) {
        let sending = Arc::clone(&a);
        let sender = thread::spawn(move || {
            let piece = vec![7; 1_000_000];
            loop {
                if let Err(e) = sending.wait_for_room().and_then(|()| sending.send(&piece)) {
                    return e;
                }
            }
        });
        thread::sleep(Duration::from_millis(300));
        assert!(!sender.is_finished(), "it should be waiting for the other side to read");
        in_time("closing", move || a.close());
        in_time("the send", move || sender.join().unwrap());
    }

    pub fn a_closed_session_does_nothing((a, _b): Pair) {
        a.close();
        a.close();
        assert_eq!(a.read(&mut [0; 16]).unwrap(), 0);
        assert_eq!(a.wait_for_room().unwrap_err().kind(), io::ErrorKind::NotConnected);
        assert_eq!(a.send(b"late").unwrap_err().kind(), io::ErrorKind::NotConnected);
    }
}

#[cfg(test)]
mod tests {
    use std::net::TcpListener;
    use std::sync::Arc;

    use super::checks::{self, Pair};
    use super::*;

    fn pair() -> Pair {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let near = TcpStream::connect(listener.local_addr().unwrap()).unwrap();
        let (far, _) = listener.accept().unwrap();
        (Arc::new(TcpConnection::new(near).unwrap()), Arc::new(TcpConnection::new(far).unwrap()))
    }

    #[test]
    fn every_size_arrives_by_itself() {
        checks::every_size_arrives_by_itself(pair());
    }

    #[test]
    fn both_ways_at_once_stay_in_order() {
        checks::both_ways_at_once_stay_in_order(pair());
    }

    #[test]
    fn closing_wakes_a_waiting_read() {
        checks::closing_wakes_a_waiting_read(pair());
    }

    #[test]
    fn closing_wakes_a_stuck_send() {
        checks::closing_wakes_a_stuck_send(pair());
    }

    #[test]
    fn a_closed_session_does_nothing() {
        checks::a_closed_session_does_nothing(pair());
    }

    #[test]
    fn the_other_side_hears_a_tcp_session_close() {
        let (a, b) = pair();
        drop(a);
        assert_eq!(checks::in_time("the other side's read", move || b.read(&mut [0; 16])).unwrap(), 0);
    }
}
