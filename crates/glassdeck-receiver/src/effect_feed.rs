//! The key effect layer's pictures on their way to the compose loop, and how long a key press takes to
//! show.

use std::sync::{Arc, Mutex};

use crate::platform::{Doorbell, Picture};

#[cfg_attr(not(target_os = "linux"), allow(dead_code, reason = "only the keyboard's renderers show key effects"))]
pub enum EffectFrame {
    Show(Picture),
    /// Nothing to show: the layer comes off the screen
    Off,
}

/// The newest frame wins; one that's replaced before the compose loop takes it is never shown.
#[cfg_attr(not(target_os = "linux"), allow(dead_code, reason = "only the keyboard's renderers show key effects"))]
pub struct EffectFeed {
    slot: Mutex<Slot>,
    doorbell: Arc<Doorbell>,
}

#[derive(Default)]
struct Slot {
    frame: Option<EffectFrame>,
    /// When the oldest key press not yet in a shown frame went down, in Unix microseconds
    pressed_us: Option<u64>,
}

impl EffectFeed {
    pub fn new(doorbell: Arc<Doorbell>) -> Self {
        Self { slot: Mutex::new(Slot::default()), doorbell }
    }

    #[cfg_attr(not(target_os = "linux"), allow(dead_code, reason = "only the keyboard's renderers show key effects"))]
    pub fn show(&self, picture: Picture) {
        self.put(EffectFrame::Show(picture));
    }

    #[cfg_attr(not(target_os = "linux"), allow(dead_code, reason = "only the keyboard's renderers show key effects"))]
    pub fn off(&self) {
        self.put(EffectFrame::Off);
    }

    /// A key went down; the next picture shown is timed from `at_us`.
    pub fn pressed(&self, at_us: u64) {
        self.lock().pressed_us.get_or_insert(at_us);
    }

    /// The newest frame, if there's one, with the time of the key press it's the first to show.
    pub fn take(&self) -> Option<(EffectFrame, Option<u64>)> {
        let mut slot = self.lock();
        let frame = slot.frame.take()?;
        let pressed_us = match frame {
            EffectFrame::Show(_) => slot.pressed_us.take(),
            EffectFrame::Off => None,
        };
        Some((frame, pressed_us))
    }

    #[cfg_attr(not(target_os = "linux"), allow(dead_code, reason = "only the keyboard's renderers show key effects"))]
    fn put(&self, frame: EffectFrame) {
        self.lock().frame = Some(frame);
        self.doorbell.ring();
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Slot> {
        self.slot.lock().expect("effect feed poisoned")
    }
}

/// How long key presses took to reach the screen since the last report.
#[derive(Default)]
pub struct EffectTimes {
    presses: u32,
    total_us: u64,
    worst_us: u64,
}

impl EffectTimes {
    pub fn record(&mut self, took_us: u64) {
        self.presses += 1;
        self.total_us += took_us;
        self.worst_us = self.worst_us.max(took_us);
    }

    /// A line for the log, if any press was shown; and starts over.
    pub fn take_summary(&mut self) -> Option<String> {
        let times = std::mem::take(self);
        (times.presses > 0).then(|| {
            let ms = |us: u64| us as f64 / 1000.0;
            format!(
                "key effects: {} presses shown, key down to screen {:.1} ms on average, {:.1} ms at worst",
                times.presses,
                ms(times.total_us / u64::from(times.presses)),
                ms(times.worst_us)
            )
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn press_times_are_averaged_then_forgotten() {
        let mut times = EffectTimes::default();
        assert_eq!(times.take_summary(), None);
        times.record(10_000);
        times.record(30_000);
        assert_eq!(times.take_summary().as_deref(), Some("key effects: 2 presses shown, key down to screen 20.0 ms on average, 30.0 ms at worst"));
        assert_eq!(times.take_summary(), None);
    }
}
