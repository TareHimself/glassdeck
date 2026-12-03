use super::{DEFAULT_ACTUATION, DEFAULT_HYSTERESIS, ISO, ROWS, SPACE_ROW};
use crate::MAX_ROW_KEYS;
use crate::guard::{CHORD_CONFIRM_US, CONFIRM_US, is_clear_change};

/// One row's resolved key settings.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Settings {
    /// Position-scaled depths, which neighbor correction also reads.
    pub actuation: [u16; MAX_ROW_KEYS],
    pub hysteresis: [u16; MAX_ROW_KEYS],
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
}

const ROW_GAIN: [u16; ROWS] = [256, 253, 250, 246, 242, 234];
/// Keys whose wide cap puts the switch off center, by layout (ISO, other) and row.
const WIDE: [[u16; ROWS]; 2] = [
    [0, 1 << 13, 1 | (1 << 13), 1 | (1 << 12), 1 | (1 << 11), 1],
    [0, 1 << 13, 1 | (1 << 13), 1 | (1 << 13), 1 | (1 << 12), 1],
];
/// Rapid-trigger travel above which a key stays down whatever it reverses by.
const DEEP: i32 = 820;
const MIN_RESET: i32 = 120;
/// How long a rapid key's partial release or re-press must hold before it commits.
const RAPID_CONFIRM_US: u32 = 4_000;

impl Settings {
    /// Applies the row gain, then the extra gain for off-center wide keys, to thresholds that are
    /// already resolved. Leaves key state alone.
    pub fn weight(&mut self, layout: u8, row: usize, col: usize) {
        if !(1..=3).contains(&layout) || row >= ROWS || col >= MAX_ROW_KEYS {
            return;
        }
        let mut gain = ROW_GAIN[row] as u32;
        if WIDE[(layout == ISO) as usize][row] & (1 << col) != 0 {
            gain = (gain * 224) >> 8;
        }
        self.actuation[col] = ((self.actuation[col] as u32 * gain) >> 8) as u16;
        self.hysteresis[col] = ((self.hysteresis[col] as u32 * gain) >> 8) as u16;
    }
}

impl Keys {
    /// Decodes one key's actuation word on a layout, keymap or mode load, even a zero word.
    /// `has_table` is false when the keymap has no section for the layout (unscaled defaults).
    /// A mode change clears reversal history but keeps `down`. Fixed loads also cancel a
    /// pending fixed confirmation; rapid loads keep it until a rapid edge.
    pub fn load(
        &mut self,
        settings: &mut Settings,
        layout: u8,
        row: usize,
        col: usize,
        has_table: bool,
        word: u32,
    ) {
        if row >= ROWS || col >= MAX_ROW_KEYS {
            return;
        }
        let kind = if has_table { word >> 30 } else { 0 };
        let specified = kind == 1 || kind == 2;
        settings.actuation[col] = if specified {
            (word & 0xFFF) as u16
        } else {
            DEFAULT_ACTUATION
        };
        settings.hysteresis[col] = if specified {
            ((word >> 12) & 0xFFF) as u16
        } else {
            DEFAULT_HYSTERESIS
        };
        settings.rapid[col] = kind == 2;
        self.reversal[col] = ARMED;
        if kind == 2 {
            // Reversals use unweighted travel. Switching to rapid doesn't cancel a fixed
            // proposal; it still counts toward row occupancy until a rapid edge commits.
            settings.sensitivity[col] = settings.hysteresis[col];
        } else {
            self.pending[col] = self.down[col];
        }
        if has_table {
            settings.weight(layout, row, col);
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
        for (i, &f) in flux.iter().enumerate() {
            let (a, h) = (settings.actuation[i] as i32, settings.hysteresis[i] as i32);
            let press = press_threshold(a, row, occupied);
            if settings.rapid[i] {
                let next = self.reversal[i].step(
                    self.down[i],
                    f,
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
    /// makes.
    #[allow(clippy::too_many_arguments)]
    fn step(
        &mut self,
        down: bool,
        f: i32,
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
            self.peak = self.peak.max(f);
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

    const ANSI: u8 = 1;
    const TOP: usize = 0;

    fn fixed(actuation: u32, hysteresis: u32) -> u32 {
        1 << 30 | hysteresis << 12 | actuation
    }

    fn rapid(actuation: u32, sensitivity: u32) -> u32 {
        2 << 30 | sensitivity << 12 | actuation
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
        fn new(row: usize, words: &[u32], has_table: bool) -> Self {
            let (mut settings, mut keys) = (Settings::default(), Keys::default());
            for (col, &word) in words.iter().enumerate() {
                keys.load(&mut settings, ANSI, row, col, has_table, word);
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
    fn a_fixed_key_stays_down_until_it_rises_past_actuation_minus_hysteresis() {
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
        let mut row = Row::new(space, &[0; 3], false);
        row.run(0, &[1200, 1200, 0], 3);
        assert!(!row.run(2, &[1200, 1200, 990], 20)[19]);
        assert!(row.run(2, &[1200, 1200, 1010], 20)[19]);
    }

    #[test]
    fn a_key_without_a_table_uses_650_and_216_unscaled() {
        let row = Row::new(5, &[0], false);
        assert_eq!(row.settings.actuation[0], DEFAULT_ACTUATION);
        assert_eq!(row.settings.hysteresis[0], DEFAULT_HYSTERESIS);
    }

    #[test]
    fn a_tabled_key_is_scaled_once_by_its_row_gain() {
        let top = Row::new(TOP, &[fixed(650, 216)], true);
        assert_eq!(top.settings.actuation[0], 650);
        let space = Row::new(5, &[fixed(650, 216); 2], true);
        assert_eq!(space.settings.actuation[1], 594);
        assert_eq!(space.settings.hysteresis[1], 197);
        // Column 0 of the space row is a wide off-center key, with a further 224/256.
        assert_eq!(space.settings.actuation[0], 517);
        assert_eq!(space.settings.hysteresis[0], 172);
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
        row.keys.load(&mut settings, ANSI, TOP, 0, true, rapid(650, 100));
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
    fn a_rapid_key_that_rises_to_its_reset_point_releases_and_rearms() {
        let mut row = Row::new(TOP, &[rapid(650, 100)], true);
        row.run(0, &[700], 1);
        assert!(!row.run(0, &[500], 5)[4]);
        row.run(0, &[500], 1);
        assert_eq!(row.run(0, &[660], 1), [true]);
    }
}
