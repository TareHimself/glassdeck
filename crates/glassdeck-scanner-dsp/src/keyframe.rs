//! Which keyframe is attached, from the field at the ends of the board and two ID sensors
//! (Keyglass `fw_keyframe.c`).

use glassdeck_scanner_proto::serial::KeyframeLayout;

use crate::layout::KEY_SENSORS;

/// What an attached keyframe's ID magnets name.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Keyframe {
    pub layout: KeyframeLayout,
    pub switch_feel: u8,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum KeyframeState {
    #[default]
    Absent,
    FieldDetected,
    IdsSettling,
    Attached(Keyframe),
    /// Attached, while keys held at boot are still being recovered.
    Recovering(Keyframe),
}

/// A move [`KeyframeState::allows`] refuses.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct IllegalMove {
    pub from: KeyframeState,
    pub to: KeyframeState,
}

impl KeyframeState {
    pub fn attached(self) -> Option<Keyframe> {
        match self {
            Self::Attached(keyframe) | Self::Recovering(keyframe) => Some(keyframe),
            Self::Absent | Self::FieldDetected | Self::IdsSettling => None,
        }
    }

    /// Every reading the detector makes is a legal move; recovery only continues the keyframe
    /// that is attached.
    pub fn allows(self, to: Self) -> bool {
        match to {
            Self::Absent | Self::FieldDetected | Self::IdsSettling | Self::Attached(_) => true,
            Self::Recovering(keyframe) => self.attached() == Some(keyframe),
        }
    }

    pub fn move_to(self, to: Self) -> Result<Self, IllegalMove> {
        if self.allows(to) {
            Ok(to)
        } else {
            Err(IllegalMove { from: self, to })
        }
    }
}

/// What the detector concluded; it never reports [`KeyframeState::Recovering`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Frame {
    pub state: KeyframeState,
    pub changed: bool,
    pub calibrate: bool,
}

const HISTORY: usize = 30;
/// The two sensors that read the frame's layout and switch-feel magnets.
const ID_SENSORS: [usize; 2] = [5, 106];
const POLL_MS: u32 = 100;

/// Where an ID sensor's reading says which magnet is under it, with a margin to keep it.
struct IdLevels {
    /// Polarity 1 above this.
    high: u16,
    /// Polarity 2 below this.
    low: u16,
    /// A steady polarity 1 is dropped at or below this.
    high_floor: u16,
    /// A steady polarity 2 is dropped above this.
    low_ceiling: u16,
}

/// By ID sensor: layout, then feel.
const ID_LEVELS: [IdLevels; 2] = [
    IdLevels {
        high: 2540,
        low: 2037,
        high_floor: 2439,
        low_ceiling: 2137,
    },
    IdLevels {
        high: 2020,
        low: 1518,
        high_floor: 1919,
        low_ceiling: 1618,
    },
];
/// An ID reading this far from its median isn't steady.
const ID_NOISE: u32 = 31;
/// An ID reading this far from its median means the magnet moved.
const ID_MOVED: u32 = 250;
/// A key sensor that changes this much between scans is moving.
const MOVING: i32 = 60;
/// The field at the board's ends that keeps a frame attached.
const KEEP_LEFT_ABOVE: i32 = 2100;
const KEEP_RIGHT_AT_MOST: i32 = 1899;
/// The stronger field a frame needs to attach.
const ATTACH_LEFT_ABOVE: i32 = 2200;
const ATTACH_RIGHT_BELOW: i32 = 1800;
/// Scans without movement after which a frame with readable IDs attaches.
const STILL_SCANS_TO_ATTACH: u8 = 3;
/// Scans with readable IDs after which a frame attaches even while keys move.
const WAITING_SCANS_TO_ATTACH: u8 = 10;
/// Scans without readable IDs after which an attached frame detaches.
const MISSING_SCANS_TO_DETACH: u8 = 4;
/// Scans both IDs must have stayed steady for before they count as settling.
const SETTLED_SCANS: u32 = 9;

/// Zeroed at power-up, not on detach.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Detector {
    pub history: [[u16; HISTORY]; 2],
    pub previous: [u16; KEY_SENSORS],
    pub last_poll_ms: u32,
    pub next: u8,
    pub samples: u8,
    pub stable_id: [u8; 2],
    pub stable_scans: u8,
    pub wait_scans: u8,
    pub missing_scans: u8,
    /// Test mode: report an ANSI frame when there's no field.
    pub stress_frame: bool,
    pub frame: Frame,
}

impl Default for Detector {
    fn default() -> Self {
        Self {
            history: [[0; HISTORY]; 2],
            previous: [0; KEY_SENSORS],
            last_poll_ms: 0,
            next: 0,
            samples: 0,
            stable_id: [0; 2],
            stable_scans: 0,
            wait_scans: 0,
            missing_scans: 0,
            stress_frame: false,
            frame: Frame::default(),
        }
    }
}

/// Scans since history slot `j` was written: 0 for the newest.
fn scans_since(next: u8, j: usize) -> u32 {
    ((next as usize + 2 * HISTORY - 1 - j) % HISTORY) as u32
}

fn upper_median(values: &[u16]) -> i32 {
    let mut sorted = [0u16; HISTORY];
    let sorted = &mut sorted[..values.len()];
    sorted.copy_from_slice(values);
    sorted.sort_unstable();
    sorted[values.len() / 2] as i32
}

impl Detector {
    /// Call after every sensor sweep with milliseconds since boot. Only samples at least 100 ms
    /// apart enter the detector; a sample too soon after the last one returns `None`.
    #[expect(clippy::too_many_lines, reason = "kept as ported, to compare with the C")]
    pub fn poll(&mut self, raw: &[u16; KEY_SENSORS], now_ms: u32) -> Option<Frame> {
        if self.last_poll_ms != 0 && now_ms.wrapping_sub(self.last_poll_ms) < POLL_MS {
            return None;
        }
        let old = self.frame;
        self.last_poll_ms = now_ms;
        let id = ID_SENSORS.map(|s| raw[s]);
        let next = self.next as usize;
        self.history[0][next] = id[0];
        self.history[1][next] = id[1];
        self.next = ((next + 1) % HISTORY) as u8;
        if (self.samples as usize) < HISTORY {
            self.samples += 1;
        }

        let (mut deviation, mut age) = ([0u32; 2], [HISTORY as u32; 2]);
        for i in 0..2 {
            if (self.samples as usize) < HISTORY {
                continue;
            }
            let median = upper_median(&self.history[i]);
            for j in 0..HISTORY {
                let delta = (self.history[i][j] as i32 - median).unsigned_abs();
                deviation[i] = deviation[i].max(delta);
                let since = scans_since(self.next, j);
                if delta > ID_NOISE && age[i] > since {
                    age[i] = since;
                }
            }
        }

        let was_attached = old.state.attached();
        let one_moved =
            was_attached.is_some() && ((deviation[0] > ID_MOVED) != (deviation[1] > ID_MOVED));
        let polarity: [u8; 2] = core::array::from_fn(|i| {
            if id[i] > ID_LEVELS[i].high {
                1
            } else if id[i] < ID_LEVELS[i].low {
                2
            } else {
                0
            }
        });
        for i in 0..2 {
            let IdLevels {
                high_floor,
                low_ceiling,
                ..
            } = ID_LEVELS[i];
            if deviation[i] > ID_NOISE {
                if deviation[i] > ID_MOVED
                    && !one_moved
                    && (was_attached.is_none() || self.stable_id[i] != polarity[i])
                {
                    self.stable_id[i] = 0;
                }
            } else if polarity[i] != 0 {
                self.stable_id[i] = polarity[i];
            } else if (self.stable_id[i] == 1 && id[i] <= high_floor)
                || (self.stable_id[i] == 2 && id[i] > low_ceiling)
            {
                self.stable_id[i] = 0;
            }
        }

        let moving = (0..KEY_SENSORS)
            .filter(|&i| {
                !ID_SENSORS.contains(&i) && (raw[i] as i32 - self.previous[i] as i32).abs() > MOVING
            })
            .count();
        self.previous = *raw;
        self.stable_scans = if moving > 1 {
            0
        } else {
            self.stable_scans.saturating_add(1)
        };

        let left = upper_median(&raw[..5]);
        let right = upper_median(&raw[107..112]);
        let field = if was_attached.is_some() {
            left > KEEP_LEFT_ABOVE && right <= KEEP_RIGHT_AT_MOST
        } else {
            left > ATTACH_LEFT_ABOVE && right < ATTACH_RIGHT_BELOW
        };
        let stress = self.stress_frame as u8;
        let layout = KeyframeLayout::from_id(if field { self.stable_id[0] } else { stress });
        let switch_feel = if field { self.stable_id[1] } else { stress };
        let mut attached = was_attached;
        if let (Some(layout), 1..) = (layout, switch_feel) {
            if was_attached.is_some()
                || self.stable_scans >= STILL_SCANS_TO_ATTACH
                || self.wait_scans >= WAITING_SCANS_TO_ATTACH
            {
                attached = Some(Keyframe {
                    layout,
                    switch_feel,
                });
                self.missing_scans = 0;
                self.wait_scans = 0;
            } else {
                self.wait_scans += 1;
            }
        } else if was_attached.is_none() || {
            self.missing_scans += 1;
            self.missing_scans >= MISSING_SCANS_TO_DETACH
        } {
            attached = None;
            self.missing_scans = 0;
            if was_attached.is_none() {
                self.wait_scans = 0;
            }
        }
        let state = match attached {
            Some(keyframe) => KeyframeState::Attached(keyframe),
            None if !field => KeyframeState::Absent,
            None if polarity[0] != 0
                && polarity[1] != 0
                && age[0] > SETTLED_SCANS
                && age[1] > SETTLED_SCANS =>
            {
                KeyframeState::IdsSettling
            }
            None => KeyframeState::FieldDetected,
        };
        let changed = attached != was_attached;
        self.frame = Frame {
            state,
            changed,
            calibrate: changed && attached.is_some(),
        };
        Some(self.frame)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_listed_keyframe_moves_are_allowed() {
        use KeyframeState::*;
        let ansi = Keyframe {
            layout: KeyframeLayout::Ansi,
            switch_feel: 1,
        };
        let iso = Keyframe {
            layout: KeyframeLayout::Iso,
            switch_feel: 2,
        };
        let states = [
            Absent,
            FieldDetected,
            IdsSettling,
            Attached(ansi),
            Attached(iso),
            Recovering(ansi),
            Recovering(iso),
        ];
        let allowed = [
            (Attached(ansi), Recovering(ansi)),
            (Recovering(ansi), Recovering(ansi)),
            (Attached(iso), Recovering(iso)),
            (Recovering(iso), Recovering(iso)),
        ];
        for from in states {
            for to in states {
                let listed = !matches!(to, Recovering(_)) || allowed.contains(&(from, to));
                let moved = from.move_to(to);
                assert_eq!(moved.is_ok(), listed, "{from:?} to {to:?}");
                if let Ok(state) = moved {
                    assert_eq!(state, to);
                }
            }
        }
    }
}
