//! kbase's Job Manager interface at 11.47, from Rockchip kernel commit d1b62d2e45b4
//! (`include/uapi/gpu/arm/bifrost`). Those headers are (C) COPYRIGHT 2010-2024 ARM Limited, under
//! GPL-2.0 WITH Linux-syscall-note.
//!
//! `SyncFileInfo` and `SYNC_FILE_INFO` are from `include/uapi/linux/sync_file.h` in the same commit,
//! Copyright (C) 2012 Google, Inc., under GPL-1.0+ WITH Linux-syscall-note.

use std::fmt;

#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Version {
    pub major: u16,
    pub minor: u16,
}

pub const VERSION: Version = Version { major: 11, minor: 47 };

#[repr(C)]
#[derive(Clone, Copy)]
pub struct SetFlags {
    pub create_flags: u32,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct GetGpuProps {
    pub buffer: u64,
    pub size: u32,
    pub flags: u32,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct MemAllocIn {
    pub va_pages: u64,
    pub commit_pages: u64,
    pub extension: u64,
    pub flags: u64,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct MemAllocOut {
    pub flags: u64,
    pub gpu_va: u64,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub union MemAlloc {
    pub input: MemAllocIn,
    pub output: MemAllocOut,
}

pub mod mem {
    pub const CPU_RD: u64 = 1 << 0;
    pub const CPU_WR: u64 = 1 << 1;
    pub const GPU_RD: u64 = 1 << 2;
    pub const GPU_WR: u64 = 1 << 3;
    pub const GPU_EX: u64 = 1 << 4;
    /// Inner shareable. Without it, the tiler drops triangles whose positions a shader wrote earlier
    /// in the same job.
    pub const COHERENT_LOCAL: u64 = 1 << 11;
    pub const SAME_VA: u64 = 1 << 13;
    /// The address kbase gave is a cookie: mapping it picks the real one.
    pub const NEED_MMAP: u64 = 1 << 14;
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct MemImportIn {
    pub flags: u64,
    /// The address of a handle, which for a dma-buf is its descriptor, as an i32
    pub phandle: u64,
    pub kind: u32,
    pub padding: u32,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct MemImportOut {
    pub flags: u64,
    pub gpu_va: u64,
    pub va_pages: u64,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub union MemImport {
    pub input: MemImportIn,
    pub output: MemImportOut,
}

/// `BASE_MEM_IMPORT_TYPE_UMM`
pub const IMPORT_DMA_BUF: u32 = 2;

/// Imported memory to keep mapped on the GPU, or to stop keeping mapped.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct StickyResources {
    pub count: u64,
    /// Where their `count` GPU addresses are
    pub addresses: u64,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct JobSubmit {
    pub addr: u64,
    pub nr_atoms: u32,
    pub stride: u32,
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct Dependency {
    pub atom_id: u8,
    pub kind: u8,
}

/// What an atom's jobs need, which decides the job slot they run in.
#[repr(u32)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CoreReq {
    Fragment = 1 << 0,
    Compute = 1 << 1,
    /// Vertex shading and tiling
    Geometry = 1 << 1 | 1 << 2,
}

/// A kernel-side atom that makes a fence, and signals it once the atoms it depends on are done.
pub const CORE_REQ_FENCE_TRIGGER: u32 = 1 << 9 | 2;
pub const DEPENDENCY_DATA: u8 = 1 << 0;

/// `base_fence`, where a fence atom's `jc` points. kbase fills in `fd` as it's submitted.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct Fence {
    pub fd: i32,
    pub stream_fd: i32,
}

/// `sync_file_info`, from Linux's `sync_file.h`. `status` is 1 once signalled, and negative on error.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct SyncFileInfo {
    pub name: [u8; 32],
    pub status: i32,
    pub flags: u32,
    pub num_fences: u32,
    pub pad: u32,
    pub sync_fence_info: u64,
}

/// `base_jd_atom`, which keeps `renderpass_id`: 11.46 removed it only from `base_jd_atom_v2`.
#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct Atom {
    pub seq_nr: u64,
    pub jc: u64,
    pub udata: [u64; 2],
    pub extres_list: u64,
    pub nr_extres: u16,
    pub jit_id: [u8; 2],
    pub pre_dep: [Dependency; 2],
    pub atom_number: u8,
    pub prio: u8,
    pub device_nr: u8,
    pub jobslot: u8,
    pub core_req: u32,
    pub renderpass_id: u8,
    pub padding: [u8; 7],
}

#[repr(transparent)]
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct EventCode(pub u32);

impl EventCode {
    pub const DONE: Self = Self(0x01);
}

impl fmt::Debug for EventCode {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let name = match self.0 {
            0x01 => "DONE",
            0x04 => "TERMINATED",
            0x40 => "JOB_CONFIG_FAULT",
            0x41 => "JOB_POWER_FAULT",
            0x42 => "JOB_READ_FAULT",
            0x43 => "JOB_WRITE_FAULT",
            0x44 => "JOB_AFFINITY_FAULT",
            0x48 => "JOB_BUS_FAULT",
            0x58 => "DATA_INVALID_FAULT",
            0x5a => "STATE_FAULT",
            0x60 => "OUT_OF_MEMORY",
            0x4002 => "JOB_CANCELLED",
            0x4003 => "JOB_INVALID",
            _ => "unnamed",
        };
        write!(f, "{name} ({:#x})", self.0)
    }
}

/// `base_jd_event_v2`.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct Event {
    pub code: EventCode,
    pub atom_number: u8,
    pub padding: [u8; 3],
    pub udata: [u64; 2],
}

/// `prfcnt_request_item`, whose last 24 bytes depend on `kind`.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct CounterRequest {
    kind: u16,
    version: u16,
    padding: [u8; 4],
    /// The mode, the scope, or the block's type
    choice: u8,
    /// The block's set of counters: 0 is the primary set, the only one kbase allows by default
    set: u8,
    padding_2: [u8; 6],
    /// The block's counters, one bit each. The other requests leave it at 0.
    mask: [u64; 2],
}

impl CounterRequest {
    const fn new(kind: u16, choice: u8, mask: [u64; 2]) -> Self {
        Self { kind, version: 0, padding: [0; 4], choice, set: 0, padding_2: [0; 6], mask }
    }

    /// `PRFCNT_MODE_MANUAL`: kbase only samples when it's asked to.
    pub const fn manual() -> Self {
        Self::new(0x1000, 0, [0; 2])
    }

    /// `PRFCNT_SCOPE_GLOBAL`
    pub const fn whole_gpu() -> Self {
        Self::new(0x1002, 0, [0; 2])
    }

    /// Every counter in a type of block.
    pub const fn all_of(block: u8) -> Self {
        Self::new(0x1001, block, [u64::MAX; 2])
    }

    pub const fn end() -> Self {
        Self::new(0, 0, [0; 2])
    }
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct CounterSetupIn {
    pub count: u32,
    pub size: u32,
    /// Where the `CounterRequest`s are
    pub requests: u64,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct CounterSetupOut {
    pub item_bytes: u32,
    pub buffer_bytes: u32,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub union CounterSetup {
    pub input: CounterSetupIn,
    pub output: CounterSetupOut,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct CounterCommand {
    command: u16,
    padding: [u16; 3],
    user_data: u64,
}

impl CounterCommand {
    pub const fn new(command: u16) -> Self {
        Self { command, padding: [0; 3], user_data: 0 }
    }
}

pub const COUNTER_START: u16 = 1;
/// `PRFCNT_CONTROL_CMD_SAMPLE_SYNC`
pub const COUNTER_SAMPLE: u16 = 3;

#[repr(C)]
#[derive(Clone, Copy)]
pub struct CounterSample {
    pub sequence: u64,
    /// Where its items start in the mapped buffer
    pub offset: u64,
}

const WRITE: u32 = 1;
const READ: u32 = 2;
const READ_WRITE: u32 = 3;

const KBASE: u8 = 0x80;
const COUNTERS: u8 = 0xbf;
const SYNC_FILE: u8 = b'>';

const fn opcode<T>(direction: u32, group: u8, number: u32) -> u32 {
    direction << 30 | (size_of::<T>() as u32) << 16 | (group as u32) << 8 | number
}

pub const VERSION_CHECK: u32 = opcode::<Version>(READ_WRITE, KBASE, 0);
pub const SET_FLAGS: u32 = opcode::<SetFlags>(WRITE, KBASE, 1);
pub const JOB_SUBMIT: u32 = opcode::<JobSubmit>(WRITE, KBASE, 2);
pub const GET_GPUPROPS: u32 = opcode::<GetGpuProps>(WRITE, KBASE, 3);
pub const MEM_ALLOC: u32 = opcode::<MemAlloc>(READ_WRITE, KBASE, 5);
pub const MEM_IMPORT: u32 = opcode::<MemImport>(READ_WRITE, KBASE, 22);
pub const STICKY_RESOURCE_MAP: u32 = opcode::<StickyResources>(WRITE, KBASE, 29);
pub const STICKY_RESOURCE_UNMAP: u32 = opcode::<StickyResources>(WRITE, KBASE, 30);
pub const COUNTER_SETUP: u32 = opcode::<CounterSetup>(READ_WRITE, KBASE, 57);
pub const COUNTER_COMMAND: u32 = opcode::<CounterCommand>(WRITE, COUNTERS, 0);
pub const COUNTER_GET: u32 = opcode::<CounterSample>(READ, COUNTERS, 1);
pub const COUNTER_PUT: u32 = opcode::<CounterSample>(WRITE, COUNTERS, 0x10);
pub const SYNC_FILE_INFO: u32 = opcode::<SyncFileInfo>(READ_WRITE, SYNC_FILE, 4);

#[cfg(test)]
mod tests {
    use super::*;
    use std::mem::offset_of;

    #[test]
    fn layouts_and_ioctls_match_the_kernel_headers() {
        assert_eq!(
            [VERSION_CHECK, SET_FLAGS, JOB_SUBMIT, GET_GPUPROPS, MEM_ALLOC],
            [0xc004_8000, 0x4004_8001, 0x4010_8002, 0x4010_8003, 0xc020_8005]
        );
        assert_eq!(
            [MEM_IMPORT, STICKY_RESOURCE_MAP, STICKY_RESOURCE_UNMAP],
            [0xc018_8016, 0x4010_801d, 0x4010_801e]
        );
        assert_eq!(
            [COUNTER_SETUP, COUNTER_COMMAND, COUNTER_GET, COUNTER_PUT],
            [0xc010_8039, 0x4010_bf00, 0x8010_bf01, 0x4010_bf10]
        );
        assert_eq!(size_of::<CounterRequest>(), 32);
        assert_eq!(
            [offset_of!(CounterRequest, choice), offset_of!(CounterRequest, set), offset_of!(CounterRequest, mask)],
            [8, 9, 16]
        );
        assert_eq!([offset_of!(CounterCommand, command), offset_of!(CounterCommand, user_data)], [0, 8]);
        assert_eq!(size_of::<MemImportIn>(), size_of::<MemImportOut>());
        assert_eq!([offset_of!(MemImportIn, phandle), offset_of!(MemImportIn, kind)], [8, 16]);
        assert_eq!(size_of::<Atom>(), 64);
        assert_eq!(
            [
                offset_of!(Atom, jc),
                offset_of!(Atom, udata),
                offset_of!(Atom, extres_list),
                offset_of!(Atom, nr_extres),
                offset_of!(Atom, pre_dep),
                offset_of!(Atom, atom_number),
                offset_of!(Atom, jobslot),
                offset_of!(Atom, core_req),
                offset_of!(Atom, renderpass_id),
            ],
            [8, 16, 32, 40, 44, 48, 51, 52, 56]
        );
        assert_eq!((size_of::<Fence>(), CORE_REQ_FENCE_TRIGGER), (8, 0x202));
        assert_eq!((SYNC_FILE_INFO, offset_of!(SyncFileInfo, status)), (0xc038_3e04, 32));
        assert_eq!(size_of::<Event>(), 24);
        assert_eq!([offset_of!(Event, atom_number), offset_of!(Event, udata)], [4, 8]);
    }
}
