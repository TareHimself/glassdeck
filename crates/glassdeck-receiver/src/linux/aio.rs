//! Linux AIO on one FunctionFS endpoint: several transfers at once, which can all be cancelled.
//! Blocking reads and writes there can't do either. Layouts follow linux/aio_abi.h (GPL-2.0 WITH
//! Linux-syscall-note).

use std::collections::VecDeque;
use std::fs::File;
use std::io;
use std::os::fd::AsRawFd;
use std::sync::Arc;
use std::time::{Duration, Instant};

const READ: u16 = 0;
const WRITE: u16 = 1;

/// `struct iocb`, little-endian.
#[repr(C)]
#[derive(Default)]
struct Request {
    data: u64,
    key: u32,
    rw_flags: u32,
    operation: u16,
    priority: i16,
    fd: u32,
    buffer: u64,
    len: u64,
    offset: i64,
    reserved: u64,
    flags: u32,
    event_fd: u32,
}

/// `struct io_event`.
#[repr(C)]
#[derive(Clone, Copy, Default)]
struct Finished {
    data: u64,
    request: u64,
    result: i64,
    result2: i64,
}

const _: () = assert!(size_of::<Request>() == 64 && size_of::<Finished>() == 32);

struct Transfer {
    number: u64,
    /// The kernel uses its memory until the transfer finishes.
    buffer: Vec<u8>,
    result: Option<io::Result<usize>>,
}

/// One endpoint's transfers for one session, taken in the order they were started.
pub struct Transfers {
    endpoint: Arc<File>,
    context: libc::c_ulong,
    open: bool,
    /// Oldest first
    started: VecDeque<Transfer>,
    next: u64,
}

impl Transfers {
    /// With room for `most` at once. `endpoint` has to be `O_NONBLOCK`, or starting one waits for USB
    /// to be configured.
    pub fn new(endpoint: Arc<File>, most: usize) -> io::Result<Self> {
        let mut context: libc::c_ulong = 0;
        // SAFETY: the kernel only writes the new context's ID.
        check(unsafe { libc::syscall(libc::SYS_io_setup, most as libc::c_long, &raw mut context) })?;
        Ok(Self { endpoint, context, open: true, started: VecDeque::with_capacity(most), next: 0 })
    }

    /// How many haven't been taken from `wait` yet.
    pub fn pending(&self) -> usize {
        self.started.len()
    }

    /// Fills `buffer`, or less of it if the PC sends a short packet.
    pub fn read_into(&mut self, buffer: Vec<u8>) -> io::Result<()> {
        self.start(READ, buffer)
    }

    pub fn write(&mut self, bytes: Vec<u8>) -> io::Result<()> {
        self.start(WRITE, bytes)
    }

    fn start(&mut self, operation: u16, mut buffer: Vec<u8>) -> io::Result<()> {
        // Moving the Vec doesn't move its memory, so these stay right.
        let (address, len) = (buffer.as_mut_ptr() as u64, buffer.len() as u64);
        self.submit(operation, address, len, buffer)
    }

    fn submit(&mut self, operation: u16, address: u64, len: u64, buffer: Vec<u8>) -> io::Result<()> {
        if !self.open {
            return Err(io::ErrorKind::NotConnected.into());
        }
        let number = self.next;
        let mut request = Request {
            data: number,
            operation,
            fd: self.endpoint.as_raw_fd() as u32,
            buffer: address,
            len,
            ..Request::default()
        };
        let mut requests = [&raw mut request];
        self.started.push_back(Transfer { number, buffer, result: None });
        self.next += 1;
        loop {
            // SAFETY: the kernel copies the request now. Its buffer stays in `started` until the
            // transfer finishes, or `cancel` has waited for it.
            match check(unsafe { libc::syscall(libc::SYS_io_submit, self.context, 1 as libc::c_long, requests.as_mut_ptr()) }) {
                Ok(1) => return Ok(()),
                Ok(_) => {
                    self.started.pop_back();
                    return Err(io::ErrorKind::WouldBlock.into());
                }
                Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
                Err(e) => {
                    self.started.pop_back();
                    return Err(e);
                }
            }
        }
    }

    /// Waits for the oldest transfer, and gives back its buffer and how much of it was used. `None` if
    /// it's still going.
    pub fn wait(&mut self, timeout: Duration) -> Option<io::Result<(Vec<u8>, usize)>> {
        assert!(!self.started.is_empty(), "there's no transfer to wait for");
        let until = Instant::now() + timeout;
        loop {
            if let Some(result) = self.started.front_mut().and_then(|oldest| oldest.result.take()) {
                let oldest = self.started.pop_front().expect("it was just there");
                return Some(result.map(|used| (oldest.buffer, used)));
            }
            let left = until.saturating_duration_since(Instant::now());
            match self.collect(left) {
                Ok(0) if left.is_zero() => return None,
                Ok(_) => {}
                Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
                Err(e) => return Some(Err(e)),
            }
        }
    }

    /// Notes what has finished, waiting up to `timeout` for something to. Returns how many did.
    fn collect(&mut self, timeout: Duration) -> io::Result<usize> {
        let mut finished = [Finished::default(); 8];
        let mut timeout = libc::timespec {
            tv_sec: timeout.as_secs() as libc::time_t,
            tv_nsec: libc::c_long::from(timeout.subsec_nanos() as i32),
        };
        // SAFETY: there's room for as many events as it's told, and it only reads the timeout.
        let count = check(unsafe {
            let (least, most) = (1 as libc::c_long, finished.len() as libc::c_long);
            libc::syscall(libc::SYS_io_getevents, self.context, least, most, finished.as_mut_ptr(), &raw mut timeout)
        })?;
        for event in &finished[..count] {
            let transfer = self.started.iter_mut().find(|t| t.number == event.data).expect("only started transfers finish");
            transfer.result = Some(match usize::try_from(event.result) {
                Ok(used) => Ok(used),
                Err(_) => Err(io::Error::from_raw_os_error(-event.result as i32)),
            });
        }
        Ok(count)
    }

    /// Cancels everything, waits until the kernel has finished with the buffers, and starts nothing more.
    pub fn cancel(&mut self) {
        if !std::mem::replace(&mut self.open, false) {
            return;
        }
        // SAFETY: this is our context, and nothing uses it after this. It cancels every transfer and
        // returns once they've all finished.
        match check(unsafe { libc::syscall(libc::SYS_io_destroy, self.context) }) {
            Ok(_) => self.started.clear(),
            Err(e) => {
                // The kernel may still use them, so they can never be freed.
                eprintln!("error: cancelling USB transfers: {e}");
                self.started.drain(..).for_each(std::mem::forget);
            }
        }
    }
}

impl Drop for Transfers {
    fn drop(&mut self) {
        self.cancel();
    }
}

fn check(result: libc::c_long) -> io::Result<usize> {
    usize::try_from(result).map_err(|_| io::Error::last_os_error())
}

#[cfg(test)]
mod tests {
    use std::fs::OpenOptions;
    use std::io::{Read, Seek, Write};

    use super::*;

    const SOON: Duration = Duration::from_secs(5);

    fn temporary(name: &str) -> File {
        let path = std::env::temp_dir().join(format!("glassdeck-aio-{name}-{}", std::process::id()));
        let file = OpenOptions::new().read(true).write(true).create(true).truncate(true).open(&path).unwrap();
        std::fs::remove_file(path).unwrap();
        file
    }

    #[test]
    fn writes_and_reads_go_through_the_kernel() {
        let mut file = temporary("both");
        let shared = Arc::new(file.try_clone().unwrap());
        let mut transfers = Transfers::new(Arc::clone(&shared), 4).unwrap();
        transfers.write(b"over USB".to_vec()).unwrap();
        assert_eq!(transfers.pending(), 1);
        assert_eq!(transfers.wait(SOON).unwrap().unwrap().1, 8);
        assert_eq!(transfers.pending(), 0);
        let mut text = String::new();
        file.rewind().unwrap();
        file.read_to_string(&mut text).unwrap();
        assert_eq!(text, "over USB");

        transfers.read_into(vec![0; 32]).unwrap();
        let (buffer, used) = transfers.wait(SOON).unwrap().unwrap();
        assert_eq!((&buffer[..used], used), (&b"over USB"[..], 8));
    }

    #[test]
    fn several_come_back_in_order_with_their_own_buffers() {
        let mut file = temporary("order");
        file.write_all(&[5; 4096]).unwrap();
        let mut transfers = Transfers::new(Arc::new(file), 4).unwrap();
        for len in [1, 20, 300, 4000] {
            transfers.read_into(vec![0; len]).unwrap();
        }
        for len in [1, 20, 300, 4000] {
            let (buffer, used) = transfers.wait(SOON).unwrap().unwrap();
            assert_eq!((buffer.len(), used), (len, len));
            assert!(buffer.iter().all(|&byte| byte == 5));
        }
    }

    #[test]
    fn an_empty_write_and_a_failed_one_both_finish() {
        let mut transfers = Transfers::new(Arc::new(temporary("empty")), 4).unwrap();
        transfers.write(Vec::new()).unwrap();
        assert_eq!(transfers.wait(SOON).unwrap().unwrap().1, 0);

        let read_only = File::open("/proc/self/exe").unwrap();
        let mut transfers = Transfers::new(Arc::new(read_only), 4).unwrap();
        let failed = transfers.write(vec![1]).err().or_else(|| transfers.wait(SOON).unwrap().err());
        assert_eq!(failed.unwrap().raw_os_error(), Some(libc::EBADF));
        assert_eq!(transfers.pending(), 0);
    }

    /// Finishes once the file can be read. A file's own reads and writes finish too soon to cancel.
    fn wait_until_readable(transfers: &mut Transfers) {
        const POLL: u16 = 5;
        transfers.submit(POLL, libc::POLLIN as u64, 0, Vec::new()).unwrap();
    }

    fn quiet_pipe() -> (File, File) {
        let (reader, writer) = std::io::pipe().unwrap();
        (File::from(std::os::fd::OwnedFd::from(reader)), File::from(std::os::fd::OwnedFd::from(writer)))
    }

    #[test]
    fn one_that_finishes_early_waits_its_turn() {
        let (reader, mut writer) = quiet_pipe();
        let mut transfers = Transfers::new(Arc::new(reader), 4).unwrap();
        wait_until_readable(&mut transfers);
        let mut file = temporary("early");
        file.write_all(b"early").unwrap();
        let pipe = std::mem::replace(&mut transfers.endpoint, Arc::new(file));
        transfers.read_into(vec![0; 5]).unwrap();
        assert!(transfers.wait(Duration::from_millis(50)).is_none(), "it came back before the one started first");
        writer.write_all(b"!").unwrap();
        let (first, _) = transfers.wait(SOON).unwrap().unwrap();
        assert!(first.is_empty());
        let (second, used) = transfers.wait(SOON).unwrap().unwrap();
        assert_eq!((&second[..], used), (&b"early"[..], 5));
        drop(pipe);
    }

    #[test]
    fn cancelling_ends_the_kernels_side_too() {
        let (reader, _writer) = quiet_pipe();
        let mut transfers = Transfers::new(Arc::new(reader), 4).unwrap();
        wait_until_readable(&mut transfers);
        transfers.cancel();
        assert_eq!(transfers.collect(Duration::ZERO).unwrap_err().raw_os_error(), Some(libc::EINVAL), "its context is still there");
    }

    #[test]
    fn waiting_gives_up_and_cancelling_ends_what_is_still_going() {
        let (reader, _writer) = quiet_pipe();
        let mut transfers = Transfers::new(Arc::new(reader), 4).unwrap();
        wait_until_readable(&mut transfers);
        wait_until_readable(&mut transfers);
        assert!(transfers.wait(Duration::ZERO).is_none());
        let start = Instant::now();
        assert!(transfers.wait(Duration::from_millis(50)).is_none());
        assert!(start.elapsed() >= Duration::from_millis(50));
        assert_eq!(transfers.pending(), 2);

        let start = Instant::now();
        transfers.cancel();
        transfers.cancel();
        assert!(start.elapsed() < Duration::from_secs(1));
        assert_eq!(transfers.pending(), 0);
        assert_eq!(transfers.write(vec![1]).unwrap_err().kind(), io::ErrorKind::NotConnected);
    }
}
