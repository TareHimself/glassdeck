//! Keys the Linux side sends through the scanner's HID reports (`Send`). A press always reaches one
//! delivered report, even when its release arrives before the next scan.

use glassdeck_scanner_proto::serial::{SendKey, SentKey};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SentKeys {
    down: [u8; 32],
    /// Pressed since the last report was built.
    pending: [u8; 32],
    /// In the last report, until it's delivered.
    reporting: [u8; 32],
    consumer_down: u16,
    consumer_pending: u16,
    consumer_reporting: u16,
}

impl SentKeys {
    pub fn apply(&mut self, send: SendKey) {
        match (send.key, send.down) {
            (SentKey::Keyboard(usage), true) => {
                set(&mut self.down, usage);
                set(&mut self.pending, usage);
            }
            (SentKey::Keyboard(usage), false) => {
                self.down[usize::from(usage) / 8] &= !(1 << (usage % 8));
            }
            (SentKey::Consumer(usage), true) => {
                self.consumer_down = usage;
                self.consumer_pending = usage;
            }
            (SentKey::Consumer(usage), false) if self.consumer_down == usage => self.consumer_down = 0,
            (SentKey::Consumer(_), false) => {}
        }
    }

    /// Before building a report: `delivered` says whether the last one went out.
    pub fn start_report(&mut self, delivered: bool) {
        if delivered {
            self.reporting = [0; 32];
            self.consumer_reporting = 0;
        }
        for (reporting, pending) in self.reporting.iter_mut().zip(&mut self.pending) {
            *reporting |= core::mem::take(pending);
        }
        if self.consumer_pending != 0 {
            self.consumer_reporting = core::mem::take(&mut self.consumer_pending);
        }
    }

    pub fn keyboard(&self) -> [u8; 32] {
        core::array::from_fn(|i| self.down[i] | self.reporting[i])
    }

    pub fn consumer(&self) -> u16 {
        if self.consumer_down != 0 { self.consumer_down } else { self.consumer_reporting }
    }
}

fn set(bitmap: &mut [u8; 32], usage: u8) {
    bitmap[usize::from(usage) / 8] |= 1 << (usage % 8);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn send(key: SentKey, down: bool) -> SendKey {
        SendKey { key, down }
    }

    #[test]
    fn a_quick_tap_still_reaches_one_delivered_report() {
        let mut sent = SentKeys::default();
        sent.apply(send(SentKey::Keyboard(0x04), true));
        sent.apply(send(SentKey::Keyboard(0x04), false));
        sent.start_report(true);
        assert_eq!(sent.keyboard()[0], 0x10);
        sent.start_report(false);
        assert_eq!(sent.keyboard()[0], 0x10, "the endpoint didn't take it yet");
        sent.start_report(true);
        assert_eq!(sent.keyboard()[0], 0);
    }

    #[test]
    fn a_held_key_stays_until_released_and_media_keys_too() {
        let mut sent = SentKeys::default();
        sent.apply(send(SentKey::Keyboard(0xE1), true));
        sent.apply(send(SentKey::Consumer(0xCD), true));
        for _ in 0..3 {
            sent.start_report(true);
            assert_eq!((sent.keyboard()[0xE1 / 8], sent.consumer()), (1 << 1, 0xCD));
        }
        sent.apply(send(SentKey::Consumer(0xE9), false));
        sent.start_report(true);
        assert_eq!(sent.consumer(), 0xCD, "releasing another media key changes nothing");
        sent.apply(send(SentKey::Keyboard(0xE1), false));
        sent.apply(send(SentKey::Consumer(0xCD), false));
        sent.start_report(true);
        assert_eq!((sent.keyboard(), sent.consumer()), ([0; 32], 0));
    }
}
