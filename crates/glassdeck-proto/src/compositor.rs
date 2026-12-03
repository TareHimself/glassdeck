//! The receiver's compositor socket, for renderers on the keyboard itself (glassdeck-gpu).
//!
//! One message per SOCK_SEQPACKET datagram, little-endian: `[version u8][kind u8][0 u8; 2][body]`.
//! `Register` carries the buffer's dma-buf fd as SCM_RIGHTS; no other message carries an fd.

use std::fmt;

use crate::Kind;

pub const VERSION: u8 = 1;
pub const HEADER_LEN: usize = 4;
/// Room for the longest message: `Data` at its largest.
pub const MAX_MESSAGE_LEN: usize = HEADER_LEN + MAX_DATA_LEN;
/// What a canvas's host half may send in one `Data`; it's latest-wins state, not a file.
pub const MAX_DATA_LEN: usize = 60 * 1024;

const KIND_REGISTER: u8 = 1;
const KIND_PRESENT: u8 = 2;
const KIND_REGISTERED: u8 = 3;
const KIND_REFUSED: u8 = 4;
const KIND_RELEASED: u8 = 5;
const KIND_DATA: u8 = 6;
const KIND_SCRIPT_MESSAGE: u8 = 7;
const KIND_SCRIPT_CRASHED: u8 = 9;
const KIND_KEY: u8 = 10;
const KIND_CLEAR: u8 = 11;
/// key, down, then the key's x, y, width and height
const KEY_LEN: usize = 11;
const REGISTER_LEN: usize = 28;
const ID_LEN: usize = 4;
/// kind, message number; `ToCompositor`'s has no kind, since a canvas only sends `HostEvent`s
const SCRIPT_MESSAGE_FIXED_LEN: usize = 3;
/// The most a canvas script message's values may pack to, so the message fits one datagram.
pub const MAX_SCRIPT_PAYLOAD_LEN: usize = MAX_DATA_LEN - SCRIPT_MESSAGE_FIXED_LEN;
/// Plenty for a reason, and far inside one datagram
const MAX_REASON_LEN: usize = 512 - HEADER_LEN;

/// A single-plane buffer layout; its fd travels beside the message.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BufferLayout {
    pub width: u32,
    pub height: u32,
    /// DRM fourcc, e.g. XR24
    pub fourcc: u32,
    pub stride: u32,
    pub offset: u32,
    pub modifier: u64,
}

pub type BufferId = u32;

/// Renderer to receiver.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ToCompositor {
    /// Answered with `Registered` or `Refused`, in order.
    Register(BufferLayout),
    /// Show this buffer from the next flip. It comes back as `Released` once replaced on screen,
    /// or at once if the renderer doesn't own the screen right now.
    Present(BufferId),
    /// A `HostEvent` the canvas's script sent its host half.
    ScriptMessage { message: u16, payload: Vec<u8> },
    /// The canvas's script crashed, so the renderer is about to stop. It's not sent for anything else.
    ScriptCrashed { error: String },
    /// There's nothing to show: the layer comes off the screen until the next `Present`. Only the key
    /// effect layer can be cleared.
    Clear,
}

/// Receiver to renderer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FromCompositor {
    Registered(BufferId),
    /// The buffer can't be scanned out; the renderer should give up rather than show nothing.
    Refused {
        reason: String,
    },
    /// The renderer may draw into this buffer again.
    Released(BufferId),
    /// What the canvas's host half sent, for its script: MessagePack, at most `MAX_DATA_LEN` bytes.
    Data(Vec<u8>),
    /// A message from the canvas's host half, for its script's `bridge.on_<message>`.
    ScriptMessage { kind: Kind, message: u16, payload: Vec<u8> },
    /// A key went down or up, for a key effect. `at` is the key in upright panel pixels: x, y, width, height.
    Key { key: u16, down: bool, at: [u16; 4] },
}

#[derive(Debug, PartialEq, Eq)]
pub enum CompositorProtoError {
    UnsupportedVersion(u8),
    UnknownKind(u8),
    BadLength { kind: u8, len: usize },
    TooShort(usize),
    ReasonNotUtf8,
    DataTooLong(usize),
    ScriptPayloadTooLong(usize),
    BadScriptKind(u8),
}

impl fmt::Display for CompositorProtoError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UnsupportedVersion(v) => write!(f, "unsupported compositor protocol version {v} (expected {VERSION})"),
            Self::UnknownKind(k) => write!(f, "unknown compositor message kind {k}"),
            Self::BadLength { kind, len } => write!(f, "compositor message kind {kind} has invalid length {len}"),
            Self::TooShort(len) => write!(f, "compositor message of {len} bytes is shorter than its header"),
            Self::ReasonNotUtf8 => write!(f, "refusal reason is not UTF-8"),
            Self::DataTooLong(len) => write!(f, "{len} bytes of canvas data is more than the {MAX_DATA_LEN} a message holds"),
            Self::ScriptPayloadTooLong(len) => {
                write!(f, "a canvas message of {len} bytes is more than the {MAX_SCRIPT_PAYLOAD_LEN} one message holds")
            }
            Self::BadScriptKind(k) => write!(f, "a canvas message of unknown kind {k}"),
        }
    }
}

impl std::error::Error for CompositorProtoError {}

fn script_payload_fits(payload: &[u8]) -> Result<(), CompositorProtoError> {
    match payload.len() <= MAX_SCRIPT_PAYLOAD_LEN {
        true => Ok(()),
        false => Err(CompositorProtoError::ScriptPayloadTooLong(payload.len())),
    }
}

impl ToCompositor {
    /// Refused rather than cut when it's too long for one message.
    pub fn script_message(message: u16, payload: Vec<u8>) -> Result<Self, CompositorProtoError> {
        script_payload_fits(&payload)?;
        Ok(Self::ScriptMessage { message, payload })
    }

    pub fn encode(&self) -> Vec<u8> {
        match self {
            &Self::Register(layout) => {
                let mut body = Vec::with_capacity(REGISTER_LEN);
                for field in [layout.width, layout.height, layout.fourcc, layout.stride, layout.offset] {
                    body.extend_from_slice(&field.to_le_bytes());
                }
                body.extend_from_slice(&layout.modifier.to_le_bytes());
                with_header(KIND_REGISTER, &body)
            }
            Self::Present(id) => with_header(KIND_PRESENT, &id.to_le_bytes()),
            Self::ScriptMessage { message, payload } => with_header(KIND_SCRIPT_MESSAGE, &[&message.to_le_bytes(), payload.as_slice()].concat()),
            Self::ScriptCrashed { error } => with_header(KIND_SCRIPT_CRASHED, truncate_utf8(error, MAX_REASON_LEN).as_bytes()),
            Self::Clear => with_header(KIND_CLEAR, &[]),
        }
    }

    pub fn decode(message: &[u8]) -> Result<Self, CompositorProtoError> {
        let (kind, body) = split_header(message)?;
        let bad_length = || CompositorProtoError::BadLength { kind, len: body.len() };
        match kind {
            KIND_REGISTER if body.len() == REGISTER_LEN => Ok(Self::Register(BufferLayout {
                width: u32_at(body, 0),
                height: u32_at(body, 4),
                fourcc: u32_at(body, 8),
                stride: u32_at(body, 12),
                offset: u32_at(body, 16),
                modifier: u64::from_le_bytes(body[20..28].try_into().expect("8 bytes")),
            })),
            KIND_PRESENT if body.len() == ID_LEN => Ok(Self::Present(u32_at(body, 0))),
            KIND_SCRIPT_MESSAGE if body.len() >= 2 => Ok(Self::ScriptMessage { message: u16::from_le_bytes([body[0], body[1]]), payload: body[2..].to_vec() }),
            KIND_SCRIPT_CRASHED => {
                let error = std::str::from_utf8(body).map_err(|_| CompositorProtoError::ReasonNotUtf8)?;
                Ok(Self::ScriptCrashed { error: error.to_owned() })
            }
            KIND_CLEAR if body.is_empty() => Ok(Self::Clear),
            KIND_REGISTER | KIND_PRESENT | KIND_SCRIPT_MESSAGE | KIND_CLEAR => Err(bad_length()),
            other => Err(CompositorProtoError::UnknownKind(other)),
        }
    }
}

impl FromCompositor {
    /// `Data` longer than `MAX_DATA_LEN` is refused rather than cut.
    pub fn data(payload: Vec<u8>) -> Result<Self, CompositorProtoError> {
        if payload.len() > MAX_DATA_LEN {
            return Err(CompositorProtoError::DataTooLong(payload.len()));
        }
        Ok(Self::Data(payload))
    }

    /// Refused rather than cut when it's too long for one message.
    pub fn script_message(kind: Kind, message: u16, payload: Vec<u8>) -> Result<Self, CompositorProtoError> {
        script_payload_fits(&payload)?;
        Ok(Self::ScriptMessage { kind, message, payload })
    }

    pub fn encode(&self) -> Vec<u8> {
        match self {
            Self::Registered(id) => with_header(KIND_REGISTERED, &id.to_le_bytes()),
            Self::Refused { reason } => with_header(KIND_REFUSED, truncate_utf8(reason, MAX_REASON_LEN).as_bytes()),
            Self::Released(id) => with_header(KIND_RELEASED, &id.to_le_bytes()),
            Self::Data(payload) => with_header(KIND_DATA, payload),
            Self::ScriptMessage { kind, message, payload } => {
                let kind = Kind::ALL.iter().position(|k| k == kind).expect("Kind::ALL lists every kind") as u8;
                with_header(KIND_SCRIPT_MESSAGE, &[&[kind], message.to_le_bytes().as_slice(), payload].concat())
            }
            Self::Key { key, down, at } => {
                let mut body = Vec::with_capacity(KEY_LEN);
                body.extend_from_slice(&key.to_le_bytes());
                body.push(u8::from(*down));
                for side in at {
                    body.extend_from_slice(&side.to_le_bytes());
                }
                with_header(KIND_KEY, &body)
            }
        }
    }

    pub fn decode(message: &[u8]) -> Result<Self, CompositorProtoError> {
        let (kind, body) = split_header(message)?;
        let bad_length = || CompositorProtoError::BadLength { kind, len: body.len() };
        match kind {
            KIND_REGISTERED if body.len() == ID_LEN => Ok(Self::Registered(u32_at(body, 0))),
            KIND_RELEASED if body.len() == ID_LEN => Ok(Self::Released(u32_at(body, 0))),
            KIND_REFUSED => {
                let reason = std::str::from_utf8(body).map_err(|_| CompositorProtoError::ReasonNotUtf8)?;
                Ok(Self::Refused { reason: reason.to_owned() })
            }
            KIND_DATA if body.len() <= MAX_DATA_LEN => Ok(Self::Data(body.to_vec())),
            KIND_DATA => Err(CompositorProtoError::DataTooLong(body.len())),
            KIND_SCRIPT_MESSAGE if body.len() >= SCRIPT_MESSAGE_FIXED_LEN => Ok(Self::ScriptMessage {
                kind: *Kind::ALL.get(usize::from(body[0])).ok_or(CompositorProtoError::BadScriptKind(body[0]))?,
                message: u16::from_le_bytes([body[1], body[2]]),
                payload: body[SCRIPT_MESSAGE_FIXED_LEN..].to_vec(),
            }),
            KIND_SCRIPT_MESSAGE => Err(bad_length()),
            KIND_KEY if body.len() == KEY_LEN && body[2] <= 1 => {
                let u16_at = |at: usize| u16::from_le_bytes([body[at], body[at + 1]]);
                Ok(Self::Key { key: u16_at(0), down: body[2] == 1, at: [u16_at(3), u16_at(5), u16_at(7), u16_at(9)] })
            }
            KIND_REGISTERED | KIND_RELEASED | KIND_KEY => Err(bad_length()),
            other => Err(CompositorProtoError::UnknownKind(other)),
        }
    }
}

fn with_header(kind: u8, body: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(HEADER_LEN + body.len());
    out.extend_from_slice(&[VERSION, kind, 0, 0]);
    out.extend_from_slice(body);
    out
}

fn split_header(message: &[u8]) -> Result<(u8, &[u8]), CompositorProtoError> {
    if message.len() < HEADER_LEN {
        return Err(CompositorProtoError::TooShort(message.len()));
    }
    if message[0] != VERSION {
        return Err(CompositorProtoError::UnsupportedVersion(message[0]));
    }
    Ok((message[1], &message[HEADER_LEN..]))
}

fn truncate_utf8(text: &str, max_len: usize) -> &str {
    let mut end = text.len().min(max_len);
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    &text[..end]
}

fn u32_at(bytes: &[u8], at: usize) -> u32 {
    u32::from_le_bytes(bytes[at..at + 4].try_into().expect("4 bytes"))
}

#[cfg(test)]
mod tests {
    use super::*;

    const XR24: u32 = u32::from_le_bytes(*b"XR24");

    fn layout() -> BufferLayout {
        BufferLayout { width: 1920, height: 1080, fourcc: XR24, stride: 7680, offset: 0, modifier: 0 }
    }

    #[test]
    fn every_message_round_trips() {
        for message in [
            ToCompositor::Register(layout()),
            ToCompositor::Present(7),
            ToCompositor::ScriptMessage { message: 3, payload: vec![1, 2] },
            ToCompositor::ScriptCrashed { error: "keyboard.luau:3: no".into() },
            ToCompositor::Clear,
        ] {
            assert_eq!(ToCompositor::decode(&message.encode()), Ok(message.clone()));
        }
        for message in [
            FromCompositor::Registered(7),
            FromCompositor::Released(7),
            FromCompositor::Refused { reason: "plane rejected XR24 linear".into() },
            FromCompositor::Data(vec![0x81, 0xa1, b'a', 1]),
            FromCompositor::ScriptMessage { kind: Kind::KeyboardState, message: 2, payload: vec![9] },
            FromCompositor::ScriptMessage { kind: Kind::KeyboardEvent, message: 0, payload: Vec::new() },
            FromCompositor::Key { key: 46, down: true, at: [612, 735, 104, 104] },
            FromCompositor::Key { key: 0, down: false, at: [0, 0, 1, 1] },
        ] {
            assert_eq!(FromCompositor::decode(&message.encode()), Ok(message.clone()));
        }
    }

    /// The exact bytes on the wire, which only change with the version.
    #[test]
    fn wire_layout_is_fixed() {
        assert_eq!(
            ToCompositor::Register(layout()).encode(),
            [
                [1, 1, 0, 0].as_slice(),
                &1920u32.to_le_bytes(),
                &1080u32.to_le_bytes(),
                b"XR24",
                &7680u32.to_le_bytes(),
                &0u32.to_le_bytes(),
                &0u64.to_le_bytes(),
            ]
            .concat()
        );
        assert_eq!(ToCompositor::Present(258).encode(), [1, 2, 0, 0, 2, 1, 0, 0]);
        assert_eq!(FromCompositor::Registered(258).encode(), [1, 3, 0, 0, 2, 1, 0, 0]);
        assert_eq!(FromCompositor::Refused { reason: "no".into() }.encode(), [1, 4, 0, 0, b'n', b'o']);
        assert_eq!(FromCompositor::Released(258).encode(), [1, 5, 0, 0, 2, 1, 0, 0]);
        assert_eq!(ToCompositor::Clear.encode(), [1, 11, 0, 0]);
        assert_eq!(FromCompositor::Key { key: 258, down: true, at: [1, 2, 3, 4] }.encode(), [1, 10, 0, 0, 2, 1, 1, 1, 0, 2, 0, 3, 0, 4, 0]);
    }

    #[test]
    fn refuses_bad_messages() {
        assert_eq!(ToCompositor::decode(&[1, 2]), Err(CompositorProtoError::TooShort(2)));
        assert_eq!(ToCompositor::decode(&[2, 2, 0, 0, 1, 0, 0, 0]), Err(CompositorProtoError::UnsupportedVersion(2)));
        assert_eq!(ToCompositor::decode(&[1, 99, 0, 0]), Err(CompositorProtoError::UnknownKind(99)));
        assert_eq!(ToCompositor::decode(&[1, 2, 0, 0, 1]), Err(CompositorProtoError::BadLength { kind: KIND_PRESENT, len: 1 }));
        assert_eq!(ToCompositor::decode(&FromCompositor::Released(1).encode()), Err(CompositorProtoError::UnknownKind(5)));
        assert_eq!(FromCompositor::decode(&[1, 4, 0, 0, 0xff]), Err(CompositorProtoError::ReasonNotUtf8));
        assert_eq!(ToCompositor::decode(&[1, 9, 0, 0, 0xff]), Err(CompositorProtoError::ReasonNotUtf8));
        assert_eq!(ToCompositor::decode(&[1, 11, 0, 0, 0]), Err(CompositorProtoError::BadLength { kind: KIND_CLEAR, len: 1 }));
        let mut not_a_bool = FromCompositor::Key { key: 1, down: true, at: [0; 4] }.encode();
        not_a_bool[6] = 2;
        assert!(FromCompositor::decode(&not_a_bool).is_err());
    }

    #[test]
    fn data_past_the_limit_is_refused_not_cut() {
        assert_eq!(FromCompositor::data(vec![0; MAX_DATA_LEN + 1]), Err(CompositorProtoError::DataTooLong(MAX_DATA_LEN + 1)));
        assert!(FromCompositor::data(vec![0; MAX_DATA_LEN]).is_ok());
        let too_long = MAX_SCRIPT_PAYLOAD_LEN + 1;
        assert_eq!(ToCompositor::script_message(0, vec![0; too_long]), Err(CompositorProtoError::ScriptPayloadTooLong(too_long)));
        let longest = FromCompositor::script_message(Kind::KeyboardEvent, 0, vec![0; MAX_SCRIPT_PAYLOAD_LEN]).unwrap();
        assert_eq!(longest.encode().len(), MAX_MESSAGE_LEN);
    }

    #[test]
    fn long_reasons_are_cut_on_a_character_boundary() {
        let reason = "é".repeat(1024);
        let encoded = FromCompositor::Refused { reason: reason.clone() }.encode();
        assert!(encoded.len() <= 512);
        assert!(FromCompositor::decode(&encoded).is_ok());
        let encoded = ToCompositor::ScriptCrashed { error: reason }.encode();
        assert!(encoded.len() <= 512);
        assert!(ToCompositor::decode(&encoded).is_ok());
    }
}
