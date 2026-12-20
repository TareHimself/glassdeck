//! The model-free key tracker, used when press refinement is not active (Keyglass
//! `fw_classic_row.c`, `fw_classic_neighbors.c`, `fw_classic_keys.c`). Per scan and row:
//! [`condition_row`], then [`Neighbors::correct`], then [`Keys::step`].

mod keys;
mod neighbors;
mod row;

pub use keys::{Keys, Reversal, Settings, moved_release_depth};
pub use neighbors::{Neighbors, Thresholds};
pub use row::condition_row;

/// The bottom row, whose busy-row thresholds differ.
const SPACE_ROW: usize = 5;
const ROWS: usize = 6;

#[cfg(test)]
mod tests {
    use glassdeck_scanner_proto::keymap::Actuation;
    use glassdeck_scanner_proto::serial::KeyframeLayout;

    use super::*;
    use crate::MAX_ROW_KEYS;

    const ANSI: KeyframeLayout = KeyframeLayout::Ansi;
    const TOP_LETTERS: usize = 2;
    const SENSORS: usize = 16;
    const KEYS: usize = SENSORS - 1;
    const W: usize = 2;
    const R: usize = 4;

    /// Each key's field on the sensors either side of it. `lopsided` percent more of R's field
    /// lands on its left sensor than its right, so R's two sides don't cancel.
    fn sensors(travel: &[i32; KEYS], lopsided: i32) -> [i32; SENSORS] {
        let share = |k: usize, left: bool| {
            let skew = if k == R { lopsided } else { 0 };
            travel[k] * (100 + if left { skew } else { -skew }) / 200
        };
        core::array::from_fn(|s| {
            let left_side_of_key = if s < KEYS { share(s, true) } else { 0 };
            let right_side_of_key = if s > 0 { share(s - 1, false) } else { 0 };
            left_side_of_key - right_side_of_key
        })
    }

    /// W on rapid trigger and R fixed, as the keyboard's gaming mode has them. Holds W, presses R
    /// over 40 scans and holds both; returns whether W was down after each scan with R moving or held.
    fn hold_w_and_press_r(lopsided: i32) -> Vec<bool> {
        let (mut settings, mut keys, mut neighbors) =
            (Settings::default(), Keys::default(), Neighbors::default());
        for col in 0..KEYS {
            let entry = match col {
                W => Actuation::Rapid { actuation: 336, sensitivity: 254 },
                _ => Actuation::Fixed { actuation: 509, release_depth: 222 },
            };
            keys.load(&mut settings, ANSI, TOP_LETTERS, col, Some(entry));
        }
        let mut travel = [0; KEYS];
        let mut w_down = Vec::new();
        for scan in 0..120 {
            travel[W] = (40 * scan).min(700);
            travel[R] = (30 * (scan - 40).max(0)).min(1200);
            let mut field = sensors(&travel, lopsided);
            let mut flux = [0; MAX_ROW_KEYS];
            condition_row(TOP_LETTERS, &mut field, &mut flux[..KEYS]);
            let thresholds = Thresholds {
                actuation: &settings.actuation,
                release_depth: &settings.release_depth,
            };
            let down = keys.down;
            neighbors.correct(ANSI, TOP_LETTERS, &field, &mut flux[..KEYS], &down, Some(thresholds));
            keys.step(&settings, TOP_LETTERS, 2, &flux[..KEYS], scan as u32 * 1000);
            if scan >= 40 {
                w_down.push(keys.down[W]);
            }
        }
        w_down
    }

    #[test]
    fn a_lopsided_key_pulls_the_keys_left_of_it_down() {
        let travel_of_w = |lopsided| {
            let mut travel = [0; KEYS];
            (travel[W], travel[R]) = (700, 1200);
            let mut field = sensors(&travel, lopsided);
            let mut flux = [0; KEYS];
            condition_row(TOP_LETTERS, &mut field, &mut flux);
            flux[W]
        };
        let (even, lopsided) = (travel_of_w(0), travel_of_w(40));
        assert!(lopsided < even - 254, "W reads {lopsided}, {even} with an even R");
    }

    #[test]
    fn holding_w_while_pressing_a_lopsided_r_keeps_w_down() {
        for lopsided in [0, 20, 40] {
            let w_down = hold_w_and_press_r(lopsided);
            assert!(w_down.iter().all(|&down| down), "R {lopsided}% lopsided: {w_down:?}");
        }
    }
}
