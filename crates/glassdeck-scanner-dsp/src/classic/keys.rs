use glassdeck_scanner_proto::keymap::{Actuation, DEFAULT_ACTUATION, DEFAULT_RELEASE_DEPTH};
use glassdeck_scanner_proto::serial::KeyframeLayout;

use super::{ROWS, SPACE_ROW};
use crate::MAX_ROW_KEYS;
use crate::guard::{CHORD_CONFIRM_US, CONFIRM_US, is_clear_change};
use crate::layout::position_gain;

/// One row's resolved key settings.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Settings {
    /// Position-scaled depths, which neighbor correction also reads.
    pub actuation: [u16; MAX_ROW_KEYS],
    pub release_depth: [u16; MAX_ROW_KEYS],
    /// Unscaled rapid-trigger reversal distance.
    pub sensitivity: [u16; MAX_ROW_KEYS],
    pub rapid: [bool; MAX_ROW_KEYS],
}

/// A rapid key's travel since its last committed edge.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Reversal {
    pub peak: i32,
    pub trough: i32,
    pub armed: bool,
    pub proposed: bool,
    /// When the proposal that differs from the key's state began; none until one does.
    pub since_us: Option<u32>,
}

const ARMED: Reversal = Reversal {
    peak: 0,
    trough: 0,
    armed: true,
    proposed: false,
    since_us: None,
};

/// One row's key decisions. Zeroed is at rest.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Keys {
    /// Confirmed state.
    pub down: [bool; MAX_ROW_KEYS],
    /// Proposed state; rapid keys only publish committed edges.
    pub pending: [bool; MAX_ROW_KEYS],
    /// When `pending` began to differ from `down`; unused while they agree.
    pub since_us: [u32; MAX_ROW_KEYS],
    pub reversal: [Reversal; MAX_ROW_KEYS],
    /// Last scan's travel, to tell a key's own movement from the row's.
    pub travel: [i32; MAX_ROW_KEYS],
}

/// Rapid-trigger travel above which a key stays down whatever it reverses by.
const DEEP: i32 = 820;
const MIN_RESET: i32 = 120;
/// How long a rapid key's partial release or re-press must hold before it commits.
const RAPID_CONFIRM_US: u32 = 4_000;
/// The most a key moves in one scan from sensor noise alone.
const ROW_MOTION_FLOOR: i32 = 16;

/// The release depth that keeps a fixed key's release point at the same share of its actuation
/// point once that point moves to `to`.
pub fn moved_release_depth(actuation: u16, release_depth: u16, to: u16) -> u16 {
    (release_depth as u32 * to as u32 / actuation.max(1) as u32) as u16
}

impl Settings {
    /// Moves the key's actuation point to `to`, after position gain.
    pub fn override_actuation(&mut self, col: usize, to: u16) {
        if col >= MAX_ROW_KEYS {
            return;
        }
        if !self.rapid[col] {
            self.release_depth[col] =
                moved_release_depth(self.actuation[col], self.release_depth[col], to);
        }
        self.actuation[col] = to;
    }

    /// Applies the key's position gain to thresholds that are already resolved. Leaves key state
    /// alone.
    pub fn apply_position_gain(&mut self, layout: KeyframeLayout, row: usize, col: usize) {
        if row >= ROWS || col >= MAX_ROW_KEYS {
            return;
        }
        let gain = position_gain(layout, row, col) as u32;
        self.actuation[col] = ((self.actuation[col] as u32 * gain) >> 8) as u16;
        self.release_depth[col] = ((self.release_depth[col] as u32 * gain) >> 8) as u16;
    }
}

impl Keys {
    /// Loads one key's actuation table entry on a layout, keymap or mode load. `setting` is `None`
    /// when the keymap has no entry for the key, which keeps the defaults without position gain.
    /// A mode change clears reversal history but keeps `down`. Fixed loads also cancel a
    /// pending fixed confirmation; rapid loads keep it until a rapid edge.
    pub fn load(
        &mut self,
        settings: &mut Settings,
        layout: KeyframeLayout,
        row: usize,
        col: usize,
        setting: Option<Actuation>,
    ) {
        if row >= ROWS || col >= MAX_ROW_KEYS {
            return;
        }
        let (actuation, release_depth) = match setting.unwrap_or(Actuation::Default) {
            Actuation::Default => (DEFAULT_ACTUATION, DEFAULT_RELEASE_DEPTH),
            Actuation::Fixed {
                actuation,
                release_depth,
            } => (actuation, release_depth),
            Actuation::Rapid {
                actuation,
                sensitivity,
            } => (actuation, sensitivity),
        };
        let rapid = matches!(setting, Some(Actuation::Rapid { .. }));
        settings.actuation[col] = actuation;
        settings.release_depth[col] = release_depth;
        settings.rapid[col] = rapid;
        self.reversal[col] = ARMED;
        if rapid {
            // Reversals use travel without position gain. Switching to rapid doesn't cancel a fixed
            // proposal; it still counts toward row occupancy until a rapid edge commits.
            settings.sensitivity[col] = release_depth;
        } else {
            self.pending[col] = self.down[col];
        }
        if setting.is_some() {
            settings.apply_position_gain(layout, row, col);
        }
    }

    /// Advances one scan taken at `now_us`, after the whole row's corrected flux is known. Every
    /// row must get the held count from before this scan.
    pub fn step(
        &mut self,
        settings: &Settings,
        row: usize,
        held_before: usize,
        flux: &[i32],
        now_us: u32,
    ) {
        let n = flux.len();
        if row >= ROWS || n > MAX_ROW_KEYS {
            return;
        }
        let occupied = (0..n).filter(|&i| self.down[i] || self.pending[i]).count();
        let row_falls = falls_the_row_explains(&self.travel[..n], flux);
        self.travel[..n].copy_from_slice(flux);
        for (i, &f) in flux.iter().enumerate() {
            let (a, h) = (settings.actuation[i] as i32, settings.release_depth[i] as i32);
            let press = press_threshold(a, row, occupied);
            if settings.rapid[i] {
                let next = self.reversal[i].step(
                    self.down[i],
                    f,
                    row_falls[i],
                    press,
                    a,
                    h,
                    settings.sensitivity[i] as i32,
                    now_us,
                );
                if next != self.down[i] {
                    self.down[i] = next;
                    self.pending[i] = next;
                }
            } else {
                let next = f > if self.down[i] { a - h } else { press };
                let wait = if held_before > 3 { CHORD_CONFIRM_US } else { CONFIRM_US };
                if next == self.down[i] {
                    self.pending[i] = next;
                } else if is_clear_change(self.down[i], f, a, a - h) {
                    self.down[i] = next;
                    self.pending[i] = next;
                } else if next != self.pending[i] {
                    self.pending[i] = next;
                    self.since_us[i] = now_us;
                } else if now_us.wrapping_sub(self.since_us[i]) >= wait {
                    self.down[i] = next;
                }
            }
        }
    }
}

/// How far each key fell this scan because another key in its row moved. A key's travel is read
/// from the field on both sides of it across the whole row, so a key pressed elsewhere in the row
/// can pull it down. A fall counts as the row's when another key moved at least twice as far, by
/// more than noise; otherwise the key moved on its own and the result is 0.
fn falls_the_row_explains(before: &[i32], now: &[i32]) -> [i32; MAX_ROW_KEYS] {
    let mut falls = [0; MAX_ROW_KEYS];
    let (mut largest, mut largest_key, mut second) = (0, None, 0);
    for (k, (&b, &f)) in before.iter().zip(now).enumerate() {
        let motion = (f - b).abs();
        if motion > largest {
            (second, largest, largest_key) = (largest, motion, Some(k));
        } else if motion > second {
            second = motion;
        }
    }
    for (k, (&b, &f)) in before.iter().zip(now).enumerate() {
        let others = if largest_key == Some(k) { second } else { largest };
        let fall = b - f;
        if fall > 0 && others > ROW_MOTION_FLOOR && others >= 2 * fall {
            falls[k] = fall;
        }
    }
    falls
}

/// A busier row needs more travel to press.
fn press_threshold(a: i32, row: usize, occupied: usize) -> i32 {
    let (extra, cap) = match (row == SPACE_ROW, occupied) {
        (true, 2..) => (400, 1000),
        (false, 8..) => (1000, 1200),
        (false, 4..) => (400, 800),
        _ => return a,
    };
    (a + extra).min(cap)
}

impl Reversal {
    /// An armed first press is immediate. A partial release or re-press must be proposed for
    /// `RAPID_CONFIRM_US`. Very deep in its travel a key stays down whatever small reversal it
    /// makes. A held key's peak comes down with `row_fall`, so another key's press in the row
    /// isn't read as this key lifting.
    #[allow(clippy::too_many_arguments, reason = "close to the C it was ported from, to compare them")]
    fn step(
        &mut self,
        down: bool,
        f: i32,
        row_fall: i32,
        press: i32,
        a: i32,
        h: i32,
        sensitivity: i32,
        now_us: u32,
    ) -> bool {
        let reset = (a - h).max(MIN_RESET);
        let (mut proposed, mut immediate) = (down, false);
        if f > DEEP {
            proposed = true;
            if !down && self.armed {
                self.armed = false;
                self.trough = f;
                immediate = true;
            }
            self.peak = self.peak.max(f);
        } else if down {
            self.peak = (self.peak - row_fall).max(f);
            if f < (self.peak as u32).wrapping_sub(sensitivity as u32) as i32
                || (f <= a && f < reset)
            {
                proposed = false;
            }
        } else if self.armed && f > press {
            self.armed = false;
            self.trough = f;
            proposed = true;
            immediate = true;
        } else {
            if !self.armed {
                self.trough = self.trough.min(f);
                proposed = f > (self.trough as u32).wrapping_add(sensitivity as u32) as i32;
            }
            if f <= press && f < reset {
                proposed = false;
                self.armed = true;
                self.trough = 0;
                self.peak = 0;
            }
        }

        if proposed == down {
            self.proposed = down;
            self.since_us = None;
        } else if immediate {
            self.peak = f;
            return true;
        } else if self.proposed != proposed || self.since_us.is_none() {
            self.proposed = proposed;
            self.since_us = Some(now_us);
        } else if self
            .since_us
            .is_some_and(|since| now_us.wrapping_sub(since) >= RAPID_CONFIRM_US)
        {
            if proposed {
                self.peak = f;
            } else {
                self.trough = f;
            }
            return proposed;
        }
        down
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ANSI: KeyframeLayout = KeyframeLayout::Ansi;
    const TOP: usize = 0;

    fn fixed(actuation: u16, release_depth: u16) -> Actuation {
        Actuation::Fixed {
            actuation,
            release_depth,
        }
    }

    fn rapid(actuation: u16, sensitivity: u16) -> Actuation {
        Actuation::Rapid {
            actuation,
            sensitivity,
        }
    }

    struct Row {
        settings: Settings,
        keys: Keys,
        row: usize,
        held_before: usize,
        now_us: u32,
        scan_us: u32,
    }

    impl Row {
        fn new(row: usize, entries: &[Actuation], has_table: bool) -> Self {
            let (mut settings, mut keys) = (Settings::default(), Keys::default());
            for (col, &entry) in entries.iter().enumerate() {
                keys.load(&mut settings, ANSI, row, col, has_table.then_some(entry));
            }
            Self {
                settings,
                keys,
                row,
                held_before: 0,
                now_us: 0,
                scan_us: 1000,
            }
        }

        /// Steps `scans` times, `scan_us` apart, with the same travel, and returns key `col`'s
        /// state after each.
        fn run(&mut self, col: usize, travel: &[i32], scans: usize) -> Vec<bool> {
            (0..scans)
                .map(|_| {
                    self.now_us = self.now_us.wrapping_add(self.scan_us);
                    self.keys.step(
                        &self.settings,
                        self.row,
                        self.held_before,
                        travel,
                        self.now_us,
                    );
                    self.keys.down[col]
                })
                .collect()
        }
    }

    #[test]
    fn a_fixed_key_presses_2_ms_after_it_passes_actuation() {
        let mut row = Row::new(TOP, &[fixed(650, 216)], true);
        assert_eq!(row.run(0, &[700], 3), [false, false, true]);
    }

    #[test]
    fn the_wait_is_in_time_not_scans() {
        let mut fast = Row::new(TOP, &[fixed(650, 216)], true);
        fast.scan_us = 500;
        assert_eq!(fast.run(0, &[700], 5), [false, false, false, false, true]);
        let mut slow = Row::new(TOP, &[fixed(650, 216)], true);
        slow.scan_us = 2000;
        assert_eq!(slow.run(0, &[700], 2), [false, true]);
    }

    #[test]
    fn the_wait_survives_the_clock_wrapping() {
        let mut row = Row::new(TOP, &[fixed(650, 216)], true);
        row.now_us = u32::MAX - 1500;
        assert_eq!(row.run(0, &[700], 3), [false, false, true]);
    }

    #[test]
    fn a_dip_below_actuation_restarts_the_count() {
        let mut row = Row::new(TOP, &[fixed(650, 216)], true);
        row.run(0, &[700], 2);
        assert_eq!(row.run(0, &[600], 1), [false]);
        assert_eq!(row.run(0, &[700], 3), [false, false, true]);
    }

    #[test]
    fn a_fixed_key_stays_down_until_it_rises_past_actuation_minus_release_depth() {
        let mut row = Row::new(TOP, &[fixed(650, 216)], true);
        row.run(0, &[700], 3);
        assert!(row.run(0, &[440], 20).iter().all(|&down| down));
        assert_eq!(row.run(0, &[430], 3), [true, true, false]);
    }

    #[test]
    fn with_more_than_three_keys_held_a_change_needs_16_ms() {
        let mut row = Row::new(TOP, &[fixed(650, 216)], true);
        row.held_before = 4;
        let downs = row.run(0, &[700], 17);
        assert_eq!(downs.iter().position(|&d| d), Some(16));
    }

    #[test]
    fn a_press_past_175_percent_of_actuation_counts_at_once() {
        let mut row = Row::new(TOP, &[fixed(650, 216)], true);
        row.held_before = 4;
        assert_eq!(row.run(0, &[1140], 1), [true]);
    }

    #[test]
    fn a_release_below_75_percent_of_the_release_point_counts_at_once() {
        let mut row = Row::new(TOP, &[fixed(650, 216)], true);
        row.run(0, &[1140], 1);
        row.held_before = 4;
        assert_eq!(row.run(0, &[320], 1), [false]);
    }

    #[test]
    fn four_busy_keys_on_a_row_raise_the_next_press_to_800() {
        let words = [fixed(650, 216); 5];
        let mut row = Row::new(TOP, &words, true);
        row.run(0, &[1200, 1200, 1200, 1200, 0], 3);
        row.held_before = 4;
        assert!(!row.run(4, &[1200, 1200, 1200, 1200, 790], 20)[19]);
        assert!(row.run(4, &[1200, 1200, 1200, 1200, 810], 20)[19]);
    }

    #[test]
    fn two_busy_keys_on_the_space_row_raise_the_next_press_to_1000() {
        let space = 5;
        let mut row = Row::new(space, &[Actuation::Default; 3], false);
        row.run(0, &[1200, 1200, 0], 3);
        assert!(!row.run(2, &[1200, 1200, 990], 20)[19]);
        assert!(row.run(2, &[1200, 1200, 1010], 20)[19]);
    }

    #[test]
    fn a_key_without_a_table_uses_650_and_216_unscaled() {
        let row = Row::new(5, &[Actuation::Default], false);
        assert_eq!(row.settings.actuation[0], DEFAULT_ACTUATION);
        assert_eq!(row.settings.release_depth[0], DEFAULT_RELEASE_DEPTH);
    }

    #[test]
    fn a_tabled_key_is_scaled_once_by_its_row_gain() {
        let top = Row::new(TOP, &[fixed(650, 216)], true);
        assert_eq!(top.settings.actuation[0], 650);
        let space = Row::new(5, &[fixed(650, 216); 2], true);
        assert_eq!(space.settings.actuation[1], 594);
        assert_eq!(space.settings.release_depth[1], 197);
        // Column 0 of the space row is a wide off-center key, with a further 224/256.
        assert_eq!(space.settings.actuation[0], 517);
        assert_eq!(space.settings.release_depth[0], 172);
    }

    #[test]
    fn a_rapid_key_presses_at_once_from_rest() {
        let mut row = Row::new(TOP, &[rapid(650, 100)], true);
        assert_eq!(row.run(0, &[600], 1), [false]);
        assert_eq!(row.run(0, &[700], 1), [true]);
    }

    #[test]
    fn a_rapid_key_releases_4_ms_after_rising_by_its_sensitivity() {
        let mut row = Row::new(TOP, &[rapid(650, 100)], true);
        row.run(0, &[700], 1);
        row.run(0, &[800], 1);
        assert!(row.run(0, &[710], 10).iter().all(|&down| down));
        assert_eq!(row.run(0, &[690], 5), [true, true, true, true, false]);
    }

    #[test]
    fn a_rapid_key_reloaded_while_held_still_waits_4_ms_to_release() {
        let mut row = Row::new(TOP, &[rapid(650, 100)], true);
        row.run(0, &[700], 1);
        row.run(0, &[800], 1);
        let mut settings = row.settings;
        row.keys.load(&mut settings, ANSI, TOP, 0, Some(rapid(650, 100)));
        row.settings = settings;
        assert_eq!(row.run(0, &[500], 5), [true, true, true, true, false]);
    }

    #[test]
    fn a_released_rapid_key_presses_again_after_falling_by_its_sensitivity() {
        let mut row = Row::new(TOP, &[rapid(650, 100)], true);
        row.run(0, &[700], 1);
        row.run(0, &[800], 1);
        row.run(0, &[690], 5);
        assert!(!row.run(0, &[780], 10).iter().any(|&down| down));
        assert_eq!(row.run(0, &[800], 5), [false, false, false, false, true]);
    }

    #[test]
    fn a_rapid_key_deeper_than_820_stays_down_whatever_it_reverses_by() {
        let mut row = Row::new(TOP, &[rapid(650, 100)], true);
        row.run(0, &[1150], 1);
        assert!(row.run(0, &[830], 10).iter().all(|&down| down));
    }

    #[test]
    fn a_held_rapid_key_stays_down_while_another_key_in_its_row_pulls_it_down() {
        let mut row = Row::new(TOP, &[rapid(336, 254), fixed(509, 222), fixed(509, 222)], true);
        row.run(0, &[600, 0, 0], 3);
        let downs: Vec<bool> = (1..=40)
            .flat_map(|step| row.run(0, &[600 - 9 * step, 0, 30 * step], 1))
            .collect();
        assert!(downs.iter().all(|&down| down));
        assert!(row.run(0, &[240, 0, 1200], 20).iter().all(|&down| down));
    }

    #[test]
    fn a_held_rapid_key_lifting_faster_than_its_row_moves_still_releases() {
        let mut row = Row::new(TOP, &[rapid(336, 254), fixed(509, 222), fixed(509, 222)], true);
        row.run(0, &[600, 0, 0], 3);
        let downs: Vec<bool> = (1..=14)
            .flat_map(|step| row.run(0, &[600 - 40 * step.min(8), 0, 20 * step], 1))
            .collect();
        assert_eq!(downs.iter().position(|&down| !down), Some(10));
    }

    #[test]
    fn a_held_rapid_key_lifting_on_its_own_after_the_row_settles_releases() {
        let mut row = Row::new(TOP, &[rapid(336, 254), fixed(509, 222), fixed(509, 222)], true);
        row.run(0, &[600, 0, 0], 3);
        for step in 1..=40 {
            row.run(0, &[600 - 9 * step, 0, 30 * step], 1);
        }
        assert_eq!(row.run(0, &[0, 0, 1200], 5), [true, true, true, true, false]);
    }

    #[test]
    fn noise_is_not_row_motion() {
        let before = [600, 0, 0, 1200];
        let now = [588, 10, -12, 1190];
        assert_eq!(falls_the_row_explains(&before, &now), [0; MAX_ROW_KEYS]);
    }

    #[test]
    fn a_fall_counts_as_the_rows_only_while_another_key_moves_twice_as_far() {
        let before = [600, 0, 500];
        assert_eq!(falls_the_row_explains(&before, &[590, 0, 530])[0], 10);
        assert_eq!(falls_the_row_explains(&before, &[585, 0, 530])[0], 15);
        assert_eq!(falls_the_row_explains(&before, &[584, 0, 530])[0], 0);
        assert_eq!(falls_the_row_explains(&before, &[590, 0, 530])[2], 0);
    }

    #[test]
    fn a_rapid_key_that_rises_to_its_reset_point_releases_and_rearms() {
        let mut row = Row::new(TOP, &[rapid(650, 100)], true);
        row.run(0, &[700], 1);
        assert!(!row.run(0, &[500], 5)[4]);
        row.run(0, &[500], 1);
        assert_eq!(row.run(0, &[660], 1), [true]);
    }
}
