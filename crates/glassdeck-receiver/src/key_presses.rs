//! Which keys go down and up, from each report the key scanner sends. Nothing here keeps or logs what
//! was typed.

use std::collections::BTreeSet;
use std::time::{Duration, Instant};

use glassdeck_key_layers::FwLayer;
use glassdeck_layout::Rect;
use glassdeck_layout::usage::{KeysByUsage, Usage};
use glassdeck_proto::compositor::{KeyChange, PanelRect};
use glassdeck_scanner_proto::flux::{FluxKeyState, LEFT_SHIFT, RIGHT_SHIFT};
use glassdeck_scanner_proto::key_states::ScannerKeyState;
use glassdeck_scanner_proto::serial::KeyState;

/// One key state, from either firmware, in the layout's terms.
pub struct KeyReport {
    pub sequence: u32,
    /// When the key scanner made it, by its own clock; Oates's report has no such clock
    pub scanner_ms: Option<u32>,
    pub down: BTreeSet<usize>,
    pub shift: bool,
    /// Oates doesn't say, so its reports are always Base
    pub layer: FwLayer,
}

/// `key_count` is the layout's: Keyglass's key bits are in the same order, row by row.
pub fn key_report(state: &ScannerKeyState, keys: &KeysByUsage, key_count: usize) -> KeyReport {
    match state {
        ScannerKeyState::Stock(state) => KeyReport {
            sequence: state.sequence,
            scanner_ms: None,
            down: keys_down(state, keys),
            shift: state.shift(),
            layer: FwLayer::Base,
        },
        ScannerKeyState::Keyglass(state) => {
            let down = physical_keys_down(state, key_count);
            let shift_keys = [LEFT_SHIFT, RIGHT_SHIFT].map(|bit| Usage::Modifier(bit.trailing_zeros() as u8));
            let shift = shift_keys.iter().flat_map(|&usage| keys.keys(usage)).any(|key| down.contains(key));
            KeyReport {
                sequence: state.seq,
                scanner_ms: Some(state.uptime_ms),
                down,
                shift,
                layer: FwLayer::from_active_layers(state.active_layers),
            }
        }
    }
}

fn physical_keys_down(state: &KeyState, key_count: usize) -> BTreeSet<usize> {
    (0..key_count).filter(|&key| state.is_pressed(key)).collect()
}

/// The keys down in `state`. Keys that send no usage, such as Fn, are never among them.
fn keys_down(state: &FluxKeyState, keys: &KeysByUsage) -> BTreeSet<usize> {
    let usages = (0..=u8::MAX).filter(|&usage| state.is_down(usage)).map(Usage::Key);
    let modifiers = (0..8).filter(|bit| state.modifiers & (1 << bit) != 0).map(Usage::Modifier);
    usages.chain(modifiers).flat_map(|usage| keys.keys(usage).iter().copied()).collect()
}

/// What changed from `before` to `now`: the keys that went up, then the ones that went down, each
/// where `keys` places it. A key `keys` doesn't place is left out.
pub fn changes(before: &BTreeSet<usize>, now: &BTreeSet<usize>, keys: &[Rect]) -> Vec<KeyChange> {
    let up = before.difference(now).map(|&key| (key, false));
    let down = now.difference(before).map(|&key| (key, true));
    up.chain(down)
        .filter_map(|(key, down)| {
            let at = keys.get(key)?;
            Some(KeyChange { key: u16::try_from(key).ok()?, down, at: PanelRect::rounded(at.x, at.y, at.width, at.height) })
        })
        .collect()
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
    last_scanner_ms: Option<u32>,
    scanner_gaps: u32,
    scanner_ms_total: u64,
    scanner_ms_shortest: Option<u32>,
}

impl ReportStats {
    pub fn record(&mut self, at: Instant, report: &KeyReport, changed: usize) {
        self.reports += 1;
        self.changes[changed.min(3)] += 1;
        if let Some(before) = self.since_last.replace(at) {
            let gap = at.saturating_duration_since(before);
            self.gaps += 1;
            self.gap_total += gap;
            self.gap_shortest = Some(self.gap_shortest.map_or(gap, |shortest| shortest.min(gap)));
            self.gap_longest = self.gap_longest.max(gap);
        }
        if let Some(before) = self.last_sequence.replace(report.sequence) {
            self.sequence_steps += u64::from(report.sequence.wrapping_sub(before));
        }
        if let Some(made) = report.scanner_ms
            && let Some(before) = self.last_scanner_ms.replace(made)
        {
            let gap = made.wrapping_sub(before);
            self.scanner_gaps += 1;
            self.scanner_ms_total += u64::from(gap);
            self.scanner_ms_shortest = Some(self.scanner_ms_shortest.map_or(gap, |shortest| shortest.min(gap)));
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
        let steps = if self.gaps == 0 { 0.0 } else { self.sequence_steps as f64 / f64::from(self.gaps) };
        let [none, one, two, more] = self.changes;
        let mut line = format!(
            "key scanner: {} reports, {:.1} ms apart on average ({:.1} at least, {:.1} at most); keys changed per report: none {none}, one {one}, two {two}, more {more}; its report numbers step {steps:.2} on average",
            self.reports,
            ms(average),
            ms(self.gap_shortest.unwrap_or_default()),
            ms(self.gap_longest),
        );
        if let Some(shortest) = self.scanner_ms_shortest {
            let made = self.scanner_ms_total as f64 / f64::from(self.scanner_gaps);
            line += &format!("; made {made:.1} ms apart on average by its own clock ({shortest} at least)");
        }
        *self = Self {
            since_last: self.since_last,
            last_sequence: self.last_sequence,
            last_scanner_ms: self.last_scanner_ms,
            ..Self::default()
        };
        line
    }
}

#[cfg(test)]
mod tests {
    use glassdeck_layout::Variant;
    use glassdeck_layout::keymap::Keymap;
    use glassdeck_scanner_proto::serial::KeyframePhase;

    use super::*;

    fn state(usages: &[u8], modifiers: u8) -> FluxKeyState {
        let mut bits = [0u8; 28];
        for &usage in usages {
            bits[usage as usize / 8] |= 1 << (usage % 8);
        }
        FluxKeyState { sequence: 0, usages: bits, modifiers }
    }

    fn keyglass(keys: &[usize], uptime_ms: u32) -> KeyState {
        let mut pressed = [0u8; 32];
        for &key in keys {
            pressed[key / 8] |= 1 << (key % 8);
        }
        KeyState {
            seq: 5,
            pressed,
            uptime_ms,
            keyframe_layout: None,
            keyframe_attached: true,
            switch_feel: 0,
            active_layers: 1,
            actuation_mode: 0,
            function_events: None,
            host_leds: 0,
            language_code: 0,
            platform_code: 0,
            active_profile: 0,
            keyframe_phase: KeyframePhase::Attached,
            module_types: 0,
            module_buttons: 0,
        }
    }

    fn report(sequence: u32, scanner_ms: Option<u32>) -> KeyReport {
        KeyReport { sequence, scanner_ms, down: BTreeSet::new(), shift: false, layer: FwLayer::Base }
    }

    #[test]
    fn keyglass_reports_physical_keys_fn_included() {
        let keymap = Keymap::default_for(Variant::Ansi);
        let keys = KeysByUsage::new(&keymap);
        let label = |name: &str| (0..85).find(|&key| keymap.label(0, key) == name).unwrap();
        let (j, fn_key, shift) = (label("J"), label("Fn"), label("Shift"));
        let report = key_report(&ScannerKeyState::Keyglass(keyglass(&[j, fn_key, 200], 77)), &keys, 85);
        assert_eq!(report.down, [j, fn_key].into(), "keys past the layout's are dropped");
        assert!(!report.shift);
        assert_eq!((report.sequence, report.scanner_ms), (5, Some(77)));
        assert!(key_report(&ScannerKeyState::Keyglass(keyglass(&[shift], 0)), &keys, 85).shift);
        assert_eq!(report.layer, FwLayer::Base);
        let fn_held = KeyState { active_layers: 0b11, ..keyglass(&[fn_key], 0) };
        assert_eq!(key_report(&ScannerKeyState::Keyglass(fn_held), &keys, 85).layer, FwLayer::Fn);
    }

    #[test]
    fn stock_reports_go_through_the_keymap() {
        let keys = KeysByUsage::new(&Keymap::default_for(Variant::Ansi));
        let report = key_report(&ScannerKeyState::Stock(state(&[0x0d], 0x02)), &keys, 85);
        assert_eq!(report.down.len(), 2);
        assert!(report.shift);
        assert_eq!(report.scanner_ms, None);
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
        stats.record(start, &report(10, None), 0);
        assert!(!stats.any_changes());
        stats.record(start + Duration::from_millis(8), &report(11, None), 1);
        stats.record(start + Duration::from_millis(40), &report(14, None), 3);
        assert!(stats.any_changes());
        assert_eq!(
            stats.take_summary(),
            "key scanner: 3 reports, 20.0 ms apart on average (8.0 at least, 32.0 at most); keys changed per report: none 1, one 1, two 0, more 1; its report numbers step 2.00 on average"
        );
        stats.record(start + Duration::from_millis(50), &report(15, None), 2);
        assert!(stats.take_summary().starts_with("key scanner: 1 reports, 10.0 ms apart"), "the gap from the last report is kept");
    }

    #[test]
    fn the_scanners_own_clock_is_summed_when_it_has_one() {
        let start = Instant::now();
        let mut stats = ReportStats::default();
        stats.record(start, &report(1, Some(1000)), 1);
        stats.record(start + Duration::from_millis(30), &report(2, Some(1001)), 1);
        stats.record(start + Duration::from_millis(31), &report(3, Some(1004)), 1);
        assert!(stats.take_summary().ends_with("; made 2.0 ms apart on average by its own clock (1 at least)"));
    }

    #[test]
    fn only_what_changed_is_reported() {
        let keys: Vec<Rect> = (0..10).map(|key| Rect { x: key as f32 * 10.4, y: 5.0, width: 9.6, height: 9.6 }).collect();
        let before: BTreeSet<usize> = [3, 7].into();
        let now: BTreeSet<usize> = [7, 9, 12].into();
        let at = |x| PanelRect { x, y: 5, width: 10, height: 10 };
        assert_eq!(changes(&before, &now, &keys), [KeyChange { key: 3, down: false, at: at(31) }, KeyChange { key: 9, down: true, at: at(94) }]);
        assert_eq!(changes(&now, &now, &keys), []);
    }
}
