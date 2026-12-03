//! How much stack has been used: `paint` fills the free stack at boot, and stack that was
//! ever used has lost the paint.

use core::ptr::addr_of;

const PAINT: u32 = 0xcccc_cccc;
const RAM_START: usize = 0x2000_0000;
/// Room for `paint`'s own frame, left unpainted below the stack pointer.
const PAINT_MARGIN: usize = 64;

unsafe extern "C" {
    static _stack_start: u32;
    static __sdata: u32;
    static __ebss: u32;
}

fn top() -> usize {
    addr_of!(_stack_start) as usize
}

/// flip-link puts the stack below the data, down to the start of RAM; without it, the stack
/// runs down to the end of the statics.
fn bottom() -> usize {
    let (data, ebss) = (addr_of!(__sdata) as usize, addr_of!(__ebss) as usize);
    if top() <= data { RAM_START } else { ebss }
}

pub fn size() -> usize {
    top() - bottom()
}

/// Call first in main, before anything deep runs.
pub fn paint() {
    let below_frame = cortex_m::register::msp::read() as usize - PAINT_MARGIN;
    let mut p = bottom() as *mut u32;
    while (p as usize) < below_frame {
        // SAFETY: free stack below the caller's frame; nothing lives there yet.
        unsafe {
            p.write_volatile(PAINT);
            p = p.add(1);
        }
    }
}

/// The most stack used since boot. Reads up to the whole free stack, so call it rarely.
pub fn used() -> usize {
    let top = top();
    let mut p = bottom() as *const u32;
    // SAFETY: reads within the stack region.
    while (p as usize) < top && unsafe { p.read_volatile() } == PAINT {
        p = unsafe { p.add(1) };
    }
    top - p as usize
}
