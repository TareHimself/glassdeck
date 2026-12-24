//! The compose loop: puts each picture, key effect and label change on screen. The parts it asks keep
//! track of what was sent and how long it took; only the loop touches the compositor.

mod background;
mod key_effects;
mod progress_line;

use std::sync::mpsc::Sender;
use std::time::{Duration, Instant};

use anyhow::Result;

use crate::EFFECT_REPORT_EVERY;
use crate::effect_feed::{EffectFeed, EffectFrame};
use crate::indicator::UploadProgress;
use crate::mailbox::{FeedId, Mailboxes, ShownFrame, Taken};
use crate::platform::Compositor;
use crate::widgets::Changes;
use background::BackgroundPictures;
use key_effects::KeyEffectPictures;
use progress_line::ProgressLine;

const STATS_INTERVAL: Duration = Duration::from_secs(1);

/// `on_screen` hears each feed whose first picture has gone up, replacing what was there.
pub fn compose_loop(
    mailboxes: &Mailboxes,
    changes: &Changes,
    uploads: &UploadProgress,
    effects: &EffectFeed,
    on_screen: &Sender<FeedId>,
    mut compositor: Compositor,
) -> Result<()> {
    let mut background = BackgroundPictures::default();
    let mut key_effects = KeyEffectPictures::default();
    let mut line = ProgressLine::new(Instant::now());
    let mut stats_due = Every::new(STATS_INTERVAL);
    let mut effect_report_due = Every::new(EFFECT_REPORT_EVERY);
    // Names each picture handed to the compositor, whose outcomes come back by it
    let mut next_token = 0;

    while compositor.is_open() {
        let Taken { switches, frames, replaced } = mailboxes.take();
        let changed = changes.take();
        let effect_frame = effects.take();
        let idle = frames.is_empty() && switches.is_empty() && changed.is_empty() && effect_frame.is_none();

        if !changed.is_empty() {
            compositor.show_changes(changed)?;
        }
        background.skipped(replaced);
        for switch in switches {
            background.switch(switch);
        }
        for (feed, ShownFrame { picture, timing }) in frames {
            if background.admit(next_token, feed, timing) {
                compositor.submit(picture, next_token)?;
                next_token += 1;
            }
        }
        match effect_frame {
            Some((EffectFrame::Show(picture), timing)) => {
                key_effects.sent(next_token, timing);
                compositor.submit_effect(picture, next_token)?;
                next_token += 1;
            }
            Some((EffectFrame::Off, _)) => compositor.effects_off()?,
            None => {}
        }
        if let Some(redrawn) = line.update(Instant::now(), uploads.get(), background.waiting()) {
            compositor.show_changes(vec![redrawn])?;
        }
        compositor.commit_when_due()?;

        for outcome in compositor.poll()? {
            if key_effects.is_waiting_for(outcome) {
                if let Some(pressed_us) = key_effects.landed(outcome) {
                    effects.pressed(pressed_us);
                }
            } else if let Some(feed) = background.landed(outcome)? {
                // It's gone only at shutdown, when nobody needs to hear.
                let _ = on_screen.send(feed);
            }
        }

        if idle {
            let until_line = line.next_change().map(|at| at.saturating_duration_since(Instant::now()));
            compositor.wait(until_line.map_or(stats_due.left(), |until_line| until_line.min(stats_due.left())))?;
        }
        if effect_report_due.take().is_some() {
            for summary in [key_effects.take_summary(), compositor.take_commit_summary()].into_iter().flatten() {
                println!("{summary}");
            }
        }
        if let Some(elapsed) = stats_due.take() {
            compositor.answer_screenshot();
            if let Some(summary) = background.take_summary(elapsed) {
                println!("recv: {summary}");
                compositor.set_status(&summary);
            }
        }
    }
    Ok(())
}

/// Something done once every `interval`.
struct Every {
    interval: Duration,
    since: Instant,
}

impl Every {
    fn new(interval: Duration) -> Self {
        Self { interval, since: Instant::now() }
    }

    fn left(&self) -> Duration {
        self.interval.saturating_sub(self.since.elapsed())
    }

    /// The time since it was last done, if it's due again; and starts the next wait.
    fn take(&mut self) -> Option<Duration> {
        let elapsed = self.since.elapsed();
        (elapsed >= self.interval).then(|| {
            self.since = Instant::now();
            elapsed
        })
    }
}
