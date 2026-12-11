use std::sync::{Arc, Mutex, Weak};
use std::time::Instant;

use crate::handover::Event;
use crate::platform::{Doorbell, Picture};

pub enum Timing {
    Live { capture_us: u64, received_us: u64, decoded_us: u64 },
    Paced { late_us: u64 },
}

pub struct ShownFrame {
    pub picture: Picture,
    pub timing: Timing,
}

/// One source of pictures: a background, the built-in canvas, or a stream.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct FeedId(u64);

#[cfg(test)]
impl FeedId {
    pub fn for_test(id: u64) -> Self {
        Self(id)
    }
}

/// One feed's newest picture, so a slow display skips its frames instead of falling behind.
pub struct Mailbox {
    feed: FeedId,
    slot: Mutex<Slot>,
    doorbell: Arc<Doorbell>,
}

#[derive(Default)]
struct Slot {
    frame: Option<ShownFrame>,
    replaced: u32,
    last_put: Option<Instant>,
}

impl Mailbox {
    pub fn feed(&self) -> FeedId {
        self.feed
    }

    pub fn put(&self, frame: ShownFrame) {
        let mut slot = self.lock();
        if slot.frame.replace(frame).is_some() {
            slot.replaced += 1;
        }
        slot.last_put = Some(Instant::now());
        drop(slot);
        self.doorbell.ring();
    }

    /// When its newest picture came, if one has.
    pub fn last_put(&self) -> Option<Instant> {
        self.lock().last_put
    }

    fn take(&self) -> (Option<ShownFrame>, u32) {
        let mut slot = self.lock();
        (slot.frame.take(), std::mem::take(&mut slot.replaced))
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Slot> {
        self.slot.lock().expect("mailbox poisoned")
    }
}

/// What the compose loop takes each time round.
pub struct Taken {
    /// Feeds to take over the screen once they have a picture, or the end of a wait, oldest first.
    /// A feed's came before any of its pictures.
    pub switches: Vec<Event<FeedId>>,
    pub frames: Vec<(FeedId, ShownFrame)>,
    /// Pictures replaced in their feed before the compose loop took them
    pub replaced: u32,
}

struct Feeds {
    next: u64,
    open: Vec<Weak<Mailbox>>,
    switches: Vec<Event<FeedId>>,
}

/// Every feed's mailbox. A feed's mailbox goes when its producer drops it.
pub struct Mailboxes {
    feeds: Mutex<Feeds>,
    doorbell: Arc<Doorbell>,
}

impl Mailboxes {
    pub fn new(doorbell: Arc<Doorbell>) -> Self {
        Self { feeds: Mutex::new(Feeds { next: 1, open: Vec::new(), switches: Vec::new() }), doorbell }
    }

    /// A mailbox for a new feed.
    pub fn open(&self) -> Arc<Mailbox> {
        let mut feeds = self.lock();
        let feed = FeedId(feeds.next);
        feeds.next += 1;
        let mailbox = Arc::new(Mailbox { feed, slot: Mutex::default(), doorbell: Arc::clone(&self.doorbell) });
        feeds.open.push(Arc::downgrade(&mailbox));
        mailbox
    }

    /// `feed` takes over the screen once it has a picture. Call before its producer starts.
    pub fn expect(&self, feed: FeedId) {
        self.switch(Event::Expect(feed));
    }

    /// Nothing is coming after all: what's on screen stays.
    pub fn stop_waiting(&self) {
        self.switch(Event::Cancel);
    }

    fn switch(&self, event: Event<FeedId>) {
        self.lock().switches.push(event);
        self.doorbell.ring();
    }

    pub fn take(&self) -> Taken {
        let mut feeds = self.lock();
        let switches = std::mem::take(&mut feeds.switches);
        let mut frames = Vec::new();
        let mut replaced = 0;
        feeds.open.retain(|open| {
            let Some(mailbox) = open.upgrade() else { return false };
            let (frame, skipped) = mailbox.take();
            replaced += skipped;
            frames.extend(frame.map(|frame| (mailbox.feed, frame)));
            true
        });
        Taken { switches, frames, replaced }
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Feeds> {
        self.feeds.lock().expect("mailboxes poisoned")
    }
}
