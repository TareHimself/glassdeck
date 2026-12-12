//! When a renderer starts its next frame: at its frame rate, and, once the receiver says when one of its
//! frames reached the screen, lined up with the display's vblanks.

use std::time::{Duration, Instant};

/// The display's vblanks, from one a frame of ours was shown at.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Vblanks {
    at: Instant,
    every: Duration,
}

impl Vblanks {
    /// `None` when `every` is zero.
    pub fn new(at: Instant, every: Duration) -> Option<Self> {
        (!every.is_zero()).then_some(Self { at, every })
    }

    /// The first vblank at or after `time`.
    fn first_from(self, time: Instant) -> Instant {
        let every = self.every_ns();
        self.vblank(-(-self.offset_ns(time)).div_euclid(every))
    }

    /// The vblank closest to `time`.
    fn nearest(self, time: Instant) -> Instant {
        let every = self.every_ns();
        self.vblank((2 * self.offset_ns(time) + every).div_euclid(2 * every))
    }

    fn every_ns(self) -> i128 {
        self.every.as_nanos() as i128
    }

    fn offset_ns(self, time: Instant) -> i128 {
        match time.checked_duration_since(self.at) {
            Some(after) => after.as_nanos() as i128,
            None => -((self.at - time).as_nanos() as i128),
        }
    }

    fn vblank(self, index: i128) -> Instant {
        let offset = Duration::from_nanos((index.unsigned_abs() * self.every.as_nanos()) as u64);
        if index >= 0 { self.at + offset } else { self.at - offset }
    }
}

pub struct Pacing {
    interval: Duration,
    /// When the next frame is due by the frame rate alone
    due: Instant,
    display: Option<Lined>,
}

/// The display's vblanks, and the latest one a frame of ours was shown at or aimed for.
#[derive(Clone, Copy)]
struct Lined {
    vblanks: Vblanks,
    last: Instant,
}

impl Lined {
    /// The first vblank a frame due at `due` may show at, after the one the last frame aimed for.
    fn aim(self, due: Instant) -> Instant {
        self.vblanks.first_from(due).max(self.last + self.vblanks.every)
    }
}

impl Pacing {
    /// `interval`: between frames, at the frame rate.
    pub fn new(interval: Duration, now: Instant) -> Self {
        Self { interval, due: now, display: None }
    }

    /// When the next frame starts: when it's due, or, lined up with the display, a vblank before the
    /// one it aims for, so a frame drawn within a vblank shows right then.
    pub fn next_start(&self) -> Instant {
        match self.display {
            None => self.due,
            Some(lined) => lined.aim(self.due) - lined.vblanks.every,
        }
    }

    /// A frame starts drawing at `now`. One that starts more than half a vblank late shows a vblank later.
    pub fn frame_started(&mut self, now: Instant) {
        if let Some(lined) = &mut self.display {
            lined.last = lined.aim(self.due).max(lined.vblanks.nearest(now + lined.vblanks.every));
        }
        self.due = (self.due + self.interval).max(now);
    }

    /// A frame of ours reached the screen at the vblank `vblanks` starts from.
    pub fn shown(&mut self, vblanks: Vblanks) {
        let last = self.display.map_or(vblanks.at, |lined| lined.last.max(vblanks.at));
        self.display = Some(Lined { vblanks, last });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const VBLANK: Duration = Duration::from_nanos(16_666_667);

    fn ms(ms: f64) -> Duration {
        Duration::from_secs_f64(ms / 1000.0)
    }

    /// Starts `frames` frames each at its planned start, and returns their starts and the vblanks they
    /// aimed for, from `t0`.
    fn run(pacing: &mut Pacing, t0: Instant, frames: usize) -> Vec<(Duration, Duration)> {
        (0..frames)
            .map(|_| {
                let start = pacing.next_start();
                pacing.frame_started(start);
                let aimed = pacing.display.expect("lined up").last;
                (start - t0, aimed - t0)
            })
            .collect()
    }

    #[test]
    fn vblanks_are_found_either_side_of_the_one_seen() {
        let t0 = Instant::now();
        let vblanks = Vblanks::new(t0 + ms(100.0), ms(10.0)).unwrap();
        assert_eq!(vblanks.first_from(t0 + ms(100.0)), t0 + ms(100.0));
        assert_eq!(vblanks.first_from(t0 + ms(101.0)), t0 + ms(110.0));
        assert_eq!(vblanks.first_from(t0 + ms(85.0)), t0 + ms(90.0));
        assert_eq!(vblanks.first_from(t0 + ms(80.0)), t0 + ms(80.0));
        assert_eq!(vblanks.nearest(t0 + ms(104.0)), t0 + ms(100.0));
        assert_eq!(vblanks.nearest(t0 + ms(106.0)), t0 + ms(110.0));
        assert_eq!(vblanks.nearest(t0 + ms(94.0)), t0 + ms(90.0));
        assert_eq!(Vblanks::new(t0, Duration::ZERO), None);
    }

    #[test]
    fn frames_follow_the_frame_rate_until_one_is_shown() {
        let t0 = Instant::now();
        let mut pacing = Pacing::new(ms(33.0), t0);
        assert_eq!(pacing.next_start(), t0);
        pacing.frame_started(t0);
        assert_eq!(pacing.next_start(), t0 + ms(33.0));
        pacing.frame_started(t0 + ms(40.0));
        assert_eq!(pacing.next_start(), t0 + ms(66.0));
        pacing.frame_started(t0 + ms(200.0));
        assert_eq!(pacing.next_start(), t0 + ms(200.0));
    }

    #[test]
    fn thirty_frames_a_second_show_every_other_vblank_each_drawn_a_vblank_ahead() {
        let t0 = Instant::now();
        let mut pacing = Pacing::new(Duration::from_secs(1) / 30, t0);
        pacing.frame_started(t0);
        pacing.shown(Vblanks::new(t0 + ms(10.0), VBLANK).unwrap());
        let frames = run(&mut pacing, t0, 60);
        for (start, aimed) in &frames {
            assert_eq!(*aimed, *start + VBLANK);
        }
        for pair in frames.windows(2) {
            assert_eq!(pair[1].1 - pair[0].1, 2 * VBLANK);
        }
    }

    #[test]
    fn a_frame_a_vblank_never_aims_two_frames_at_one_vblank() {
        let t0 = Instant::now();
        // A display a little slower than the frame rate: by the frame rate alone, two frames would
        // sometimes fall in one vblank.
        let mut pacing = Pacing::new(VBLANK, t0);
        pacing.frame_started(t0);
        pacing.shown(Vblanks::new(t0 + ms(3.0), VBLANK + ms(0.05)).unwrap());
        let frames = run(&mut pacing, t0, 600);
        for pair in frames.windows(2) {
            assert_eq!(pair[1].1 - pair[0].1, VBLANK + ms(0.05));
        }
    }

    #[test]
    fn twenty_four_frames_a_second_keep_their_rate_over_sixty_vblanks() {
        let t0 = Instant::now();
        let mut pacing = Pacing::new(Duration::from_secs(1) / 24, t0);
        pacing.frame_started(t0);
        pacing.shown(Vblanks::new(t0 + ms(1.0), VBLANK).unwrap());
        let frames = run(&mut pacing, t0, 24);
        let gaps: Vec<u32> = frames.windows(2).map(|pair| ((pair[1].1 - pair[0].1).as_secs_f64() / VBLANK.as_secs_f64()).round() as u32).collect();
        assert!(gaps.iter().all(|gap| *gap == 2 || *gap == 3), "{gaps:?}");
        assert_eq!(gaps.iter().sum::<u32>(), 57, "23 frames after the first span 57.5 vblanks at 24 a second");
    }

    #[test]
    fn a_frame_started_late_aims_a_vblank_later_and_the_next_keeps_to_the_frame_rate() {
        let t0 = Instant::now();
        let mut pacing = Pacing::new(Duration::from_secs(1) / 30, t0);
        pacing.frame_started(t0);
        pacing.shown(Vblanks::new(t0, VBLANK).unwrap());
        let start = pacing.next_start();
        assert_eq!(start, t0 + VBLANK);
        pacing.frame_started(start + ms(10.0));
        assert_eq!(pacing.display.unwrap().last, t0 + 3 * VBLANK);
        assert_eq!(pacing.next_start(), t0 + 3 * VBLANK);
    }

    #[test]
    fn a_shown_frame_never_pulls_the_next_aim_back() {
        let t0 = Instant::now();
        let mut pacing = Pacing::new(VBLANK, t0);
        pacing.frame_started(t0);
        pacing.shown(Vblanks::new(t0 + VBLANK, VBLANK).unwrap());
        pacing.frame_started(pacing.next_start());
        let aimed = pacing.display.unwrap().last;
        // The frame before it reaches the screen only now.
        pacing.shown(Vblanks::new(t0 + VBLANK, VBLANK).unwrap());
        assert_eq!(pacing.display.unwrap().last, aimed);
    }
}
