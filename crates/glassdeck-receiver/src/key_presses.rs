//! Which keys go down and up, from each report the key scanner sends. Nothing here keeps or logs what
//! was typed.

use std::collections::BTreeSet;
use std::time::{Duration, Instant};

use glassdeck_layout::usage::{KeysByUsage, Usage};
use glassdeck_scanner_proto::flux::FluxKeyState;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct KeyChange {
    /// In the layout's key order
    pub key: usize,
    pub down: bool,
}

/// The keys down in `state`. Keys that send no usage, such as Fn, are never among them.
pub fn keys_down(state: &FluxKeyState, keys: &KeysByUsage) -> BTreeSet<usize> {
    let usages = (0..=u8::MAX).filter(|&usage| state.is_down(usage)).map(Usage::Key);
    let modifiers = (0..8).filter(|bit| state.modifiers & (1 << bit) != 0).map(Usage::Modifier);
    usages.chain(modifiers).flat_map(|usage| keys.keys(usage).iter().copied()).collect()
}

/// What changed from `before` to `now`: the keys that went up, then the ones that went down.
pub fn changes(before: &BTreeSet<usize>, now: &BTreeSet<usize>) -> Vec<KeyChange> {
    let up = before.difference(now).map(|&key| KeyChange { key, down: false });
    let down = now.difference(before).map(|&key| KeyChange { key, down: true });
    up.chain(down).collect()
}

/// How the key scanner reports, for the log: how often, how many keys change in each report, and
/// whether its own report numbers skip. Never which keys.
#[derive(Default)]
pub struct ReportStats {
    reports: u32,
    /// Reports that changed no key, one, two, and more
    changes: [u32; 4],
    since_last: Option<Instant>,
    gaps: u32,
    gap_total: Duration,
    gap_shortest: Option<Duration>,
    gap_longest: Duration,
    last_sequence: Option<u32>,
    sequence_steps: u64,
    last_clock: Option<u16>,
    clock_steps: u64,
    clock_step_longest: u16,
}

impl ReportStats {
    pub fn record(&mut self, at: Instant, sequence: u32, clock: u16, changed: usize) {
        self.reports += 1;
        self.changes[changed.min(3)] += 1;
        if let Some(before) = self.since_last.replace(at) {
            let gap = at.saturating_duration_since(before);
            self.gaps += 1;
            self.gap_total += gap;
            self.gap_shortest = Some(self.gap_shortest.map_or(gap, |shortest| shortest.min(gap)));
            self.gap_longest = self.gap_longest.max(gap);
        }
        if let Some(before) = self.last_sequence.replace(sequence) {
            self.sequence_steps += u64::from(sequence.wrapping_sub(before));
        }
        if let Some(before) = self.last_clock.replace(clock) {
            let step = clock.wrapping_sub(before);
            self.clock_steps += u64::from(step);
            self.clock_step_longest = self.clock_step_longest.max(step);
        }
    }

    /// Whether any report changed a key.
    pub fn any_changes(&self) -> bool {
        self.changes[1..].iter().any(|&n| n > 0)
    }

    /// A line for the log; starts over, keeping only when the last report came.
    pub fn take_summary(&mut self) -> String {
        let ms = |d: Duration| d.as_secs_f64() * 1000.0;
        let average = if self.gaps == 0 { Duration::ZERO } else { self.gap_total / self.gaps };
        let per_gap = |total: u64| if self.gaps == 0 { 0.0 } else { total as f64 / f64::from(self.gaps) };
        let [none, one, two, more] = self.changes;
        let line = format!(
            "key scanner: {} reports, {:.1} ms apart on average ({:.1} at least, {:.1} at most); keys changed per report: none {none}, one {one}, two {two}, more {more}; its report numbers step {:.2} and its clock {:.2} on average ({} at most)",
            self.reports,
            ms(average),
            ms(self.gap_shortest.unwrap_or_default()),
            ms(self.gap_longest),
            per_gap(self.sequence_steps),
            per_gap(self.clock_steps),
            self.clock_step_longest,
        );
        *self = Self { since_last: self.since_last, last_sequence: self.last_sequence, last_clock: self.last_clock, ..Self::default() };
        line
    }
}

#[cfg(test)]
mod tests {
    use glassdeck_layout::Variant;
    use glassdeck_layout::keymap::Keymap;

    use super::*;

    fn state(usages: &[u8], modifiers: u8) -> FluxKeyState {
        let mut bits = [0u8; 28];
        for &usage in usages {
            bits[usage as usize / 8] |= 1 << (usage % 8);
        }
        FluxKeyState { sequence: 0, usages: bits, modifiers, clock: 0 }
    }

    #[test]
    fn usages_and_modifiers_become_keys() {
        let keymap = Keymap::default_for(Variant::Ansi);
        let keys = KeysByUsage::new(&keymap);
        let down = keys_down(&state(&[0x0d, 0x2c], 0x20), &keys);
        let labels: Vec<String> = down.iter().map(|&key| keymap.label(0, key)).collect();
        assert_eq!(labels.len(), 3);
        for label in ["J", "Space", "Shift"] {
            assert!(labels.contains(&label.to_owned()), "{labels:?}");
        }
        assert!(keys_down(&state(&[0x01], 0), &keys).is_empty(), "too many keys at once is a usage too, but no key's");
    }

    #[test]
    fn reports_are_counted_without_their_keys() {
        let start = Instant::now();
        let mut stats = ReportStats::default();
        stats.record(start, 10, 100, 0);
        assert!(!stats.any_changes());
        stats.record(start + Duration::from_millis(8), 11, 101, 1);
        stats.record(start + Duration::from_millis(40), 14, 105, 3);
        assert!(stats.any_changes());
        assert_eq!(
            stats.take_summary(),
            "key scanner: 3 reports, 20.0 ms apart on average (8.0 at least, 32.0 at most); keys changed per report: none 1, one 1, two 0, more 1; its report numbers step 2.00 and its clock 2.50 on average (4 at most)"
        );
        stats.record(start + Duration::from_millis(50), 15, 106, 2);
        assert!(stats.take_summary().starts_with("key scanner: 1 reports, 10.0 ms apart"), "the gap from the last report is kept");
    }

    #[test]
    fn only_what_changed_is_reported() {
        let before: BTreeSet<usize> = [3, 7].into();
        let now: BTreeSet<usize> = [7, 9].into();
        assert_eq!(changes(&before, &now), [KeyChange { key: 3, down: false }, KeyChange { key: 9, down: true }]);
        assert_eq!(changes(&now, &now), []);
    }
}
