use std::ffi::c_void;
use std::marker::PhantomData;
use std::os::fd::{AsRawFd, BorrowedFd, FromRawFd, OwnedFd};
use std::ptr::{self, NonNull};
use std::sync::atomic::{Ordering, fence};
use std::time::Duration;

use anyhow::{Context, Result, ensure};
use rustix::event::{PollFd, PollFlags, Timespec, poll};
use rustix::fs::{Mode, OFlags, open};
use rustix::io::read;
use rustix::ioctl::{Ioctl, IoctlOutput, Opcode, ioctl};
use rustix::mm::{MapFlags, ProtFlags, mmap, munmap};
use rustix::param::page_size;

use crate::abi::{
    self, Atom, CoreReq, Dependency, Event, GetGpuProps, JobSubmit, MemAlloc, MemAllocIn, MemImport,
    MemImportIn, SetFlags, StickyResources, mem,
};
use crate::fence::Fence;
use crate::props::{GpuProps, MALI_G52_R1};

pub(crate) const DEVICE: &str = "/dev/mali0";
/// What PanVK aligns shaders to.
const CODE_ALIGN: usize = 128;

struct Call<'a, T> {
    opcode: u32,
    arg: &'a mut T,
}

// SAFETY: `arg` outlives the call, and the kernel reads and writes exactly the size in the opcode.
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
/// `opcode` must be `fd`'s ioctl that takes a `T`, and any address in `arg` must be valid for it.
pub(crate) unsafe fn call<T>(fd: &OwnedFd, opcode: u32, arg: &mut T) -> rustix::io::Result<IoctlOutput> {
    unsafe { ioctl(fd, Call { opcode, arg }) }
}

/// A job chain for `Kbase::submit_linked`. Atom 0 can't be waited for: to kbase it means no
/// dependency.
#[derive(Clone, Copy, Debug)]
pub struct Work {
    pub chain: u64,
    pub atom_number: u8,
    pub needs: CoreReq,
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
        self.alloc_for_gpu(pages, mem::GPU_RD | mem::GPU_WR)
    }

    /// Memory holding `shaders`, each at its own address, which the GPU can run but not write.
    pub fn load_code<const N: usize>(&self, shaders: [&[u32]; N]) -> Result<Code<'_, N>> {
        let mut end = 0;
        let offsets = shaders.map(|shader| {
            let start = end;
            end = (start + size_of_val(shader)).next_multiple_of(CODE_ALIGN);
            start
        });
        let pages = end.div_ceil(page_size());
        let mut memory = self.alloc_for_gpu(pages, mem::GPU_RD | mem::GPU_EX)?;
        for (offset, shader) in offsets.into_iter().zip(shaders) {
            memory.write_u32s(offset, shader);
        }
        let addresses = offsets.map(|offset| memory.gpu_address(offset));
        Ok(Code { addresses, _memory: memory })
    }

    fn alloc_for_gpu(&self, pages: usize, gpu_access: u64) -> Result<Memory<'_>> {
        let mut request = MemAlloc {
            input: MemAllocIn {
                va_pages: pages as u64,
                commit_pages: pages as u64,
                extension: 0,
                flags: mem::CPU_RD | mem::CPU_WR | mem::SAME_VA | mem::COHERENT_LOCAL | gpu_access,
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

    /// Lets the GPU read and write all of a dma-buf, until what this gives is dropped. The GPU doesn't
    /// wait for anything else that uses it.
    pub fn import(&self, dma_buf: BorrowedFd) -> Result<Imported<'_>> {
        let handle: i32 = dma_buf.as_raw_fd();
        let mut request = MemImport {
            input: MemImportIn {
                flags: mem::GPU_RD | mem::GPU_WR | mem::COHERENT_LOCAL,
                phandle: ptr::from_ref(&handle) as u64,
                kind: abi::IMPORT_DMA_BUF,
                padding: 0,
            },
        };
        unsafe { call(&self.fd, abi::MEM_IMPORT, &mut request) }.context("importing a dma-buf")?;
        // SAFETY: the ioctl succeeded, so kbase filled in the output.
        let imported = unsafe { request.output };
        ensure!(imported.flags & mem::NEED_MMAP != 0, "kbase didn't give the dma-buf a cookie to map");
        let len = usize::try_from(imported.va_pages)?
            .checked_mul(page_size())
            .context("the dma-buf is too big")?;

        // This only picks and reserves its GPU address: the CPU can't use the mapping.
        // SAFETY: a new mapping, at an address the kernel picks.
        let address = unsafe {
            let flags = MapFlags::SHARED;
            mmap(ptr::null_mut(), len, ProtFlags::empty(), flags, &self.fd, imported.gpu_va)
        }
        .context("mapping a dma-buf")?;
        let reserved = Reserved { address: NonNull::new(address).context("a dma-buf mapped at null")?, len };

        // Some kernels only map a dma-buf on the GPU while something asks them to.
        self.keep_mapped(abi::STICKY_RESOURCE_MAP, &reserved)
            .context("keeping a dma-buf mapped on the GPU")?;
        Ok(Imported { gpu: self, reserved })
    }

    fn keep_mapped(&self, opcode: u32, reserved: &Reserved) -> Result<()> {
        let address = reserved.address.as_ptr() as u64;
        let mut request = StickyResources { count: 1, addresses: ptr::from_ref(&address) as u64 };
        unsafe { call(&self.fd, opcode, &mut request) }?;
        Ok(())
    }

    /// Queues the job chain at `chain` as atom `atom_number`.
    ///
    /// # Safety
    /// `chain` must be a valid chain. It and everything it points to must stay mapped and untouched
    /// until the atom's event arrives.
    pub unsafe fn submit(&self, chain: u64, atom_number: u8, needs: CoreReq) -> Result<()> {
        let atom = Atom { jc: chain, atom_number, core_req: needs as u32, ..Atom::default() };
        unsafe { self.submit_atoms(&[atom]) }
    }

    /// Queues `work` in order, each waiting for the one before it, and then, as atom `fence_atom`, the
    /// fence it returns, which signals once they've all ended. Every atom sends an event. If one
    /// fails, so do those after it, and the fence says so.
    ///
    /// # Safety
    /// As for `submit`, for all of `work`. After an error any of it may still run, so the same holds
    /// until exit.
    pub unsafe fn submit_linked(&self, work: &[Work], fence_atom: u8) -> Result<Fence> {
        const NO_FD: i32 = -1;
        let mut made = abi::Fence { fd: NO_FD, stream_fd: NO_FD };
        let mut atoms: Vec<Atom> = work
            .iter()
            .map(|work| Atom {
                jc: work.chain,
                atom_number: work.atom_number,
                core_req: work.needs as u32,
                ..Atom::default()
            })
            .collect();
        ensure!(!atoms.is_empty(), "there's no work to make a fence for");
        ensure!(work.iter().all(|work| work.atom_number != 0), "atom 0 can't be waited for");
        atoms.push(Atom {
            jc: ptr::from_mut(&mut made) as u64,
            atom_number: fence_atom,
            core_req: abi::CORE_REQ_FENCE_TRIGGER,
            ..Atom::default()
        });
        for i in 1..atoms.len() {
            let before = atoms[i - 1].atom_number;
            atoms[i].pre_dep[0] = Dependency { atom_id: before, kind: abi::DEPENDENCY_DATA };
        }
        unsafe { self.submit_atoms(&atoms) }?;
        // SAFETY: kbase wrote `fd` during the ioctl, which the compiler can't see.
        let fd = unsafe { ptr::from_ref(&made.fd).read_volatile() };
        ensure!(fd != NO_FD, "kbase didn't make a fence as atom {fence_atom}");
        // SAFETY: kbase opened this descriptor for us, and nothing else owns it.
        Ok(Fence::new(unsafe { OwnedFd::from_raw_fd(fd) }))
    }

    unsafe fn submit_atoms(&self, atoms: &[Atom]) -> Result<()> {
        let mut request = JobSubmit {
            addr: atoms.as_ptr() as u64,
            nr_atoms: atoms.len() as u32,
            stride: size_of::<Atom>() as u32,
        };
        fence(Ordering::SeqCst);
        unsafe { call(&self.fd, abi::JOB_SUBMIT, &mut request) }
            .with_context(|| format!("submitting atom {}", atoms[0].atom_number))?;
        Ok(())
    }

    /// Takes the next finished atom's event.
    pub fn next_event(&self, timeout: Duration) -> Result<Event> {
        self.event_within(timeout)?.with_context(|| format!("no GPU event within {timeout:?}"))
    }

    /// The next event, or `None` if none came within `timeout`.
    pub fn event_within(&self, timeout: Duration) -> Result<Option<Event>> {
        let limit = Timespec::try_from(timeout).context("the event timeout is too long")?;
        let mut fds = [PollFd::new(&self.fd, PollFlags::IN)];
        if poll(&mut fds, Some(&limit)).context("waiting for a GPU event")? == 0 {
            return Ok(None);
        }
        let ready = fds[0].revents();
        ensure!(ready.contains(PollFlags::IN), "kbase can't give us events ({ready:?})");

        let mut bytes = [0u8; size_of::<Event>()];
        let count = read(&self.fd, &mut bytes).context("reading a GPU event")?;
        ensure!(count == bytes.len(), "a GPU event was {count} bytes, not {}", bytes.len());
        fence(Ordering::SeqCst);
        // SAFETY: `bytes` is a whole Event, whose fields accept any bits.
        Ok(Some(unsafe { ptr::read_unaligned(bytes.as_ptr().cast()) }))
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

/// Shaders loaded by `Kbase::load_code`.
pub struct Code<'a, const N: usize> {
    addresses: [u64; N],
    _memory: Memory<'a>,
}

impl<const N: usize> Code<'_, N> {
    /// Each shader's GPU address, in the order they were given.
    pub fn addresses(&self) -> [u64; N] {
        self.addresses
    }
}

/// The address of imported memory, which kbase lets go of when it's unmapped.
struct Reserved {
    address: NonNull<c_void>,
    len: usize,
}

impl Drop for Reserved {
    fn drop(&mut self) {
        // SAFETY: the mapping is ours, and nothing can borrow from it.
        if let Err(e) = unsafe { munmap(self.address.as_ptr(), self.len) } {
            eprintln!("unmapping a dma-buf failed: {e}");
        }
    }
}

/// A dma-buf that only the GPU can use through this. As with `Memory`, its jobs must finish first.
pub struct Imported<'a> {
    gpu: &'a Kbase,
    reserved: Reserved,
}

impl Imported<'_> {
    /// The address of `len` bytes that start at `offset`.
    pub fn gpu_address(&self, offset: usize, len: usize) -> Result<u64> {
        let fits = offset.checked_add(len).is_some_and(|end| end <= self.reserved.len);
        ensure!(fits, "{len} bytes at {offset} aren't in a {}-byte dma-buf", self.reserved.len);
        Ok(self.reserved.address.as_ptr() as u64 + offset as u64)
    }
}

impl Drop for Imported<'_> {
    fn drop(&mut self) {
        if let Err(e) = self.gpu.keep_mapped(abi::STICKY_RESOURCE_UNMAP, &self.reserved) {
            eprintln!("letting go of a dma-buf failed: {e:#}");
        }
    }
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
