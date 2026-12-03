//! A sampling profiler, built only with the `profile` feature. While a program has the USB serial
//! port open, SysTick notes where the CPU is about 2000 times a second; once `SAMPLES` are taken,
//! they go out on the port as `pc <address>` lines, and `profile done` after the last.

use core::fmt::Write;
use core::ptr::addr_of_mut;
use core::sync::atomic::{AtomicUsize, Ordering};

use cortex_m::peripheral::{SYST, syst::SystClkSource};

use crate::timing::Outbox;

const SAMPLES: usize = 4096;
/// Not a divisor of the loop's length, so samples don't lock onto one part of it.
const PERIOD_CYCLES: u32 = 62_497;

static mut PCS: [u32; SAMPLES] = [0; SAMPLES];
static TAKEN: AtomicUsize = AtomicUsize::new(0);

// The interrupted code's PC sits 24 bytes into the frame the CPU pushed; the loop runs on MSP.
core::arch::global_asm!(
    ".section .text.SysTick,\"ax\",%progbits",
    ".global SysTick",
    ".type SysTick,%function",
    ".thumb_func",
    "SysTick:",
    "mov r0, sp",
    "ldr r0, [r0, #24]",
    "ldr r1, =record_sample",
    "bx r1",
    ".ltorg",
);

#[unsafe(no_mangle)]
extern "C" fn record_sample(pc: u32) {
    let i = TAKEN.load(Ordering::Relaxed);
    if i < SAMPLES {
        // SAFETY: only this interrupt writes PCS, and `Profiler` reads it only once TAKEN is full.
        unsafe { (*addr_of_mut!(PCS))[i] = pc };
        TAKEN.store(i + 1, Ordering::Relaxed);
    }
}

pub struct Profiler {
    sent: usize,
    was_open: bool,
}

impl Profiler {
    pub fn start(mut syst: SYST) -> Self {
        syst.set_clock_source(SystClkSource::Core);
        syst.set_reload(PERIOD_CYCLES);
        syst.clear_current();
        syst.enable_interrupt();
        syst.enable_counter();
        TAKEN.store(SAMPLES, Ordering::Relaxed);
        Self {
            sent: SAMPLES,
            was_open: false,
        }
    }

    /// Starts a fresh run each time the port opens, and sends finished samples a few at a time.
    pub fn step(&mut self, port_open: bool, out: &mut Outbox) {
        if port_open && !self.was_open {
            self.sent = 0;
            TAKEN.store(0, Ordering::Relaxed);
        }
        self.was_open = port_open;
        if !port_open || self.sent == SAMPLES || TAKEN.load(Ordering::Relaxed) < SAMPLES {
            return;
        }
        if out.next_packet().is_some() {
            return;
        }
        // SAFETY: TAKEN is full, so the interrupt no longer writes PCS.
        let pcs = unsafe { &*addr_of_mut!(PCS) };
        let end = (self.sent + 16).min(SAMPLES);
        for &pc in &pcs[self.sent..end] {
            let _ = write!(out, "pc {pc:08x}\r\n");
        }
        self.sent = end;
        if self.sent == SAMPLES {
            let _ = write!(out, "profile done\r\n");
        }
    }
}
