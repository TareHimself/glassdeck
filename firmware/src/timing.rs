//! Where main-loop time goes: each pass is split into stages, and once a second the averages and
//! worst cases are written to the USB serial port while a program has it open.

use core::fmt::Write;

use rp2040_hal::pac;

/// The parts of a main-loop pass, in the order they run.
#[derive(Clone, Copy)]
pub enum Stage {
    /// USB polling, commands and serial-link replies.
    Usb,
    Sweep,
    /// Keyframe detection, and a rest measurement when a frame attaches.
    Frame,
    /// `process_scan`: travel, key decisions, keymap and the HID report.
    Scan,
    /// `finish_scan`: drift, recovery and idle re-learning, and any flash saves.
    Finish,
    Hid,
    /// Key-state and sensor messages to the keyboard's computer.
    Link,
}

const STAGES: usize = 7;
const NAMES: [&str; STAGES] = ["usb", "sweep", "frame", "scan", "finish", "hid", "link"];

/// One pass's stage times. Each [`PassClock::end`] closes a stage and starts the next.
pub struct PassClock {
    last_us: u64,
    stage_us: [u32; STAGES],
}

impl PassClock {
    pub fn start(now_us: u64) -> Self {
        Self {
            last_us: now_us,
            stage_us: [0; STAGES],
        }
    }

    pub fn end(&mut self, stage: Stage, now_us: u64) {
        self.stage_us[stage as usize] += (now_us - self.last_us) as u32;
        self.last_us = now_us;
    }
}

/// The figures for the second so far.
#[derive(Default)]
pub struct LoopTiming {
    passes: u32,
    total_us: u64,
    max_us: u32,
    stage_total_us: [u64; STAGES],
    stage_max_us: [u32; STAGES],
    started_ms: u32,
}

impl LoopTiming {
    pub fn new(now_ms: u32) -> Self {
        Self {
            started_ms: now_ms,
            ..Self::default()
        }
    }

    pub fn record(&mut self, pass: &PassClock) {
        let us: u32 = pass.stage_us.iter().sum();
        self.passes += 1;
        self.total_us += us as u64;
        self.max_us = self.max_us.max(us);
        for (i, &stage) in pass.stage_us.iter().enumerate() {
            self.stage_total_us[i] += stage as u64;
            self.stage_max_us[i] = self.stage_max_us[i].max(stage);
        }
    }

    /// Once a second, writes that second's lines to `out`, if given and done with the last
    /// ones, and starts a fresh count.
    pub fn report(&mut self, now_ms: u32, out: Option<&mut Outbox>) {
        if now_ms.wrapping_sub(self.started_ms) < 1000 || self.passes == 0 {
            return;
        }
        if let Some(out) = out.filter(|out| out.is_empty()) {
            let passes = self.passes as u64;
            let hits = take_cache_hits_permille();
            let _ = write!(
                out,
                "loop {}/s avg {}us max {}us cache {}.{}% stack {}/{}\r\navg",
                self.passes,
                self.total_us / passes,
                self.max_us,
                hits / 10,
                hits % 10,
                crate::stack::used(),
                crate::stack::size()
            );
            for (name, total) in NAMES.iter().zip(self.stage_total_us) {
                let _ = write!(out, " {name} {}", total / passes);
            }
            let _ = write!(out, "\r\nmax");
            for (name, max) in NAMES.iter().zip(self.stage_max_us) {
                let _ = write!(out, " {name} {max}");
            }
            let _ = write!(out, "\r\n");
        }
        *self = Self::new(now_ms);
    }
}

/// The flash cache's hits per thousand reads since the last call; starts a new count.
fn take_cache_hits_permille() -> u64 {
    // SAFETY: the cache counters are only read and cleared here.
    let xip = unsafe { &*pac::XIP_CTRL::ptr() };
    let hits = xip.ctr_hit().read().bits() as u64;
    let reads = xip.ctr_acc().read().bits() as u64;
    // Any write clears a counter.
    xip.ctr_hit().write(|w| unsafe { w.bits(0) });
    xip.ctr_acc().write(|w| unsafe { w.bits(0) });
    (hits * 1000).checked_div(reads).unwrap_or(1000)
}

/// Text waiting for the serial port, sent a packet at a time. Text that doesn't fit is cut off.
pub struct Outbox {
    bytes: [u8; 256],
    len: usize,
    sent: usize,
}

impl Outbox {
    pub const fn new() -> Self {
        Self {
            bytes: [0; 256],
            len: 0,
            sent: 0,
        }
    }

    fn is_empty(&self) -> bool {
        self.sent == self.len
    }

    /// The next packet's worth of text, if any.
    pub fn next_packet(&self) -> Option<&[u8]> {
        (!self.is_empty()).then(|| &self.bytes[self.sent..self.len.min(self.sent + 64)])
    }

    pub fn mark_sent(&mut self, n: usize) {
        self.sent += n;
        if self.is_empty() {
            self.clear();
        }
    }

    pub fn clear(&mut self) {
        self.len = 0;
        self.sent = 0;
    }
}

impl Write for Outbox {
    fn write_str(&mut self, s: &str) -> core::fmt::Result {
        let room = self.bytes.len() - self.len;
        let n = s.len().min(room);
        self.bytes[self.len..self.len + n].copy_from_slice(&s.as_bytes()[..n]);
        self.len += n;
        if n < s.len() {
            Err(core::fmt::Error)
        } else {
            Ok(())
        }
    }
}
