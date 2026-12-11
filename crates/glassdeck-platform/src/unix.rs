use std::fs::File;
use std::os::fd::AsRawFd;
use std::time::Duration;

use anyhow::{Result, ensure};

pub fn thread_cpu_time() -> Result<Duration> {
    let mut time = libc::timespec { tv_sec: 0, tv_nsec: 0 };
    // SAFETY: `time` is a valid timespec for the call to fill.
    let status = unsafe { libc::clock_gettime(libc::CLOCK_THREAD_CPUTIME_ID, &raw mut time) };
    ensure!(status == 0, "reading the thread's CPU time: {}", std::io::Error::last_os_error());
    Ok(Duration::new(u64::try_from(time.tv_sec)?, u32::try_from(time.tv_nsec)?))
}

pub fn has_output() -> bool {
    // SAFETY: only asks whether descriptor 1 is open.
    let flags = unsafe { libc::fcntl(libc::STDOUT_FILENO, libc::F_GETFD) };
    flags != -1
}

pub fn send_output_to(log: File) -> Result<()> {
    for output in [libc::STDOUT_FILENO, libc::STDERR_FILENO] {
        // SAFETY: the log's descriptor is open, and dup2 points `output` at the same file.
        let status = unsafe { libc::dup2(log.as_raw_fd(), output) };
        ensure!(status != -1, "sending output to the log: {}", std::io::Error::last_os_error());
    }
    Ok(())
}
