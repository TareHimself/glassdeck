//! Clears part of an image in a dma-buf, as a display buffer would be drawn into. It's always one this
//! test allocates, never the display's.

use std::ffi::c_void;
use std::os::fd::{AsFd, FromRawFd, OwnedFd};
use std::ptr::NonNull;

use anyhow::{Context, Result, ensure};
use glassdeck_mali::framebuffer::{Area, ByteOrder, Image};
use glassdeck_mali::pass::{Pass, Recorder};
use glassdeck_mali::program::Program;
use glassdeck_mali::{Frame, Kbase};
use rustix::fs::{Mode, OFlags, open};
use rustix::io::Errno;
use rustix::ioctl::{Setter, Updater, ioctl, opcode};
use rustix::mm::{MapFlags, ProtFlags, mmap, munmap};

use crate::checks;

const HEAPS: [&str; 3] = [
    "/dev/dma_heap/system-uncached",
    "/dev/dma_heap/system",
    "/dev/dma_heap/cma",
];
const ATOM: u8 = 1;
/// Importing and letting go this many times shows that both work.
const ROUNDS: u8 = 5;

const WIDTH: u32 = 300;
const HEIGHT: u32 = 200;
/// Wider than the image, and it doesn't start at the buffer's start, so stray writes show up
const STRIDE: u32 = 1280;
const OFFSET: usize = 4096;
const LEN: usize = (OFFSET + (STRIDE * (HEIGHT + 16)) as usize).next_multiple_of(4096);

/// `dma_heap_allocation_data`
#[repr(C)]
struct HeapAllocation {
    len: u64,
    fd: u32,
    fd_flags: u32,
    heap_flags: u64,
}

const HEAP_ALLOC: rustix::ioctl::Opcode = opcode::read_write::<HeapAllocation>(b'H', 0);
/// Takes `dma_buf_sync`, which is just its flags
const BUFFER_SYNC: rustix::ioctl::Opcode = opcode::write::<u64>(b'b', 0);
const SYNC_READ_WRITE: u64 = 3;
const SYNC_END: u64 = 1 << 2;

/// A dma-buf of our own, mapped for the CPU
struct Buffer {
    fd: OwnedFd,
    address: NonNull<c_void>,
}

impl Buffer {
    fn new(heap: &OwnedFd) -> Result<Self> {
        let flags = (OFlags::RDWR | OFlags::CLOEXEC).bits();
        let mut request = HeapAllocation { len: LEN as u64, fd: 0, fd_flags: flags, heap_flags: 0 };
        // SAFETY: the opcode takes a HeapAllocation.
        unsafe { ioctl(heap, Updater::<HEAP_ALLOC, _>::new(&mut request)) }
            .context("allocating a dma-buf")?;
        // SAFETY: the heap opened this descriptor for us, and nothing else owns it.
        let fd = unsafe { OwnedFd::from_raw_fd(request.fd as i32) };
        let access = ProtFlags::READ | ProtFlags::WRITE;
        // SAFETY: a new mapping, at an address the kernel picks.
        let address = unsafe { mmap(std::ptr::null_mut(), LEN, access, MapFlags::SHARED, &fd, 0) }
            .context("mapping our dma-buf for the CPU")?;
        Ok(Self { fd, address: NonNull::new(address).context("our dma-buf mapped at null")? })
    }

    /// Lets the CPU use the buffer while `act` runs, with its caches kept in step.
    fn with_words<T>(&mut self, act: impl FnOnce(&mut [u32]) -> T) -> Result<T> {
        self.sync(SYNC_READ_WRITE)?;
        // SAFETY: the mapping is this long and aligned, and only borrowed here. No GPU job is running.
        let words = unsafe { std::slice::from_raw_parts_mut(self.address.as_ptr().cast(), LEN / 4) };
        let result = act(words);
        self.sync(SYNC_READ_WRITE | SYNC_END)?;
        Ok(result)
    }

    fn sync(&self, flags: u64) -> Result<()> {
        // SAFETY: the opcode takes a u64 of flags.
        unsafe { ioctl(&self.fd, Setter::<BUFFER_SYNC, u64>::new(flags)) }
            .context("keeping our dma-buf in step with the CPU's caches")
    }
}

impl Drop for Buffer {
    fn drop(&mut self) {
        // SAFETY: the mapping is ours, and nothing borrows from it.
        if let Err(e) = unsafe { munmap(self.address.as_ptr(), LEN) } {
            eprintln!("unmapping our dma-buf failed: {e}");
        }
    }
}

pub fn run(gpu: &Kbase) -> Result<()> {
    let Some(heap) = open_heap()? else {
        println!("milestone 4, drawing into our own dma-buf: SKIPPED, as we can't use any dma-buf heap");
        return Ok(());
    };
    let program = Program::parse(
        include_str!("../../../native/glassdeck-shaderc/compiled/triangle.json"),
        include_bytes!("../../../native/glassdeck-shaderc/compiled/triangle.vert.bin"),
        include_bytes!("../../../native/glassdeck-shaderc/compiled/triangle.frag.bin"),
    )?;
    let recorder = Recorder::new(gpu, program)?;
    let mut frame = Frame::new(gpu, 4)?;
    let mut buffer = Buffer::new(&heap)?;
    for round in 0..ROUNDS {
        clear_part(gpu, &recorder, &mut frame, &mut buffer, round)
            .with_context(|| format!("drawing into our own dma-buf, round {round}"))?;
    }
    println!("milestone 4, drawing into our own dma-buf, {ROUNDS} times: PASS");
    Ok(())
}

/// `None` if there are no heaps, or we aren't allowed to use any. Any other error is a failure.
fn open_heap() -> Result<Option<OwnedFd>> {
    for path in HEAPS {
        match open(path, OFlags::RDONLY | OFlags::CLOEXEC, Mode::empty()) {
            Ok(heap) => {
                println!("using {path}");
                return Ok(Some(heap));
            }
            Err(e @ (Errno::NOENT | Errno::ACCESS | Errno::PERM)) => println!("{path}: {e}"),
            Err(e) => return Err(e).with_context(|| format!("opening {path}")),
        }
    }
    Ok(None)
}

fn clear_part(
    gpu: &Kbase,
    recorder: &Recorder,
    frame: &mut Frame,
    buffer: &mut Buffer,
    round: u8,
) -> Result<()> {
    let before = |i: usize| 0x5500_0000 | u32::from(round) << 20 | i as u32;
    let (min, max) = ([37 + u32::from(round), 21], [211, 149]);
    let colour = [10 + round, 100, 200, 255];
    buffer.with_words(|words| (0..).zip(words).for_each(|(i, word)| *word = before(i)))?;

    let imported = gpu.import(buffer.fd.as_fd())?;
    ensure!(imported.gpu_address(LEN, 1).is_err(), "the import is bigger than the buffer");
    let address = imported.gpu_address(OFFSET, (STRIDE * HEIGHT) as usize)?;
    let image = Image::new(ByteOrder::Bgra, address, WIDTH, HEIGHT, STRIDE)?;
    // SAFETY: each round takes every event of its jobs before the next.
    unsafe { frame.reset() };
    let area = Area::new(&image, min, max)?;
    let pass = Pass { image, area, background: colour, draws: &[] };
    let work = recorder.record(frame, &pass)?.work(ATOM);
    let fence_atom = ATOM + work.len() as u8;
    // SAFETY: the jobs only use `frame`, `recorder` and `imported`, which are all kept and left alone
    // until every event below. Any error before then exits.
    let fence = checks::or_exit(unsafe { gpu.submit_linked(&work, fence_atom) });
    checks::or_exit(fence.wait(checks::EVENT_WAIT));
    checks::take_events(gpu, ATOM, fence_atom)?;
    drop(imported);

    let [r, g, b, a] = colour;
    let stored = u32::from_le_bytes([b, g, r, a]);
    let (wrong, cleared) = buffer.with_words(|words| {
        let (mut wrong, mut cleared) = (0, 0);
        for (i, &got) in words.iter().enumerate() {
            let inside = (i * 4).checked_sub(OFFSET).is_some_and(|at| {
                let (x, y) = (at as u32 % STRIDE / 4, at as u32 / STRIDE);
                (min[0]..=max[0]).contains(&x) && (min[1]..=max[1]).contains(&y)
            });
            let want = if inside { stored } else { before(i) };
            cleared += u32::from(inside);
            if got != want {
                if wrong < 8 {
                    println!("word {i}: {got:#010x}, expected {want:#010x}");
                }
                wrong += 1;
            }
        }
        (wrong, cleared)
    })?;
    println!("round {round}: {cleared} pixels cleared, {wrong} words wrong");
    ensure!(wrong == 0, "{wrong} words of our dma-buf are wrong");
    Ok(())
}
