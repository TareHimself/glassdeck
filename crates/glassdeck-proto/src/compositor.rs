//! The receiver's compositor socket, for renderers on the keyboard itself (glassdeck-gpu).
//!
//! One message per SOCK_SEQPACKET datagram, little-endian: `[version u8][kind u8][0 u8; 2][body]`.
//! `Register` carries the buffer's dma-buf fd as SCM_RIGHTS; no other message carries an fd.

use std::fmt;

use crate::{CanvasFrame, LineText, u32_at, u64_at};

pub const VERSION: u8 = 1;
/// Room for the longest message: a `CanvasFrame` at its largest.
pub const MAX_MESSAGE_LEN: usize = Header::LEN + CanvasFrame::MAX_LEN;
/// What a canvas's host half may send in one `Data`; it's latest-wins state, not a file.
pub const MAX_DATA_LEN: usize = 60 * 1024;

/// key, down, then the key's x, y, width and height
const KEY_LEN: usize = 11;
const REGISTER_LEN: usize = 28;
const ID_LEN: usize = 4;
/// The vblank's time, then the time between vblanks
const SHOWN_LEN: usize = 16;
/// The message number
const SCRIPT_MESSAGE_FIXED_LEN: usize = 2;
/// The most a canvas script message's values may pack to, so the message fits one datagram.
pub const MAX_SCRIPT_PAYLOAD_LEN: usize = MAX_DATA_LEN - SCRIPT_MESSAGE_FIXED_LEN;
/// Plenty for a reason, and far inside one datagram
const MAX_REASON_LEN: usize = 512 - Header::LEN;

/// What a socket message is, by its number. Each kind goes one way only.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum MessageKind {
    Register = 1,
    Present = 2,
    Registered = 3,
    Refused = 4,
    Released = 5,
    Data = 6,
    ScriptMessage = 7,
    ScriptCrashed = 9,
    Key = 10,
    Clear = 11,
    Shown = 12,
    CanvasFrame = 13,
    SendEverything = 14,
    ScriptPrinted = 15,
    Failed = 16,
}

impl MessageKind {
    const ALL: [Self; 15] = [
        Self::Register,
        Self::Present,
        Self::Registered,
        Self::Refused,
        Self::Released,
        Self::Data,
        Self::ScriptMessage,
        Self::ScriptCrashed,
        Self::Key,
        Self::Clear,
        Self::Shown,
        Self::CanvasFrame,
        Self::SendEverything,
        Self::ScriptPrinted,
        Self::Failed,
    ];

    pub fn from_byte(byte: u8) -> Option<Self> {
        Self::ALL.into_iter().find(|kind| *kind as u8 == byte)
    }
}

/// The 4 bytes before every message's body: `VERSION`, the kind, then two zero bytes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Header {
    pub kind: MessageKind,
}

impl Header {
    pub const LEN: usize = 4;

    pub fn encode(&self) -> [u8; Self::LEN] {
        [VERSION, self.kind as u8, 0, 0]
    }

    pub fn decode(bytes: [u8; Self::LEN]) -> Result<Self, CompositorProtoError> {
        let [version, kind, _, _] = bytes;
        if version != VERSION {
            return Err(CompositorProtoError::UnsupportedVersion(version));
        }
        let kind = MessageKind::from_byte(kind).ok_or(CompositorProtoError::UnknownKind(kind))?;
        Ok(Self { kind })
    }
}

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
#[derive(Clone, Debug, PartialEq)]
pub enum ToCompositor {
    /// Answered with `Registered` or `Refused`, in order.
    Register(BufferLayout),
    /// Show this buffer from the next flip. It comes back as `Released` once replaced on screen,
    /// or at once if the renderer doesn't own the screen right now.
    Present(BufferId),
    /// The canvas's script crashed, so the renderer is about to stop. It's not sent for anything else.
    ScriptCrashed { error: String },
    /// The renderer is about to stop because of anything else.
    Failed { error: String },
    /// The script printed a line.
    ScriptPrinted { text: String },
    /// There's nothing to show: the layer comes off the screen until the next `Present`. Only the key
    /// effect layer can be cleared.
    Clear,
    /// A frame for the host to draw, from a canvas that runs on the host; such a renderer draws nothing.
    CanvasFrame(CanvasFrame),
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
    /// The canvas's options for its script, `{ options, changed }` in MessagePack, at most `MAX_DATA_LEN` bytes.
    Data(Vec<u8>),
    /// A message from the canvas's host half, for its script's `bridge.on_<message>`.
    ScriptMessage { message: u16, payload: Vec<u8> },
    Key(KeyChange),
    /// One of the renderer's buffers reached the screen at the vblank `at_ns` (CLOCK_MONOTONIC), and
    /// vblanks come `every_ns` apart.
    Shown { at_ns: u64, every_ns: u64 },
    /// The host started drawing again, with nothing: the next `CanvasFrame` carries every input, even
    /// if nothing changed.
    SendEverything,
}

/// A place on the panel, upright, in whole pixels.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PanelRect {
    pub x: u16,
    pub y: u16,
    pub width: u16,
    pub height: u16,
}

impl PanelRect {
    /// Each side rounded to a whole pixel, and held inside what a `u16` holds.
    pub fn rounded(x: f32, y: f32, width: f32, height: f32) -> Self {
        let pixels = |side: f32| side.round().clamp(0.0, f32::from(u16::MAX)) as u16;
        Self { x: pixels(x), y: pixels(y), width: pixels(width), height: pixels(height) }
    }

    pub fn sides(&self) -> [u16; 4] {
        [self.x, self.y, self.width, self.height]
    }
}

/// A key went down or up, for a key effect or a canvas.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct KeyChange {
    /// In the layout's key order
    pub key: u16,
    pub down: bool,
    pub at: PanelRect,
}

#[derive(Debug, PartialEq, Eq)]
pub enum CompositorProtoError {
    UnsupportedVersion(u8),
    UnknownKind(u8),
    WrongDirection(MessageKind),
    BadLength { kind: MessageKind, len: usize },
    TooShort(usize),
    TextNotUtf8,
    DataTooLong(usize),
    ScriptPayloadTooLong(usize),
    BadCanvasFrame(usize),
}

impl fmt::Display for CompositorProtoError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UnsupportedVersion(v) => write!(f, "unsupported compositor protocol version {v} (expected {VERSION})"),
            Self::UnknownKind(k) => write!(f, "unknown compositor message kind {k}"),
            Self::WrongDirection(kind) => write!(f, "received a {kind:?} compositor message, which only this side can send"),
            Self::BadLength { kind, len } => write!(f, "a {kind:?} compositor message has invalid length {len}"),
            Self::TooShort(len) => write!(f, "compositor message of {len} bytes is shorter than its header"),
            Self::TextNotUtf8 => write!(f, "a compositor message's text is not UTF-8"),
            Self::DataTooLong(len) => write!(f, "the canvas data is {len} bytes, but a message can have up to {MAX_DATA_LEN}"),
            Self::ScriptPayloadTooLong(len) => {
                write!(f, "a canvas message is {len} bytes, but it can be up to {MAX_SCRIPT_PAYLOAD_LEN}")
            }
            Self::BadCanvasFrame(len) => write!(f, "the length of a canvas frame, {len} bytes, doesn't match its contents"),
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
    pub fn encode(&self) -> Vec<u8> {
        match self {
            &Self::Register(layout) => {
                let mut body = Vec::with_capacity(REGISTER_LEN);
                for field in [layout.width, layout.height, layout.fourcc, layout.stride, layout.offset] {
                    body.extend_from_slice(&field.to_le_bytes());
                }
                body.extend_from_slice(&layout.modifier.to_le_bytes());
                with_header(MessageKind::Register, &body)
            }
            Self::Present(id) => with_header(MessageKind::Present, &id.to_le_bytes()),
            Self::ScriptCrashed { error } => with_header(MessageKind::ScriptCrashed, LineText::new(error.clone()).as_str().as_bytes()),
            Self::Failed { error } => with_header(MessageKind::Failed, LineText::new(error.clone()).as_str().as_bytes()),
            Self::ScriptPrinted { text } => with_header(MessageKind::ScriptPrinted, LineText::new(text.clone()).as_str().as_bytes()),
            Self::Clear => with_header(MessageKind::Clear, &[]),
            Self::CanvasFrame(frame) => {
                let mut body = Vec::new();
                frame.write(&mut body);
                with_header(MessageKind::CanvasFrame, &body)
            }
        }
    }

    pub fn decode(message: &[u8]) -> Result<Self, CompositorProtoError> {
        let (kind, body) = split_header(message)?;
        let fits = |fits: bool| if fits { Ok(()) } else { Err(CompositorProtoError::BadLength { kind, len: body.len() }) };
        match kind {
            MessageKind::Register => {
                fits(body.len() == REGISTER_LEN)?;
                Ok(Self::Register(BufferLayout {
                    width: u32_at(body, 0),
                    height: u32_at(body, 4),
                    fourcc: u32_at(body, 8),
                    stride: u32_at(body, 12),
                    offset: u32_at(body, 16),
                    modifier: u64_at(body, 20),
                }))
            }
            MessageKind::Present => {
                fits(body.len() == ID_LEN)?;
                Ok(Self::Present(u32_at(body, 0)))
            }
            MessageKind::ScriptCrashed => Ok(Self::ScriptCrashed { error: utf8(body)? }),
            MessageKind::Failed => Ok(Self::Failed { error: utf8(body)? }),
            MessageKind::ScriptPrinted => Ok(Self::ScriptPrinted { text: utf8(body)? }),
            MessageKind::Clear => {
                fits(body.is_empty())?;
                Ok(Self::Clear)
            }
            MessageKind::CanvasFrame => CanvasFrame::read(body).map(Self::CanvasFrame).ok_or(CompositorProtoError::BadCanvasFrame(body.len())),
            MessageKind::Registered
            | MessageKind::Refused
            | MessageKind::Released
            | MessageKind::Data
            | MessageKind::ScriptMessage
            | MessageKind::Key
            | MessageKind::Shown
            | MessageKind::SendEverything => Err(CompositorProtoError::WrongDirection(kind)),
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
    pub fn script_message(message: u16, payload: Vec<u8>) -> Result<Self, CompositorProtoError> {
        script_payload_fits(&payload)?;
        Ok(Self::ScriptMessage { message, payload })
    }

    pub fn encode(&self) -> Vec<u8> {
        match self {
            Self::Registered(id) => with_header(MessageKind::Registered, &id.to_le_bytes()),
            Self::Refused { reason } => with_header(MessageKind::Refused, truncate_utf8(reason, MAX_REASON_LEN).as_bytes()),
            Self::Released(id) => with_header(MessageKind::Released, &id.to_le_bytes()),
            Self::Data(payload) => with_header(MessageKind::Data, payload),
            Self::ScriptMessage { message, payload } => {
                with_header(MessageKind::ScriptMessage, &[message.to_le_bytes().as_slice(), payload].concat())
            }
            Self::Key(KeyChange { key, down, at }) => {
                let mut body = Vec::with_capacity(KEY_LEN);
                body.extend_from_slice(&key.to_le_bytes());
                body.push(u8::from(*down));
                for side in at.sides() {
                    body.extend_from_slice(&side.to_le_bytes());
                }
                with_header(MessageKind::Key, &body)
            }
            Self::Shown { at_ns, every_ns } => with_header(MessageKind::Shown, &[at_ns.to_le_bytes(), every_ns.to_le_bytes()].concat()),
            Self::SendEverything => with_header(MessageKind::SendEverything, &[]),
        }
    }

    pub fn decode(message: &[u8]) -> Result<Self, CompositorProtoError> {
        let (kind, body) = split_header(message)?;
        let fits = |fits: bool| if fits { Ok(()) } else { Err(CompositorProtoError::BadLength { kind, len: body.len() }) };
        match kind {
            MessageKind::Registered => {
                fits(body.len() == ID_LEN)?;
                Ok(Self::Registered(u32_at(body, 0)))
            }
            MessageKind::Released => {
                fits(body.len() == ID_LEN)?;
                Ok(Self::Released(u32_at(body, 0)))
            }
            MessageKind::Refused => Ok(Self::Refused { reason: utf8(body)? }),
            MessageKind::Data if body.len() <= MAX_DATA_LEN => Ok(Self::Data(body.to_vec())),
            MessageKind::Data => Err(CompositorProtoError::DataTooLong(body.len())),
            MessageKind::ScriptMessage => {
                fits(body.len() >= SCRIPT_MESSAGE_FIXED_LEN)?;
                Ok(Self::ScriptMessage { message: u16::from_le_bytes([body[0], body[1]]), payload: body[SCRIPT_MESSAGE_FIXED_LEN..].to_vec() })
            }
            MessageKind::Key => {
                fits(body.len() == KEY_LEN && body[2] <= 1)?;
                let u16_at = |at: usize| u16::from_le_bytes([body[at], body[at + 1]]);
                let at = PanelRect { x: u16_at(3), y: u16_at(5), width: u16_at(7), height: u16_at(9) };
                Ok(Self::Key(KeyChange { key: u16_at(0), down: body[2] == 1, at }))
            }
            MessageKind::Shown => {
                fits(body.len() == SHOWN_LEN)?;
                Ok(Self::Shown { at_ns: u64_at(body, 0), every_ns: u64_at(body, 8) })
            }
            MessageKind::SendEverything => {
                fits(body.is_empty())?;
                Ok(Self::SendEverything)
            }
            MessageKind::Register
            | MessageKind::Present
            | MessageKind::ScriptCrashed
            | MessageKind::Failed
            | MessageKind::ScriptPrinted
            | MessageKind::Clear
            | MessageKind::CanvasFrame => Err(CompositorProtoError::WrongDirection(kind)),
        }
    }
}

fn with_header(kind: MessageKind, body: &[u8]) -> Vec<u8> {
    [&Header { kind }.encode()[..], body].concat()
}

fn split_header(message: &[u8]) -> Result<(MessageKind, &[u8]), CompositorProtoError> {
    let (&header, body) = message.split_first_chunk().ok_or(CompositorProtoError::TooShort(message.len()))?;
    Ok((Header::decode(header)?.kind, body))
}

fn utf8(bytes: &[u8]) -> Result<String, CompositorProtoError> {
    std::str::from_utf8(bytes).map(str::to_owned).map_err(|_| CompositorProtoError::TextNotUtf8)
}

fn truncate_utf8(text: &str, max_len: usize) -> &str {
    let mut end = text.len().min(max_len);
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    &text[..end]
}

#[cfg(test)]
mod tests {
    use super::*;

    const XR24: u32 = u32::from_le_bytes(*b"XR24");

    fn layout() -> BufferLayout {
        BufferLayout { width: 1920, height: 1080, fourcc: XR24, stride: 7680, offset: 0, modifier: 0 }
    }

    fn key(key: u16, down: bool, [x, y, width, height]: [u16; 4]) -> FromCompositor {
        FromCompositor::Key(KeyChange { key, down, at: PanelRect { x, y, width, height } })
    }

    #[test]
    fn every_message_round_trips() {
        for message in [
            ToCompositor::Register(layout()),
            ToCompositor::Present(7),
            ToCompositor::ScriptCrashed { error: "keyboard.luau:3: no".into() },
            ToCompositor::Failed { error: "no GPU".into() },
            ToCompositor::ScriptPrinted { text: "ready".into() },
            ToCompositor::Clear,
            ToCompositor::CanvasFrame(CanvasFrame { seconds: 2.5, delta: 0.25, index: 9, inputs: vec![crate::InputWords { input: 1, words: vec![3, 4] }] }),
            ToCompositor::CanvasFrame(CanvasFrame { seconds: 0.0, delta: 0.0, index: 0, inputs: Vec::new() }),
        ] {
            assert_eq!(ToCompositor::decode(&message.encode()), Ok(message.clone()));
        }
        for message in [
            FromCompositor::Registered(7),
            FromCompositor::Released(7),
            FromCompositor::Refused { reason: "plane rejected XR24 linear".into() },
            FromCompositor::Data(vec![0x81, 0xa1, b'a', 1]),
            FromCompositor::ScriptMessage { message: 2, payload: vec![9] },
            FromCompositor::ScriptMessage { message: 0, payload: Vec::new() },
            key(46, true, [612, 735, 104, 104]),
            key(0, false, [0, 0, 1, 1]),
            FromCompositor::Shown { at_ns: 81_234_567_890, every_ns: 16_666_666 },
            FromCompositor::SendEverything,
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
        assert_eq!(FromCompositor::SendEverything.encode(), [1, 14, 0, 0]);
        assert_eq!(FromCompositor::ScriptMessage { message: 258, payload: vec![9] }.encode(), [1, 7, 0, 0, 2, 1, 9]);
        assert_eq!(key(258, true, [1, 2, 3, 4]).encode(), [1, 10, 0, 0, 2, 1, 1, 1, 0, 2, 0, 3, 0, 4, 0]);
    }

    #[test]
    fn a_panel_rect_rounds_to_pixels_inside_a_u16() {
        assert_eq!(PanelRect::rounded(1.4, 1.6, -3.0, 70_000.0), PanelRect { x: 1, y: 2, width: 0, height: u16::MAX });
    }

    #[test]
    fn kinds_keep_their_numbers() {
        let numbers: Vec<u8> = MessageKind::ALL.iter().map(|kind| *kind as u8).collect();
        assert_eq!(numbers, [1, 2, 3, 4, 5, 6, 7, 9, 10, 11, 12, 13, 14, 15, 16]);
        let known: Vec<MessageKind> = (0..=u8::MAX).filter_map(MessageKind::from_byte).collect();
        assert_eq!(known, MessageKind::ALL);
    }

    #[test]
    fn refuses_bad_messages() {
        assert_eq!(ToCompositor::decode(&[1, 2]), Err(CompositorProtoError::TooShort(2)));
        assert_eq!(ToCompositor::decode(&[2, 2, 0, 0, 1, 0, 0, 0]), Err(CompositorProtoError::UnsupportedVersion(2)));
        assert_eq!(ToCompositor::decode(&[1, 99, 0, 0]), Err(CompositorProtoError::UnknownKind(99)));
        assert_eq!(ToCompositor::decode(&[1, 2, 0, 0, 1]), Err(CompositorProtoError::BadLength { kind: MessageKind::Present, len: 1 }));
        assert_eq!(ToCompositor::decode(&FromCompositor::Released(1).encode()), Err(CompositorProtoError::WrongDirection(MessageKind::Released)));
        assert_eq!(FromCompositor::decode(&ToCompositor::Clear.encode()), Err(CompositorProtoError::WrongDirection(MessageKind::Clear)));
        let empty_frame = ToCompositor::CanvasFrame(CanvasFrame { seconds: 0.0, delta: 0.0, index: 0, inputs: Vec::new() });
        assert_eq!(FromCompositor::decode(&empty_frame.encode()), Err(CompositorProtoError::WrongDirection(MessageKind::CanvasFrame)));
        assert_eq!(ToCompositor::decode(&FromCompositor::SendEverything.encode()), Err(CompositorProtoError::WrongDirection(MessageKind::SendEverything)));
        assert_eq!(FromCompositor::decode(&[1, 4, 0, 0, 0xff]), Err(CompositorProtoError::TextNotUtf8));
        assert_eq!(FromCompositor::decode(&[1, 12, 0, 0, 1]), Err(CompositorProtoError::BadLength { kind: MessageKind::Shown, len: 1 }));
        assert_eq!(ToCompositor::decode(&[1, 9, 0, 0, 0xff]), Err(CompositorProtoError::TextNotUtf8));
        assert_eq!(ToCompositor::decode(&[1, 11, 0, 0, 0]), Err(CompositorProtoError::BadLength { kind: MessageKind::Clear, len: 1 }));
        assert_eq!(ToCompositor::decode(&[1, 13, 0, 0, 0]), Err(CompositorProtoError::BadCanvasFrame(1)));
        assert_eq!(FromCompositor::decode(&[1, 14, 0, 0, 0]), Err(CompositorProtoError::BadLength { kind: MessageKind::SendEverything, len: 1 }));
        let mut not_a_bool = key(1, true, [0; 4]).encode();
        not_a_bool[6] = 2;
        assert!(FromCompositor::decode(&not_a_bool).is_err());
    }

    #[test]
    fn data_past_the_limit_is_refused_not_cut() {
        assert_eq!(FromCompositor::data(vec![0; MAX_DATA_LEN + 1]), Err(CompositorProtoError::DataTooLong(MAX_DATA_LEN + 1)));
        assert!(FromCompositor::data(vec![0; MAX_DATA_LEN]).is_ok());
        let too_long = MAX_SCRIPT_PAYLOAD_LEN + 1;
        assert_eq!(FromCompositor::script_message(0, vec![0; too_long]), Err(CompositorProtoError::ScriptPayloadTooLong(too_long)));
        let longest = FromCompositor::script_message(0, vec![0; MAX_SCRIPT_PAYLOAD_LEN]).unwrap();
        assert_eq!(longest.encode().len(), Header::LEN + MAX_DATA_LEN);
    }

    #[test]
    fn the_largest_canvas_frame_fits_one_message() {
        let inputs = (0..16 * 1024).map(|input| crate::InputWords { input: input as u16, words: vec![1] }).collect();
        let largest = ToCompositor::CanvasFrame(CanvasFrame { seconds: 1.0, delta: 1.0, index: 1, inputs });
        assert_eq!(largest.encode().len(), MAX_MESSAGE_LEN);
    }

    #[test]
    fn long_reasons_are_cut_on_a_character_boundary() {
        let reason = "é".repeat(1024);
        let encoded = FromCompositor::Refused { reason }.encode();
        assert!(encoded.len() <= 512);
        assert!(FromCompositor::decode(&encoded).is_ok());
    }

    #[test]
    fn what_a_script_says_is_cut_like_a_line_of_the_log() {
        for length in [10, 508, 600, 1000, 1001, 5000] {
            let long = "é".repeat(length);
            let line = LineText::new(long.clone()).into_string();
            for message in [ToCompositor::ScriptCrashed { error: long.clone() }, ToCompositor::Failed { error: long.clone() }, ToCompositor::ScriptPrinted { text: long.clone() }] {
                let (ToCompositor::ScriptCrashed { error: heard } | ToCompositor::Failed { error: heard } | ToCompositor::ScriptPrinted { text: heard }) = ToCompositor::decode(&message.encode()).unwrap() else { panic!("{message:?}") };
                assert_eq!(heard, line, "{length}");
            }
        }
    }
}
