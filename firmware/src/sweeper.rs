//! The sensor sweep on core 1, one sweep ahead of core 0's key decisions. Core 0 hands core 1 a
//! buffer through the SIO FIFO and gets the same buffer back, swept. A buffer belongs to one core
//! at a time, and only the core holding the sweep uses the ADC: core 0 only measures rest itself
//! with no sweep in flight.
//!
//! Core 1 runs only from RAM, as a flash write stalls flash for both cores.

use glassdeck_scanner_dsp::layout::SENSORS;
use rp2040_hal::multicore::{Multicore, Stack};
use rp2040_hal::pac;
use rp2040_hal::sio::SioFifo;

use crate::board::{self, Sweep};

pub type Readings = [u16; SENSORS];

/// Set in a FIFO word for a full sweep; buffer addresses are even, so bit 0 is free.
const FULL_SWEEP: u32 = 1;

static CORE1_STACK: Stack<512> = Stack::new();

#[inline(always)]
fn fifo() -> &'static pac::sio::RegisterBlock {
    // SAFETY: each core's FIFO registers are its own; after the spawn, core 0 uses them only
    // through `Sweeper` and core 1 only in `core1_main`.
    unsafe { &*pac::SIO::ptr() }
}

#[inline(always)]
fn fifo_write(word: u32) {
    while fifo().fifo_st().read().rdy().bit_is_clear() {}
    cortex_m::asm::dmb();
    fifo().fifo_wr().write(|w| unsafe { w.bits(word) });
    cortex_m::asm::sev();
}

#[inline(always)]
fn fifo_read() -> u32 {
    while fifo().fifo_st().read().vld().bit_is_clear() {}
    let word = fifo().fifo_rd().read().bits();
    cortex_m::asm::dmb();
    word
}

#[inline(never)]
#[unsafe(link_section = ".data.ram_func")]
fn core1_main() -> ! {
    loop {
        let word = fifo_read();
        let readings = (word & !FULL_SWEEP) as *mut Readings;
        let sweep = if word & FULL_SWEEP != 0 { Sweep::All } else { Sweep::Keys };
        // SAFETY: core 0 handed this buffer over and doesn't touch it until it's back.
        board::scan_sensors(unsafe { &mut *readings }, sweep);
        fifo_write(word);
    }
}

/// A sweep that core 1 has finished.
pub struct Swept {
    pub readings: &'static mut Readings,
    pub sweep: Sweep,
    /// When it was asked for, just before it began.
    pub started_us: u64,
}

struct InFlight {
    word: u32,
    sweep: Sweep,
    started_us: u64,
}

pub struct Sweeper {
    in_flight: Option<InFlight>,
}

impl Sweeper {
    pub fn spawn(psm: &mut pac::PSM, ppb: &mut pac::PPB, fifo: &mut SioFifo) -> Self {
        let mut multicore = Multicore::new(psm, ppb, fifo);
        let stack = CORE1_STACK.take().expect("taken once");
        multicore.cores()[1]
            .spawn(stack, || core1_main())
            .unwrap_or_else(|_| panic!("core 1 didn't start"));
        Self { in_flight: None }
    }

    pub fn begin(&mut self, readings: &'static mut Readings, sweep: Sweep, now_us: u64) {
        assert!(self.in_flight.is_none(), "one sweep at a time");
        let full = if sweep == Sweep::All { FULL_SWEEP } else { 0 };
        let word = readings as *mut Readings as u32 | full;
        self.in_flight = Some(InFlight {
            word,
            sweep,
            started_us: now_us,
        });
        fifo_write(word);
    }

    /// Waits for the sweep in flight, if any. Once this returns, core 1 is idle and the ADC free.
    pub fn finish(&mut self) -> Option<Swept> {
        let sent = self.in_flight.take()?;
        let word = fifo_read();
        assert_eq!(word, sent.word, "core 1 returns the buffer it was given");
        Some(Swept {
            // SAFETY: core 1 has handed the buffer back; it came from a `&'static mut`.
            readings: unsafe { &mut *((word & !FULL_SWEEP) as *mut Readings) },
            sweep: sent.sweep,
            started_us: sent.started_us,
        })
    }
}
