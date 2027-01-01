use std::ffi::c_void;
use std::os::fd::{FromRawFd, OwnedFd};
use std::ptr::{self, NonNull};

use anyhow::{Context, Result, ensure};
use rustix::fs::{Mode, OFlags, open};
use rustix::mm::{MapFlags, ProtFlags, mmap, munmap};

use crate::unfreed::{Unfreed, remember};
use crate::abi::{self, CounterCommand, CounterRequest, CounterSample, CounterSetup, CounterSetupIn};
use crate::counters::{Block, ITEM_BYTES, Sample};
use crate::kbase::{DEVICE, call};

/// Reads the whole GPU's counters. They only run while this is open, and closing it (even by crashing)
/// stops them. It makes no GPU context of its own, but while it's open, kbase keeps one of its own
/// scheduled, which may keep the GPU powered.
pub struct CounterReader {
    fd: OwnedFd,
    address: NonNull<c_void>,
    len: usize,
}

impl CounterReader {
    /// Opens the counters and starts them.
    pub fn start() -> Result<Self> {
        let device = open(DEVICE, OFlags::RDWR | OFlags::CLOEXEC, Mode::empty())
            .with_context(|| format!("opening {DEVICE}"))?;
        let mut requests = vec![CounterRequest::manual(), CounterRequest::whole_gpu()];
        requests.extend(Block::ALL.map(|block| CounterRequest::all_of(block.kind())));
        requests.push(CounterRequest::end());
        let mut setup = CounterSetup {
            input: CounterSetupIn {
                count: requests.len() as u32,
                size: size_of::<CounterRequest>() as u32,
                requests: requests.as_ptr() as u64,
            },
        };
        // SAFETY: `requests` outlives the call, and its length and item size are right.
        let fd = unsafe { call(&device, abi::COUNTER_SETUP, &mut setup) }.context("setting up the GPU's counters")?;
        // SAFETY: kbase opened this descriptor for us, and nothing else owns it.
        let fd = unsafe { OwnedFd::from_raw_fd(fd) };
        // SAFETY: the ioctl succeeded, so kbase filled in the output.
        let output = unsafe { setup.output };
        ensure!(output.item_bytes as usize == ITEM_BYTES, "kbase's counter items are {} bytes, not {ITEM_BYTES}", output.item_bytes);

        let len = output.buffer_bytes as usize;
        // SAFETY: a new read-only mapping, at an address the kernel picks.
        let address = unsafe { mmap(ptr::null_mut(), len, ProtFlags::READ, MapFlags::SHARED, &fd, 0) }
            .context("mapping the GPU's counters")?;
        let address = NonNull::new(address).context("the GPU's counters mapped at null")?;
        let reader = Self { fd, address, len };
        reader.command(abi::COUNTER_START).context("starting the GPU's counters")?;
        Ok(reader)
    }

    /// What the GPU did since the last sample, or since the counters started.
    pub fn take(&mut self) -> Result<Sample> {
        self.command(abi::COUNTER_SAMPLE).context("sampling the GPU's counters")?;
        let mut found = CounterSample { sequence: 0, offset: 0 };
        // SAFETY: kbase only writes `found`.
        unsafe { call(&self.fd, abi::COUNTER_GET, &mut found) }.context("getting a counter sample")?;
        let mut buffer = vec![0u8; self.len];
        // SAFETY: the mapping is `len` bytes, and kbase doesn't change this sample until it's put back.
        // Other samples may change, but `parse` only uses this one.
        unsafe { ptr::copy_nonoverlapping(self.address.as_ptr().cast(), buffer.as_mut_ptr(), self.len) };
        // SAFETY: kbase only reads `found`.
        unsafe { call(&self.fd, abi::COUNTER_PUT, &mut found) }.context("putting back a counter sample")?;
        Sample::parse(&buffer, usize::try_from(found.offset)?)
    }

    fn command(&self, command: u16) -> Result<()> {
        // SAFETY: kbase only reads the command.
        unsafe { call(&self.fd, abi::COUNTER_COMMAND, &mut CounterCommand::new(command)) }?;
        Ok(())
    }
}

impl Drop for CounterReader {
    fn drop(&mut self) {
        // SAFETY: the mapping is ours, and nothing borrows from it.
        if let Err(e) = unsafe { munmap(self.address.as_ptr(), self.len) } {
            remember(Unfreed::Counters(e));
        }
    }
}
