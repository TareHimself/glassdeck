//! Guards on the refined path's decision signal (Keyglass `fw_press_guard.h`).

use crate::rapid::KeyMotion;

/// The travel a new press needs while drift correction wants a strong signal, before position gain.
const STRONG_PRESS: u32 = 1000;
/// The travel a protected held key needs to stay down, before position gain.
const PROTECTED_HOLD: u32 = 600;
/// A release counts at once below this percentage of the release point.
const CLEAR_RELEASE_PERCENT: i32 = 75;
/// A press counts at once above this percentage of the actuation point.
const CLEAR_PRESS_PERCENT: i32 = 175;

/// Applies the temporary calibration guards to the decision signal only; row motion keeps the
/// original flux. A key held through a guarded interval keeps its release protection until it's up.
#[allow(clippy::too_many_arguments, reason = "kept as ported, to compare with the C")]
pub fn guard_key_signal(
    flux: u16,
    gain_q8: u16,
    down: bool,
    rapid: bool,
    peak: u16,
    require_strong_signal: bool,
    protected_held: &mut u8,
    mask_presses: bool,
) -> u16 {
    let gain = if gain_q8 != 0 { gain_q8 as u32 } else { 256 };
    let flux32 = flux as u32;
    if !down {
        *protected_held = 0;
        if mask_presses || (require_strong_signal && flux32 < (STRONG_PRESS * gain) >> 8) {
            return 0;
        }
    } else if require_strong_signal || *protected_held != 0 {
        if flux32 < (PROTECTED_HOLD * gain) >> 8 {
            return 0;
        }
        if rapid && peak > flux {
            return peak;
        }
    }
    flux
}

/// How long a marginal press or release must hold before it counts.
pub const CONFIRM_US: u32 = 2_000;
/// The same while several keys are held, whose fields can briefly push a neighbour past its point.
pub const CHORD_CONFIRM_US: u32 = 16_000;

/// Whether a fixed key's travel is so far past its actuation point (pressing), or above its
/// release point (releasing), that it can't be crosstalk from neighbors: such a change needs no
/// confirmation.
pub fn is_clear_change(down: bool, travel: i32, actuation: i32, release: i32) -> bool {
    if down {
        100 * travel < CLEAR_RELEASE_PERCENT * release
    } else {
        100 * travel > CLEAR_PRESS_PERCENT * actuation
    }
}

/// The most press samples, disturbed by a neighbor's motion, that one above-threshold excursion
/// may ignore.
const MAX_NEIGHBOR_VETOES: u8 = 6;

/// A fixed-mode key's candidate state (not yet committed). A sustained spatial guard can still
/// veto presses after the neighbor vetoes run out.
pub fn fixed_candidate(
    down: bool,
    flux: i32,
    actuation: i32,
    release: i32,
    neighbor_delta: i32,
    motion: &KeyMotion,
    neighbor_vetoes: &mut u8,
) -> bool {
    if down {
        return flux > release || (motion.inhibit_release != 0 && 2 * flux > release);
    }
    if flux <= actuation {
        *neighbor_vetoes = 0;
        return false;
    }
    if *neighbor_vetoes < MAX_NEIGHBOR_VETOES && neighbor_delta > 15 {
        *neighbor_vetoes += 1;
        return false;
    }
    motion.inhibit_press == 0
}
