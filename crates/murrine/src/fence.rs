use std::os::fd::{AsFd, BorrowedFd, OwnedFd};
use std::time::Duration;

use anyhow::{Context, Result, bail, ensure};
use rustix::event::{PollFd, PollFlags, Timespec, poll};

use crate::abi::{SYNC_FILE_INFO, SyncFileInfo};
use crate::kbase::call;

/// A sync file that signals once the GPU work it's for has ended, whether or not it worked.
pub struct Fence {
    fd: OwnedFd,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FenceState {
    Pending,
    Done,
}

impl Fence {
    pub(crate) fn new(fd: OwnedFd) -> Self {
        Self { fd }
    }

    /// An error if the work failed.
    pub fn state(&self) -> Result<FenceState> {
        let mut info = SyncFileInfo::default();
        // SAFETY: SYNC_FILE_INFO takes a SyncFileInfo, and asking about no fences leaves its address unused.
        unsafe { call(&self.fd, SYNC_FILE_INFO, &mut info) }.context("reading the state of a fence")?;
        match info.status {
            0 => Ok(FenceState::Pending),
            1 => Ok(FenceState::Done),
            status => bail!("the GPU work behind a fence failed ({status})"),
        }
    }

    pub fn wait(&self, timeout: Duration) -> Result<()> {
        let limit = Timespec::try_from(timeout).context("the fence timeout is too long")?;
        let mut fds = [PollFd::new(&self.fd, PollFlags::IN)];
        let ready = poll(&mut fds, Some(&limit)).context("waiting for a fence")?;
        ensure!(ready != 0, "a fence didn't signal within {timeout:?}");
        ensure!(self.state()? == FenceState::Done, "the wait for a fence ended before the fence signalled");
        Ok(())
    }
}

impl From<Fence> for OwnedFd {
    fn from(fence: Fence) -> Self {
        fence.fd
    }
}

impl AsFd for Fence {
    fn as_fd(&self) -> BorrowedFd<'_> {
        self.fd.as_fd()
    }
}
