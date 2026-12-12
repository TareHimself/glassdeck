//! The thin line along the panel's bottom edge, under the space bar row where nothing else draws.
//! It fills while a file arrives, then sweeps while a new background gets ready. It only shows once
//! that has taken longer than `SHOW_AFTER`, so quick switches show nothing.

use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use glassdeck_gpu::widgets::rect::Rect;
use glassdeck_layout::{PANEL_HEIGHT, PANEL_WIDTH};

use crate::platform::Doorbell;

pub const SHOW_AFTER: Duration = Duration::from_millis(400);
/// How often a moving line is redrawn
const FRAME: Duration = Duration::from_millis(16);
const FADE_IN: Duration = Duration::from_millis(200);
const FADE_OUT: Duration = Duration::from_millis(250);
const HEIGHT: u32 = 4;
const WIDTH: u32 = PANEL_WIDTH as u32;
const COLOR: [f32; 3] = [141.0, 188.0, 255.0];
const OPACITY: f32 = 0.85;
/// The share of the width the sweep covers, and how long it takes to cross
const SWEEP_SHARE: f32 = 0.28;
const SWEEP_PERIOD: Duration = Duration::from_millis(1556);

/// How far the file arriving now has got; none when nothing is arriving.
pub struct UploadProgress {
    fraction: Mutex<Option<f32>>,
    doorbell: Arc<Doorbell>,
}

impl UploadProgress {
    pub fn new(doorbell: Arc<Doorbell>) -> Self {
        Self { fraction: Mutex::new(None), doorbell }
    }

    pub fn set(&self, fraction: Option<f32>) {
        *self.fraction.lock().expect("upload progress poisoned") = fraction;
        self.doorbell.ring();
    }

    pub fn get(&self) -> Option<f32> {
        *self.fraction.lock().expect("upload progress poisoned")
    }
}

/// What keeps the line up
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Busy {
    Idle,
    /// A file is arriving, this far through
    Uploading(f32),
    /// A new background is getting ready
    Waiting,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Indicator {
    /// When the current busy spell began
    busy_since: Option<Instant>,
    /// What the line last showed, kept while it fades out
    shape: Busy,
    /// 0 is gone, 1 fully shown
    opacity: f32,
    at: Instant,
    /// Where the sweep counts its phase from
    epoch: Instant,
}

impl Indicator {
    pub fn idle(now: Instant) -> Self {
        Self { busy_since: None, shape: Busy::Idle, opacity: 0.0, at: now, epoch: now }
    }

    /// Where the line goes, as the panel is seen.
    pub fn rect() -> Rect {
        Rect { x: 0, y: PANEL_HEIGHT as u32 - HEIGHT, w: WIDTH, h: HEIGHT }
    }

    /// The line at `now`, with `busy` keeping it up.
    pub fn advance(self, now: Instant, busy: Busy) -> Self {
        let busy_since = match busy {
            Busy::Idle => None,
            Busy::Uploading(_) | Busy::Waiting => Some(self.busy_since.unwrap_or(now)),
        };
        let wanted = busy_since.is_some_and(|since| now.saturating_duration_since(since) >= SHOW_AFTER);
        let elapsed = now.saturating_duration_since(self.at).as_secs_f32();
        let opacity = if wanted {
            (self.opacity + elapsed / FADE_IN.as_secs_f32()).min(1.0)
        } else {
            (self.opacity - elapsed / FADE_OUT.as_secs_f32()).max(0.0)
        };
        let shape = if busy == Busy::Idle { self.shape } else { busy };
        Self { busy_since, shape, opacity, at: now, epoch: self.epoch }
    }

    /// When it may next look different with nothing new arriving: none while it's gone, or shows an
    /// upload, whose progress rings the doorbell when it moves.
    pub fn next_change(self) -> Option<Instant> {
        let shown = self.opacity > 0.0;
        let fading = match self.busy_since {
            Some(_) => shown && self.opacity < 1.0,
            None => shown,
        };
        let sweeping = self.busy_since.is_some() && shown && self.shape == Busy::Waiting;
        if fading || sweeping {
            return Some(self.at + FRAME);
        }
        self.busy_since.filter(|_| !shown).map(|since| (since + SHOW_AFTER).max(self.at + FRAME))
    }

    /// What it shows; every blank line looks the same.
    pub fn look(self) -> Look {
        let (from, to) = match self.shape {
            Busy::Idle => (0.0, 0.0),
            Busy::Uploading(fraction) => (0.0, fraction.clamp(0.0, 1.0)),
            Busy::Waiting => {
                let phase = self.at.saturating_duration_since(self.epoch).as_secs_f32() % SWEEP_PERIOD.as_secs_f32() / SWEEP_PERIOD.as_secs_f32();
                let left = phase * (1.0 + SWEEP_SHARE) - SWEEP_SHARE;
                (left.max(0.0), (left + SWEEP_SHARE).min(1.0))
            }
        };
        let alpha = OPACITY * self.opacity;
        if alpha == 0.0 || from >= to { Look::BLANK } else { Look { from, to, alpha } }
    }
}

/// The line's lit span, as shares of the width, and its alpha.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Look {
    from: f32,
    to: f32,
    alpha: f32,
}

impl Look {
    pub const BLANK: Self = Self { from: 0.0, to: 0.0, alpha: 0.0 };

    /// Premultiplied ARGB, row by row, filling `Indicator::rect()`.
    pub fn pixels(self) -> Vec<u32> {
        let width = WIDTH as f32;
        let row: Vec<u32> = (0..WIDTH)
            .map(|x| {
                let (left, right) = (x as f32, x as f32 + 1.0);
                let covered = (right.min(self.to * width) - left.max(self.from * width)).clamp(0.0, 1.0);
                premultiplied(self.alpha * covered)
            })
            .collect();
        row.repeat(HEIGHT as usize)
    }
}

fn premultiplied(alpha: f32) -> u32 {
    let channel = |value: f32| (value * alpha).round() as u32;
    channel(255.0) << 24 | channel(COLOR[0]) << 16 | channel(COLOR[1]) << 8 | channel(COLOR[2])
}

#[cfg(test)]
mod tests {
    use super::*;

    const MS: fn(u64) -> Duration = Duration::from_millis;

    fn lit(indicator: Indicator) -> usize {
        indicator.look().pixels()[..WIDTH as usize].iter().filter(|&&pixel| pixel != 0).count()
    }

    #[test]
    fn a_quick_switch_shows_nothing() {
        let start = Instant::now();
        let mut line = Indicator::idle(start);
        for ms in (0..400).step_by(16) {
            line = line.advance(start + MS(ms), Busy::Waiting);
            assert_eq!(lit(line), 0, "at {ms} ms");
        }
        line = line.advance(start + MS(410), Busy::Idle);
        assert_eq!(lit(line), 0);
        assert_eq!(line.next_change(), None, "nothing is left to fade");
    }

    #[test]
    fn a_wait_wakes_once_when_the_line_may_show() {
        let start = Instant::now();
        let line = Indicator::idle(start).advance(start, Busy::Waiting);
        assert_eq!((line.look(), line.next_change()), (Look::BLANK, Some(start + SHOW_AFTER)));
        let line = line.advance(start + MS(100), Busy::Waiting);
        assert_eq!(line.next_change(), Some(start + SHOW_AFTER));
    }

    #[test]
    fn a_still_upload_needs_no_wakes() {
        let start = Instant::now();
        let mut line = Indicator::idle(start);
        for ms in (0..=700).step_by(16) {
            line = line.advance(start + MS(ms), Busy::Uploading(0.5));
        }
        let look = line.look();
        line = line.advance(start + MS(5000), Busy::Uploading(0.5));
        assert_eq!((line.look(), line.next_change()), (look, None));
        line = line.advance(start + MS(5010), Busy::Uploading(0.6));
        assert_ne!(line.look(), look);
    }

    #[test]
    fn a_line_that_is_gone_is_blank() {
        let line = Indicator::idle(Instant::now());
        assert_eq!((line.look(), line.next_change()), (Look::BLANK, None));
        assert!(Look::BLANK.pixels().iter().all(|&pixel| pixel == 0));
    }

    #[test]
    fn it_fades_in_after_the_wait_and_out_when_done() {
        let start = Instant::now();
        let mut line = Indicator::idle(start);
        for ms in (0..=700).step_by(16) {
            line = line.advance(start + MS(ms), Busy::Uploading(0.5));
        }
        assert!((line.opacity - 1.0).abs() < 1e-6);
        assert_eq!(lit(line), WIDTH as usize / 2);
        assert_eq!(line.look().pixels()[0], premultiplied(OPACITY));
        line = line.advance(start + MS(800), Busy::Idle);
        assert!(line.opacity > 0.0 && line.next_change().is_some(), "it fades out instead of vanishing");
        assert_eq!(lit(line), WIDTH as usize / 2, "it keeps its shape while it fades");
        line = line.advance(start + MS(1100), Busy::Idle);
        assert_eq!((line.opacity, lit(line), line.next_change()), (0.0, 0, None));
    }

    #[test]
    fn the_sweep_crosses_the_whole_width() {
        let start = Instant::now();
        let mut line = Indicator::idle(start).advance(start, Busy::Waiting);
        let mut lit_anywhere = vec![false; WIDTH as usize];
        for ms in (0..3200).step_by(8) {
            line = line.advance(start + MS(ms), Busy::Waiting);
            for (x, pixel) in line.look().pixels()[..WIDTH as usize].iter().enumerate() {
                lit_anywhere[x] |= *pixel != 0;
            }
            assert!(lit(line) <= (SWEEP_SHARE * WIDTH as f32) as usize + 2);
        }
        assert!(lit_anywhere.iter().all(|&lit| lit));
    }

    #[test]
    fn the_line_fills_the_bottom_rows() {
        assert_eq!(Indicator::rect(), Rect { x: 0, y: 1076, w: 1920, h: 4 });
        assert_eq!(Look::BLANK.pixels().len(), (WIDTH * HEIGHT) as usize);
    }
}
