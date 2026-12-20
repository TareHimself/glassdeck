//! What the command interface's requests and responses carry.

/// The argument of `SET_LANGUAGE`, `SET_PLATFORM` and `SET_ACTIVE_PROFILE`. Like the stock
/// firmware, bytes after the first four are ignored.
pub fn u32_argument(payload: &[u8]) -> Option<u32> {
    Some(u32::from_le_bytes(payload.get(..4)?.try_into().ok()?))
}

fn word(bytes: &[u8], at: usize) -> u32 {
    u32::from_le_bytes(bytes[at..at + 4].try_into().unwrap())
}

/// The `GET_RUNTIME_STATE` answer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RuntimeState {
    pub active_profile: u32,
    pub actuation_mode: u32,
    pub platform_code: u32,
}

impl RuntimeState {
    pub const LEN: usize = 12;

    pub fn encode(&self) -> [u8; Self::LEN] {
        words([self.active_profile, self.actuation_mode, self.platform_code])
    }

    pub fn parse(payload: &[u8]) -> Option<Self> {
        let p: &[u8; Self::LEN] = payload.try_into().ok()?;
        Some(Self {
            active_profile: word(p, 0),
            actuation_mode: word(p, 4),
            platform_code: word(p, 8),
        })
    }
}

fn words<const N: usize, const BYTES: usize>(values: [u32; N]) -> [u8; BYTES] {
    const { assert!(N * 4 == BYTES) };
    let mut out = [0; BYTES];
    for (slot, value) in out.as_chunks_mut::<4>().0.iter_mut().zip(values) {
        *slot = value.to_le_bytes();
    }
    out
}

/// When a key lets go: below a fixed depth, or a distance back up from its deepest point.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Release {
    At(u16),
    /// Rapid trigger.
    Sensitivity(u16),
}

/// One key in the `GET_KEY_TRAVEL` answer, in the units the keymap's actuation depths use.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct KeyTravel {
    pub travel: u16,
    /// The deepest travel since the last `GET_KEY_TRAVEL`.
    pub peak: u16,
    /// After position gain, as the scan compares it.
    pub actuation: u16,
    /// What `actuation` is when no `SET_KEY_ACTUATION` moves it.
    pub keymap_actuation: u16,
    pub release: Release,
    pub pressed: bool,
    /// `actuation` comes from `SET_KEY_ACTUATION`, not the keymap.
    pub overridden: bool,
}

const PRESSED: u8 = 1;
const RAPID: u8 = 2;
const OVERRIDDEN: u8 = 4;

impl KeyTravel {
    pub const LEN: usize = 11;

    pub fn encode(&self) -> [u8; Self::LEN] {
        let (release, rapid) = match self.release {
            Release::At(depth) => (depth, 0),
            Release::Sensitivity(distance) => (distance, RAPID),
        };
        let mut out = [0; Self::LEN];
        out[0..2].copy_from_slice(&self.travel.to_le_bytes());
        out[2..4].copy_from_slice(&self.peak.to_le_bytes());
        out[4..6].copy_from_slice(&self.actuation.to_le_bytes());
        out[6..8].copy_from_slice(&self.keymap_actuation.to_le_bytes());
        out[8..10].copy_from_slice(&release.to_le_bytes());
        out[10] = rapid
            | if self.pressed { PRESSED } else { 0 }
            | if self.overridden { OVERRIDDEN } else { 0 };
        out
    }

    fn parse(p: &[u8; Self::LEN]) -> Option<Self> {
        let half = |at: usize| u16::from_le_bytes([p[at], p[at + 1]]);
        let flags = p[10];
        if flags & !(PRESSED | RAPID | OVERRIDDEN) != 0 {
            return None;
        }
        Some(Self {
            travel: half(0),
            peak: half(2),
            actuation: half(4),
            keymap_actuation: half(6),
            release: if flags & RAPID != 0 {
                Release::Sensitivity(half(8))
            } else {
                Release::At(half(8))
            },
            pressed: flags & PRESSED != 0,
            overridden: flags & OVERRIDDEN != 0,
        })
    }
}

pub const KEY_TRAVEL_FORMAT: u8 = 1;
const KEY_TRAVEL_HEADER_LEN: usize = 2;

/// The `GET_KEY_TRAVEL` answer: the format, the key count, then each key in keymap order.
pub struct KeyTravelAnswer<'a> {
    keys: &'a [[u8; KeyTravel::LEN]],
}

impl<'a> KeyTravelAnswer<'a> {
    pub const fn len(keys: usize) -> usize {
        KEY_TRAVEL_HEADER_LEN + keys * KeyTravel::LEN
    }

    /// Writes the answer for `keys` to `out`; the bytes written, or `None` when they don't fit.
    pub fn encode(keys: impl ExactSizeIterator<Item = KeyTravel>, out: &mut [u8]) -> Option<usize> {
        let len = Self::len(keys.len());
        let count = u8::try_from(keys.len()).ok()?;
        let out = out.get_mut(..len)?;
        out[0] = KEY_TRAVEL_FORMAT;
        out[1] = count;
        let slots = out[KEY_TRAVEL_HEADER_LEN..]
            .as_chunks_mut::<{ KeyTravel::LEN }>()
            .0;
        for (slot, key) in slots.iter_mut().zip(keys) {
            *slot = key.encode();
        }
        Some(len)
    }

    pub fn parse(payload: &'a [u8]) -> Option<Self> {
        let (&[format, count], rest) = payload.split_first_chunk::<KEY_TRAVEL_HEADER_LEN>()?;
        if format != KEY_TRAVEL_FORMAT || rest.len() != count as usize * KeyTravel::LEN {
            return None;
        }
        let (keys, _) = rest.as_chunks::<{ KeyTravel::LEN }>();
        keys.iter()
            .all(|k| KeyTravel::parse(k).is_some())
            .then_some(Self { keys })
    }

    pub fn keys(&self) -> impl ExactSizeIterator<Item = KeyTravel> + 'a {
        self.keys
            .iter()
            .map(|k| KeyTravel::parse(k).expect("checked in parse"))
    }
}

/// An actuation point a key may be moved to: deep enough that a key at rest never reaches it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct OverrideDepth(u16);

impl OverrideDepth {
    pub const MIN: u16 = 200;

    pub fn new(depth: u16) -> Option<Self> {
        (depth >= Self::MIN).then_some(Self(depth))
    }

    pub fn get(self) -> u16 {
        self.0
    }
}

/// A `SET_KEY_ACTUATION` request: the key, in keymap order, and its new actuation point after
/// position gain, or `None` to go back to the keymap's.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ActuationOverride {
    pub key: u8,
    pub to: Option<OverrideDepth>,
}

const KEYMAP_DEPTH: u16 = 0;

impl ActuationOverride {
    pub const LEN: usize = 3;

    pub fn encode(&self) -> [u8; Self::LEN] {
        let depth = self.to.map_or(KEYMAP_DEPTH, OverrideDepth::get).to_le_bytes();
        [self.key, depth[0], depth[1]]
    }

    pub fn parse(payload: &[u8]) -> Option<Self> {
        let &[key, low, high] = payload else {
            return None;
        };
        let to = match u16::from_le_bytes([low, high]) {
            KEYMAP_DEPTH => None,
            depth => Some(OverrideDepth::new(depth)?),
        };
        Some(Self { key, to })
    }
}

pub const REFINEMENT_FORMAT: u32 = 1;
pub const REFINEMENT_HEADER_LEN: usize = 16;
pub const REFINEMENT_PAYLOAD_LEN: usize = 1456;
pub const REFINEMENT_RECORD_LEN: usize = REFINEMENT_HEADER_LEN + REFINEMENT_PAYLOAD_LEN;
const REFINEMENT_MAGIC: &[u8; 4] = b"OFRM";

/// A press-refinement record (`OFRM`) whose header and payload CRC check out.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RefinementRecord<'a> {
    bytes: &'a [u8; REFINEMENT_RECORD_LEN],
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RefinementError {
    WrongLength(usize),
    BadMagic,
    UnsupportedFormat(u32),
    WrongPayloadLength(u32),
    BadCrc,
}

impl<'a> RefinementRecord<'a> {
    pub fn parse(bytes: &'a [u8]) -> Result<Self, RefinementError> {
        let bytes: &[u8; REFINEMENT_RECORD_LEN] = bytes
            .try_into()
            .map_err(|_| RefinementError::WrongLength(bytes.len()))?;
        if &bytes[..4] != REFINEMENT_MAGIC {
            return Err(RefinementError::BadMagic);
        }
        if word(bytes, 4) != REFINEMENT_FORMAT {
            return Err(RefinementError::UnsupportedFormat(word(bytes, 4)));
        }
        if word(bytes, 8) as usize != REFINEMENT_PAYLOAD_LEN {
            return Err(RefinementError::WrongPayloadLength(word(bytes, 8)));
        }
        let record = Self { bytes };
        if zlib_crc32(record.payload()) != record.payload_crc() {
            return Err(RefinementError::BadCrc);
        }
        Ok(record)
    }

    pub fn bytes(&self) -> &'a [u8; REFINEMENT_RECORD_LEN] {
        self.bytes
    }

    pub fn payload(&self) -> &'a [u8; REFINEMENT_PAYLOAD_LEN] {
        self.bytes.last_chunk().expect("the payload ends the record")
    }

    pub fn payload_crc(&self) -> u32 {
        word(self.bytes, 12)
    }
}

/// What `PRESS_REFINEMENT_STATUS` reports.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RefinementState {
    Absent,
    /// Stored; `active` when the scan uses it.
    Installed {
        active: bool,
        payload_crc: u32,
    },
    Invalid,
    StorageUnavailable,
}

impl RefinementState {
    pub const LEN: usize = 16;

    pub fn encode(&self) -> [u8; Self::LEN] {
        let installed = REFINEMENT_PAYLOAD_LEN as u32;
        let (state, len, crc) = match *self {
            Self::Absent => (0, 0, 0),
            Self::Installed {
                active: true,
                payload_crc,
            } => (1, installed, payload_crc),
            Self::Invalid => (2, 0, 0),
            Self::StorageUnavailable => (3, 0, 0),
            Self::Installed {
                active: false,
                payload_crc,
            } => (4, installed, payload_crc),
        };
        words([REFINEMENT_FORMAT, state, len, crc])
    }

    pub fn parse(payload: &[u8]) -> Option<Self> {
        let p: &[u8; Self::LEN] = payload.try_into().ok()?;
        if word(p, 0) != REFINEMENT_FORMAT {
            return None;
        }
        let installed = |active| {
            (word(p, 8) as usize == REFINEMENT_PAYLOAD_LEN).then_some(Self::Installed {
                active,
                payload_crc: word(p, 12),
            })
        };
        match word(p, 4) {
            0 => Some(Self::Absent),
            1 => installed(true),
            2 => Some(Self::Invalid),
            3 => Some(Self::StorageUnavailable),
            4 => installed(false),
            _ => None,
        }
    }
}

const ZLIB_CRC_TABLE: [u32; 256] = {
    let mut table = [0u32; 256];
    let mut i = 0;
    while i < 256 {
        let mut crc = i as u32;
        let mut bit = 0;
        while bit < 8 {
            crc = if crc & 1 != 0 {
                (crc >> 1) ^ 0xEDB8_8320
            } else {
                crc >> 1
            };
            bit += 1;
        }
        table[i] = crc;
        i += 1;
    }
    table
};

/// CRC-32/ISO-HDLC, as `zlib.crc32` computes it. Not the serial link's CRC.
pub fn zlib_crc32(data: &[u8]) -> u32 {
    !data.iter().fold(!0u32, |crc, &byte| {
        ZLIB_CRC_TABLE[((crc ^ byte as u32) & 0xFF) as usize] ^ (crc >> 8)
    })
}
