use std::ffi::c_void;
use std::marker::PhantomData;
use std::os::fd::OwnedFd;
use std::ptr::{self, NonNull};
use std::sync::atomic::{Ordering, fence};
use std::time::Duration;

use anyhow::{Context, Result, bail, ensure};
use rustix::event::{PollFd, PollFlags, Timespec, poll};
use rustix::fs::{Mode, OFlags, open};
use rustix::io::read;
use rustix::ioctl::{Ioctl, IoctlOutput, Opcode, ioctl};
use rustix::mm::{MapFlags, ProtFlags, mmap, munmap};
use rustix::param::page_size;

use crate::abi::{self, Atom, CoreReq, Event,GetGpuProps, JobSubmit, MemAlloc, MemAllocIn, SetFlags, mem};
use crate::props::{GpuProps, MALI_G52_R1};

const DEVICE: &str = "/dev/mali0";

struct Call<'a, T> {
    opcode: u32,
    arg: &'a mut T,
}

// SAFETY: `arg` outlives the call, and kbase reads and writes exactly the size in the opcode.
unsafe impl<T> Ioctl for Call<'_, T> {
    type Output = IoctlOutput;
    const IS_MUTATING: bool = true;

    fn opcode(&self) -> Opcode {
        self.opcode as Opcode
    }

    fn as_ptr(&mut self) -> *mut c_void {
        ptr::from_mut(self.arg).cast()
    }

    unsafe fn output_from_ptr(out: IoctlOutput, _: *mut c_void) -> rustix::io::Result<IoctlOutput> {
        Ok(out)
    }
}

/// # Safety
/// `opcode` must be the kbase ioctl that takes a `T`, and any address in `arg` must be valid for it.
unsafe fn call<T>(fd: &OwnedFd, opcode: u32, arg: &mut T) -> rustix::io::Result<IoctlOutput> {
    unsafe { ioctl(fd, Call { opcode, arg }) }
}

/// A kbase context on the keyboard's Mali-G52 r1.
pub struct Kbase {
    fd: OwnedFd,
    props: GpuProps,
}

impl Kbase {
    pub fn open() -> Result<Self> {
        let fd = open(DEVICE, OFlags::RDWR | OFlags::CLOEXEC, Mode::empty())
            .with_context(|| format!("opening {DEVICE}"))?;

        let mut version = abi::VERSION;
        unsafe { call(&fd, abi::VERSION_CHECK, &mut version) }.context("checking kbase's version")?;
        ensure!(version == abi::VERSION, "kbase speaks {version:?}, we only speak {:?}", abi::VERSION);

        unsafe { call(&fd, abi::SET_FLAGS, &mut SetFlags { create_flags: 0 }) }
            .context("creating the kbase context")?;

        let props = gpu_props(&fd)?;
        ensure!(
            props.gpu_id.product() == MALI_G52_R1,
            "the GPU is {:#010x} (register {:#x}), not a Mali-G52 r1",
            props.gpu_id.product(),
            props.gpu_id.0
        );
        Ok(Self { fd, props })
    }

    pub fn props(&self) -> &GpuProps {
        &self.props
    }

    /// Memory the CPU and the GPU can both read and write, at the same address for both.
    pub fn alloc(&self, pages: usize) -> Result<Memory<'_>> {
        let mut request = MemAlloc {
            input: MemAllocIn {
                va_pages: pages as u64,
                commit_pages: pages as u64,
                extension: 0,
                flags: mem::CPU_RD | mem::CPU_WR | mem::GPU_RD | mem::GPU_WR | mem::SAME_VA,
            },
        };
        unsafe { call(&self.fd, abi::MEM_ALLOC, &mut request) }
            .with_context(|| format!("allocating {pages} GPU pages"))?;
        // SAFETY: the ioctl succeeded, so kbase filled in the output.
        let allocated = unsafe { request.output };
        ensure!(allocated.flags & mem::SAME_VA != 0, "kbase didn't give us SAME_VA memory");

        let len = pages * page_size();
        // A SAME_VA allocation's gpu_va is a cookie; mapping it picks the real address.
        // SAFETY: a new mapping, at an address the kernel picks.
        let address = unsafe {
            mmap(
                ptr::null_mut(),
                len,
                ProtFlags::READ | ProtFlags::WRITE,
                MapFlags::SHARED,
                &self.fd,
                allocated.gpu_va,
            )
        }
        .context("mapping GPU memory")?;
        Ok(Memory {
            address: NonNull::new(address.cast()).context("GPU memory mapped at null")?,
            len,
            context: PhantomData,
        })
    }

    /// Queues the job chain at `chain` as atom `atom_number`.
    ///
    /// # Safety
    /// `chain` must be a valid chain. It and everything it points to must stay mapped and untouched
    /// until the atom's event arrives.
    pub unsafe fn submit(&self, chain: u64, atom_number: u8, needs: CoreReq) -> Result<()> {
        let mut atom = Atom { jc: chain, atom_number, core_req: needs as u32, ..Atom::default() };
        let mut request = JobSubmit {
            addr: ptr::from_mut(&mut atom) as u64,
            nr_atoms: 1,
            stride: size_of::<Atom>() as u32,
        };
        fence(Ordering::SeqCst);
        unsafe { call(&self.fd, abi::JOB_SUBMIT, &mut request) }
            .with_context(|| format!("submitting atom {atom_number}"))?;
        Ok(())
    }

    /// Takes the next finished atom's event.
    pub fn next_event(&self, timeout: Duration) -> Result<Event> {
        let limit = Timespec::try_from(timeout).context("the event timeout is too long")?;
        let mut fds = [PollFd::new(&self.fd, PollFlags::IN)];
        if poll(&mut fds, Some(&limit)).context("waiting for a GPU event")? == 0 {
            bail!("no GPU event within {timeout:?}");
        }
        let ready = fds[0].revents();
        ensure!(ready.contains(PollFlags::IN), "kbase can't give us events ({ready:?})");

        let mut bytes = [0u8; size_of::<Event>()];
        let count = read(&self.fd, &mut bytes).context("reading a GPU event")?;
        ensure!(count == bytes.len(), "a GPU event was {count} bytes, not {}", bytes.len());
        fence(Ordering::SeqCst);
        // SAFETY: `bytes` is a whole Event, whose fields accept any bits.
        Ok(unsafe { ptr::read_unaligned(bytes.as_ptr().cast()) })
    }
}

fn gpu_props(fd: &OwnedFd) -> Result<GpuProps> {
    let mut request = GetGpuProps { buffer: 0, size: 0, flags: 0 };
    let size = unsafe { call(fd, abi::GET_GPUPROPS, &mut request) }
        .context("asking how big the GPU properties are")?;
    let mut bytes = vec![0u8; usize::try_from(size).context("kbase gave a negative size")?];
    let mut request = GetGpuProps { buffer: bytes.as_mut_ptr() as u64, size: size as u32, flags: 0 };
    let written =
        unsafe { call(fd, abi::GET_GPUPROPS, &mut request) }.context("reading the GPU properties")?;
    ensure!(written == size, "kbase wrote {written} bytes of GPU properties, not {size}");
    GpuProps::parse(&bytes)
}

/// GPU memory, which kbase frees when it's unmapped.
pub struct Memory<'a> {
    address: NonNull<u8>,
    len: usize,
    context: PhantomData<&'a Kbase>,
}

impl Memory<'_> {
    pub(crate) fn len(&self) -> usize {
        self.len
    }

    pub fn gpu_address(&self, offset: usize) -> u64 {
        self.at::<u8>(offset) as u64
    }

    pub fn write_u32s(&mut self, offset: usize, words: &[u32]) {
        for (i, word) in words.iter().enumerate() {
            // SAFETY: `at` checked the bounds and alignment.
            unsafe { self.at::<u32>(offset + i * 4).write_volatile(*word) }
        }
    }

    pub fn write_u64(&mut self, offset: usize, value: u64) {
        // SAFETY: `at` checked the bounds and alignment.
        unsafe { self.at::<u64>(offset).write_volatile(value) }
    }

    pub fn read_u32(&self, offset: usize) -> u32 {
        // SAFETY: `at` checked the bounds and alignment.
        unsafe { self.at::<u32>(offset).read_volatile() }
    }

    pub fn read_u64(&self, offset: usize) -> u64 {
        // SAFETY: `at` checked the bounds and alignment.
        unsafe { self.at::<u64>(offset).read_volatile() }
    }

    fn at<T>(&self, offset: usize) -> *mut T {
        let fits = offset.checked_add(size_of::<T>()).is_some_and(|end| end <= self.len);
        assert!(fits && offset.is_multiple_of(align_of::<T>()), "bad offset {offset} in {} bytes", self.len);
        // SAFETY: the offset is inside the mapping.
        unsafe { self.address.as_ptr().add(offset).cast() }
    }
}

impl Drop for Memory<'_> {
    fn drop(&mut self) {
        // SAFETY: the mapping is ours, and nothing borrows from it.
        if let Err(e) = unsafe { munmap(self.address.as_ptr().cast(), self.len) } {
            eprintln!("unmapping GPU memory failed: {e}");
        }
    }
}
