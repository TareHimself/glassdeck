//! Not in the stock firmware: a build that keeps crashing drops the chip into its USB boot ROM,
//! which can't be overwritten, so a fixed image can be flashed without opening the keyboard.
//! Panics and watchdog timeouts count in a watchdog scratch register, which survives those
//! resets; a power-on or a healthy run clears it. What crashed survives the reset in RAM, and
//! the next start keeps it in one flash sector for the app to read.

use core::mem::MaybeUninit;
use core::sync::atomic::{AtomicBool, Ordering};

use glassdeck_scanner_proto::crash::{
    Commit, CrashKind, CrashRecord, RECORD_LEN, SourceFile, Stage,
};
use rp2040_hal::pac;

use crate::{board, storage};

const CRASHES_TO_BOOTLOADER: u32 = 3;
/// How long the loop must run before earlier crashes are forgotten.
pub const HEALTHY_AFTER_MS: u32 = 10_000;
/// Longer than any loop pass, littlefs compaction included.
pub const WATCHDOG_TIMEOUT_US: u32 = 8_000_000;
const MAGIC: u32 = 0x6C61_7300;
const COUNT_MASK: u32 = 0xFF;

const SECTOR_SIZE: u32 = 4096;
const PAGE_SIZE: usize = 256;
/// The sector just below littlefs, which holds the factory calibration and is never written
/// here. memory.x ends the image below this sector.
const CRASH_SECTOR: u32 = storage::PARTITION_OFFSET - SECTOR_SIZE;
const RUNNING_MAGIC: u32 = 0x5275_6E21;

#[repr(C)]
struct Slot {
    /// Filled by a panic or fault just before it resets the chip.
    record: [u8; RECORD_LEN],
    running_magic: u32,
    stage: u8,
    stage_started_us: u64,
}

/// In its own RAM region that neither startup nor the boot ROM writes (memory.x), so it outlives
/// the watchdog reset.
#[unsafe(link_section = ".crash_slot")]
static mut SLOT: MaybeUninit<Slot> = MaybeUninit::uninit();

/// Set by the first crash, so a crash while recording one only resets.
static CRASHING: AtomicBool = AtomicBool::new(false);

fn slot() -> *mut Slot {
    (&raw mut SLOT).cast()
}

fn watchdog() -> &'static pac::watchdog::RegisterBlock {
    // SAFETY: SCRATCH0 belongs to this module; REASON is read-only.
    unsafe { &*pac::WATCHDOG::ptr() }
}

fn crashes() -> u32 {
    let word = watchdog().scratch0().read().bits();
    if word & !COUNT_MASK == MAGIC {
        word & COUNT_MASK
    } else {
        0
    }
}

fn set_crashes(count: u32) {
    watchdog()
        .scratch0()
        .write(|w| unsafe { w.bits(MAGIC | count.min(COUNT_MASK)) });
}

fn this_build() -> Commit {
    Commit::head(env!("GLASSDECK_COMMIT"))
}

/// Call first at boot. Keeps the crash this start follows, if any, then enters the USB boot ROM
/// instead of returning after too many crashes.
pub fn boot() -> Option<CrashRecord> {
    let reason = watchdog().reason().read();
    let (count, crash) = if reason.timer().bit_is_set() {
        (crashes() + 1, hang())
    } else if reason.force().bit_is_set() {
        (crashes(), recorded_crash())
    } else {
        (0, None)
    };
    clear_slot();
    if let Some(record) = &crash {
        keep(record);
    }
    if count >= CRASHES_TO_BOOTLOADER {
        enter_usb_boot();
    }
    set_crashes(count);
    crash
}

/// What a panic or fault wrote before resetting. A damaged record reads as none: the crash
/// still counts, and there is nowhere to report it from this early.
fn recorded_crash() -> Option<CrashRecord> {
    // SAFETY: plain bytes; any value is checked by the parse.
    let bytes = unsafe { (&raw const (*slot()).record).read_volatile() };
    CrashRecord::parse(&bytes).ok().flatten()
}

/// The stage a hang stopped in, if the loop had started.
fn hang() -> Option<CrashRecord> {
    let p = slot();
    // SAFETY: plain values, checked against the magic before use.
    let (magic, stage, started_us) = unsafe {
        (
            (&raw const (*p).running_magic).read_volatile(),
            (&raw const (*p).stage).read_volatile(),
            (&raw const (*p).stage_started_us).read_volatile(),
        )
    };
    let stage = Stage::from_index(stage).filter(|_| magic == RUNNING_MAGIC)?;
    Some(CrashRecord {
        commit: this_build(),
        uptime_ms: (started_us / 1000) as u32,
        kind: CrashKind::Hang { stage },
    })
}

fn clear_slot() {
    let p = slot();
    // SAFETY: only this core touches the slot, and nothing reads it after boot.
    unsafe {
        (&raw mut (*p).record).write_volatile([0; RECORD_LEN]);
        (&raw mut (*p).running_magic).write_volatile(0);
    }
}

/// Call as each loop stage starts, so a hang names the stage it stuck in. Takes microseconds,
/// since dividing them down here would cost every loop stage a 64-bit division.
pub fn running(stage: Stage, now_us: u64) {
    let p = slot();
    // SAFETY: as in `clear_slot`.
    unsafe {
        (&raw mut (*p).stage).write_volatile(stage as u8);
        (&raw mut (*p).stage_started_us).write_volatile(now_us);
        (&raw mut (*p).running_magic).write_volatile(RUNNING_MAGIC);
    }
}

/// Writes `record` to the crash sector unless it already holds the same crash, so a crash loop
/// at one place writes once.
fn keep(record: &CrashRecord) {
    if let Ok(Some(stored)) = CrashRecord::parse(&stored_crash())
        && stored.same_crash(record)
    {
        return;
    }
    let mut page = [0xFF; PAGE_SIZE];
    page[..RECORD_LEN].copy_from_slice(&record.encode());
    // SAFETY: one sector below littlefs and past the image's end (memory.x), programmed from a
    // RAM buffer. Nothing else runs yet, so nothing reads flash while XIP is off.
    cortex_m::interrupt::free(|_| unsafe {
        rp2040_flash::flash::flash_range_erase(CRASH_SECTOR, SECTOR_SIZE, true);
        rp2040_flash::flash::flash_range_program(CRASH_SECTOR, &page, true);
    });
}

/// The crash sector's first bytes, read past the XIP cache so a fresh write shows.
pub fn stored_crash() -> [u8; RECORD_LEN] {
    let at = (storage::XIP_NOCACHE_NOALLOC + CRASH_SECTOR) as *const [u8; RECORD_LEN];
    // SAFETY: mapped flash, which is always readable.
    unsafe { at.read_volatile() }
}

/// Crashes at every start, to check that the third start in a row enters the boot ROM.
#[cfg(feature = "crash-drill")]
pub fn crash_drill() {
    panic!("crash drill");
}

pub fn mark_healthy() {
    set_crashes(0);
}

/// Clears the count and the slot first, so the next image starts fresh.
pub fn enter_usb_boot() -> ! {
    set_crashes(0);
    clear_slot();
    rp2040_hal::rom_data::reset_to_usb_boot(0, 0);
    loop {
        cortex_m::asm::nop();
    }
}

#[panic_handler]
fn panic(info: &core::panic::PanicInfo) -> ! {
    let (file, line, column) = info
        .location()
        .map_or(("", 0, 0), |at| (at.file(), at.line(), at.column()));
    crash(CrashKind::Panic {
        file: SourceFile::tail(file),
        line,
        column,
    })
}

/// A fault counts as a crash like a panic. A stack overflow can't get here (flip-link makes it
/// fault while pushing this handler's frame, which locks the core up); the watchdog resets that.
#[cortex_m_rt::exception]
unsafe fn HardFault(frame: &cortex_m_rt::ExceptionFrame) -> ! {
    crash(CrashKind::Fault {
        pc: frame.pc(),
        lr: frame.lr(),
    })
}

fn crash(kind: CrashKind) -> ! {
    cortex_m::interrupt::disable();
    if !CRASHING.load(Ordering::Relaxed) {
        CRASHING.store(true, Ordering::Relaxed);
        set_crashes(crashes() + 1);
        let record = CrashRecord {
            commit: this_build(),
            uptime_ms: board::now_ms(),
            kind,
        };
        // SAFETY: as in `clear_slot`; interrupts are off and the chip resets next.
        unsafe { (&raw mut (*slot()).record).write_volatile(record.encode()) };
    }
    // SAFETY: resetting the chip; nothing else runs.
    let psm = unsafe { &*pac::PSM::ptr() };
    psm.wdsel().write(|w| {
        unsafe { w.bits(0x0001_FFFF) }
            .xosc()
            .clear_bit()
            .rosc()
            .clear_bit()
    });
    watchdog().ctrl().write(|w| w.trigger().set_bit());
    loop {
        cortex_m::asm::nop();
    }
}
