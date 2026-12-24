//! The key effect layer's pictures on their way to the compose loop, and how long a key press takes to
//! show.

use std::sync::{Arc, Mutex};

use glassdeck_proto::unix_micros;

use crate::platform::{Doorbell, Picture};

#[cfg_attr(not(target_os = "linux"), allow(dead_code, reason = "only the keyboard's renderers show key effects"))]
pub enum EffectFrame {
    Show(Picture),
    /// Nothing to show: the layer comes off the screen
    Off,
}

pub struct EffectTiming {
    /// When the key press this picture is the first to show went down, in Unix microseconds
    pub pressed_us: Option<u64>,
    /// When the picture was handed over
    pub handed_us: u64,
}

/// The newest frame wins; one that's replaced before the compose loop takes it is never shown.
#[cfg_attr(not(target_os = "linux"), allow(dead_code, reason = "only the keyboard's renderers show key effects"))]
pub struct EffectFeed {
    slot: Mutex<Slot>,
    doorbell: Arc<Doorbell>,
}

#[derive(Default)]
struct Slot {
    /// With when it was handed over, in Unix microseconds
    frame: Option<(EffectFrame, u64)>,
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

    /// The newest frame, if there's one.
    pub fn take(&self) -> Option<(EffectFrame, EffectTiming)> {
        let mut slot = self.lock();
        let (frame, handed_us) = slot.frame.take()?;
        let pressed_us = match frame {
            EffectFrame::Show(_) => slot.pressed_us.take(),
            EffectFrame::Off => None,
        };
        Some((frame, EffectTiming { pressed_us, handed_us }))
    }

    #[cfg_attr(not(target_os = "linux"), allow(dead_code, reason = "only the keyboard's renderers show key effects"))]
    fn put(&self, frame: EffectFrame) {
        self.lock().frame = Some((frame, unix_micros()));
        self.doorbell.ring();
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Slot> {
        self.slot.lock().expect("effect feed poisoned")
    }
}

/// Some durations' count, average and worst.
#[derive(Default)]
struct Durations {
    count: u32,
    total_us: u64,
    worst_us: u64,
}

impl Durations {
    fn record(&mut self, took_us: u64) {
        self.count += 1;
        self.total_us += took_us;
        self.worst_us = self.worst_us.max(took_us);
    }

    fn describe(&self) -> String {
        let ms = |us: u64| us as f64 / 1000.0;
        format!("{:.1} ms on average, {:.1} ms at worst", ms(self.total_us / u64::from(self.count.max(1))), ms(self.worst_us))
    }
}

/// How long key presses, and key effect frames once handed over, took to reach the screen since the
/// last report.
#[derive(Default)]
pub struct EffectTimes {
    presses: Durations,
    frames: Durations,
}

impl EffectTimes {
    pub fn record_press(&mut self, took_us: u64) {
        self.presses.record(took_us);
    }

    pub fn record_frame(&mut self, took_us: u64) {
        self.frames.record(took_us);
    }

    /// A line for the log, if any press was shown; and starts over.
    pub fn take_summary(&mut self) -> Option<String> {
        let times = std::mem::take(self);
        (times.presses.count > 0).then(|| {
            format!(
                "key effects: {} presses shown, key down to screen {}; {} frames, handed over to screen {}",
                times.presses.count,
                times.presses.describe(),
                times.frames.count,
                times.frames.describe()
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
        times.record_frame(5_000);
        assert_eq!(times.take_summary(), None, "only frames shown, no press");
        times.record_press(10_000);
        times.record_press(30_000);
        times.record_frame(16_000);
        times.record_frame(18_000);
        let summary = times.take_summary();
        assert_eq!(
            summary.as_deref(),
            Some("key effects: 2 presses shown, key down to screen 20.0 ms on average, 30.0 ms at worst; 2 frames, handed over to screen 17.0 ms on average, 18.0 ms at worst")
        );
        assert_eq!(times.take_summary(), None);
    }
}
