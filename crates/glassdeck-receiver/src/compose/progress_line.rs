//! The line along the bottom that shows an upload, or a wait for a new background.

use std::time::Instant;

use crate::indicator::{Busy, Indicator, Look};
use crate::widgets::Change;

pub struct ProgressLine {
    indicator: Indicator,
    on_panel: Look,
}

impl ProgressLine {
    pub fn new(now: Instant) -> Self {
        Self { indicator: Indicator::idle(now), on_panel: Look::BLANK }
    }

    /// Moves the line on to `now`. Gives what to draw when it looks different.
    pub fn update(&mut self, now: Instant, uploaded: Option<f32>, waiting: bool) -> Option<Change> {
        let busy = match uploaded {
            Some(fraction) => Busy::Uploading(fraction),
            None if waiting => Busy::Waiting,
            None => Busy::Idle,
        };
        self.indicator = self.indicator.advance(now, busy);
        let look = self.indicator.look();
        (look != self.on_panel).then(|| {
            self.on_panel = look;
            Change::Label { at: Indicator::rect(), pixels: look.pixels() }
        })
    }

    /// When it may next look different with nothing new arriving.
    pub fn next_change(&self) -> Option<Instant> {
        self.indicator.next_change()
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;

    #[test]
    fn its_drawn_only_when_it_looks_different() {
        let start = Instant::now();
        let mut line = ProgressLine::new(start);
        assert!(line.update(start, None, false).is_none(), "there's nothing to show");

        let mut now = start;
        let mut upload = |fraction| {
            now += Duration::from_secs(2);
            line.update(now, Some(fraction), false).is_some()
        };
        upload(0.5);
        assert!(upload(0.5), "it fades in after a moment");
        assert!(!upload(0.5), "it looks the same");
        assert!(upload(0.6));
    }
}
