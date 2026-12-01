//! A session over USB, the same on both sides. Each side only supplies its two pipes.

use std::io;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use super::{IN_FLIGHT, transfers};
use crate::connection::{Connection, ended};

/// How often a waiting thread checks whether the session has ended.
const LOOK_UP: Duration = Duration::from_millis(50);
/// With no transfer finishing for this long, the other side has stopped reading. USB doesn't say so.
const STUCK: Duration = Duration::from_secs(10);

/// Transfers to the other side, which finish in the order they're submitted.
pub trait SendPipe: Send {
    /// Starts a transfer without waiting.
    fn submit(&mut self, bytes: &[u8]) -> io::Result<()>;
    /// How many haven't been taken from `wait` yet.
    fn pending(&self) -> usize;
    /// Waits for the oldest one, which there must be. `None` if it's still going.
    fn wait(&mut self, timeout: Duration) -> Option<io::Result<()>>;
    /// Cancels them all, and returns once none are using their memory.
    fn cancel(&mut self);
}

/// Transfers of up to `TRANSFER` bytes from the other side, which finish in the order they're submitted.
pub trait ReceivePipe: Send {
    /// Starts a transfer without waiting.
    fn submit(&mut self) -> io::Result<()>;
    /// Waits for the oldest one, which there must be. `None` if it's still going.
    fn wait(&mut self, timeout: Duration) -> Option<io::Result<Vec<u8>>>;
    /// Cancels them all, and returns once none are using their memory.
    fn cancel(&mut self);
}

pub struct UsbConnection {
    sending: Mutex<Sending>,
    receiving: Mutex<Receiving>,
    ended: AtomicBool,
    stuck: Duration,
}

struct Sending {
    pipe: Box<dyn SendPipe>,
    /// When a transfer last finished, or the first one started
    moved: Instant,
}

impl Sending {
    fn submit(&mut self, transfer: &[u8]) -> io::Result<()> {
        if self.pipe.pending() == 0 {
            self.moved = Instant::now();
        }
        self.pipe.submit(transfer)
    }
}

struct Receiving {
    pipe: Box<dyn ReceivePipe>,
    data: Vec<u8>,
    taken: usize,
}

impl UsbConnection {
    /// Starts the session's reads.
    pub fn start(sending: Box<dyn SendPipe>, receiving: Box<dyn ReceivePipe>) -> io::Result<Self> {
        Self::start_with(sending, receiving, STUCK)
    }

    fn start_with(sending: Box<dyn SendPipe>, mut receiving: Box<dyn ReceivePipe>, stuck: Duration) -> io::Result<Self> {
        for _ in 0..IN_FLIGHT {
            if let Err(e) = receiving.submit() {
                receiving.cancel();
                return Err(e);
            }
        }
        let sending = Sending { pipe: sending, moved: Instant::now() };
        let receiving = Receiving { pipe: receiving, data: Vec::new(), taken: 0 };
        Ok(Self { sending: Mutex::new(sending), receiving: Mutex::new(receiving), ended: AtomicBool::new(false), stuck })
    }

    fn has_ended(&self) -> bool {
        self.ended.load(Ordering::Acquire)
    }

    /// A failed transfer ends the session both ways.
    fn failed(&self, e: io::Error) -> io::Error {
        if self.ended.swap(true, Ordering::AcqRel) { ended() } else { e }
    }

    /// Collects finished transfers, waiting for one if there are already `IN_FLIGHT`. Fails if any has
    /// been stuck for too long, even if there's still room.
    fn make_room(&self, sending: &mut Sending) -> io::Result<()> {
        loop {
            if self.has_ended() {
                return Err(ended());
            }
            let pending = sending.pipe.pending();
            if pending == 0 {
                return Ok(());
            }
            let full = pending >= IN_FLIGHT;
            match sending.pipe.wait(if full { LOOK_UP } else { Duration::ZERO }) {
                Some(Ok(())) => sending.moved = Instant::now(),
                Some(Err(e)) => return Err(self.failed(e)),
                None if sending.moved.elapsed() >= self.stuck => {
                    return Err(self.failed(io::Error::new(io::ErrorKind::TimedOut, "the other side has stopped reading")));
                }
                None if !full => return Ok(()),
                None => {}
            }
        }
    }
}

impl Connection for UsbConnection {
    fn read(&self, buffer: &mut [u8]) -> io::Result<usize> {
        let mut receiving = lock(&self.receiving);
        while receiving.taken == receiving.data.len() {
            if self.has_ended() {
                return Ok(0);
            }
            match receiving.pipe.wait(LOOK_UP) {
                Some(Ok(data)) => {
                    receiving.pipe.submit().map_err(|e| self.failed(e))?;
                    (receiving.data, receiving.taken) = (data, 0);
                }
                Some(Err(_)) if self.has_ended() => return Ok(0),
                Some(Err(e)) => return Err(self.failed(e)),
                None => {}
            }
        }
        let left = &receiving.data[receiving.taken..];
        let len = left.len().min(buffer.len());
        buffer[..len].copy_from_slice(&left[..len]);
        receiving.taken += len;
        Ok(len)
    }

    fn wait_for_room(&self) -> io::Result<()> {
        self.make_room(&mut lock(&self.sending))
    }

    fn send(&self, bytes: &[u8]) -> io::Result<()> {
        let mut sending = lock(&self.sending);
        for transfer in transfers(bytes) {
            self.make_room(&mut sending)?;
            sending.submit(transfer).map_err(|e| self.failed(e))?;
        }
        Ok(())
    }

    fn close(&self) {
        // Their memory is still in use until they're cancelled, even after a panic.
        self.ended.store(true, Ordering::Release);
        self.sending.lock().unwrap_or_else(PoisonError::into_inner).pipe.cancel();
        let mut receiving = self.receiving.lock().unwrap_or_else(PoisonError::into_inner);
        receiving.pipe.cancel();
        (receiving.data, receiving.taken) = (Vec::new(), 0);
    }
}

impl Drop for UsbConnection {
    fn drop(&mut self) {
        self.close();
    }
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().expect("a USB session's lock was poisoned")
}

#[cfg(test)]
mod tests {
    use std::collections::VecDeque;
    use std::sync::{Arc, Condvar};
    use std::thread;

    use super::super::{FULL_SPEED_PACKET, HIGH_SPEED_PACKET, TRANSFER};
    use super::*;
    use crate::connection::checks::{self, Pair};

    /// One direction of a USB cable. Packets only move while the other side has a read waiting, and a
    /// read finishes when it's full or a packet is short.
    struct Cable {
        packet: usize,
        state: Mutex<CableState>,
        changed: Condvar,
    }

    impl Cable {
        fn new(packet: u16) -> Arc<Self> {
            Arc::new(Self { packet: packet.into(), state: Mutex::default(), changed: Condvar::new() })
        }

        /// Still works after a check fails while it's locked, so the test can clean up and say why.
        fn lock(&self) -> MutexGuard<'_, CableState> {
            self.state.lock().unwrap_or_else(PoisonError::into_inner)
        }
    }

    fn read_in_time(from: &Arc<UsbConnection>) -> io::Result<usize> {
        let from = Arc::clone(from);
        checks::in_time("a read", move || from.read(&mut [0; 8]))
    }

    #[derive(Default)]
    struct CableState {
        /// Each transfer's packets still to go, oldest first.
        sending: VecDeque<VecDeque<Vec<u8>>>,
        sent: usize,
        reads: usize,
        filling: Vec<u8>,
        arrived: VecDeque<Vec<u8>>,
        submitted: Vec<usize>,
        most_sending: usize,
        most_reads: usize,
        broken: bool,
    }

    impl CableState {
        fn move_packets(&mut self, full: usize) {
            while self.reads > 0 {
                let Some(transfer) = self.sending.front_mut() else { return };
                let packet = transfer.pop_front().expect("a transfer has a packet until it finishes");
                let finished = transfer.is_empty();
                let short = packet.len() < full;
                self.filling.extend(packet);
                if short || self.filling.len() == TRANSFER {
                    self.arrived.push_back(std::mem::take(&mut self.filling));
                    self.reads -= 1;
                }
                if finished {
                    self.sending.pop_front();
                    self.sent += 1;
                }
            }
        }
    }

    impl Cable {
        fn change<T>(&self, change: impl FnOnce(&mut CableState) -> T) -> T {
            let mut state = self.lock();
            let result = change(&mut state);
            state.move_packets(self.packet);
            drop(state);
            self.changed.notify_all();
            result
        }

        fn wait<T>(&self, timeout: Duration, mut ready: impl FnMut(&mut CableState) -> Option<T>) -> Option<io::Result<T>> {
            let until = Instant::now() + timeout;
            let mut state = self.lock();
            loop {
                if state.broken {
                    return Some(Err(io::ErrorKind::BrokenPipe.into()));
                }
                if let Some(value) = ready(&mut state) {
                    return Some(Ok(value));
                }
                let left = until.saturating_duration_since(Instant::now());
                if left.is_zero() {
                    return None;
                }
                state = self.changed.wait_timeout(state, left).unwrap_or_else(PoisonError::into_inner).0;
            }
        }

        fn unplug(&self) {
            self.change(|state| state.broken = true);
        }
    }

    struct FakeSend(Arc<Cable>);

    impl SendPipe for FakeSend {
        fn submit(&mut self, bytes: &[u8]) -> io::Result<()> {
            let mut packets: VecDeque<Vec<u8>> = bytes.chunks(self.0.packet).map(<[u8]>::to_vec).collect();
            if packets.is_empty() {
                packets.push_back(Vec::new());
            }
            self.0.change(|state| {
                state.submitted.push(bytes.len());
                state.sending.push_back(packets);
                state.most_sending = state.most_sending.max(state.sending.len() + state.sent);
            });
            Ok(())
        }

        fn pending(&self) -> usize {
            let state = self.0.lock();
            state.sending.len() + state.sent
        }

        fn wait(&mut self, timeout: Duration) -> Option<io::Result<()>> {
            assert!(self.pending() > 0, "nothing to wait for");
            self.0.wait(timeout, |state| (state.sent > 0).then(|| state.sent -= 1))
        }

        fn cancel(&mut self) {
            self.0.change(|state| {
                state.sending.clear();
                state.sent = 0;
            });
        }
    }

    struct FakeReceive(Arc<Cable>);

    impl ReceivePipe for FakeReceive {
        fn submit(&mut self) -> io::Result<()> {
            self.0.change(|state| {
                state.reads += 1;
                state.most_reads = state.most_reads.max(state.reads + state.arrived.len());
            });
            Ok(())
        }

        fn wait(&mut self, timeout: Duration) -> Option<io::Result<Vec<u8>>> {
            {
                let state = self.0.lock();
                assert!(state.reads + state.arrived.len() > 0, "nothing to wait for");
            }
            self.0.wait(timeout, |state| state.arrived.pop_front())
        }

        fn cancel(&mut self) {
            self.0.change(|state| {
                state.reads = 0;
                state.filling.clear();
                state.arrived.clear();
            });
        }
    }

    struct Ends {
        host: Arc<UsbConnection>,
        keyboard: Arc<UsbConnection>,
        to_keyboard: Arc<Cable>,
        to_host: Arc<Cable>,
    }

    fn connect(stuck: Duration) -> Ends {
        connect_at(HIGH_SPEED_PACKET, stuck)
    }

    fn connect_at(packet: u16, stuck: Duration) -> Ends {
        let (to_keyboard, to_host) = (Cable::new(packet), Cable::new(packet));
        let end = |out: &Arc<Cable>, input: &Arc<Cable>| {
            let (out, input) = (FakeSend(Arc::clone(out)), FakeReceive(Arc::clone(input)));
            Arc::new(UsbConnection::start_with(Box::new(out), Box::new(input), stuck).unwrap())
        };
        Ends { host: end(&to_keyboard, &to_host), keyboard: end(&to_host, &to_keyboard), to_keyboard, to_host }
    }

    fn pair() -> Pair {
        let Ends { host, keyboard, .. } = connect(STUCK);
        (host, keyboard)
    }

    #[test]
    fn every_size_arrives_by_itself() {
        checks::every_size_arrives_by_itself(pair());
    }

    #[test]
    fn every_size_arrives_by_itself_at_full_speed() {
        let Ends { host, keyboard, .. } = connect_at(FULL_SPEED_PACKET, STUCK);
        checks::every_size_arrives_by_itself((host, keyboard));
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
    fn data_is_split_into_transfers_with_an_empty_one_only_where_its_needed() {
        let ends = connect(STUCK);
        for (len, expected) in [
            (1, vec![1]),
            (512, vec![512, 0]),
            (TRANSFER, vec![TRANSFER]),
            (TRANSFER + 512, vec![TRANSFER, 512, 0]),
            (2 * TRANSFER, vec![TRANSFER, TRANSFER]),
            (2 * TRANSFER + 3, vec![TRANSFER, TRANSFER, 3]),
        ] {
            ends.to_keyboard.lock().submitted.clear();
            ends.host.send(&vec![1; len]).unwrap();
            assert_eq!(ends.to_keyboard.lock().submitted, expected, "{len} bytes");
            let keyboard = Arc::clone(&ends.keyboard);
            checks::in_time("reading them", move || {
                let mut left = len;
                while left > 0 {
                    left -= keyboard.read(&mut vec![0; TRANSFER]).unwrap();
                }
            });
        }
    }

    #[test]
    fn several_transfers_go_at_once_but_a_slow_reader_still_slows_the_sender() {
        let ends = connect(STUCK);
        let host = Arc::clone(&ends.host);
        let sender = thread::spawn(move || host.send(&vec![9; 40 * TRANSFER]));
        thread::sleep(Duration::from_millis(200));
        {
            let state = ends.to_keyboard.lock();
            assert_eq!((state.most_sending, state.most_reads), (IN_FLIGHT, IN_FLIGHT));
            assert_eq!(state.submitted.len(), 2 * IN_FLIGHT, "as many as the keyboard's reads and the host's transfers hold");
        }
        let keyboard = Arc::clone(&ends.keyboard);
        checks::in_time("reading the rest", move || {
            let mut left = 40 * TRANSFER;
            while left > 0 {
                left -= keyboard.read(&mut vec![0; 10_000]).unwrap();
            }
        });
        sender.join().unwrap().unwrap();
        let state = ends.to_keyboard.lock();
        assert_eq!((state.most_sending, state.most_reads), (IN_FLIGHT, IN_FLIGHT));
    }

    #[test]
    fn unplugging_ends_the_session_both_ways() {
        let ends = connect(STUCK);
        ends.to_host.unplug();
        assert_eq!(read_in_time(&ends.host).unwrap_err().kind(), io::ErrorKind::BrokenPipe);
        assert_eq!(read_in_time(&ends.host).unwrap(), 0);
        assert_eq!(ends.host.send(b"more").unwrap_err().kind(), io::ErrorKind::NotConnected);
    }

    #[test]
    fn an_unsent_transfer_that_fails_is_reported() {
        let ends = connect(STUCK);
        ends.host.send(b"first").unwrap();
        ends.to_keyboard.unplug();
        assert_eq!(ends.host.wait_for_room().unwrap_err().kind(), io::ErrorKind::BrokenPipe);
        assert_eq!(read_in_time(&ends.host).unwrap(), 0);
    }

    #[test]
    fn a_keyboard_that_stops_reading_ends_the_session() {
        let ends = connect(Duration::from_millis(200));
        ends.keyboard.close();
        let host = Arc::clone(&ends.host);
        let error = checks::in_time("noticing", move || host.send(&vec![0; 10 * TRANSFER]).unwrap_err());
        assert_eq!(error.kind(), io::ErrorKind::TimedOut);
        assert_eq!(read_in_time(&ends.host).unwrap(), 0);
    }

    #[test]
    fn one_small_stuck_message_is_enough_to_notice() {
        let stuck = Duration::from_millis(200);
        let ends = connect(stuck);
        ends.keyboard.close();
        ends.host.send(b"one small message").unwrap();
        ends.host.wait_for_room().unwrap();
        thread::sleep(stuck);
        assert_eq!(ends.host.wait_for_room().unwrap_err().kind(), io::ErrorKind::TimedOut);
        assert_eq!(read_in_time(&ends.host).unwrap(), 0);
    }

    #[test]
    fn a_message_after_a_quiet_spell_isnt_stuck_yet() {
        let stuck = Duration::from_millis(300);
        let ends = connect(stuck);
        ends.host.send(b"first").unwrap();
        ends.host.wait_for_room().unwrap();
        // Nothing reads the next one, so it's still going when it's looked at.
        ends.keyboard.close();
        thread::sleep(2 * stuck);
        ends.host.send(b"after a while").unwrap();
        ends.host.wait_for_room().expect("it only just started");
    }

    #[test]
    fn closing_still_cancels_everything_after_a_panic() {
        let ends = connect(STUCK);
        let host = Arc::clone(&ends.host);
        let panicked = thread::spawn(move || {
            let (_sending, _receiving) = (host.sending.lock().unwrap(), host.receiving.lock().unwrap());
            panic!("on purpose, with both locks held");
        });
        assert!(panicked.join().is_err());
        let host = Arc::clone(&ends.host);
        checks::in_time("closing", move || host.close());
        assert_eq!(ends.to_host.lock().reads, 0);
    }

    #[test]
    fn closing_cancels_everything_so_old_data_never_reaches_a_new_session() {
        let ends = connect(STUCK);
        let host = Arc::clone(&ends.host);
        let sender = thread::spawn(move || host.send(&vec![0xAA; 12 * TRANSFER + 100]));
        thread::sleep(Duration::from_millis(100));
        let (host, keyboard) = (Arc::clone(&ends.host), Arc::clone(&ends.keyboard));
        checks::in_time("closing both ends", move || {
            host.close();
            keyboard.close();
        });
        sender.join().unwrap().unwrap_err();
        for cable in [&ends.to_keyboard, &ends.to_host] {
            let state = cable.lock();
            assert!(state.sending.is_empty() && state.sent == 0 && state.reads == 0);
            assert!(state.filling.is_empty() && state.arrived.is_empty());
        }
        let host = UsbConnection::start(Box::new(FakeSend(Arc::clone(&ends.to_keyboard))), Box::new(FakeReceive(Arc::clone(&ends.to_host)))).unwrap();
        let keyboard = UsbConnection::start(Box::new(FakeSend(Arc::clone(&ends.to_host))), Box::new(FakeReceive(Arc::clone(&ends.to_keyboard)))).unwrap();
        host.send(b"new").unwrap();
        let arrived = checks::in_time("reading the new session", move || {
            let mut buffer = [0; 16];
            let len = keyboard.read(&mut buffer).unwrap();
            buffer[..len].to_vec()
        });
        assert_eq!(arrived, b"new");
    }

    #[test]
    fn a_read_that_cant_start_leaves_nothing_behind() {
        struct Failing(usize, Arc<Mutex<bool>>);
        impl ReceivePipe for Failing {
            fn submit(&mut self) -> io::Result<()> {
                self.0 += 1;
                if self.0 == 3 { Err(io::ErrorKind::WouldBlock.into()) } else { Ok(()) }
            }
            fn wait(&mut self, _: Duration) -> Option<io::Result<Vec<u8>>> {
                unreachable!("it never started")
            }
            fn cancel(&mut self) {
                *lock(&self.1) = true;
            }
        }
        let cancelled = Arc::new(Mutex::new(false));
        let started = UsbConnection::start(Box::new(FakeSend(Cable::new(HIGH_SPEED_PACKET))), Box::new(Failing(0, Arc::clone(&cancelled))));
        assert_eq!(started.err().unwrap().kind(), io::ErrorKind::WouldBlock);
        assert!(*lock(&cancelled));
    }
}
