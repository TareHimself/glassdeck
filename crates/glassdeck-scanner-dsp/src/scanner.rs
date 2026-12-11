//! The key scanner's runtime: one scan pass from 160 ADC readings to key states and a HID
//! report, the keymap, layers, macros and profiles, the frame lifecycle and the serial-link
//! messages (Keyglass `fw_scanner.c` and `fw_lifecycle.c`). Everything here is pure: the
//! firmware feeds it readings and the clock, and does the I/O.

use glassdeck_scanner_proto::keymap::{
    Actuation, DEFAULT_ACTUATION, DEFAULT_RELEASE_DEPTH, KeyCode, Keymap, KeymapError, LayerKind,
    MAX_BLOB, MAX_PROFILES, MacroStep, Profile, ProfileError, ProfileSettings, Section,
};
use glassdeck_scanner_proto::serial::{
    self, FunctionEvents, KeyState, KeyframeLayout, KeyframePhase, SensorReadings,
};

use crate::calibration::{Calibration, UNITY_Q8};
use crate::classic::{self, Keys, Neighbors, Settings, Thresholds};
use crate::depth::DepthRow;
use crate::guard::{
    CHORD_CONFIRM_US, CONFIRM_US, fixed_candidate, guard_key_signal, is_clear_change,
};
use crate::keyframe::{Detector, Keyframe, KeyframeState};
use crate::layout::{
    ByLayout, KEY_SENSORS, MAX_COLS, ROW_LEN, ROWS, SENSOR_MAP, SENSORS, position_gain,
};
use crate::rapid::{KeyMotion, RapidInput, RapidState, neighbor_delta, update_row_motion};
use crate::refine::{MODEL_LEN, Model, RefineRow};
use crate::rest;
use crate::rest_session::RestSession;
use crate::thermal::{KeyGrid, Thermal, ThermalKey};
use crate::{MAX_ROW_KEYS, condition_row_q4};

pub const MAX_KEYS: usize = 96;
const RESTING_BASELINE: u16 = 1800;

/// One layout's section of the stored keymap, which it reads through the keymap's decoders. Only
/// a section of a keymap that parsed makes one, and it reads that keymap's blob.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LayoutView {
    pub num_act_modes: u16,
    pub num_keys: u16,
    pub num_layers: u16,
    pub num_macros: u16,
    pool_word: u32,
    keycodes_word: u32,
    actuations_word: u32,
}

impl LayoutView {
    fn of(section: &Section<'_>) -> Self {
        Self {
            num_act_modes: section.modes() as u16,
            num_keys: section.keys() as u16,
            num_layers: section.layers() as u16,
            num_macros: section.macro_count() as u16,
            pool_word: section.pool_word(),
            keycodes_word: section.keycodes_word(),
            actuations_word: section.actuations_word(),
        }
    }

    fn word(blob: &[u8], index: u32) -> u32 {
        let at = index as usize * 4;
        u32::from_le_bytes(blob[at..at + 4].try_into().unwrap())
    }

    pub fn keycode(&self, blob: &[u8], layer: u32, key: usize) -> KeyCode {
        let index = self.keycodes_word + layer * self.num_keys as u32 + key as u32;
        KeyCode::from_word(Self::word(blob, index))
    }

    /// `None` for a key past the section's keys, which keeps the defaults without position gain.
    pub fn actuation(&self, blob: &[u8], mode: u32, key: usize) -> Option<Actuation> {
        (key < self.num_keys as usize).then(|| {
            let index = self.actuations_word + mode * self.num_keys as u32 + key as u32;
            Actuation::from_word(Self::word(blob, index))
        })
    }

    pub fn macro_len(&self, blob: &[u8], id: u16) -> u32 {
        Self::word(blob, self.pool_word + self.macro_start(blob, id))
    }

    pub fn macro_step(&self, blob: &[u8], id: u16, step: u32) -> MacroStep {
        let index = self.pool_word + self.macro_start(blob, id) + 1 + step;
        MacroStep::from_word(Self::word(blob, index))
    }

    /// Where the macro's length word is, in words from the pool's start.
    fn macro_start(&self, blob: &[u8], id: u16) -> u32 {
        Self::word(blob, self.pool_word + id as u32)
    }
}

/// What the classic tracker must do with its settings at the next scan.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ClassicSetup {
    /// Load every key's settings for the mode in use.
    #[default]
    Load,
    /// The keymap was replaced while attached: one scan on table 0, then the profile's mode.
    Replaced,
    Ready,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SetupEvent {
    KeyframeChanged,
    /// The mode in use changed, or its table did.
    ActuationChanged,
    KeymapReplacedWhileAttached,
    /// A classic scan finished in `mode`.
    Scanned { mode: u32 },
}

impl ClassicSetup {
    pub fn next(self, event: SetupEvent) -> Self {
        match (self, event) {
            (_, SetupEvent::KeyframeChanged) => Self::Load,
            (Self::Ready, SetupEvent::ActuationChanged) => Self::Load,
            (state, SetupEvent::ActuationChanged) => state,
            (_, SetupEvent::KeymapReplacedWhileAttached) => Self::Replaced,
            (Self::Replaced, SetupEvent::Scanned { mode }) if mode != 0 => Self::Load,
            (_, SetupEvent::Scanned { .. }) => Self::Ready,
        }
    }
}

/// The keyboard HID report a scan wants sent.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct HidReport {
    pub modifiers: u8,
    pub keycodes: [u8; 6],
    pub nkro_bitmap: [u8; 32],
    pub consumer_usage: u16,
    pub of_func_mask: u32,
}

/// Frame detection, the drift tracker and boot recovery, which run between scan frames.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Lifecycle {
    pub detector: Detector,
    pub rest: RestSession,
    pub thermal: Thermal,
    pub observed: KeyGrid,
    pub confirmed: [[bool; 16]; ROWS],
    pub proposed: [[bool; 16]; ROWS],
    pub calibrated: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Runtime {
    pub lifecycle: Lifecycle,
    pub classic_settings: [Settings; ROWS],
    pub classic_keys: [Keys; ROWS],
    pub classic_neighbors: [Neighbors; ROWS],
    pub classic_setup: ClassicSetup,
    pub refinement_active: bool,
    pub refinement: Option<Model>,
    pub depth_rows: [DepthRow; ROWS],
    pub refine_rows: [RefineRow; ROWS],
    pub cal: Calibration,
    pub baseline_adc: [u16; SENSORS],
    pub raw_adc: [u16; SENSORS],
    pub sensor_scaled: [i32; SENSORS],
    pub flux: [u16; MAX_KEYS],
    pub motion: [KeyMotion; MAX_KEYS],
    pub rapid: [RapidState; MAX_KEYS],
    pub key_pressed: [bool; MAX_KEYS],
    /// When a fixed key's marginal change began, while one is pending.
    pub fixed_change_since_us: [Option<u32>; MAX_KEYS],
    /// When this scan was taken, for the confirm waits.
    pub scan_us: u32,
    pub neighbor_vetoes: [u8; MAX_KEYS],
    pub last_scan_mode: u16,
    pub latched_valid: [bool; MAX_KEYS],
    pub latched_action: [KeyCode; MAX_KEYS],
    pub key_bitmap: [u8; 32],
    pub keymap_blob: [u8; MAX_BLOB],
    pub keymap_len: usize,
    pub layouts: ByLayout<Option<LayoutView>>,
    pub profiles: [Profile; MAX_PROFILES],
    pub num_profiles: u32,
    pub keyframe: KeyframeState,
    /// The configured, default or switched base layers.
    pub active_layer_bitfield: u32,
    /// Layers latched on by toggle keys.
    pub toggled_layer_bitfield: u32,
    /// Base, toggled and held layers together.
    pub effective_layer_bitfield: u32,
    pub active_actuation_mode: u32,
    pub language_code: u32,
    pub platform_code: u32,
    pub active_profile: u32,
    pub macro_active: bool,
    pub macro_layout: Option<KeyframeLayout>,
    pub macro_clock_updated: bool,
    pub macro_hid_ready: bool,
    pub macro_id: u16,
    pub macro_step_idx: u32,
    pub macro_next_ms: u32,
    pub macro_clock_ms: u32,
    pub macro_nkro_bitmap: [u8; 32],
    pub qc_mode: bool,
    pub stress_test_enabled: bool,
    /// The host's lock LEDs: 0x01 Num, 0x02 Caps, 0x04 Scroll.
    pub host_state_status: u8,
    pub platform_dirty: bool,
    pub of_event_seq: u16,
    pub of_event_ring: [u8; 16],
    pub of_event_profiles: [u8; 16],
    pub rest_ref_valid: bool,
    pub rest_ref_adc: [i16; KEY_SENSORS],
}

impl Runtime {
    /// [`Runtime::default`] as a constant, so the key scanner can keep it in a static that starts
    /// out initialized instead of building 64 KB on its stack first. All-zero bytes, then the
    /// fields whose default isn't zero; a test checks it equals `default()`.
    pub const DEFAULT: Self = {
        // SAFETY: every field is plain data, and const evaluation rejects an all-zero value that
        // isn't valid for its type.
        let mut rt: Self = unsafe { core::mem::zeroed() };
        rt.cal.factors = [UNITY_Q8; SENSORS];
        rt.baseline_adc = [RESTING_BASELINE; SENSORS];
        rt.active_layer_bitfield = 1;
        rt.effective_layer_bitfield = 1;
        rt.macro_hid_ready = true;
        rt
    };
}

impl Default for Runtime {
    fn default() -> Self {
        Self {
            lifecycle: Lifecycle::default(),
            classic_settings: [Settings::default(); ROWS],
            classic_keys: [Keys::default(); ROWS],
            classic_neighbors: [Neighbors::default(); ROWS],
            classic_setup: ClassicSetup::Load,
            refinement_active: false,
            refinement: None,
            depth_rows: [DepthRow::default(); ROWS],
            refine_rows: [RefineRow::default(); ROWS],
            cal: Calibration::default(),
            baseline_adc: [RESTING_BASELINE; SENSORS],
            raw_adc: [0; SENSORS],
            sensor_scaled: [0; SENSORS],
            flux: [0; MAX_KEYS],
            motion: [KeyMotion::default(); MAX_KEYS],
            rapid: [RapidState::default(); MAX_KEYS],
            key_pressed: [false; MAX_KEYS],
            fixed_change_since_us: [None; MAX_KEYS],
            scan_us: 0,
            neighbor_vetoes: [0; MAX_KEYS],
            last_scan_mode: 0,
            latched_valid: [false; MAX_KEYS],
            latched_action: [KeyCode::Nothing; MAX_KEYS],
            key_bitmap: [0; 32],
            keymap_blob: [0; MAX_BLOB],
            keymap_len: 0,
            layouts: ByLayout([None; 3]),
            profiles: [Profile::default(); MAX_PROFILES],
            num_profiles: 0,
            keyframe: KeyframeState::Absent,
            active_layer_bitfield: 1,
            toggled_layer_bitfield: 0,
            effective_layer_bitfield: 1,
            active_actuation_mode: 0,
            language_code: 0,
            platform_code: 0,
            active_profile: 0,
            macro_active: false,
            macro_layout: None,
            macro_clock_updated: false,
            macro_hid_ready: true,
            macro_id: 0,
            macro_step_idx: 0,
            macro_next_ms: 0,
            macro_clock_ms: 0,
            macro_nkro_bitmap: [0; 32],
            qc_mode: false,
            stress_test_enabled: false,
            host_state_status: 0,
            platform_dirty: false,
            of_event_seq: 0,
            of_event_ring: [0; 16],
            of_event_profiles: [0; 16],
            rest_ref_valid: false,
            rest_ref_adc: [0; KEY_SENSORS],
        }
    }
}

/// OpenFlux function codes the scanner handles itself.
mod function {
    pub const PROFILE_CYCLE_NEXT: u8 = 0x04;
    pub const PROFILE_CYCLE_PREV: u8 = 0x05;
    pub const ACTUATION_MODE_NEXT: u8 = 0x06;
    pub const ACTUATION_MODE_PREV: u8 = 0x07;
    pub const PLATFORM_LINUX: u8 = 0x08;
    pub const PLATFORM_MACOS: u8 = 0x09;
    pub const PLATFORM_WINDOWS: u8 = 0x0A;
}

/// Platform codes as `SET_PLATFORM` and the key state carry them.
mod platform {
    pub const WINDOWS: u32 = 1;
    pub const MACOS: u32 = 2;
    pub const LINUX: u32 = 3;
}

/// The switch feel whose travel is boosted on boards with scaled calibration factors.
const BOOSTED_FEEL: u8 = 2;
const FEEL_BOOST_Q8: u32 = 307;
/// The calibration version whose factors are scaled down as they load.
const SCALED_CALIBRATION: u32 = 2;

fn with_gain(value: u16, gain_q8: u16) -> u16 {
    ((value as u32 * gain_q8 as u32) >> 8) as u16
}

fn report_flux(value: i32) -> u16 {
    value.clamp(0, u16::MAX as i32) as u16
}

fn feel_boosted(feel: u8, cal: &Calibration) -> bool {
    feel == BOOSTED_FEEL && cal.loaded_from_flash && cal.version == SCALED_CALIBRATION
}

fn apply_feel(flux: i32, stronger: bool) -> i32 {
    if stronger {
        ((flux as u32).wrapping_mul(FEEL_BOOST_Q8) as i32) >> 8
    } else {
        flux
    }
}

fn set_bit(bitmap: &mut [u8; 32], bit: usize) {
    bitmap[bit >> 3] |= 1 << (bit & 7);
}

impl Runtime {
    /// `None` when the keymap has no table for the key: no section for the layout, or a key past
    /// its keys.
    fn actuation(&self, lv: Option<&LayoutView>, mode: u32, key: usize) -> Option<Actuation> {
        lv?.actuation(&self.keymap_blob, mode, key)
    }

    /// Restarts signal history after a calibration, without releasing held actions.
    pub fn reset_tracking(&mut self) {
        self.depth_rows = [DepthRow::default(); ROWS];
        self.refine_rows = [RefineRow::default(); ROWS];
        for k in 0..MAX_KEYS {
            if !self.key_pressed[k] {
                self.rapid[k].rearm();
                self.fixed_change_since_us[k] = None;
            }
        }
    }

    pub fn install_refinement(&mut self, payload: &[u8; MODEL_LEN]) {
        self.refinement = Some(Model::decode(payload));
        self.refinement_active = true;
        self.reset_tracking();
    }

    fn move_keyframe(&mut self, to: KeyframeState) {
        self.keyframe = self
            .keyframe
            .move_to(to)
            .expect("the detector and boot recovery only make allowed moves");
    }

    /// Records the attached keyframe, or none, and resets key state if it changed.
    pub fn set_keyframe(&mut self, keyframe: Option<Keyframe>) {
        if self.keyframe.attached() == keyframe {
            return;
        }
        self.move_keyframe(keyframe.map_or(KeyframeState::Absent, KeyframeState::Attached));
        self.rest_ref_valid = false;
        self.lifecycle.calibrated = false;
        self.advance_setup(SetupEvent::KeyframeChanged);
        self.classic_keys = [Keys::default(); ROWS];
        self.classic_neighbors = [Neighbors::default(); ROWS];
        self.key_pressed = [false; MAX_KEYS];
        self.latched_valid = [false; MAX_KEYS];
        self.latched_action = [KeyCode::Nothing; MAX_KEYS];
        self.rapid = [RapidState::default(); MAX_KEYS];
        self.motion = [KeyMotion::default(); MAX_KEYS];
        self.neighbor_vetoes = [0; MAX_KEYS];
        self.key_bitmap = [0; 32];
        self.flux = [0; MAX_KEYS];
        self.effective_layer_bitfield = self.base_layers() | self.toggled_layer_bitfield;
        self.reset_tracking();
    }

    fn base_layers(&self) -> u32 {
        if self.active_layer_bitfield != 0 {
            self.active_layer_bitfield
        } else {
            1
        }
    }

    /// The mode the keys use: the active one, or 0 when the attached layout has fewer modes.
    pub fn effective_actuation_mode(&self) -> u32 {
        match self.keyframe.attached().and_then(|k| self.layouts[k.layout]) {
            Some(lv) if self.active_actuation_mode >= lv.num_act_modes as u32 => 0,
            _ => self.active_actuation_mode,
        }
    }

    pub fn set_time(&mut self, now_us: u64) {
        self.scan_us = now_us as u32;
        self.macro_clock_ms = (now_us / 1000) as u32;
        self.macro_clock_updated = true;
    }

    /// Tells macro playback whether the keyboard endpoint can take a report this scan.
    pub fn set_hid_ready(&mut self, ready: bool) {
        self.macro_hid_ready = ready;
    }

    fn advance_setup(&mut self, event: SetupEvent) {
        self.classic_setup = self.classic_setup.next(event);
    }

    fn reload_actuation(&mut self) {
        self.advance_setup(SetupEvent::ActuationChanged);
        self.fixed_change_since_us = [None; MAX_KEYS];
        for r in &mut self.rapid {
            r.rearm();
        }
    }

    /// Checks and loads a keymap blob. Leaves the runtime alone when it doesn't parse.
    pub fn load_keymap(&mut self, blob: &[u8]) -> Result<(), KeymapError> {
        let keymap = Keymap::parse(blob)?;
        let layouts = ByLayout(
            [
                KeyframeLayout::Ansi,
                KeyframeLayout::Iso,
                KeyframeLayout::Jis,
            ]
            .map(|layout| keymap.section(layout).map(LayoutView::of)),
        );
        self.keymap_blob[..blob.len()].copy_from_slice(blob);
        self.toggled_layer_bitfield = 0;
        self.macro_active = false;
        self.macro_nkro_bitmap = [0; 32];
        self.reload_actuation();
        if self.keyframe.attached().is_some() {
            self.advance_setup(SetupEvent::KeymapReplacedWhileAttached);
        }
        self.keymap_len = blob.len();
        self.layouts = layouts;
        Ok(())
    }

    pub fn load_profile_settings(&mut self, upload: &[u8]) -> Result<(), ProfileError> {
        let settings = ProfileSettings::parse_upload(upload)?;
        self.num_profiles = settings.profiles().len() as u32;
        self.profiles[..settings.profiles().len()].copy_from_slice(settings.profiles());
        let kept = if self.has_profile(self.active_profile) {
            self.active_profile
        } else {
            0
        };
        self.set_active_profile(kept);
        Ok(())
    }

    pub fn profile_settings(&self) -> ProfileSettings {
        ProfileSettings::new(&self.profiles[..self.num_profiles as usize])
            .expect("at most MAX_PROFILES are stored")
    }

    /// Profile 0 always exists, as the defaults when none are stored.
    pub fn has_profile(&self, index: u32) -> bool {
        index < self.num_profiles.max(1)
    }

    /// Selects a profile's actuation mode and default layers. `index` must pass [`Self::has_profile`].
    pub fn set_active_profile(&mut self, index: u32) {
        debug_assert!(self.has_profile(index));
        self.active_profile = index;
        self.toggled_layer_bitfield = 0;
        if index < self.num_profiles {
            let p = self.profiles[index as usize];
            self.active_actuation_mode = p.actuation_mode;
            if p.default_layers != 0 {
                self.active_layer_bitfield = p.default_layers;
            }
        }
        self.effective_layer_bitfield = self.base_layers();
    }

    /// Handles a function key; returns whether the active profile changed.
    fn handle_function(&mut self, lv: &LayoutView, code: u8) -> bool {
        match code {
            function::PROFILE_CYCLE_NEXT | function::PROFILE_CYCLE_PREV
                if self.num_profiles > 0 =>
            {
                let n = self.num_profiles;
                let next = if code == function::PROFILE_CYCLE_NEXT {
                    (self.active_profile.wrapping_add(1)) % n
                } else {
                    (self.active_profile.wrapping_add(n - 1)) % n
                };
                self.set_active_profile(next);
                true
            }
            function::ACTUATION_MODE_NEXT | function::ACTUATION_MODE_PREV
                if lv.num_act_modes > 0 =>
            {
                let n = lv.num_act_modes as u32;
                self.active_actuation_mode = if code == function::ACTUATION_MODE_NEXT {
                    (self.active_actuation_mode.wrapping_add(1)) % n
                } else {
                    (self.active_actuation_mode.wrapping_add(n - 1)) % n
                };
                false
            }
            function::PLATFORM_LINUX | function::PLATFORM_MACOS | function::PLATFORM_WINDOWS => {
                let platform = match code {
                    function::PLATFORM_LINUX => platform::LINUX,
                    function::PLATFORM_MACOS => platform::MACOS,
                    _ => platform::WINDOWS,
                };
                if self.platform_code != platform {
                    self.platform_code = platform;
                    self.platform_dirty = true;
                }
                false
            }
            _ => false,
        }
    }

    /// A clear transition commits at once; a marginal one needs an unbroken run of evidence, longer
    /// during a chord. Uses the held count from the start of the scan, so key order can't change it.
    #[allow(clippy::too_many_arguments)]
    fn confirm_fixed_key(
        &mut self,
        k: usize,
        flux: i32,
        act: u16,
        release: i32,
        held_count: usize,
        neighbor_delta: i32,
    ) {
        let down = self.key_pressed[k];
        let proposed = fixed_candidate(
            down,
            flux,
            act as i32,
            release,
            neighbor_delta,
            &self.motion[k],
            &mut self.neighbor_vetoes[k],
        );
        if proposed == down {
            self.fixed_change_since_us[k] = None;
            return;
        }
        let wait = if held_count > 2 { CHORD_CONFIRM_US } else { CONFIRM_US };
        let since = *self.fixed_change_since_us[k].get_or_insert(self.scan_us);
        if is_clear_change(down, flux, act as i32, release)
            || self.scan_us.wrapping_sub(since) >= wait
        {
            self.key_pressed[k] = proposed;
            self.fixed_change_since_us[k] = None;
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn guard_flux(
        &mut self,
        row: usize,
        col: usize,
        flux: u16,
        gain_q8: u16,
        down: bool,
        rapid: bool,
        peak: u16,
    ) -> u16 {
        let l = &mut self.lifecycle;
        if !l.calibrated {
            return flux;
        }
        let mask = l.rest.inhibit_all_new || l.rest.inhibit[row][col];
        guard_key_signal(
            flux,
            gain_q8,
            down,
            rapid,
            peak,
            l.thermal.require_strong,
            &mut l.thermal.protect_held[row][col],
            mask,
        )
    }

    fn observe_key(
        &mut self,
        row: usize,
        col: usize,
        tracked_flux: u16,
        down: bool,
        proposed: bool,
    ) {
        self.lifecycle.observed[row][col] = ThermalKey {
            flux: tracked_flux,
            down,
            pending: proposed,
            masked: false,
        };
    }

    #[allow(clippy::too_many_arguments)]
    fn evaluate_key(
        &mut self,
        k: usize,
        layout: KeyframeLayout,
        row: usize,
        col: usize,
        row_keys: usize,
        setting: Actuation,
        held_count: usize,
        row_active: u8,
    ) {
        let (stored_actuation, stored_release_depth) = match setting {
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
        let rapid = matches!(setting, Actuation::Rapid { .. });
        let gain = position_gain(layout, row, col);
        let act = with_gain(stored_actuation, gain);
        let release_depth = with_gain(stored_release_depth, gain);
        let flux = self.guard_flux(
            row,
            col,
            self.flux[k],
            gain,
            self.key_pressed[k],
            rapid,
            self.rapid[k].peak,
        );
        let nd = neighbor_delta(&self.motion[k - col..k - col + row_keys], col);
        if rapid {
            let input = RapidInput {
                flux,
                actuation: act,
                release_depth,
                sensitivity: stored_release_depth,
                gain_q8: gain,
                row_active,
                motion: &self.motion[k],
                neighbor_delta: nd,
            };
            let down = self.key_pressed[k];
            self.key_pressed[k] = self.rapid[k].step(down, &input);
        } else {
            self.confirm_fixed_key(
                k,
                flux as i32,
                act,
                act as i32 - release_depth as i32,
                held_count,
                nd,
            );
        }
        let down = self.key_pressed[k];
        let proposed = if !rapid && self.fixed_change_since_us[k].is_some() {
            !down
        } else {
            down
        };
        self.observe_key(row, col, self.flux[k], down, proposed);
        if down {
            set_bit(&mut self.key_bitmap, k);
        }
    }

    /// The classic tracker over every row: conditioning, neighbor correction, then decisions
    /// against the previous scan's occupancy. Returns the keys evaluated.
    fn scan_classic(
        &mut self,
        layout: KeyframeLayout,
        lv: Option<LayoutView>,
        mode: u32,
        stronger: bool,
    ) -> usize {
        let replaced = self.classic_setup == ClassicSetup::Replaced;
        let table_mode = if replaced { 0 } else { mode };
        let held = self.key_pressed.iter().filter(|&&p| p).count();
        let mut base = 0usize;
        for r in 0..ROWS {
            let width = ROW_LEN[layout][r] as usize;
            if !(2..=MAX_COLS).contains(&width) {
                continue;
            }
            let n = width - 1;
            let mut field = [0i32; MAX_COLS];
            let mut travel = [0i32; MAX_ROW_KEYS];
            for c in 0..width {
                let s = SENSOR_MAP[layout][r][c] as usize;
                field[c] = if s < SENSORS {
                    self.sensor_scaled[s]
                } else {
                    0
                };
            }
            if self.classic_setup != ClassicSetup::Ready {
                for c in 0..n {
                    let setting = self.actuation(lv.as_ref(), table_mode, base + c);
                    self.classic_keys[r].load(
                        &mut self.classic_settings[r],
                        layout,
                        r,
                        c,
                        setting,
                    );
                }
            }
            classic::condition_row(r, &mut field[..width], &mut travel[..n]);
            for t in &mut travel[..n] {
                *t = apply_feel(*t, stronger);
            }
            let cfg = self.classic_settings[r];
            let thresholds = Some(Thresholds {
                actuation: &cfg.actuation,
                release_depth: &cfg.release_depth,
            });
            let down = self.classic_keys[r].down;
            self.classic_neighbors[r].correct(
                layout,
                r,
                &field[..width],
                &mut travel[..n],
                &down,
                thresholds,
            );
            for c in 0..n {
                let f = report_flux(travel[c]);
                self.flux[base + c] = f;
                let keys = &self.classic_keys[r];
                let (down, rapid, peak) = (
                    keys.down[c],
                    cfg.rapid[c],
                    report_flux(keys.reversal[c].peak),
                );
                let guarded =
                    self.guard_flux(r, c, f, position_gain(layout, r, c), down, rapid, peak);
                if guarded != f {
                    travel[c] = guarded as i32;
                }
            }
            self.classic_keys[r]
                .step(&cfg, r, held, &travel[..n], self.scan_us);
            for c in 0..n {
                let k = base + c;
                let (down, pending) = (
                    self.classic_keys[r].down[c],
                    self.classic_keys[r].pending[c],
                );
                self.key_pressed[k] = down;
                if down {
                    set_bit(&mut self.key_bitmap, k);
                }
                self.observe_key(r, c, self.flux[k], down, pending);
            }
            base += n;
        }
        self.advance_setup(SetupEvent::Scanned { mode });
        base
    }

    /// The refined path: line fit, depth and refinement per row, then a decision per key.
    fn scan_refined(
        &mut self,
        layout: KeyframeLayout,
        lv: Option<LayoutView>,
        act_mode: u32,
        stronger: bool,
    ) -> usize {
        let model = self
            .refinement
            .expect("refinement is active only with a model");
        let mut logical_k = 0;
        for row in 0..ROWS {
            let rlen = ROW_LEN[layout][row] as usize;
            if rlen <= 1 || rlen > MAX_COLS {
                continue;
            }
            let mut rvals = [0i32; MAX_COLS];
            for c in 0..rlen {
                let s = SENSOR_MAP[layout][row][c] as usize;
                rvals[c] = if s < SENSORS {
                    self.sensor_scaled[s]
                } else {
                    0
                };
            }
            condition_row_q4(&mut rvals[..rlen]);
            let mut travel = [0i32; MAX_ROW_KEYS];
            self.depth_rows[row].update(&rvals[..rlen], &mut travel[..rlen - 1]);
            for v in &mut rvals[..rlen] {
                *v /= 16;
            }
            self.refine_rows[row].step(&model, &rvals[..rlen], &mut travel[..rlen - 1]);
            for c in 0..rlen - 1 {
                self.flux[logical_k] = report_flux(apply_feel(travel[c], stronger));
                logical_k += 1;
            }
        }
        let n_keys = logical_k;
        let held_count = self.key_pressed[..n_keys].iter().filter(|&&p| p).count();
        let mut k = 0;
        for row in 0..ROWS {
            let len = ROW_LEN[layout][row] as usize;
            if len <= 1 || len > MAX_COLS || k >= n_keys {
                continue;
            }
            let row_keys = (len - 1).min(n_keys - k);
            update_row_motion(
                &mut self.motion[k..k + row_keys],
                &self.flux[k..k + row_keys],
            );
            let row_active = (0..row_keys)
                .filter(|&c| self.key_pressed[k + c] || self.fixed_change_since_us[k + c].is_some())
                .count() as u8;
            for col in 0..row_keys {
                let setting = self
                    .actuation(lv.as_ref(), act_mode, k)
                    .unwrap_or(Actuation::Default);
                self.evaluate_key(k, layout, row, col, row_keys, setting, held_count, row_active);
                k += 1;
            }
        }
        n_keys
    }

    /// Looks a newly pressed key up from the highest active layer down; transparent falls through.
    fn lookup(&self, lv: &LayoutView, lookup_mask: u32, k: usize) -> KeyCode {
        for l in (0..lv.num_layers as u32).rev() {
            if (lookup_mask >> l) & 1 == 0 {
                continue;
            }
            match lv.keycode(&self.keymap_blob, l, k) {
                KeyCode::Transparent => {}
                candidate => return candidate,
            }
        }
        KeyCode::Nothing
    }

    fn clear_actions(&mut self) {
        self.latched_valid = [false; MAX_KEYS];
        self.latched_action = [KeyCode::Nothing; MAX_KEYS];
        self.macro_active = false;
        self.macro_nkro_bitmap = [0; 32];
        self.effective_layer_bitfield = self.base_layers() | self.toggled_layer_bitfield;
    }

    /// One scan pass over all 160 readings: key states, layers, macros and the HID report. On the
    /// key scanner this and `finish_scan` run from RAM, where flash cache misses can't slow them.
    #[inline(never)]
    #[cfg_attr(target_os = "none", unsafe(link_section = ".data.ram_func"))]
    pub fn process_scan(&mut self, raw_adc: &[u16; SENSORS]) -> HidReport {
        self.raw_adc = *raw_adc;
        let mut out = HidReport::default();
        self.key_bitmap = [0; 32];
        self.flux = [0; MAX_KEYS];
        let Some(keyframe) = self.keyframe.attached() else {
            self.fixed_change_since_us = [None; MAX_KEYS];
            self.key_pressed = [false; MAX_KEYS];
            self.rapid = [RapidState::default(); MAX_KEYS];
            self.motion = [KeyMotion::default(); MAX_KEYS];
            self.neighbor_vetoes = [0; MAX_KEYS];
            self.clear_actions();
            return out;
        };
        if !self.macro_clock_updated {
            self.macro_clock_ms = self.macro_clock_ms.wrapping_add(1);
        }
        self.macro_clock_updated = false;

        // A signed calibrated change per physical sensor, with a ±2 count dead band.
        for s in 0..SENSORS {
            let d = raw_adc[s] as i32 - self.baseline_adc[s] as i32;
            let scaled = (d * self.cal.factors[s] as i32) >> 8;
            self.sensor_scaled[s] = match scaled {
                -2..=2 => 0,
                3.. => scaled - 3,
                _ => scaled + 3,
            };
        }
        let layout = keyframe.layout;
        let lv = self.layouts[layout];
        let act_mode = self.effective_actuation_mode();
        if self.last_scan_mode as u32 != act_mode {
            self.reload_actuation();
            self.last_scan_mode = act_mode as u16;
        }
        let stronger = feel_boosted(keyframe.switch_feel, &self.cal);
        let mut n_keys = if self.refinement_active {
            self.scan_refined(layout, lv, act_mode, stronger)
        } else {
            self.scan_classic(layout, lv, act_mode, stronger)
        };

        let Some(lv) = lv else {
            self.clear_actions();
            return out;
        };
        n_keys = n_keys.min(lv.num_keys as usize);

        // Releases free their latched actions; held momentary layer keys collect their layers.
        let mut eff_mask = self.base_layers() | self.toggled_layer_bitfield;
        let mut held_layer_mask = 0u32;
        for k in 0..n_keys {
            if !self.key_pressed[k] {
                self.latched_valid[k] = false;
                self.latched_action[k] = KeyCode::Nothing;
            } else if self.latched_valid[k]
                && let KeyCode::Layer {
                    kind: LayerKind::Momentary,
                    target,
                } = self.latched_action[k]
                && (target as u16) < lv.num_layers
            {
                held_layer_mask |= 1 << target;
                eff_mask |= 1 << target;
            }
        }

        // Newly pressed layer keys latch first, until no more change (a key never chains off itself),
        // then the other newly pressed keys latch against the complete layer mask.
        let mut lookup_mask = eff_mask | 1;
        for _pass in 0..lv.num_layers {
            let mut changed = false;
            for k in 0..n_keys {
                if !self.key_pressed[k] || self.latched_valid[k] {
                    continue;
                }
                let kc = self.lookup(&lv, lookup_mask, k);
                if let KeyCode::Layer { kind, target } = kc {
                    self.latched_action[k] = kc;
                    self.latched_valid[k] = true;
                    if (target as u16) < lv.num_layers {
                        match kind {
                            LayerKind::Toggle => self.toggled_layer_bitfield ^= 1 << target,
                            LayerKind::SwitchTo => {
                                self.active_layer_bitfield = 1 << target;
                                self.toggled_layer_bitfield = 0;
                            }
                            LayerKind::ToggleOnly => {
                                self.toggled_layer_bitfield =
                                    if self.toggled_layer_bitfield & (1 << target) != 0 {
                                        self.toggled_layer_bitfield & !(1 << target)
                                    } else {
                                        1 << target
                                    };
                            }
                            LayerKind::Momentary | LayerKind::Other(_) => {
                                held_layer_mask |= 1 << target
                            }
                        }
                        eff_mask =
                            self.base_layers() | self.toggled_layer_bitfield | held_layer_mask;
                        lookup_mask = eff_mask | 1;
                    }
                    changed = true;
                }
            }
            if !changed {
                break;
            }
        }
        for k in 0..n_keys {
            if !self.key_pressed[k] || self.latched_valid[k] {
                continue;
            }
            let kc = self.lookup(&lv, lookup_mask, k);
            self.latched_action[k] = kc;
            self.latched_valid[k] = true;
            match kc {
                KeyCode::Macro(id) if id < lv.num_macros => {
                    self.macro_nkro_bitmap = [0; 32];
                    if lv.macro_len(&self.keymap_blob, id) > 0 {
                        let first = lv.macro_step(&self.keymap_blob, id, 0);
                        self.macro_active = true;
                        self.macro_layout = Some(layout);
                        self.macro_id = id;
                        self.macro_step_idx = 0;
                        self.macro_next_ms = self.macro_clock_ms.wrapping_add(first.delay_ms as u32);
                    } else {
                        self.macro_active = false;
                    }
                }
                KeyCode::Function(code) => {
                    if self.handle_function(&lv, code) {
                        eff_mask =
                            self.base_layers() | self.toggled_layer_bitfield | held_layer_mask;
                    }
                    if code > 0 && code < 32 {
                        let slot = (self.of_event_seq & 15) as usize;
                        self.of_event_ring[slot] = code;
                        self.of_event_profiles[slot] = self.active_profile as u8;
                        self.of_event_seq = self.of_event_seq.wrapping_add(1);
                    }
                }
                _ => {}
            }
        }
        self.effective_layer_bitfield = eff_mask;
        self.advance_macro(&lv);
        self.build_report(&lv, n_keys, &mut out);
        out
    }

    /// Plays at most one macro step a scan, and only when the keyboard endpoint can send this scan's
    /// report, so no press or release in between is lost.
    fn advance_macro(&mut self, lv: &LayoutView) {
        if !self.macro_active {
            return;
        }
        let layout = self.keyframe.attached().map(|k| k.layout);
        if self.macro_layout != layout || self.macro_id >= lv.num_macros {
            self.macro_active = false;
            self.macro_nkro_bitmap = [0; 32];
            return;
        }
        if !self.macro_hid_ready {
            return;
        }
        let blob = &self.keymap_blob;
        let len = lv.macro_len(blob, self.macro_id);
        if self.macro_step_idx >= len {
            self.macro_active = false;
            self.macro_nkro_bitmap = [0; 32];
        } else if self.macro_clock_ms.wrapping_sub(self.macro_next_ms) as i32 >= 0 {
            let step = lv.macro_step(blob, self.macro_id, self.macro_step_idx);
            let usage = step.usage as usize;
            if usage > 0 {
                if step.down {
                    set_bit(&mut self.macro_nkro_bitmap, usage);
                } else {
                    self.macro_nkro_bitmap[usage >> 3] &= !(1 << (usage & 7));
                }
            }
            self.macro_step_idx += 1;
            if self.macro_step_idx < len {
                let next = lv.macro_step(blob, self.macro_id, self.macro_step_idx);
                self.macro_next_ms = self.macro_clock_ms.wrapping_add(next.delay_ms as u32);
            }
        }
    }

    fn build_report(&self, _lv: &LayoutView, n_keys: usize, out: &mut HidReport) {
        let mut nk = 0;
        for k in 0..n_keys {
            if !self.key_pressed[k] || !self.latched_valid[k] {
                continue;
            }
            match self.latched_action[k] {
                KeyCode::Key { usage, modifiers } => {
                    let hid = usage as usize;
                    out.modifiers |= modifiers;
                    for bit in 0..8 {
                        if (modifiers >> bit) & 1 != 0 {
                            set_bit(&mut out.nkro_bitmap, 0xE0 + bit);
                        }
                    }
                    if (0xE0..=0xE7).contains(&hid) {
                        out.modifiers |= 1 << (hid - 0xE0);
                        set_bit(&mut out.nkro_bitmap, hid);
                    } else if hid > 0 && hid <= 0xFF {
                        set_bit(&mut out.nkro_bitmap, hid);
                        if hid < 0xE0 && nk < 6 {
                            out.keycodes[nk] = hid as u8;
                            nk += 1;
                        }
                    }
                }
                KeyCode::Consumer(usage) if out.consumer_usage == 0 => out.consumer_usage = usage,
                KeyCode::Function(code) if code > 0 && code < 32 => {
                    out.of_func_mask |= 1 << code;
                }
                _ => {}
            }
        }
        if self.macro_active {
            for u in 1..=0xFFusize {
                if self.macro_nkro_bitmap[u >> 3] & (1 << (u & 7)) == 0 {
                    continue;
                }
                set_bit(&mut out.nkro_bitmap, u);
                if (0xE0..=0xE7).contains(&u) {
                    out.modifiers |= 1 << (u - 0xE0);
                } else if u < 0xE0 && nk < 6 && !out.keycodes[..nk].contains(&(u as u8)) {
                    out.keycodes[nk] = u as u8;
                    nk += 1;
                }
            }
        }
    }

    pub fn key_state(&self, seq: u32, timestamp_ms: u32) -> KeyState {
        let layers = if self.effective_layer_bitfield != 0 {
            self.effective_layer_bitfield
        } else {
            self.base_layers()
        };
        let attached = self.keyframe.attached();
        KeyState {
            seq,
            pressed: self.key_bitmap,
            uptime_ms: timestamp_ms,
            keyframe_layout: attached.map(|k| k.layout),
            keyframe_attached: attached.is_some(),
            switch_feel: attached.map_or(0, |k| k.switch_feel),
            active_layers: layers,
            actuation_mode: self.effective_actuation_mode(),
            function_events: Some(FunctionEvents {
                seq: self.of_event_seq,
                codes: self.of_event_ring,
                profiles: self.of_event_profiles,
            }),
            host_leds: self.host_state_status,
            language_code: self.language_code,
            platform_code: self.platform_code,
            active_profile: self.active_profile,
            keyframe_phase: match self.keyframe {
                KeyframeState::Absent => KeyframePhase::Absent,
                KeyframeState::FieldDetected => KeyframePhase::FieldDetected,
                KeyframeState::IdsSettling => KeyframePhase::IdsSettling,
                KeyframeState::Attached(_) => KeyframePhase::Attached,
                KeyframeState::Recovering(_) => KeyframePhase::Recovering,
            },
            module_types: 0,
            module_buttons: 0,
        }
    }

    pub fn sensor_readings(&self, seq: u32) -> SensorReadings {
        SensorReadings {
            seq,
            raw: self.raw_adc,
        }
    }

    /// Applies the sensor-mode and stress-test flags of a response to a scanner message.
    pub fn handle_response(&mut self, response: &serial::Response) {
        self.qc_mode = response.sensor_mode;
        self.stress_test_enabled = response.stress_test;
    }

    /// Runs on every sweep. Returns true when the frame changed to an attached one and needs a new
    /// resting measurement, after loading the rest record for the reported layout and feel.
    pub fn poll_frame(&mut self, raw: &[u16; SENSORS], now_ms: u32) -> bool {
        self.lifecycle.detector.stress_frame = self.stress_test_enabled;
        let key_raw: &[u16; KEY_SENSORS] = raw[..KEY_SENSORS].try_into().unwrap();
        let Some(frame) = self.lifecycle.detector.poll(key_raw, now_ms) else {
            return false;
        };
        let detected = frame.state.attached();
        let changed = frame.changed || self.keyframe.attached() != detected;
        if changed {
            self.set_keyframe(detected);
        }
        let l = &self.lifecycle;
        self.move_keyframe(match frame.state {
            KeyframeState::Attached(keyframe) if l.calibrated && l.rest.inhibit_all_new => {
                KeyframeState::Recovering(keyframe)
            }
            state => state,
        });
        changed && detected.is_some()
    }

    /// Takes a fresh resting measurement: `mean` over eight sweeps, and the channels whose range
    /// was over 40.
    pub fn calibrate(
        &mut self,
        mean: &[u16; SENSORS],
        unstable: &[bool; KEY_SENSORS],
        now_ms: u32,
        bridge_connected: bool,
    ) {
        self.baseline_adc = *mean;
        let Some(Keyframe { layout, .. }) = self.keyframe.attached() else {
            self.lifecycle.calibrated = false;
            return;
        };
        let reference = self.rest_ref_valid.then_some(&self.rest_ref_adc);
        let guard = rest::apply(layout, &mut self.baseline_adc, Some(unstable), reference);
        let l = &mut self.lifecycle;
        l.thermal.acquired(&self.baseline_adc);
        l.rest = RestSession::begin(
            layout,
            &guard,
            bridge_connected,
            self.qc_mode,
            l.thermal.refresh_count,
            now_ms,
        );
        l.observed = [[ThermalKey::default(); 16]; ROWS];
        self.reset_tracking();
        self.lifecycle.calibrated = true;
    }

    /// Finishes an attached scan after the key decisions. Returns true only when `rest_ref_adc` is
    /// ready to save for this layout and feel. Does no flash I/O.
    #[inline(never)]
    #[cfg_attr(target_os = "none", unsafe(link_section = ".data.ram_func"))]
    pub fn finish_scan(&mut self, now_ms: u32) -> bool {
        let Some(Keyframe { layout, .. }) = self.keyframe.attached() else {
            return false;
        };
        if !self.lifecycle.calibrated {
            return false;
        }
        let l = &mut self.lifecycle;
        let mut any_pressed = false;
        for row in 0..ROWS {
            for col in 0..16 {
                let key = &mut l.observed[row][col];
                key.masked = l.rest.inhibit[row][col];
                l.confirmed[row][col] = key.down;
                l.proposed[row][col] = key.pending;
                any_pressed |= key.down;
            }
        }
        // Accessory module fields aren't detected.
        let observed = l.observed;
        if l.thermal.after_scan(
            layout,
            now_ms,
            &self.raw_adc,
            &mut self.baseline_adc,
            &observed,
            false,
        ) {
            self.reset_tracking();
        }
        let l = &mut self.lifecycle;
        let busy = l.thermal.require_strong || l.thermal.moving;
        let generation = l.thermal.refresh_count;
        let (confirmed, proposed) = (l.confirmed, l.proposed);
        l.rest.recover(
            now_ms,
            &self.raw_adc,
            &self.sensor_scaled,
            &confirmed,
            &proposed,
            busy,
            generation,
            &mut self.baseline_adc,
        );
        // A shorter or replaced keymap mustn't keep observations of keys it no longer evaluates.
        l.observed = [[ThermalKey::default(); 16]; ROWS];
        if !l
            .rest
            .idle(now_ms, any_pressed, &self.raw_adc, &mut self.baseline_adc)
        {
            return false;
        }
        for i in 0..KEY_SENSORS {
            self.rest_ref_adc[i] = self.baseline_adc[i] as i16;
        }
        self.rest_ref_valid = true;
        true
    }
}

/// Sends at most one keyboard or consumer report per ready opportunity on the keyboard endpoint,
/// and drains the vendor-HID function queue whenever its own endpoint is ready.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct HidScheduler {
    pub initialized: bool,
    pub of_initialized: bool,
    pub last_modifiers: u8,
    pub last_keycodes: [u8; 6],
    pub last_nkro_bitmap: [u8; 32],
    pub last_consumer_usage: u16,
    pub last_of_func_mask: u32,
    /// The latest 16 function-mask states waiting for the vendor endpoint.
    pub of_queue: [u32; 16],
    pub of_q_head: u8,
    pub of_q_tail: u8,
}

/// The endpoints a [`HidScheduler`] writes to. Each returns whether the report was taken.
pub trait HidSink {
    fn keyboard(&mut self, modifiers: u8, keycodes: &[u8; 6], nkro_bitmap: &[u8; 32]) -> bool;
    fn consumer(&mut self, usage: u16) -> bool;
    fn functions(&mut self, mask: u32) -> bool;
}

impl HidScheduler {
    /// Whether every keyboard and media-key change in `desired` has been handed to the endpoint.
    pub fn caught_up(&self, desired: &HidReport) -> bool {
        self.initialized
            && self.last_modifiers == desired.modifiers
            && self.last_keycodes == desired.keycodes
            && self.last_nkro_bitmap == desired.nkro_bitmap
            && self.last_consumer_usage == desired.consumer_usage
    }

    pub fn step(
        &mut self,
        desired: &HidReport,
        ep_ready: bool,
        of_ep_ready: bool,
        sink: &mut impl HidSink,
    ) {
        let queued = self.of_q_tail.wrapping_sub(self.of_q_head);
        let last_queued = if queued > 0 {
            self.of_queue[(self.of_q_tail.wrapping_sub(1) & 15) as usize]
        } else {
            self.last_of_func_mask
        };
        if !self.of_initialized || last_queued != desired.of_func_mask {
            if queued >= 16 {
                self.of_q_head = self.of_q_head.wrapping_add(1);
            }
            self.of_queue[(self.of_q_tail & 15) as usize] = desired.of_func_mask;
            self.of_q_tail = self.of_q_tail.wrapping_add(1);
            self.of_initialized = true;
        }
        if of_ep_ready && self.of_q_head != self.of_q_tail {
            let mask = self.of_queue[(self.of_q_head & 15) as usize];
            if sink.functions(mask) {
                self.last_of_func_mask = mask;
                self.of_q_head = self.of_q_head.wrapping_add(1);
            }
        }
        if !ep_ready {
            return;
        }
        let kbd_dirty = !self.initialized
            || self.last_modifiers != desired.modifiers
            || self.last_keycodes != desired.keycodes
            || self.last_nkro_bitmap != desired.nkro_bitmap;
        let cons_dirty = !self.initialized || self.last_consumer_usage != desired.consumer_usage;
        if kbd_dirty {
            if sink.keyboard(desired.modifiers, &desired.keycodes, &desired.nkro_bitmap) {
                self.last_modifiers = desired.modifiers;
                self.last_keycodes = desired.keycodes;
                self.last_nkro_bitmap = desired.nkro_bitmap;
                self.initialized = true;
            }
            // The keyboard endpoint is busy with this report; the consumer update waits a tick.
            return;
        }
        if cons_dirty && sink.consumer(desired.consumer_usage) {
            self.last_consumer_usage = desired.consumer_usage;
            self.initialized = true;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing_runtime::input;

    #[test]
    fn the_constant_default_is_the_default() {
        assert_eq!(Runtime::DEFAULT, Runtime::default());
    }

    #[test]
    fn classic_setup_moves_as_its_table_says() {
        use ClassicSetup::*;
        use SetupEvent::*;
        let table = [
            (Load, KeyframeChanged, Load),
            (Replaced, KeyframeChanged, Load),
            (Ready, KeyframeChanged, Load),
            (Load, ActuationChanged, Load),
            (Replaced, ActuationChanged, Replaced),
            (Ready, ActuationChanged, Load),
            (Load, KeymapReplacedWhileAttached, Replaced),
            (Replaced, KeymapReplacedWhileAttached, Replaced),
            (Ready, KeymapReplacedWhileAttached, Replaced),
            (Load, Scanned { mode: 0 }, Ready),
            (Replaced, Scanned { mode: 0 }, Ready),
            (Ready, Scanned { mode: 0 }, Ready),
            (Load, Scanned { mode: 1 }, Ready),
            (Replaced, Scanned { mode: 1 }, Load),
            (Ready, Scanned { mode: 1 }, Ready),
        ];
        for (from, event, to) in table {
            assert_eq!(from.next(event), to, "{from:?} on {event:?}");
        }
    }

    const ANSI: KeyframeLayout = KeyframeLayout::Ansi;

    /// Each classic key's actuation and release depth as its table entry and position give them.
    fn expected(rt: &Runtime, mode: u32) -> Vec<(usize, usize, u16, u16)> {
        let lv = rt.layouts[ANSI];
        let mut out = Vec::new();
        let mut k = 0;
        for r in 0..ROWS {
            let width = ROW_LEN[ANSI][r] as usize;
            for c in 0..width - 1 {
                let setting = rt.actuation(lv.as_ref(), mode, k);
                let (act, depth) = match setting {
                    Some(Actuation::Fixed {
                        actuation,
                        release_depth,
                    }) => (actuation, release_depth),
                    Some(Actuation::Rapid {
                        actuation,
                        sensitivity,
                    }) => (actuation, sensitivity),
                    Some(Actuation::Default) | None => (DEFAULT_ACTUATION, DEFAULT_RELEASE_DEPTH),
                };
                let gain = if setting.is_some() {
                    position_gain(ANSI, r, c)
                } else {
                    256
                };
                out.push((r, c, with_gain(act, gain), with_gain(depth, gain)));
                k += 1;
            }
        }
        out
    }

    fn assert_thresholds(rt: &Runtime, mode: u32, when: &str) {
        for (r, c, act, depth) in expected(rt, mode) {
            let s = &rt.classic_settings[r];
            assert_eq!(
                (s.actuation[c], s.release_depth[c]),
                (act, depth),
                "{when}: row {r} key {c}"
            );
        }
    }

    fn attached() -> (Runtime, [u16; SENSORS]) {
        let mut rt = Runtime::default();
        rt.load_keymap(&input("keymap1")).unwrap();
        rt.set_keyframe(Some(Keyframe {
            layout: ANSI,
            switch_feel: 0,
        }));
        let rest = rt.baseline_adc;
        rt.process_scan(&rest);
        (rt, rest)
    }

    #[test]
    fn position_gain_is_applied_once_after_a_mode_change() {
        let (mut rt, rest) = attached();
        assert_thresholds(&rt, 0, "attach");
        assert!(rt.layouts[ANSI].unwrap().num_act_modes > 1);
        rt.active_actuation_mode = 1;
        rt.process_scan(&rest);
        assert_thresholds(&rt, 1, "mode 1");
        rt.active_actuation_mode = 0;
        rt.process_scan(&rest);
        assert_thresholds(&rt, 0, "back to mode 0");
    }

    #[test]
    fn a_mode_the_layout_lacks_is_used_and_reported_as_mode_0() {
        let (mut rt, rest) = attached();
        rt.active_actuation_mode = 99;
        rt.process_scan(&rest);
        assert_thresholds(&rt, 0, "mode 99");
        assert_eq!(rt.effective_actuation_mode(), 0);
        assert_eq!(rt.key_state(0, 0).actuation_mode, 0);
    }

    #[test]
    fn fewer_profiles_uploaded_than_the_active_index_select_profile_0() {
        let mut rt = Runtime::default();
        rt.load_profile_settings(&input("profiles")).unwrap();
        let last = rt.num_profiles - 1;
        assert!(last > 0);
        rt.set_active_profile(last);
        rt.load_profile_settings(&input("profiles")).unwrap();
        assert_eq!(rt.active_profile, last, "an index still stored is kept");
        let mut one = input("profiles")[..16 + 16 + 8].to_vec();
        one[16..20].copy_from_slice(&1u32.to_le_bytes());
        rt.load_profile_settings(&one).unwrap();
        assert_eq!(rt.active_profile, 0);
    }

    #[test]
    fn position_gain_is_applied_once_after_a_keymap_upload() {
        let (mut rt, rest) = attached();
        rt.load_keymap(&input("keymap2")).unwrap();
        rt.process_scan(&rest);
        assert_thresholds(&rt, 0, "new keymap");
    }

    /// Takes keyboard and media-key reports only while `open`.
    struct Gate {
        open: bool,
    }

    impl HidSink for Gate {
        fn keyboard(&mut self, _: u8, _: &[u8; 6], _: &[u8; 32]) -> bool {
            self.open
        }
        fn consumer(&mut self, _: u16) -> bool {
            self.open
        }
        fn functions(&mut self, _: u32) -> bool {
            true
        }
    }

    #[test]
    fn the_scheduler_is_caught_up_once_every_keyboard_and_media_change_is_taken() {
        let mut scheduler = HidScheduler::default();
        let mut desired = HidReport::default();
        desired.keycodes[0] = 0x1A;
        desired.nkro_bitmap[3] = 0x04;
        assert!(!scheduler.caught_up(&desired));
        scheduler.step(&desired, true, true, &mut Gate { open: false });
        assert!(!scheduler.caught_up(&desired), "the endpoint refused it");
        scheduler.step(&desired, true, true, &mut Gate { open: true });
        assert!(scheduler.caught_up(&desired));

        desired.consumer_usage = 0xE9;
        assert!(!scheduler.caught_up(&desired));
        scheduler.step(&desired, true, true, &mut Gate { open: true });
        assert!(scheduler.caught_up(&desired));

        desired.of_func_mask = 1;
        assert!(
            scheduler.caught_up(&desired),
            "function keys don't hold macros back"
        );
    }
}
