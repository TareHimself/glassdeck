//! The key scanner's runtime: one scan pass from 160 ADC readings to key states and a HID
//! report, the keymap, layers, macros and profiles, the frame lifecycle and the serial-link
//! messages (Keyglass `fw_scanner.c` and `fw_lifecycle.c`). Everything here is pure: the
//! firmware feeds it readings and the clock, and does the I/O.

use glassdeck_scanner_proto::keymap::{
    Actuation, DEFAULT_ACTUATION, DEFAULT_RELEASE_DEPTH, KeyCode, Keymap, LayerKind, MAX_BLOB,
    MAX_PROFILES, MacroStep, Profile, ProfileSettings, Section,
};
use glassdeck_scanner_proto::serial::{
    self, FunctionEvents, KeyMask, KeyState, KeyframeLayout, KeyframePhase, SendKey,
    SensorReadings,
};
use glassdeck_scanner_proto::usb::{KeyTravel, OverrideDepth, Release};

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
use crate::sent::SentKeys;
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

/// A macro that is playing, one step a scan.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MacroPlayback {
    pub layout: KeyframeLayout,
    pub id: u16,
    pub step: u32,
    pub next_ms: u32,
    /// The keys its steps hold down.
    pub nkro_bitmap: [u8; 32],
}

/// Keys fall through to layer 0 even when it isn't an active layer.
const FALLBACK_LAYER: u32 = 1;
/// The keymap layer the Fn key holds, which [`KeyMask`] calls Fn.
const FN_LAYER: u32 = 1 << 1;

/// The layers one scan's latching builds up.
struct LayerMasks {
    /// Held by momentary layer keys.
    held: u32,
    effective: u32,
    /// What newly pressed keys look up against.
    lookup: u32,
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

/// What a [`HidReport`] sends on the keyboard endpoint.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct KeyboardReport {
    pub modifiers: u8,
    pub keycodes: [u8; 6],
    pub nkro_bitmap: [u8; 32],
}

impl HidReport {
    pub fn keyboard(&self) -> KeyboardReport {
        KeyboardReport {
            modifiers: self.modifiers,
            keycodes: self.keycodes,
            nkro_bitmap: self.nkro_bitmap,
        }
    }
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

/// A key's actuation depth and how it lets go, after position gain.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct KeyLimits {
    pub actuation: u16,
    pub release: Release,
}

impl KeyLimits {
    /// Before a key's first scan. Zero bytes, like the rest of [`Runtime::DEFAULT`].
    const UNSCANNED: Self = Self {
        actuation: 0,
        release: Release::At(0),
    };

    fn new(actuation: u16, release_depth: u16, rapid: bool, sensitivity: u16) -> Self {
        Self {
            actuation,
            release: if rapid {
                Release::Sensitivity(sensitivity)
            } else {
                Release::At(actuation.saturating_sub(release_depth))
            },
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Runtime {
    pub lifecycle: Lifecycle,
    pub classic_settings: [Settings; ROWS],
    pub classic_keys: [Keys; ROWS],
    pub classic_neighbors: [Neighbors; ROWS],
    pub classic_setup: ClassicSetup,
    pub refinement: Option<Model>,
    pub depth_rows: [DepthRow; ROWS],
    pub refine_rows: [RefineRow; ROWS],
    pub cal: Calibration,
    pub baseline_adc: [u16; SENSORS],
    pub raw_adc: [u16; SENSORS],
    pub sensor_scaled: [i32; SENSORS],
    pub flux: [u16; MAX_KEYS],
    /// The deepest `flux` since the travel was last read, for the key travel view.
    pub travel_peak: [u16; MAX_KEYS],
    /// The depths each key was judged against in the last scan.
    pub limits: [KeyLimits; MAX_KEYS],
    /// Keys the last scan read, in keymap order.
    pub scanned_keys: usize,
    /// Actuation points set over USB, after position gain. Kept across keymap and mode changes,
    /// lost on restart.
    pub actuation_overrides: [Option<OverrideDepth>; MAX_KEYS],
    /// Each key's actuation point from the keymap, after position gain, whether overridden or not.
    pub keymap_actuation: [u16; MAX_KEYS],
    pub motion: [KeyMotion; MAX_KEYS],
    pub rapid: [RapidState; MAX_KEYS],
    pub key_pressed: [bool; MAX_KEYS],
    /// When a fixed key's marginal change began, while one is pending.
    pub fixed_change_since_us: [Option<u32>; MAX_KEYS],
    /// When this scan was taken, for the confirm waits.
    pub scan_us: u32,
    pub neighbor_vetoes: [u8; MAX_KEYS],
    pub last_scan_mode: u16,
    pub latched: [Option<KeyCode>; MAX_KEYS],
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
    pub macro_playback: Option<MacroPlayback>,
    /// Keys left to scripts on the Linux side. RAM only.
    pub key_mask: KeyMask,
    pub sent: SentKeys,
    pub macro_clock_updated: bool,
    pub macro_hid_ready: bool,
    pub macro_clock_ms: u32,
    pub qc_mode: bool,
    pub stress_test_enabled: bool,
    /// The host's lock LEDs: 0x01 Num, 0x02 Caps, 0x04 Scroll.
    pub host_state_status: u8,
    pub platform_dirty: bool,
    pub of_event_seq: u16,
    pub of_event_ring: [u8; 16],
    pub of_event_profiles: [u8; 16],
    pub rest_ref: Option<[i16; KEY_SENSORS]>,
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
        rt.latched = [None; MAX_KEYS];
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
            refinement: None,
            depth_rows: [DepthRow::default(); ROWS],
            refine_rows: [RefineRow::default(); ROWS],
            cal: Calibration::default(),
            baseline_adc: [RESTING_BASELINE; SENSORS],
            raw_adc: [0; SENSORS],
            sensor_scaled: [0; SENSORS],
            flux: [0; MAX_KEYS],
            travel_peak: [0; MAX_KEYS],
            limits: [KeyLimits::UNSCANNED; MAX_KEYS],
            scanned_keys: 0,
            actuation_overrides: [None; MAX_KEYS],
            keymap_actuation: [0; MAX_KEYS],
            motion: [KeyMotion::default(); MAX_KEYS],
            rapid: [RapidState::default(); MAX_KEYS],
            key_pressed: [false; MAX_KEYS],
            fixed_change_since_us: [None; MAX_KEYS],
            scan_us: 0,
            neighbor_vetoes: [0; MAX_KEYS],
            last_scan_mode: 0,
            latched: [None; MAX_KEYS],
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
            macro_playback: None,
            key_mask: KeyMask::default(),
            sent: SentKeys::default(),
            macro_clock_updated: false,
            macro_hid_ready: true,
            macro_clock_ms: 0,
            qc_mode: false,
            stress_test_enabled: false,
            host_state_status: 0,
            platform_dirty: false,
            of_event_seq: 0,
            of_event_ring: [0; 16],
            of_event_profiles: [0; 16],
            rest_ref: None,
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

/// A signed calibrated change per physical sensor, with a ±2 count dead band.
fn scale_sensors(
    raw: &[u16; SENSORS],
    baseline: &[u16; SENSORS],
    cal: &Calibration,
) -> [i32; SENSORS] {
    core::array::from_fn(|s| {
        let scaled = ((raw[s] as i32 - baseline[s] as i32) * cal.factors[s] as i32) >> 8;
        match scaled {
            -2..=2 => 0,
            3.. => scaled - 3,
            _ => scaled + 3,
        }
    })
}

/// Adds an NKRO bitmap's keys to a report, modifiers included, the first six in `keycodes`.
fn add_bitmap(bitmap: &[u8; 32], out: &mut HidReport, nk: &mut usize) {
    for u in 1..=0xFFusize {
        if bitmap[u >> 3] & (1 << (u & 7)) == 0 {
            continue;
        }
        set_bit(&mut out.nkro_bitmap, u);
        if (0xE0..=0xE7).contains(&u) {
            out.modifiers |= 1 << (u - 0xE0);
        } else if u < 0xE0 && *nk < 6 && !out.keycodes[..*nk].contains(&(u as u8)) {
            out.keycodes[*nk] = u as u8;
            *nk += 1;
        }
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
        self.rest_ref = None;
        self.lifecycle.calibrated = false;
        self.advance_setup(SetupEvent::KeyframeChanged);
        self.classic_keys = [Keys::default(); ROWS];
        self.classic_neighbors = [Neighbors::default(); ROWS];
        self.key_pressed = [false; MAX_KEYS];
        self.latched = [None; MAX_KEYS];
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

    pub fn load_keymap(&mut self, keymap: Keymap<'_>) {
        let blob = keymap.blob();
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
        self.macro_playback = None;
        self.reload_actuation();
        if self.keyframe.attached().is_some() {
            self.advance_setup(SetupEvent::KeymapReplacedWhileAttached);
        }
        self.keymap_len = blob.len();
        self.layouts = layouts;
    }

    pub fn load_profile_settings(&mut self, settings: &ProfileSettings) {
        self.num_profiles = settings.profiles().len() as u32;
        self.profiles[..settings.profiles().len()].copy_from_slice(settings.profiles());
        let kept = if self.has_profile(self.active_profile) {
            self.active_profile
        } else {
            0
        };
        self.set_active_profile(kept);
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
    #[allow(clippy::too_many_arguments, reason = "kept as ported, to compare with the C")]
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

    #[allow(clippy::too_many_arguments, reason = "kept as ported, to compare with the C")]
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

    #[allow(clippy::too_many_arguments, reason = "kept as ported, to compare with the C")]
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
        let (act, release_depth) = (
            with_gain(stored_actuation, gain),
            with_gain(stored_release_depth, gain),
        );
        self.keymap_actuation[k] = act;
        let (act, release_depth) = match self.actuation_overrides[k] {
            Some(to) if rapid => (to.get(), release_depth),
            Some(to) => (
                to.get(),
                classic::moved_release_depth(act, release_depth, to.get()),
            ),
            None => (act, release_depth),
        };
        self.limits[k] = KeyLimits::new(act, release_depth, rapid, stored_release_depth);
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
            let n = width - 1;
            let mut field = self.gather_row(layout, r);
            let mut travel = [0i32; MAX_ROW_KEYS];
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
                    self.keymap_actuation[base + c] = self.classic_settings[r].actuation[c];
                    if let Some(to) = self.actuation_overrides[base + c] {
                        self.classic_settings[r].override_actuation(c, to.get());
                    }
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
                self.limits[k] = KeyLimits::new(
                    cfg.actuation[c],
                    cfg.release_depth[c],
                    cfg.rapid[c],
                    cfg.sensitivity[c],
                );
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
        model: Model,
        layout: KeyframeLayout,
        lv: Option<LayoutView>,
        act_mode: u32,
        stronger: bool,
    ) -> usize {
        let mut logical_k = 0;
        for row in 0..ROWS {
            let rlen = ROW_LEN[layout][row] as usize;
            let mut rvals = self.gather_row(layout, row);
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
            let row_keys = ROW_LEN[layout][row] as usize - 1;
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
        self.latched = [None; MAX_KEYS];
        self.macro_playback = None;
        self.effective_layer_bitfield = self.base_layers() | self.toggled_layer_bitfield;
    }

    fn release_keys(&mut self, n_keys: usize) {
        for k in 0..n_keys {
            if !self.key_pressed[k] {
                self.latched[k] = None;
            }
        }
    }

    fn layer_masks(&self, held: u32) -> LayerMasks {
        let effective = self.base_layers() | self.toggled_layer_bitfield | held;
        LayerMasks {
            held,
            effective,
            lookup: effective | FALLBACK_LAYER,
        }
    }

    /// The layers that latched momentary layer keys still hold.
    fn held_layers(&self, lv: &LayoutView, n_keys: usize) -> u32 {
        self.latched[..n_keys]
            .iter()
            .filter_map(|action| match action {
                Some(KeyCode::Layer {
                    kind: LayerKind::Momentary,
                    target,
                }) if (*target as u16) < lv.num_layers => Some(1 << target),
                _ => None,
            })
            .fold(0, |held, layer| held | layer)
    }

    /// Newly pressed layer keys latch until no more change; a key never chains off itself.
    fn latch_layers(&mut self, lv: &LayoutView, n_keys: usize, masks: &mut LayerMasks) {
        for _pass in 0..lv.num_layers {
            let mut changed = false;
            for k in 0..n_keys {
                if !self.key_pressed[k] || self.latched[k].is_some() {
                    continue;
                }
                let kc = self.lookup(lv, masks.lookup, k);
                let KeyCode::Layer { kind, target } = kc else {
                    continue;
                };
                self.latched[k] = Some(kc);
                changed = true;
                if (target as u16) >= lv.num_layers {
                    continue;
                }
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
                    LayerKind::Momentary | LayerKind::Other(_) => masks.held |= 1 << target,
                }
                *masks = self.layer_masks(masks.held);
            }
            if !changed {
                break;
            }
        }
    }

    /// The other newly pressed keys latch against the complete layer mask.
    fn latch_actions(
        &mut self,
        lv: &LayoutView,
        layout: KeyframeLayout,
        n_keys: usize,
        masks: &mut LayerMasks,
    ) {
        for k in 0..n_keys {
            if !self.key_pressed[k] || self.latched[k].is_some() {
                continue;
            }
            if self.key_mask.scripted(masks.effective & FN_LAYER != 0, k) {
                self.latched[k] = Some(KeyCode::Nothing);
                continue;
            }
            let kc = self.lookup(lv, masks.lookup, k);
            self.latched[k] = Some(kc);
            match kc {
                KeyCode::Macro(id) if id < lv.num_macros => {
                    let blob = &self.keymap_blob;
                    self.macro_playback = (lv.macro_len(blob, id) > 0).then(|| {
                        let first = lv.macro_step(blob, id, 0);
                        MacroPlayback {
                            layout,
                            id,
                            step: 0,
                            next_ms: self.macro_clock_ms.wrapping_add(first.delay_ms as u32),
                            nkro_bitmap: [0; 32],
                        }
                    });
                }
                KeyCode::Function(code) => {
                    if self.handle_function(lv, code) {
                        masks.effective =
                            self.base_layers() | self.toggled_layer_bitfield | masks.held;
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
    }

    /// A row's calibrated sensor changes, left to right; columns past its width stay 0.
    fn gather_row(&self, layout: KeyframeLayout, row: usize) -> [i32; MAX_COLS] {
        let width = ROW_LEN[layout][row] as usize;
        let mut values = [0; MAX_COLS];
        for (value, &sensor) in values[..width].iter_mut().zip(&SENSOR_MAP[layout][row]) {
            *value = self.sensor_scaled[sensor as usize];
        }
        values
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
            self.scanned_keys = 0;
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
        self.sensor_scaled = scale_sensors(raw_adc, &self.baseline_adc, &self.cal);
        let layout = keyframe.layout;
        let lv = self.layouts[layout];
        let act_mode = self.effective_actuation_mode();
        if self.last_scan_mode as u32 != act_mode {
            self.reload_actuation();
            self.last_scan_mode = act_mode as u16;
        }
        let stronger = feel_boosted(keyframe.switch_feel, &self.cal);
        let mut n_keys = if let Some(model) = self.refinement {
            self.scan_refined(model, layout, lv, act_mode, stronger)
        } else {
            self.scan_classic(layout, lv, act_mode, stronger)
        };
        self.scanned_keys = n_keys.min(MAX_KEYS);
        for k in 0..self.scanned_keys {
            self.travel_peak[k] = self.travel_peak[k].max(self.flux[k]);
        }

        let Some(lv) = lv else {
            self.clear_actions();
            return out;
        };
        n_keys = n_keys.min(lv.num_keys as usize);
        self.release_keys(n_keys);
        let mut masks = self.layer_masks(self.held_layers(&lv, n_keys));
        self.latch_layers(&lv, n_keys, &mut masks);
        self.latch_actions(&lv, layout, n_keys, &mut masks);
        self.effective_layer_bitfield = masks.effective;
        self.advance_macro(&lv);
        self.sent.start_report(self.macro_hid_ready);
        self.build_report(&lv, n_keys, &mut out);
        out
    }

    /// Plays at most one macro step a scan, and only when the keyboard endpoint can send this scan's
    /// report, so no press or release in between is lost.
    fn advance_macro(&mut self, lv: &LayoutView) {
        let Some(mut playback) = self.macro_playback else {
            return;
        };
        let layout = self.keyframe.attached().map(|k| k.layout);
        if Some(playback.layout) != layout || playback.id >= lv.num_macros {
            self.macro_playback = None;
            return;
        }
        if !self.macro_hid_ready {
            return;
        }
        let blob = &self.keymap_blob;
        let len = lv.macro_len(blob, playback.id);
        if playback.step >= len {
            self.macro_playback = None;
            return;
        }
        if self.macro_clock_ms.wrapping_sub(playback.next_ms) as i32 >= 0 {
            let step = lv.macro_step(blob, playback.id, playback.step);
            let usage = step.usage as usize;
            if usage > 0 {
                if step.down {
                    set_bit(&mut playback.nkro_bitmap, usage);
                } else {
                    playback.nkro_bitmap[usage >> 3] &= !(1 << (usage & 7));
                }
            }
            playback.step += 1;
            if playback.step < len {
                let next = lv.macro_step(blob, playback.id, playback.step);
                playback.next_ms = self.macro_clock_ms.wrapping_add(next.delay_ms as u32);
            }
            self.macro_playback = Some(playback);
        }
    }

    fn build_report(&self, _lv: &LayoutView, n_keys: usize, out: &mut HidReport) {
        let mut nk = 0;
        for k in 0..n_keys {
            if !self.key_pressed[k] {
                continue;
            }
            let Some(action) = self.latched[k] else {
                continue;
            };
            match action {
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
        if let Some(playback) = &self.macro_playback {
            add_bitmap(&playback.nkro_bitmap, out, &mut nk);
        }
        add_bitmap(&self.sent.keyboard(), out, &mut nk);
        if out.consumer_usage == 0 {
            out.consumer_usage = self.sent.consumer();
        }
    }

    /// Leaves key slots to scripts. A held key that becomes scripted lets go, so the PC never sees
    /// it stuck; Fn and other layer keys always stay the keymap's.
    pub fn set_key_mask(&mut self, mask: KeyMask) {
        self.key_mask = mask;
        let fn_layer = self.effective_layer_bitfield & FN_LAYER != 0;
        for (k, latched) in self.latched.iter_mut().enumerate() {
            if mask.scripted(fn_layer, k) && !matches!(latched, None | Some(KeyCode::Layer { .. })) {
                *latched = Some(KeyCode::Nothing);
            }
        }
    }

    pub fn send_key(&mut self, send: SendKey) {
        self.sent.apply(send);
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

    /// Each key the last scan read, for `GET_KEY_TRAVEL`.
    pub fn key_travel(&self) -> impl ExactSizeIterator<Item = KeyTravel> + '_ {
        (0..self.scanned_keys).map(|k| KeyTravel {
            travel: self.flux[k],
            peak: self.travel_peak[k],
            actuation: self.limits[k].actuation,
            keymap_actuation: self.keymap_actuation[k],
            release: self.limits[k].release,
            pressed: self.key_pressed[k],
            overridden: self.actuation_overrides[k].is_some(),
        })
    }

    /// Moves key `k`'s actuation point until the scanner restarts, or back to the keymap's with
    /// `None`; whether `k` is a key.
    pub fn set_key_actuation(&mut self, k: usize, to: Option<OverrideDepth>) -> bool {
        let Some(slot) = self.actuation_overrides.get_mut(k) else {
            return false;
        };
        *slot = to;
        self.reload_actuation();
        true
    }

    /// Starts the next peaks from the current travel, once a reader has the last ones.
    pub fn restart_travel_peaks(&mut self) {
        self.travel_peak = self.flux;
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
        let reference = self.rest_ref.as_ref();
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

    /// Finishes an attached scan after the key decisions. Returns true only when `rest_ref` is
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
        self.rest_ref = Some(core::array::from_fn(|i| self.baseline_adc[i] as i16));
        true
    }
}

/// Sends at most one keyboard or consumer report per ready opportunity on the keyboard endpoint,
/// and drains the vendor-HID function queue whenever its own endpoint is ready.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct HidScheduler {
    /// Once the keyboard endpoint has taken a report.
    pub last_keyboard: Option<KeyboardReport>,
    /// The host starts with no media key held, so there is no first consumer report to send.
    pub last_consumer_usage: u16,
    /// Once the vendor endpoint has taken a mask.
    pub last_of_func_mask: Option<u32>,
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
        self.last_keyboard == Some(desired.keyboard())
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
            Some(self.of_queue[(self.of_q_tail.wrapping_sub(1) & 15) as usize])
        } else {
            self.last_of_func_mask
        };
        if last_queued != Some(desired.of_func_mask) {
            if queued >= 16 {
                self.of_q_head = self.of_q_head.wrapping_add(1);
            }
            self.of_queue[(self.of_q_tail & 15) as usize] = desired.of_func_mask;
            self.of_q_tail = self.of_q_tail.wrapping_add(1);
        }
        if of_ep_ready && self.of_q_head != self.of_q_tail {
            let mask = self.of_queue[(self.of_q_head & 15) as usize];
            if sink.functions(mask) {
                self.last_of_func_mask = Some(mask);
                self.of_q_head = self.of_q_head.wrapping_add(1);
            }
        }
        if !ep_ready {
            return;
        }
        let keyboard = desired.keyboard();
        if self.last_keyboard != Some(keyboard) {
            if sink.keyboard(keyboard.modifiers, &keyboard.keycodes, &keyboard.nkro_bitmap) {
                self.last_keyboard = Some(keyboard);
            }
            // The keyboard endpoint is busy with this report; the consumer update waits a tick.
            return;
        }
        if self.last_consumer_usage != desired.consumer_usage && sink.consumer(desired.consumer_usage)
        {
            self.last_consumer_usage = desired.consumer_usage;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing_runtime::input;
    use glassdeck_scanner_proto::serial::SentKey;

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
        rt.load_keymap(Keymap::parse(&input("keymap1")).unwrap());
        rt.set_keyframe(Some(Keyframe {
            layout: ANSI,
            switch_feel: 0,
        }));
        let rest = rt.baseline_adc;
        rt.process_scan(&rest);
        (rt, rest)
    }

    #[test]
    fn key_travel_reports_every_scanned_key_against_the_depths_it_was_judged_by() {
        let (mut rt, rest) = attached();
        let expected = expected(&rt, 0);
        let keys: Vec<KeyTravel> = rt.key_travel().collect();
        assert_eq!(keys.len(), expected.len());
        for (key, (r, c, act, depth)) in keys.iter().zip(expected) {
            assert_eq!((key.actuation, key.keymap_actuation), (act, act), "row {r} key {c}");
            let s = &rt.classic_settings[r];
            let release = if s.rapid[c] {
                Release::Sensitivity(s.sensitivity[c])
            } else {
                Release::At(act - depth)
            };
            assert_eq!(key.release, release, "row {r} key {c}");
        }
        rt.travel_peak[3] = 900;
        assert_eq!(rt.key_travel().nth(3).unwrap().peak, 900);
        rt.restart_travel_peaks();
        rt.process_scan(&rest);
        assert_eq!(rt.key_travel().nth(3).unwrap().peak, rt.flux[3]);
    }

    #[test]
    fn an_actuation_override_moves_one_key_and_survives_a_mode_change() {
        let (mut rt, rest) = attached();
        let k = 3;
        let before: Vec<KeyTravel> = rt.key_travel().collect();
        let Release::At(release) = before[k].release else {
            panic!("key {k} is rapid in keymap1");
        };
        assert!(rt.set_key_actuation(k, OverrideDepth::new(400)));
        rt.process_scan(&rest);
        let after: Vec<KeyTravel> = rt.key_travel().collect();
        assert_eq!(after[k].actuation, 400);
        assert_eq!(after[k].keymap_actuation, before[k].actuation);
        assert!(after[k].overridden);
        let depth = before[k].actuation - release;
        let moved = classic::moved_release_depth(before[k].actuation, depth, 400);
        assert_eq!(after[k].release, Release::At(400 - moved));
        for (i, (a, b)) in after.iter().zip(&before).enumerate() {
            if i != k {
                assert_eq!(
                    (a.actuation, a.release, a.overridden),
                    (b.actuation, b.release, false),
                    "key {i}"
                );
            }
        }

        rt.active_actuation_mode = 1;
        rt.process_scan(&rest);
        assert_eq!(rt.key_travel().nth(k).unwrap().actuation, 400);

        rt.active_actuation_mode = 0;
        assert!(rt.set_key_actuation(k, None));
        rt.process_scan(&rest);
        let back = KeyTravel {
            peak: rt.travel_peak[k],
            ..before[k]
        };
        assert_eq!(rt.key_travel().nth(k).unwrap(), back);
        assert!(!rt.set_key_actuation(MAX_KEYS, None));
    }

    /// `rest` with key `c` of row `r` pressed `travel` deep, as the sensors on either side see it.
    fn pressing(rest: &[u16; SENSORS], r: usize, c: usize, travel: i32) -> [u16; SENSORS] {
        let mut raw = *rest;
        let (left, right) = (SENSOR_MAP[ANSI][r][c] as usize, SENSOR_MAP[ANSI][r][c + 1] as usize);
        raw[left] = (raw[left] as i32 + travel / 2) as u16;
        raw[right] = (raw[right] as i32 - travel / 2) as u16;
        raw
    }

    fn scans(rt: &mut Runtime, raw: &[u16; SENSORS], n: usize) -> HidReport {
        (0..n).map(|_| rt.process_scan(raw)).last().unwrap()
    }

    #[test]
    fn a_scripted_key_sends_nothing_and_a_held_one_lets_go() {
        let (mut rt, rest) = attached();
        let down = pressing(&rest, 2, 3, 1600);
        let typed = scans(&mut rt, &down, 20);
        let k = (0..MAX_KEYS).find(|&k| rt.key_pressed[k]).expect("the press registers");
        assert_ne!(typed.nkro_bitmap, [0; 32], "a stock key types");

        let mut mask = KeyMask::default();
        mask.layers[0][k / 8] |= 1 << (k % 8);
        rt.set_key_mask(mask);
        assert_eq!(scans(&mut rt, &down, 2).nkro_bitmap, [0; 32], "held, it lets go");
        assert!(rt.key_pressed[k], "Linux still sees it held");
        scans(&mut rt, &rest, 20);
        assert_eq!(scans(&mut rt, &down, 20).nkro_bitmap, [0; 32], "pressed again, it stays quiet");

        rt.set_key_mask(KeyMask::default());
        assert_eq!(scans(&mut rt, &down, 2).nkro_bitmap, [0; 32], "unmasked while held, no press out of nowhere");
        scans(&mut rt, &rest, 20);
        assert_eq!(scans(&mut rt, &down, 20), typed);
    }

    #[test]
    fn a_sent_key_reaches_the_report() {
        let (mut rt, rest) = attached();
        rt.send_key(SendKey { key: SentKey::Keyboard(0x04), down: true });
        rt.send_key(SendKey { key: SentKey::Keyboard(0x04), down: false });
        rt.send_key(SendKey { key: SentKey::Consumer(0xCD), down: true });
        let report = rt.process_scan(&rest);
        assert_eq!((report.keycodes[0], report.consumer_usage), (0x04, 0xCD));
        let report = rt.process_scan(&rest);
        assert_eq!((report.keycodes[0], report.consumer_usage), (0, 0xCD));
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
        rt.load_profile_settings(&ProfileSettings::parse_upload(&input("profiles")).unwrap());
        let last = rt.num_profiles - 1;
        assert!(last > 0);
        rt.set_active_profile(last);
        rt.load_profile_settings(&ProfileSettings::parse_upload(&input("profiles")).unwrap());
        assert_eq!(rt.active_profile, last, "an index still stored is kept");
        let mut one = input("profiles")[..16 + 16 + 8].to_vec();
        one[16..20].copy_from_slice(&1u32.to_le_bytes());
        rt.load_profile_settings(&ProfileSettings::parse_upload(&one).unwrap());
        assert_eq!(rt.active_profile, 0);
    }

    #[test]
    fn position_gain_is_applied_once_after_a_keymap_upload() {
        let (mut rt, rest) = attached();
        rt.load_keymap(Keymap::parse(&input("keymap2")).unwrap());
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
