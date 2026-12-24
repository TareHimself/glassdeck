//! The compose loop: puts each picture, key effect frame and label change on screen, and times them.

use std::collections::HashMap;
use std::sync::mpsc::Sender;
use std::time::{Duration, Instant};

use anyhow::{Context, Result};

use crate::EFFECT_REPORT_EVERY;
use crate::effect_feed::{EffectFeed, EffectFrame, EffectTimes};
use crate::handover::{self, Handover};
use crate::indicator::{Busy, Indicator, Look, UploadProgress};
use crate::mailbox::{FeedId, Mailboxes, ShownFrame, Taken, Timing};
use crate::platform::Compositor;
use crate::presentation::Outcome;
use crate::stats::{FrameTimes, LatencyStats};
use crate::widgets::{Change, Changes};

const STATS_INTERVAL: Duration = Duration::from_secs(1);

/// `on_screen` hears each feed whose first picture has gone up, replacing what was there.
pub fn compose_loop(
    mailboxes: &Mailboxes,
    changes: &Changes,
    uploads: &UploadProgress,
    effects: &EffectFeed,
    on_screen: &Sender<FeedId>,
    compositor: Compositor,
) -> Result<()> {
    let mut composer = Composer::new(effects, on_screen, compositor);
    while composer.compositor.is_open() {
        let Taken { switches, frames, replaced } = mailboxes.take();
        composer.stats = composer.stats.replaced(replaced);
        let changed = changes.take();
        let effect_frame = effects.take();
        let idle = frames.is_empty() && switches.is_empty() && changed.is_empty() && effect_frame.is_none();
        if !changed.is_empty() {
            composer.compositor.show_changes(changed)?;
        }
        for event in switches {
            composer.feeds = handover::step(composer.feeds, event).handover;
        }
        for (feed, frame) in frames {
            composer.show_picture(feed, frame)?;
        }
        if let Some((frame, pressed_us, handed_us)) = effect_frame {
            composer.show_effect(frame, EffectTiming { pressed_us, handed_us })?;
        }
        composer.show_line(uploads.get())?;
        composer.compositor.commit_when_due()?;
        for outcome in composer.compositor.poll()? {
            composer.record(outcome)?;
        }
        if idle {
            composer.wait()?;
        }
        composer.report();
    }
    Ok(())
}

/// When the key press a key effect picture is the first to show went down, and when the picture was
/// handed over.
struct EffectTiming {
    pressed_us: Option<u64>,
    handed_us: u64,
}

struct Composer<'a> {
    effects: &'a EffectFeed,
    on_screen: &'a Sender<FeedId>,
    compositor: Compositor,
    stats: LatencyStats,
    stats_since: Instant,
    in_flight: HashMap<u64, (FeedId, Timing)>,
    next_token: u64,
    feeds: Handover<FeedId>,
    line: Indicator,
    line_on_panel: Look,
    effects_in_flight: HashMap<u64, EffectTiming>,
    effect_times: EffectTimes,
    effect_report_since: Instant,
}

impl<'a> Composer<'a> {
    fn new(effects: &'a EffectFeed, on_screen: &'a Sender<FeedId>, compositor: Compositor) -> Self {
        let now = Instant::now();
        Self {
            effects,
            on_screen,
            compositor,
            stats: LatencyStats::default(),
            stats_since: now,
            in_flight: HashMap::new(),
            next_token: 0,
            feeds: Handover::default(),
            line: Indicator::idle(now),
            line_on_panel: Look::BLANK,
            effects_in_flight: HashMap::new(),
            effect_times: EffectTimes::default(),
            effect_report_since: now,
        }
    }

    fn show_picture(&mut self, feed: FeedId, ShownFrame { picture, timing }: ShownFrame) -> Result<()> {
        let step = handover::step(self.feeds, handover::Event::Picture(feed));
        self.feeds = step.handover;
        match step.effect {
            Some(handover::Effect::Show | handover::Effect::TakeOver) => {}
            Some(handover::Effect::Drop | handover::Effect::Up) | None => return Ok(()),
        }
        self.in_flight.insert(self.next_token, (feed, timing));
        self.compositor.submit(picture, self.next_token)?;
        self.next_token += 1;
        Ok(())
    }

    fn show_effect(&mut self, frame: EffectFrame, timing: EffectTiming) -> Result<()> {
        match frame {
            EffectFrame::Show(picture) => {
                self.effects_in_flight.insert(self.next_token, timing);
                self.compositor.submit_effect(picture, self.next_token)?;
                self.next_token += 1;
                Ok(())
            }
            EffectFrame::Off => self.compositor.effects_off(),
        }
    }

    /// Moves the line along the bottom on, and redraws it only when it looks different.
    fn show_line(&mut self, uploading: Option<f32>) -> Result<()> {
        let busy = match uploading {
            Some(fraction) => Busy::Uploading(fraction),
            None if self.feeds.waiting() => Busy::Waiting,
            None => Busy::Idle,
        };
        self.line = self.line.advance(Instant::now(), busy);
        let look = self.line.look();
        if look != self.line_on_panel {
            self.compositor.show_changes(vec![Change::Label { at: Indicator::rect(), pixels: look.pixels() }])?;
            self.line_on_panel = look;
        }
        Ok(())
    }

    fn record(&mut self, outcome: Outcome) -> Result<()> {
        let (Outcome::Presented { token, .. } | Outcome::Dropped { token }) = outcome;
        if let Some(timing) = self.effects_in_flight.remove(&token) {
            self.record_effect(outcome, timing);
            return Ok(());
        }
        match outcome {
            Outcome::Presented { token, at_us } => self.record_presented(token, at_us),
            Outcome::Dropped { token } => {
                self.in_flight.remove(&token);
                self.stats = self.stats.replaced(1);
                Ok(())
            }
        }
    }

    fn record_effect(&mut self, outcome: Outcome, EffectTiming { pressed_us, handed_us }: EffectTiming) {
        match (outcome, pressed_us) {
            (Outcome::Presented { at_us, .. }, pressed_us) => {
                self.effect_times.record_frame(at_us.saturating_sub(handed_us));
                if let Some(pressed_us) = pressed_us {
                    self.effect_times.record_press(at_us.saturating_sub(pressed_us));
                }
            }
            // The next picture shown shows the press instead.
            (Outcome::Dropped { .. }, Some(pressed_us)) => self.effects.pressed(pressed_us),
            (Outcome::Dropped { .. }, None) => {}
        }
    }

    fn record_presented(&mut self, token: u64, at_us: u64) -> Result<()> {
        let (feed, timing) = self.in_flight.remove(&token).context("presented an unknown picture")?;
        let step = handover::step(self.feeds, handover::Event::Presented(feed));
        self.feeds = step.handover;
        if step.effect == Some(handover::Effect::Up) {
            // It's gone only at shutdown, when nobody needs to hear.
            let _ = self.on_screen.send(feed);
        }
        self.stats = match timing {
            Timing::Live { capture_us, received_us, decoded_us } => {
                self.stats.record(FrameTimes { capture_us, received_us, decoded_us, displayed_us: at_us })
            }
            Timing::Paced { late_us } => self.stats.record_paced(late_us),
        };
        Ok(())
    }

    /// Until something new arrives, the line changes, or the next stats are due.
    fn wait(&mut self) -> Result<()> {
        let until_stats = STATS_INTERVAL.saturating_sub(self.stats_since.elapsed());
        let until_line = self.line.next_change().map(|at| at.saturating_duration_since(Instant::now()));
        self.compositor.wait(until_line.map_or(until_stats, |until_line| until_line.min(until_stats)))
    }

    fn report(&mut self) {
        if self.effect_report_since.elapsed() >= EFFECT_REPORT_EVERY {
            if let Some(summary) = self.effect_times.take_summary() {
                println!("{summary}");
            }
            if let Some(summary) = self.compositor.take_commit_summary() {
                println!("{summary}");
            }
            self.effect_report_since = Instant::now();
        }
        if self.stats_since.elapsed() >= STATS_INTERVAL {
            self.compositor.answer_screenshot();
            if let Some(summary) = self.stats.summary(self.stats_since.elapsed().as_secs_f64()) {
                println!("recv: {summary}");
                self.compositor.set_status(&summary);
            }
            self.stats = LatencyStats::default();
            self.stats_since = Instant::now();
        }
    }
}
