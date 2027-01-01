//! What couldn't be given back to kbase. A drop can't return an error, so it's kept here for the program.

use std::fmt;
use std::sync::Mutex;

/// More than a program needs to see that memory leaks
const KEPT: usize = 32;

static UNFREED: Mutex<Vec<Unfreed>> = Mutex::new(Vec::new());

#[derive(Debug)]
pub enum Unfreed {
    Memory(rustix::io::Errno),
    Counters(rustix::io::Errno),
    DmaBuf(anyhow::Error),
}

impl fmt::Display for Unfreed {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        match self {
            Self::Memory(e) => write!(f, "couldn't free GPU memory: {e}"),
            Self::Counters(e) => write!(f, "couldn't unmap the GPU's counters: {e}"),
            Self::DmaBuf(e) => write!(f, "couldn't release a dma-buf: {e:#}"),
        }
    }
}

pub(crate) fn remember(what: Unfreed) {
    let mut unfreed = UNFREED.lock().expect("unfreed poisoned");
    if unfreed.len() < KEPT {
        unfreed.push(what);
    }
}

/// What couldn't be freed since the last call, for the program to log.
pub fn take_unfreed() -> Vec<Unfreed> {
    std::mem::take(&mut *UNFREED.lock().expect("unfreed poisoned"))
}
