//! Glassdeck wire protocol: an 8-byte header per message; a later `StreamStart` switches source.

pub mod compositor;
pub mod connection;
mod script_log;
mod session;
pub mod usb;

use std::fmt;
use std::io::{self, Read};
use std::time::{SystemTime, UNIX_EPOCH};

pub use glassdeck_messages::ScriptKind;

pub use script_log::{CUT, LineText, MOST_CHARACTERS, MOST_TEXT_BYTES, ScriptLine, ScriptLineKind, ScriptLog};
pub use session::{Action, SessionError, SessionState, step};

/// The Link's version: the release it last shipped in, then, as semver build metadata, its wire
/// fingerprint. Two sides can talk when their fingerprints are the same; releases are for people.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct LinkVersion {
    pub release: [u16; 3],
    pub wire: u32,
}

impl fmt::Display for LinkVersion {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let [major, minor, patch] = self.release;
        write!(f, "{major}.{minor}.{patch}+{:08x}", self.wire)
    }
}

impl LinkVersion {
    /// `major.minor.patch+wire`, with the wire as eight lowercase hex digits
    pub fn parse(text: &str) -> Option<Self> {
        let (release, wire) = text.split_once('+')?;
        let number = |part: &str| part.parse().ok().filter(|n: &u16| n.to_string() == part);
        let mut parts = release.split('.').map(number);
        let release = [parts.next()??, parts.next()??, parts.next()??];
        let wire_number = u32::from_str_radix(wire, 16).ok()?;
        (parts.next().is_none() && format!("{wire_number:08x}") == wire).then_some(Self { release, wire: wire_number })
    }

    /// Whether this was released after `other`; build metadata doesn't count, as semver says.
    pub fn newer_release_than(&self, other: &Self) -> bool {
        self.release > other.release
    }
}

/// The release the Link last shipped in
pub const RELEASE: [u16; 3] = [0, 1, 0];
/// The fingerprint of the wire, which `the_wire_fingerprint_is_recorded` keeps up to date
pub const WIRE: u32 = 0x020c_bea3;
pub const VERSION: LinkVersion = LinkVersion { release: RELEASE, wire: WIRE };
/// Every message's first byte, which no older Link's header starts with
const MAGIC: u8 = 0xC7;
pub const MAX_BODY_LEN: u32 = 8 * 1024 * 1024;
/// The built-in canvas's package id: the default background, always on the keyboard and never a file.
pub const BUILT_IN_BACKGROUND: &str = "background.core.glassdeck.gradient";
/// The built-in key effect's package id: a ring from each pressed key, always on the keyboard.
pub const BUILT_IN_EFFECT: &str = "effect.core.glassdeck.ring";
/// Files at least this big pause the stream while they go to the keyboard, which shows their
/// progress; smaller ones finish too quickly to be worth changing the screen for.
pub const LARGE_FILE_BYTES: u64 = 10 * 1024 * 1024;

/// Paced streams are wallpapers, where start-up delay costs nothing, so they buffer deeply enough to
/// ride out Wi-Fi stalls. The sender runs this far ahead of presentation time...
pub const PACED_SEND_AHEAD_US: u64 = 400_000;
/// ...and the receiver starts this far behind the first frame. It must exceed the send-ahead.
pub const PACED_PLAYOUT_DELAY_US: u64 = 500_000;

const STREAM_START_LEN: usize = 20;
const FRAME_FIXED_LEN: usize = 20;
const STREAM_END_LEN: usize = 4;
const CLOCK_PROBE_LEN: usize = 8;
const CLOCK_REPLY_LEN: usize = 16;
const HOST_TIME_LEN: usize = 12;
/// The release's three parts, then the wire
const HELLO_LEN: usize = 10;
const WIDGET_DATA_FIXED_LEN: usize = 4;
/// tag (target and kind), the instance or run, message number
const SCRIPT_MESSAGE_FIXED_LEN: usize = 7;
/// A script message's first byte: whose it is in the low bits, then its kind
const SCRIPT_TARGET_BITS: u8 = 0b111;
const SCRIPT_TO_WIDGET: u8 = 1;
const SCRIPT_TO_EFFECT: u8 = 2;
const SCRIPT_TO_CONTROLLER: u8 = 3;
const SCRIPT_TO_LAYER: u8 = 4;
const SCRIPT_KIND_SHIFT: u8 = 3;
const WIDGET_RESOURCE_FIXED_LEN: usize = 4;
const TARGET_FIXED_LEN: usize = 4;
const PUT_FILE_FIXED_LEN: usize = TARGET_FIXED_LEN + 16;
const TARGET_PACKAGE: u8 = 1;
const SET_WIDGETS_FIXED_LEN: usize = 4;
/// x, y, w, h as u16, then the id's length
const WIDGET_SLOT_FIXED_LEN: usize = 9;
/// A count, then padding, before a list's items
const LIST_FIXED_LEN: usize = 4;
/// `RunningLayer::run`
const RUN_LEN: usize = 4;
/// The digest, then the name's length
const HELD_FIXED_LEN: usize = 9;
const FLAG_KEYFRAME: u8 = 0b0000_0001;
const FLAG_BACKGROUND: u8 = 0b0000_0001;
const RUNS_ON_KEYBOARD: u8 = 0;
const RUNS_ON_HOST: u8 = 1;
/// seconds, delta, index, then the count of inputs and padding
const CANVAS_FRAME_FIXED_LEN: usize = 16;
/// The most words of inputs a canvas has, as Murrine takes no more
const MAX_INPUT_WORDS: usize = 16 * 1024;
/// An input's place, then how many words it has
const INPUT_WORDS_FIXED_LEN: usize = 4;

/// What a message is, by its number on the wire.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
#[repr(u8)]
pub enum MessageKind {
    StreamStart = 1,
    Frame = 2,
    StreamEnd = 3,
    ClockProbe = 4,
    ClockReply = 5,
    SelectBackground = 6,
    WidgetData = 7,
    PutFile = 8,
    PutDone = 9,
    PutRefused = 10,
    WidgetResource = 11,
    BackgroundData = 12,
    SetWidgets = 13,
    Inventory = 14,
    RemovePackages = 15,
    ScriptMessage = 16,
    HostTime = 17,
    Blocked = 18,
    SelectEffect = 19,
    Hello = 20,
    EffectData = 21,
    HostLocale = 22,
    CanvasFrame = 23,
    SetKeyLayers = 24,
    ScriptLog = 25,
    LayersRunning = 26,
    LayerFailed = 27,
}

impl MessageKind {
    const ALL: [Self; 27] = [
        Self::StreamStart,
        Self::Frame,
        Self::StreamEnd,
        Self::ClockProbe,
        Self::ClockReply,
        Self::SelectBackground,
        Self::WidgetData,
        Self::PutFile,
        Self::PutDone,
        Self::PutRefused,
        Self::WidgetResource,
        Self::BackgroundData,
        Self::SetWidgets,
        Self::Inventory,
        Self::RemovePackages,
        Self::ScriptMessage,
        Self::HostTime,
        Self::Blocked,
        Self::SelectEffect,
        Self::Hello,
        Self::EffectData,
        Self::HostLocale,
        Self::CanvasFrame,
        Self::SetKeyLayers,
        Self::ScriptLog,
        Self::LayersRunning,
        Self::LayerFailed,
    ];

    pub fn from_byte(byte: u8) -> Option<Self> {
        Self::ALL.into_iter().find(|kind| *kind as u8 == byte)
    }
}

/// The 8 bytes before every message's body: `MAGIC`, the kind, two zero bytes and the body's length
/// as a little-endian `u32`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Header {
    pub kind: MessageKind,
    pub body_len: u32,
}

impl Header {
    pub const LEN: usize = 8;

    pub fn encode(&self) -> [u8; Self::LEN] {
        let [a, b, c, d] = self.body_len.to_le_bytes();
        [MAGIC, self.kind as u8, 0, 0, a, b, c, d]
    }

    pub fn decode(bytes: [u8; Self::LEN]) -> Result<Self, ProtoError> {
        let [magic, kind, _, _, len @ ..] = bytes;
        if magic != MAGIC {
            return Err(ProtoError::NotThisLink(magic));
        }
        let body_len = u32::from_le_bytes(len);
        if body_len > MAX_BODY_LEN {
            return Err(ProtoError::BodyTooLarge(body_len));
        }
        let kind = MessageKind::from_byte(kind).ok_or(ProtoError::UnknownKind(kind))?;
        Ok(Self { kind, body_len })
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Codec {
    H264,
    Hevc,
}

/// How the receiver times frames.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    /// Show each frame on arrival and drop stale ones. `time_us` is the sender's wall-clock capture time;
    /// adding `clock_offset_us` (receiver clock minus sender clock) puts it on the receiver's clock.
    Live { clock_offset_us: i64 },
    /// Show each frame at its presentation time. `time_us` is microseconds from the start of the stream.
    Paced,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct StreamInfo {
    pub stream_id: u32,
    pub codec: Codec,
    pub mode: Mode,
    pub width: u16,
    pub height: u16,
    /// The pictures are the background, a canvas the host draws, rather than a stream that overrides it.
    pub background: bool,
}

/// Where a canvas background is drawn: on the keyboard, or on the host, which streams its pictures back.
/// Its script runs on the keyboard either way.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum RunsOn {
    #[default]
    Keyboard,
    Host,
}

/// One input's new value as the 32-bit words Murrine takes, by the input's place in the canvas's list.
#[derive(Clone, Debug, PartialEq)]
pub struct InputWords {
    pub input: u16,
    pub words: Vec<u32>,
}

/// One frame of a canvas the host draws: its clock, and the inputs its script changed since the last.
#[derive(Clone, Debug, PartialEq)]
pub struct CanvasFrame {
    pub seconds: f32,
    pub delta: f32,
    pub index: u32,
    pub inputs: Vec<InputWords>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Frame {
    pub stream_id: u32,
    pub seq: u32,
    pub time_us: u64,
    pub keyframe: bool,
    pub payload: Vec<u8>,
}

/// Where a file sent to the keyboard goes. The keyboard checks the names before writing anything.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FileTarget {
    /// A `.board` for the packages folder, by its file name `<id>.board`
    Package(String),
}

impl fmt::Display for FileTarget {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Package(name) => write!(f, "package {name}"),
        }
    }
}

/// A package the keyboard holds: its file name, and the digest of its bytes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HeldPackage {
    pub name: String,
    pub digest: u64,
}

/// A package that isn't run any more, because it was made for an older API and crashed on this one.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BlockedPackage {
    pub package: String,
    /// The digest of the `.deck` that crashed, or that its board was made from
    pub deck: String,
    pub made_for: String,
    pub crashed_on: String,
    pub error: String,
}

impl BlockedPackage {
    fn texts(&self) -> [&str; 5] {
        [&self.package, &self.deck, &self.made_for, &self.crashed_on, &self.error]
    }
}

/// A key layer whose script runs.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RunningLayer {
    pub layer: String,
    /// Another one each time the layer starts
    pub run: u32,
}

/// A key layer that's off because its script failed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StoppedLayer {
    pub layer: String,
    pub error: LineText,
}

/// One widget in a `SetWidgets` layout: its package id, and where it sits on the panel.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WidgetSlot {
    pub package: String,
    pub x: u16,
    pub y: u16,
    pub w: u16,
    pub h: u16,
}

/// One piece of a file. The file is complete once a piece ends at `total`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PutFile {
    pub target: FileTarget,
    pub offset: u64,
    pub total: u64,
    pub data: Vec<u8>,
}

impl PutFile {
    pub fn end(&self) -> u64 {
        self.offset + self.data.len() as u64
    }

    pub fn completes(&self) -> bool {
        self.end() >= self.total
    }
}

/// Whose script a script message is for: a widget by its place in the widget list, the background, the
/// key effect, the key layer controller, or a key layer by its run.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum ScriptTarget {
    Background,
    Widget(u16),
    Effect,
    /// The theme's key layer controller
    Controller,
    /// `RunningLayer::run`, so a message for a layer that has gone off since reaches nothing
    Layer(u32),
}

#[derive(Clone, Debug, PartialEq)]
pub enum Message {
    /// The receiver's first message in a session: the Link it speaks
    Hello {
        version: LinkVersion,
    },
    StreamStart(StreamInfo),
    Frame(Frame),
    StreamEnd {
        stream_id: u32,
    },
    /// Sender to receiver, before a stream: "my clock reads `sent_us`".
    ClockProbe {
        sent_us: u64,
    },
    /// Receiver to sender: the probe's `sent_us`, and the receiver's clock when the probe arrived.
    ClockReply {
        probe_sent_us: u64,
        received_us: u64,
    },
    /// Host to keyboard: play this background package, by id, whenever no stream is open, and remember
    /// it across restarts. A canvas the host draws comes back as a stream marked as the background.
    SelectBackground {
        name: String,
        runs_on: RunsOn,
    },
    /// Host to keyboard: draw this key effect package, by id, for every key press, or none, and
    /// remember it across restarts.
    SelectEffect {
        name: Option<String>,
    },
    /// Host to keyboard: the widgets to run, in order, and remember them across restarts. An
    /// instance's number is its place in this list.
    SetWidgets {
        widgets: Vec<WidgetSlot>,
    },
    /// Keyboard to host, on every connect: the packages it holds, so the host uploads only what's missing.
    Inventory {
        packages: Vec<HeldPackage>,
    },
    /// Either way, on connect and when another is blocked: every package that side knows is blocked.
    Blocked {
        packages: Vec<BlockedPackage>,
    },
    /// Host to keyboard: delete these packages, which the active theme no longer uses.
    RemovePackages {
        names: Vec<String>,
    },
    /// Host to keyboard: a widget's options for its `keyboard.luau`, for the instance numbered by its
    /// place in the widget list. `payload` is `{ options, changed }` in MessagePack, without secrets.
    WidgetData {
        instance: u16,
        payload: Vec<u8>,
    },
    /// Host to keyboard: a piece of a file to install. The keyboard answers only the piece that
    /// completes the file, with `PutDone` or `PutRefused`.
    PutFile(PutFile),
    /// Keyboard to host: the file is in place.
    PutDone {
        target: FileTarget,
    },
    /// Keyboard to host: the file was not installed.
    PutRefused {
        target: FileTarget,
        reason: String,
    },
    /// Host to keyboard: a resource a widget's host half made at run time, such as album art, for
    /// its keyboard half to draw. Empty `data` removes it.
    WidgetResource {
        instance: u16,
        name: String,
        data: Vec<u8>,
    },
    /// Host to keyboard: the selected canvas background's options for its `keyboard.luau`, like `WidgetData`'s.
    BackgroundData {
        payload: Vec<u8>,
    },
    /// Host to keyboard: the key effect's options for its `keyboard.luau`, like `WidgetData`'s.
    EffectData {
        payload: Vec<u8>,
    },
    /// Host to keyboard: the key layers and both stacks, as `glassdeck_key_layers::doc::KeyLayersDoc`
    /// JSON, to show and remember across restarts.
    SetKeyLayers {
        payload: Vec<u8>,
    },
    /// Either way: a message from `bridge.luau` between a package's two halves. `message` is its place
    /// in the file; `payload` its values, packed by position (`glassdeck_messages::encode`).
    ScriptMessage {
        to: ScriptTarget,
        kind: ScriptKind,
        message: u16,
        payload: Vec<u8>,
    },
    /// Host to keyboard, on connect and whenever the host's offset from UTC changes: the host's wall
    /// clock in Unix milliseconds and that offset in seconds, so the keyboard keeps the host's time.
    HostTime {
        unix_ms: u64,
        utc_offset_s: i32,
    },
    /// Host to keyboard, on connect and whenever they change: the PC user's regional settings, which
    /// scripts read as `locale`. `language` is a name such as "en-GB", at most 85 characters.
    HostLocale {
        language: String,
        hour24: bool,
        fahrenheit: bool,
        decimal: String,
    },
    /// Keyboard to host: a frame for the host to draw, of the canvas background that runs on it.
    CanvasFrame(CanvasFrame),
    /// Keyboard to host, at most once a second: what a `keyboard.luau` printed, and why it stopped.
    ScriptLog(ScriptLog),
    /// Keyboard to host, on connect and whenever it changes: the layers whose scripts run, and those whose
    /// scripts failed.
    LayersRunning {
        running: Vec<RunningLayer>,
        stopped: Vec<StoppedLayer>,
    },
    /// Host to keyboard: the `host.luau` of that run of a layer failed, so the layer goes off.
    LayerFailed {
        run: u32,
        error: LineText,
    },
}

/// A script message's first bytes: whose it is, how it travels, and its number in `bridge.luau`.
pub(crate) fn encode_script_header(out: &mut Vec<u8>, to: ScriptTarget, kind: ScriptKind, message: u16) {
    let (target, number) = match to {
        ScriptTarget::Background => (0, 0),
        ScriptTarget::Widget(instance) => (SCRIPT_TO_WIDGET, u32::from(instance)),
        ScriptTarget::Effect => (SCRIPT_TO_EFFECT, 0),
        ScriptTarget::Controller => (SCRIPT_TO_CONTROLLER, 0),
        ScriptTarget::Layer(run) => (SCRIPT_TO_LAYER, run),
    };
    let kind_bits = ScriptKind::ALL.iter().position(|k| *k == kind).expect("ScriptKind::ALL lists every kind") as u8;
    out.push(target | kind_bits << SCRIPT_KIND_SHIFT);
    out.extend_from_slice(&number.to_le_bytes());
    out.extend_from_slice(&message.to_le_bytes());
}

/// Reads what `encode_script_header` wrote: `header` is its `SCRIPT_MESSAGE_FIXED_LEN` bytes.
pub(crate) fn decode_script_header(header: &[u8]) -> Result<(ScriptTarget, ScriptKind, u16), ProtoError> {
    let tag = header[0];
    let number = u32_at(header, 1);
    let to = match tag & SCRIPT_TARGET_BITS {
        0 => ScriptTarget::Background,
        SCRIPT_TO_WIDGET => ScriptTarget::Widget(u16::try_from(number).map_err(|_| ProtoError::BadScriptTarget)?),
        SCRIPT_TO_EFFECT => ScriptTarget::Effect,
        SCRIPT_TO_CONTROLLER => ScriptTarget::Controller,
        SCRIPT_TO_LAYER => ScriptTarget::Layer(number),
        _ => return Err(ProtoError::BadScriptTarget),
    };
    let kind = *ScriptKind::ALL.get(usize::from(tag >> SCRIPT_KIND_SHIFT)).ok_or(ProtoError::BadScriptKind)?;
    Ok((to, kind, u16::from_le_bytes([header[5], header[6]])))
}


#[derive(Debug)]
pub enum ProtoError {
    /// The other side speaks a Link from before `MAGIC`; this is its message's first byte
    NotThisLink(u8),
    UnknownKind(u8),
    BodyTooLarge(u32),
    BadBodyLength { kind: MessageKind, len: usize },
    UnknownCodec(u8),
    UnknownMode(u8),
    BackgroundNameNotUtf8,
    BadFileTarget,
    BadWidgetList,
    BadList,
    BadScriptKind,
    BadScriptTarget,
    BadScriptLog,
    TextNotUtf8,
    Io(io::Error),
}

impl fmt::Display for ProtoError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NotThisLink(first) => write!(f, "this message is from an older Link (it starts with {first}, not {MAGIC})"),
            Self::UnknownKind(k) => write!(f, "unknown message kind {k}"),
            Self::BodyTooLarge(len) => write!(f, "message body of {len} bytes exceeds {MAX_BODY_LEN}"),
            Self::BadBodyLength { kind, len } => write!(f, "a {kind:?} message has invalid body length {len}"),
            Self::UnknownCodec(c) => write!(f, "unknown codec {c}"),
            Self::UnknownMode(m) => write!(f, "unknown mode {m}"),
            Self::BackgroundNameNotUtf8 => write!(f, "background name is not UTF-8"),
            Self::BadFileTarget => write!(f, "malformed file target"),
            Self::BadWidgetList => write!(f, "malformed widget list"),
            Self::BadList => write!(f, "malformed package list"),
            Self::BadScriptKind => write!(f, "unknown kind of script message"),
            Self::BadScriptTarget => write!(f, "a script message is for an unknown script"),
            Self::BadScriptLog => write!(f, "malformed script log"),
            Self::TextNotUtf8 => write!(f, "text is not UTF-8"),
            Self::Io(e) => write!(f, "{e}"),
        }
    }
}

impl std::error::Error for ProtoError {}

impl From<io::Error> for ProtoError {
    fn from(e: io::Error) -> Self {
        Self::Io(e)
    }
}

impl Codec {
    const fn to_wire(self) -> u8 {
        match self {
            Self::H264 => 1,
            Self::Hevc => 2,
        }
    }

    const fn from_wire(v: u8) -> Result<Self, ProtoError> {
        match v {
            1 => Ok(Self::H264),
            2 => Ok(Self::Hevc),
            other => Err(ProtoError::UnknownCodec(other)),
        }
    }
}

impl Mode {
    const fn to_wire(self) -> (u8, i64) {
        match self {
            Self::Live { clock_offset_us } => (1, clock_offset_us),
            Self::Paced => (2, 0),
        }
    }

    const fn from_wire(v: u8, clock_offset_us: i64) -> Result<Self, ProtoError> {
        match v {
            1 => Ok(Self::Live { clock_offset_us }),
            2 => Ok(Self::Paced),
            other => Err(ProtoError::UnknownMode(other)),
        }
    }
}

impl Message {
    /// The message with its header, written straight into one buffer so a frame's payload is copied once.
    pub fn encode(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(Header::LEN + self.body_len_hint());
        out.resize(Header::LEN, 0);
        self.write_body(&mut out);
        let body_len = u32::try_from(out.len() - Header::LEN).expect("a message body fits in 4 GiB");
        out[..Header::LEN].copy_from_slice(&Header { kind: self.kind(), body_len }.encode());
        out
    }

    fn body_len_hint(&self) -> usize {
        match self {
            Self::Frame(frame) => FRAME_FIXED_LEN + frame.payload.len(),
            Self::PutFile(put) => put.data.len() + 64,
            Self::WidgetData { payload, .. } | Self::BackgroundData { payload } | Self::EffectData { payload } => payload.len() + 4,
            Self::SetKeyLayers { payload } => payload.len(),
            Self::ScriptMessage { payload, .. } => payload.len() + SCRIPT_MESSAGE_FIXED_LEN,
            Self::WidgetResource { name, data, .. } => name.len() + data.len() + 4,
            Self::SetWidgets { widgets } => SET_WIDGETS_FIXED_LEN + widgets.iter().map(|w| WIDGET_SLOT_FIXED_LEN + w.package.len()).sum::<usize>(),
            Self::Inventory { packages } => LIST_FIXED_LEN + packages.iter().map(|p| HELD_FIXED_LEN + p.name.len()).sum::<usize>(),
            Self::RemovePackages { names } => LIST_FIXED_LEN + names.iter().map(|n| 1 + n.len()).sum::<usize>(),
            Self::CanvasFrame(frame) => {
                CANVAS_FRAME_FIXED_LEN + frame.inputs.iter().map(|input| INPUT_WORDS_FIXED_LEN + input.words.len() * 4).sum::<usize>()
            }
            _ => 64,
        }
    }

    fn kind(&self) -> MessageKind {
        match self {
            Self::StreamStart(_) => MessageKind::StreamStart,
            Self::Frame(_) => MessageKind::Frame,
            Self::StreamEnd { .. } => MessageKind::StreamEnd,
            Self::ClockProbe { .. } => MessageKind::ClockProbe,
            Self::ClockReply { .. } => MessageKind::ClockReply,
            Self::SelectBackground { .. } => MessageKind::SelectBackground,
            Self::CanvasFrame(_) => MessageKind::CanvasFrame,
            Self::ScriptLog(_) => MessageKind::ScriptLog,
            Self::LayersRunning { .. } => MessageKind::LayersRunning,
            Self::LayerFailed { .. } => MessageKind::LayerFailed,
            Self::SelectEffect { .. } => MessageKind::SelectEffect,
            Self::WidgetData { .. } => MessageKind::WidgetData,
            Self::BackgroundData { .. } => MessageKind::BackgroundData,
            Self::EffectData { .. } => MessageKind::EffectData,
            Self::SetKeyLayers { .. } => MessageKind::SetKeyLayers,
            Self::ScriptMessage { .. } => MessageKind::ScriptMessage,
            Self::HostTime { .. } => MessageKind::HostTime,
            Self::HostLocale { .. } => MessageKind::HostLocale,
            Self::Hello { .. } => MessageKind::Hello,
            Self::SetWidgets { .. } => MessageKind::SetWidgets,
            Self::Inventory { .. } => MessageKind::Inventory,
            Self::Blocked { .. } => MessageKind::Blocked,
            Self::RemovePackages { .. } => MessageKind::RemovePackages,
            Self::PutFile(_) => MessageKind::PutFile,
            Self::PutDone { .. } => MessageKind::PutDone,
            Self::PutRefused { .. } => MessageKind::PutRefused,
            Self::WidgetResource { .. } => MessageKind::WidgetResource,
        }
    }

    /// Appends the body to `out`.
    fn write_body(&self, out: &mut Vec<u8>) {
        match self {
            Self::StreamStart(info) => write_stream_start(out, info),
            Self::Frame(frame) => write_frame(out, frame),
            Self::StreamEnd { stream_id } => out.extend_from_slice(&stream_id.to_le_bytes()),
            Self::ClockProbe { sent_us } => out.extend_from_slice(&sent_us.to_le_bytes()),
            Self::ClockReply { probe_sent_us, received_us } => {
                out.extend_from_slice(&probe_sent_us.to_le_bytes());
                out.extend_from_slice(&received_us.to_le_bytes());
            }
            Self::SelectBackground { name, runs_on } => {
                out.push(match runs_on {
                    RunsOn::Keyboard => RUNS_ON_KEYBOARD,
                    RunsOn::Host => RUNS_ON_HOST,
                });
                out.extend_from_slice(name.as_bytes());
            }
            Self::CanvasFrame(frame) => frame.write(out),
            Self::ScriptLog(log) => log.write(out),
            Self::LayersRunning { running, stopped } => write_layers_running(out, running, stopped),
            Self::LayerFailed { run, error } => {
                out.extend_from_slice(&run.to_le_bytes());
                out.extend_from_slice(error.as_str().as_bytes());
            }
            Self::SelectEffect { name } => out.extend_from_slice(name.as_deref().unwrap_or_default().as_bytes()),
            Self::WidgetData { instance, payload } => {
                out.extend_from_slice(&instance.to_le_bytes());
                out.extend_from_slice(&[0, 0]);
                out.extend_from_slice(payload);
            }
            Self::BackgroundData { payload } | Self::EffectData { payload } | Self::SetKeyLayers { payload } => out.extend_from_slice(payload),
            Self::ScriptMessage { to, kind, message, payload } => {
                encode_script_header(out, *to, *kind, *message);
                out.extend_from_slice(payload);
            }
            Self::HostTime { unix_ms, utc_offset_s } => {
                out.extend_from_slice(&unix_ms.to_le_bytes());
                out.extend_from_slice(&utc_offset_s.to_le_bytes());
            }
            Self::HostLocale { language, hour24, fahrenheit, decimal } => {
                out.push(u8::from(*hour24) | u8::from(*fahrenheit) << 1);
                out.push(u8::try_from(language.len()).expect("a locale's name is at most 85 characters"));
                out.extend_from_slice(language.as_bytes());
                out.extend_from_slice(decimal.as_bytes());
            }
            Self::Hello { version } => {
                for part in version.release {
                    out.extend_from_slice(&part.to_le_bytes());
                }
                out.extend_from_slice(&version.wire.to_le_bytes());
            }
            Self::SetWidgets { widgets } => write_widgets(out, widgets),
            Self::Inventory { packages } => write_inventory(out, packages),
            Self::Blocked { packages } => write_blocked(out, packages),
            Self::RemovePackages { names } => write_names(out, names),
            Self::PutFile(put) => {
                let (head, name) = encode_target(&put.target);
                out.extend_from_slice(&head);
                out.extend_from_slice(&put.offset.to_le_bytes());
                out.extend_from_slice(&put.total.to_le_bytes());
                out.extend_from_slice(name);
                out.extend_from_slice(&put.data);
            }
            Self::PutDone { target } => {
                let (head, name) = encode_target(target);
                out.extend_from_slice(&head);
                out.extend_from_slice(name);
            }
            Self::PutRefused { target, reason } => {
                let (head, name) = encode_target(target);
                out.extend_from_slice(&head);
                out.extend_from_slice(name);
                out.extend_from_slice(reason.as_bytes());
            }
            Self::WidgetResource { instance, name, data } => {
                let len = u8::try_from(name.len()).expect("live resource names are at most 255 bytes");
                out.extend_from_slice(&instance.to_le_bytes());
                out.extend_from_slice(&[len, 0]);
                out.extend_from_slice(name.as_bytes());
                out.extend_from_slice(data);
            }
        }
    }

    /// Reads one message; `Ok(None)` on a clean end of stream between messages.
    pub fn read_from(reader: &mut impl Read) -> Result<Option<Self>, ProtoError> {
        let mut bytes = [0u8; Header::LEN];
        match reader.read_exact(&mut bytes) {
            Err(e) if e.kind() == io::ErrorKind::UnexpectedEof => return Ok(None),
            other => other?,
        }
        let header = Header::decode(bytes)?;
        let mut body = vec![0u8; header.body_len as usize];
        reader.read_exact(&mut body)?;
        Self::parse_body(header.kind, body).map(Some)
    }

    fn parse_body(kind: MessageKind, body: Vec<u8>) -> Result<Self, ProtoError> {
        let len = body.len();
        let bad_length = move || ProtoError::BadBodyLength { kind, len };
        let fits = move |fits: bool| if fits { Ok(()) } else { Err(bad_length()) };
        match kind {
            MessageKind::StreamStart => {
                fits(len == STREAM_START_LEN && body[6] & !FLAG_BACKGROUND == 0)?;
                decode_stream_start(&body).map(Self::StreamStart)
            }
            MessageKind::Frame => {
                fits(len >= FRAME_FIXED_LEN)?;
                Ok(Self::Frame(decode_frame(body)))
            }
            MessageKind::StreamEnd => {
                fits(len == STREAM_END_LEN)?;
                Ok(Self::StreamEnd { stream_id: u32_at(&body, 0) })
            }
            MessageKind::ClockProbe => {
                fits(len == CLOCK_PROBE_LEN)?;
                Ok(Self::ClockProbe { sent_us: u64_at(&body, 0) })
            }
            MessageKind::Hello => {
                fits(len == HELLO_LEN)?;
                let part = |at: usize| u16::from_le_bytes([body[at], body[at + 1]]);
                Ok(Self::Hello { version: LinkVersion { release: [part(0), part(2), part(4)], wire: u32_at(&body, 6) } })
            }
            MessageKind::HostLocale => decode_host_locale(&body, bad_length),
            MessageKind::HostTime => {
                fits(len == HOST_TIME_LEN)?;
                Ok(Self::HostTime { unix_ms: u64_at(&body, 0), utc_offset_s: i32::from_le_bytes([body[8], body[9], body[10], body[11]]) })
            }
            MessageKind::ClockReply => {
                fits(len == CLOCK_REPLY_LEN)?;
                Ok(Self::ClockReply { probe_sent_us: u64_at(&body, 0), received_us: u64_at(&body, 8) })
            }
            MessageKind::SelectBackground => decode_background(&body, bad_length),
            MessageKind::CanvasFrame => CanvasFrame::read(&body).ok_or_else(bad_length).map(Self::CanvasFrame),
            MessageKind::ScriptLog => ScriptLog::read(&body).map(Self::ScriptLog),
            MessageKind::SelectEffect => {
                let name = String::from_utf8(body).map_err(|_| ProtoError::TextNotUtf8)?;
                Ok(Self::SelectEffect { name: Some(name).filter(|name| !name.is_empty()) })
            }
            MessageKind::WidgetData => {
                fits(len >= WIDGET_DATA_FIXED_LEN)?;
                let mut body = body;
                let payload = body.split_off(WIDGET_DATA_FIXED_LEN);
                Ok(Self::WidgetData { instance: u16::from_le_bytes([body[0], body[1]]), payload })
            }
            MessageKind::BackgroundData => Ok(Self::BackgroundData { payload: body }),
            MessageKind::EffectData => Ok(Self::EffectData { payload: body }),
            MessageKind::SetKeyLayers => Ok(Self::SetKeyLayers { payload: body }),
            MessageKind::ScriptMessage => {
                fits(len >= SCRIPT_MESSAGE_FIXED_LEN)?;
                decode_script_message(body)
            }
            MessageKind::SetWidgets => {
                fits(len >= SET_WIDGETS_FIXED_LEN)?;
                decode_widgets(&body).map(|widgets| Self::SetWidgets { widgets })
            }
            MessageKind::Inventory => {
                fits(len >= LIST_FIXED_LEN)?;
                decode_inventory(&body).map(|packages| Self::Inventory { packages })
            }
            MessageKind::Blocked => {
                fits(len >= LIST_FIXED_LEN)?;
                decode_blocked(&body).map(|packages| Self::Blocked { packages })
            }
            MessageKind::LayersRunning => {
                fits(len >= LIST_FIXED_LEN)?;
                decode_layers_running(&body).map(|(running, stopped)| Self::LayersRunning { running, stopped })
            }
            MessageKind::LayerFailed => {
                fits(len >= RUN_LEN)?;
                decode_layer_failed(&body)
            }
            MessageKind::RemovePackages => {
                fits(len >= LIST_FIXED_LEN)?;
                decode_names(&body).map(|names| Self::RemovePackages { names })
            }
            MessageKind::PutFile => {
                fits(len >= PUT_FILE_FIXED_LEN)?;
                decode_put_file(body).map(Self::PutFile)
            }
            MessageKind::PutDone => {
                fits(len >= TARGET_FIXED_LEN)?;
                let (target, name_end) = decode_target(&body, TARGET_FIXED_LEN)?;
                fits(name_end == len)?;
                Ok(Self::PutDone { target })
            }
            MessageKind::PutRefused => {
                fits(len >= TARGET_FIXED_LEN)?;
                let (target, name_end) = decode_target(&body, TARGET_FIXED_LEN)?;
                let reason = String::from_utf8(body[name_end..].to_vec()).map_err(|_| ProtoError::TextNotUtf8)?;
                Ok(Self::PutRefused { target, reason })
            }
            MessageKind::WidgetResource => {
                fits(len >= WIDGET_RESOURCE_FIXED_LEN)?;
                decode_widget_resource(body, bad_length)
            }
        }
    }
}

impl CanvasFrame {
    /// The most a frame can take: every input of the largest canvas Murrine takes, each one word long.
    pub const MAX_LEN: usize = CANVAS_FRAME_FIXED_LEN + MAX_INPUT_WORDS * (INPUT_WORDS_FIXED_LEN + 4);

    /// Its encoding, as the Link and the compositor socket carry it.
    pub fn write(&self, out: &mut Vec<u8>) {
        out.extend_from_slice(&self.seconds.to_le_bytes());
        out.extend_from_slice(&self.delta.to_le_bytes());
        out.extend_from_slice(&self.index.to_le_bytes());
        out.extend_from_slice(&u16::try_from(self.inputs.len()).expect("a canvas has at most u16::MAX inputs").to_le_bytes());
        out.extend_from_slice(&[0, 0]);
        for input in &self.inputs {
            out.extend_from_slice(&input.input.to_le_bytes());
            out.extend_from_slice(&u16::try_from(input.words.len()).expect("an input is at most u16::MAX words").to_le_bytes());
            for word in &input.words {
                out.extend_from_slice(&word.to_le_bytes());
            }
        }
    }

    /// What `write` wrote; `None` if it doesn't add up.
    pub fn read(body: &[u8]) -> Option<Self> {
        let fixed = body.get(..CANVAS_FRAME_FIXED_LEN)?;
        let count = u16::from_le_bytes([fixed[12], fixed[13]]);
        let mut at = CANVAS_FRAME_FIXED_LEN;
        let mut inputs = Vec::with_capacity(usize::from(count));
        for _ in 0..count {
            let head = body.get(at..at + INPUT_WORDS_FIXED_LEN)?;
            let (input, len) = (u16::from_le_bytes([head[0], head[1]]), usize::from(u16::from_le_bytes([head[2], head[3]])));
            at += INPUT_WORDS_FIXED_LEN;
            let words = body.get(at..at + len * 4)?;
            inputs.push(InputWords { input, words: words.as_chunks::<4>().0.iter().map(|word| u32::from_le_bytes(*word)).collect() });
            at += len * 4;
        }
        let float = |at: usize| f32::from_le_bytes([fixed[at], fixed[at + 1], fixed[at + 2], fixed[at + 3]]);
        (at == body.len()).then(|| Self { seconds: float(0), delta: float(4), index: u32_at(fixed, 8), inputs })
    }

    /// This frame's changes and then `later`'s, as one frame at `later`'s time, for a host too slow to
    /// draw both. Its delta covers both frames.
    pub fn then(self, later: Self) -> Self {
        let Self { seconds, delta, index, inputs } = later;
        let mut merged: std::collections::BTreeMap<u16, Vec<u32>> = self.inputs.into_iter().map(|input| (input.input, input.words)).collect();
        merged.extend(inputs.into_iter().map(|input| (input.input, input.words)));
        let inputs = merged.into_iter().map(|(input, words)| InputWords { input, words }).collect();
        Self { seconds, delta: self.delta + delta, index, inputs }
    }
}

fn write_stream_start(out: &mut Vec<u8>, info: &StreamInfo) {
    let (mode, clock_offset_us) = info.mode.to_wire();
    out.extend_from_slice(&info.stream_id.to_le_bytes());
    out.push(info.codec.to_wire());
    out.push(mode);
    out.extend_from_slice(&[if info.background { FLAG_BACKGROUND } else { 0 }, 0]);
    out.extend_from_slice(&info.width.to_le_bytes());
    out.extend_from_slice(&info.height.to_le_bytes());
    out.extend_from_slice(&clock_offset_us.to_le_bytes());
}

fn decode_stream_start(body: &[u8]) -> Result<StreamInfo, ProtoError> {
    Ok(StreamInfo {
        stream_id: u32_at(body, 0),
        codec: Codec::from_wire(body[4])?,
        mode: Mode::from_wire(body[5], u64_at(body, 12) as i64)?,
        width: u16::from_le_bytes([body[8], body[9]]),
        height: u16::from_le_bytes([body[10], body[11]]),
        background: body[6] & FLAG_BACKGROUND != 0,
    })
}

fn write_frame(out: &mut Vec<u8>, frame: &Frame) {
    out.extend_from_slice(&frame.stream_id.to_le_bytes());
    out.extend_from_slice(&frame.seq.to_le_bytes());
    out.extend_from_slice(&frame.time_us.to_le_bytes());
    out.push(if frame.keyframe { FLAG_KEYFRAME } else { 0 });
    out.extend_from_slice(&[0, 0, 0]);
    out.extend_from_slice(&frame.payload);
}

fn decode_frame(mut body: Vec<u8>) -> Frame {
    let payload = body.split_off(FRAME_FIXED_LEN);
    Frame { stream_id: u32_at(&body, 0), seq: u32_at(&body, 4), time_us: u64_at(&body, 8), keyframe: body[16] & FLAG_KEYFRAME != 0, payload }
}

fn decode_host_locale(body: &[u8], bad_length: impl Fn() -> ProtoError) -> Result<Message, ProtoError> {
    let (&[flags, language_len], rest) = body.split_first_chunk::<2>().ok_or_else(&bad_length)?;
    if flags > 0b11 {
        return Err(bad_length());
    }
    let (language, decimal) = rest.split_at_checked(usize::from(language_len)).ok_or_else(bad_length)?;
    let text = |bytes: &[u8]| String::from_utf8(bytes.to_vec()).map_err(|_| ProtoError::TextNotUtf8);
    Ok(Message::HostLocale { language: text(language)?, hour24: flags & 1 != 0, fahrenheit: flags & 0b10 != 0, decimal: text(decimal)? })
}

fn decode_background(body: &[u8], bad_length: impl Fn() -> ProtoError) -> Result<Message, ProtoError> {
    let (&runs_on, name) = body.split_first().ok_or_else(&bad_length)?;
    let runs_on = match runs_on {
        RUNS_ON_KEYBOARD => RunsOn::Keyboard,
        RUNS_ON_HOST => RunsOn::Host,
        _ => return Err(bad_length()),
    };
    let name = String::from_utf8(name.to_vec()).map_err(|_| ProtoError::BackgroundNameNotUtf8)?;
    Ok(Message::SelectBackground { name, runs_on })
}

fn decode_put_file(mut body: Vec<u8>) -> Result<PutFile, ProtoError> {
    let (target, name_end) = decode_target(&body, PUT_FILE_FIXED_LEN)?;
    let (offset, total) = (u64_at(&body, 4), u64_at(&body, 12));
    Ok(PutFile { target, offset, total, data: body.split_off(name_end) })
}

fn decode_widget_resource(mut body: Vec<u8>, bad_length: impl Fn() -> ProtoError) -> Result<Message, ProtoError> {
    let name_end = WIDGET_RESOURCE_FIXED_LEN + body[2] as usize;
    let name = body.get(WIDGET_RESOURCE_FIXED_LEN..name_end).ok_or_else(bad_length)?;
    let name = String::from_utf8(name.to_vec()).map_err(|_| ProtoError::TextNotUtf8)?;
    let instance = u16::from_le_bytes([body[0], body[1]]);
    Ok(Message::WidgetResource { instance, name, data: body.split_off(name_end) })
}

/// A target is 4 fixed bytes (kind, name length, padding) at the body's start, and its name after
/// the message's other fixed fields.
fn encode_target(target: &FileTarget) -> ([u8; TARGET_FIXED_LEN], &[u8]) {
    let (kind, name) = match target {
        FileTarget::Package(name) => (TARGET_PACKAGE, name.as_bytes()),
    };
    let len = u8::try_from(name.len()).expect("file names are at most 255 bytes");
    ([kind, len, 0, 0], name)
}

/// Returns the target and where its name ends.
fn decode_target(body: &[u8], name_at: usize) -> Result<(FileTarget, usize), ProtoError> {
    let name_end = name_at + body[1] as usize;
    let name = body.get(name_at..name_end).ok_or(ProtoError::BadFileTarget)?;
    let text = || String::from_utf8(name.to_vec()).map_err(|_| ProtoError::TextNotUtf8);
    let target = match body[0] {
        TARGET_PACKAGE => FileTarget::Package(text()?),
        _ => return Err(ProtoError::BadFileTarget),
    };
    Ok((target, name_end))
}

fn write_count(out: &mut Vec<u8>, count: usize) {
    out.extend_from_slice(&u16::try_from(count).expect("lists hold at most u16::MAX items").to_le_bytes());
    out.extend_from_slice(&[0, 0]);
}

fn write_name(out: &mut Vec<u8>, name: &str) {
    out.push(u8::try_from(name.len()).expect("package file names are at most 255 bytes"));
    out.extend_from_slice(name.as_bytes());
}

/// A name written by `write_name` at `at`, and where the next item starts.
fn read_name(body: &[u8], at: usize) -> Result<(String, usize), ProtoError> {
    let len = usize::from(*body.get(at).ok_or(ProtoError::BadList)?);
    let name = body.get(at + 1..at + 1 + len).ok_or(ProtoError::BadList)?;
    Ok((String::from_utf8(name.to_vec()).map_err(|_| ProtoError::TextNotUtf8)?, at + 1 + len))
}

fn write_inventory(out: &mut Vec<u8>, packages: &[HeldPackage]) {
    write_count(out, packages.len());
    for held in packages {
        out.extend_from_slice(&held.digest.to_le_bytes());
        write_name(out, &held.name);
    }
}

fn decode_inventory(body: &[u8]) -> Result<Vec<HeldPackage>, ProtoError> {
    let count = u16::from_le_bytes([body[0], body[1]]);
    let mut at = LIST_FIXED_LEN;
    let mut packages = Vec::with_capacity(usize::from(count));
    for _ in 0..count {
        let digest = body.get(at..at + 8).ok_or(ProtoError::BadList)?;
        let digest = u64::from_le_bytes(digest.try_into().expect("eight bytes"));
        let (name, next) = read_name(body, at + 8)?;
        packages.push(HeldPackage { name, digest });
        at = next;
    }
    if at != body.len() {
        return Err(ProtoError::BadList);
    }
    Ok(packages)
}

fn write_text(out: &mut Vec<u8>, text: &str) {
    out.extend_from_slice(&u16::try_from(text.len()).expect("the texts in a list are short").to_le_bytes());
    out.extend_from_slice(text.as_bytes());
}

/// Takes a text written by `write_text` off the front of `rest`.
fn take_text(rest: &mut &[u8]) -> Result<String, ProtoError> {
    let (len, after) = rest.split_first_chunk().ok_or(ProtoError::BadList)?;
    let (text, after) = after.split_at_checked(usize::from(u16::from_le_bytes(*len))).ok_or(ProtoError::BadList)?;
    *rest = after;
    String::from_utf8(text.to_vec()).map_err(|_| ProtoError::TextNotUtf8)
}

fn write_layers_running(out: &mut Vec<u8>, running: &[RunningLayer], stopped: &[StoppedLayer]) {
    write_count(out, running.len());
    for RunningLayer { layer, run } in running {
        out.extend_from_slice(&run.to_le_bytes());
        write_text(out, layer);
    }
    write_count(out, stopped.len());
    for StoppedLayer { layer, error } in stopped {
        write_text(out, layer);
        write_text(out, error.as_str());
    }
}

fn decode_script_message(mut body: Vec<u8>) -> Result<Message, ProtoError> {
    let payload = body.split_off(SCRIPT_MESSAGE_FIXED_LEN);
    let (to, kind, message) = decode_script_header(&body)?;
    Ok(Message::ScriptMessage { to, kind, message, payload })
}

fn decode_layer_failed(body: &[u8]) -> Result<Message, ProtoError> {
    let error = String::from_utf8(body[RUN_LEN..].to_vec()).map_err(|_| ProtoError::TextNotUtf8)?;
    Ok(Message::LayerFailed { run: u32_at(body, 0), error: LineText::new(error) })
}

fn decode_layers_running(body: &[u8]) -> Result<(Vec<RunningLayer>, Vec<StoppedLayer>), ProtoError> {
    let mut rest = body;
    let count = take_count(&mut rest)?;
    let running = (0..count).map(|_| Ok(RunningLayer { run: take_u32(&mut rest)?, layer: take_text(&mut rest)? })).collect::<Result<_, ProtoError>>()?;
    let count = take_count(&mut rest)?;
    let stopped = (0..count).map(|_| Ok(StoppedLayer { layer: take_text(&mut rest)?, error: LineText::new(take_text(&mut rest)?) })).collect::<Result<_, ProtoError>>()?;
    if rest.is_empty() { Ok((running, stopped)) } else { Err(ProtoError::BadList) }
}

fn take_u32(rest: &mut &[u8]) -> Result<u32, ProtoError> {
    let (number, after) = rest.split_first_chunk().ok_or(ProtoError::BadList)?;
    *rest = after;
    Ok(u32::from_le_bytes(*number))
}

/// Takes what `write_count` wrote off the front of `rest`.
fn take_count(rest: &mut &[u8]) -> Result<u16, ProtoError> {
    let (count, after) = rest.split_at_checked(LIST_FIXED_LEN).ok_or(ProtoError::BadList)?;
    *rest = after;
    Ok(u16::from_le_bytes([count[0], count[1]]))
}

fn write_blocked(out: &mut Vec<u8>, packages: &[BlockedPackage]) {
    write_count(out, packages.len());
    packages.iter().flat_map(BlockedPackage::texts).for_each(|text| write_text(out, text));
}

fn decode_blocked(body: &[u8]) -> Result<Vec<BlockedPackage>, ProtoError> {
    let count = u16::from_le_bytes([body[0], body[1]]);
    let mut rest = &body[LIST_FIXED_LEN..];
    let mut text = || take_text(&mut rest);
    let mut packages = Vec::new();
    for _ in 0..count {
        packages.push(BlockedPackage { package: text()?, deck: text()?, made_for: text()?, crashed_on: text()?, error: text()? });
    }
    if !rest.is_empty() {
        return Err(ProtoError::BadList);
    }
    Ok(packages)
}

fn write_names(out: &mut Vec<u8>, names: &[String]) {
    write_count(out, names.len());
    for name in names {
        write_name(out, name);
    }
}

fn decode_names(body: &[u8]) -> Result<Vec<String>, ProtoError> {
    let count = u16::from_le_bytes([body[0], body[1]]);
    let mut at = LIST_FIXED_LEN;
    let mut names = Vec::with_capacity(usize::from(count));
    for _ in 0..count {
        let (name, next) = read_name(body, at)?;
        names.push(name);
        at = next;
    }
    if at != body.len() {
        return Err(ProtoError::BadList);
    }
    Ok(names)
}

fn write_widgets(out: &mut Vec<u8>, widgets: &[WidgetSlot]) {
    let count = u16::try_from(widgets.len()).expect("a layout holds at most u16::MAX widgets");
    out.extend_from_slice(&count.to_le_bytes());
    out.extend_from_slice(&[0, 0]);
    for slot in widgets {
        for n in [slot.x, slot.y, slot.w, slot.h] {
            out.extend_from_slice(&n.to_le_bytes());
        }
        out.push(u8::try_from(slot.package.len()).expect("package ids are at most 255 bytes"));
        out.extend_from_slice(slot.package.as_bytes());
    }
}

fn decode_widgets(body: &[u8]) -> Result<Vec<WidgetSlot>, ProtoError> {
    let count = u16::from_le_bytes([body[0], body[1]]);
    let mut at = SET_WIDGETS_FIXED_LEN;
    let mut widgets = Vec::with_capacity(usize::from(count));
    for _ in 0..count {
        let fixed = body.get(at..at + WIDGET_SLOT_FIXED_LEN).ok_or(ProtoError::BadWidgetList)?;
        let n = |i: usize| u16::from_le_bytes([fixed[i * 2], fixed[i * 2 + 1]]);
        let id_end = at + WIDGET_SLOT_FIXED_LEN + usize::from(fixed[8]);
        let id = body.get(at + WIDGET_SLOT_FIXED_LEN..id_end).ok_or(ProtoError::BadWidgetList)?;
        let package = String::from_utf8(id.to_vec()).map_err(|_| ProtoError::TextNotUtf8)?;
        widgets.push(WidgetSlot { package, x: n(0), y: n(1), w: n(2), h: n(3) });
        at = id_end;
    }
    if at != body.len() {
        return Err(ProtoError::BadWidgetList);
    }
    Ok(widgets)
}

pub(crate) fn u32_at(bytes: &[u8], at: usize) -> u32 {
    u32::from_le_bytes(bytes[at..at + 4].try_into().expect("4 bytes"))
}

pub(crate) fn u64_at(bytes: &[u8], at: usize) -> u64 {
    u64::from_le_bytes(bytes[at..at + 8].try_into().expect("8 bytes"))
}

/// Wall-clock microseconds. Comparing two machines' readings needs the offset from clock sync.
pub fn unix_micros() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).expect("system clock before 1970").as_micros() as u64
}

#[cfg(test)]
mod tests {
    use super::*;

    fn framed(kind: MessageKind, body: &[u8]) -> Vec<u8> {
        let body_len = u32::try_from(body.len()).unwrap();
        [&Header { kind, body_len }.encode()[..], body].concat()
    }

    fn kind_of(message: &Message) -> MessageKind {
        Header::decode(message.encode()[..Header::LEN].try_into().unwrap()).unwrap().kind
    }

    #[test]
    fn the_header_is_magic_kind_and_length() {
        let header = Header { kind: MessageKind::Frame, body_len: 0x0001_0203 };
        assert_eq!(header.encode(), [MAGIC, 2, 0, 0, 3, 2, 1, 0]);
        assert_eq!(Header::decode(header.encode()).unwrap(), header);
    }

    #[test]
    fn kinds_keep_their_numbers() {
        let numbers: Vec<u8> = MessageKind::ALL.iter().map(|kind| *kind as u8).collect();
        assert_eq!(numbers, (1..=27).collect::<Vec<u8>>());
        let known: Vec<MessageKind> = (0..=u8::MAX).filter_map(MessageKind::from_byte).collect();
        assert_eq!(known, MessageKind::ALL);
    }

    #[test]
    fn a_locale_that_doesnt_add_up_is_refused() {
        let frame = |body: &[u8]| framed(MessageKind::HostLocale, body);
        for body in [&[][..], &[0b100, 0], &[1, 9, b'e', b'n']] {
            assert!(Message::read_from(&mut frame(body).as_slice()).is_err(), "{body:?}");
        }
    }

    fn round_trip(message: Message) {
        let bytes = message.encode();
        let decoded = Message::read_from(&mut bytes.as_slice()).unwrap().unwrap();
        assert_eq!(decoded, message);
    }

    /// One of every message, and of each way a message's encoding can differ, for `WIRE`
    fn wire_samples() -> Vec<Message> {
        let mut samples = vec![Message::Hello { version: LinkVersion { release: [1, 2, 3], wire: 0x0405_0607 } }];
        let mut round_trip = |message: Message| samples.push(message);
        round_trip(Message::StreamStart(StreamInfo { stream_id: 3, codec: Codec::Hevc, mode: Mode::Paced, width: 1920, height: 1080, background: false }));
        round_trip(Message::StreamStart(StreamInfo {
            stream_id: 4,
            codec: Codec::H264,
            mode: Mode::Live { clock_offset_us: -1_093_250 },
            width: 1920,
            height: 1080,
            background: false,
        }));
        round_trip(Message::StreamStart(StreamInfo {
            stream_id: 5,
            codec: Codec::Hevc,
            mode: Mode::Live { clock_offset_us: 12 },
            width: 960,
            height: 540,
            background: true,
        }));
        round_trip(Message::Frame(Frame { stream_id: 3, seq: 9, time_us: 1_234_567, keyframe: true, payload: vec![0, 0, 0, 1, 0x65] }));
        round_trip(Message::StreamEnd { stream_id: 3 });
        round_trip(Message::ClockProbe { sent_us: 1_795_567_092_181_099 });
        round_trip(Message::ClockReply { probe_sent_us: 1, received_us: 1_795_567_093_267_780 });
        round_trip(Message::HostTime { unix_ms: 1_795_852_800_123, utc_offset_s: -8 * 3600 });
        round_trip(Message::HostTime { unix_ms: 0, utc_offset_s: 5 * 3600 + 1800 });
        round_trip(Message::HostLocale { language: "en-US".into(), hour24: false, fahrenheit: true, decimal: ".".into() });
        round_trip(Message::HostLocale { language: "de-DE".into(), hour24: true, fahrenheit: false, decimal: ",".into() });
        round_trip(Message::SelectBackground { name: "background.local.converted.late-night".into(), runs_on: RunsOn::Keyboard });
        round_trip(Message::SelectBackground { name: "background.local.user.black-hole".into(), runs_on: RunsOn::Host });
        round_trip(Message::CanvasFrame(CanvasFrame {
            seconds: 12.5,
            delta: 1.0 / 60.0,
            index: 750,
            inputs: vec![InputWords { input: 0, words: vec![0.25f32.to_bits(), 0.5f32.to_bits()] }, InputWords { input: 3, words: vec![7] }],
        }));
        round_trip(Message::CanvasFrame(CanvasFrame { seconds: 0.0, delta: 0.0, index: 0, inputs: vec![] }));
        round_trip(Message::SelectEffect { name: Some("effect.local.user.sparkle".into()) });
        round_trip(Message::SelectEffect { name: None });
        round_trip(Message::SetWidgets {
            widgets: vec![
                WidgetSlot { package: "widget.local.user.clock".into(), x: 792, y: 16, w: 320, h: 160 },
                WidgetSlot { package: "widget.local.user.pomodoro".into(), x: 1736, y: 16, w: 160, h: 160 },
            ],
        });
        round_trip(Message::SetWidgets { widgets: vec![] });
        round_trip(Message::Inventory {
            packages: vec![
                HeldPackage { name: "widget.local.user.clock.board".into(), digest: 0x0123_4567_89ab_cdef },
                HeldPackage { name: "background.local.converted.late-night.board".into(), digest: 7 },
            ],
        });
        round_trip(Message::Inventory { packages: vec![] });
        round_trip(Message::RemovePackages { names: vec!["a.b.board".into(), "c.d.board".into()] });
        let blocked = |package: &str, error: &str| BlockedPackage {
            package: package.into(),
            deck: "0123456789abcdef".into(),
            made_for: "0.1.0".into(),
            crashed_on: "0.2.0".into(),
            error: error.into(),
        };
        round_trip(Message::Blocked { packages: vec![blocked("widget.local.user.clock", &"long ".repeat(200)), blocked("background.a.b.c", "")] });
        round_trip(Message::Blocked { packages: vec![] });
        round_trip(Message::WidgetData { instance: 3, payload: options_sent(b'c', 0x2a) });
        round_trip(Message::ScriptMessage { to: ScriptTarget::Widget(2), kind: ScriptKind::KeyboardEvent, message: 7, payload: vec![1, 6] });
        round_trip(Message::ScriptMessage { to: ScriptTarget::Background, kind: ScriptKind::HostEvent, message: 0, payload: Vec::new() });
        round_trip(Message::ScriptMessage { to: ScriptTarget::Widget(u16::MAX), kind: ScriptKind::KeyboardState, message: 3, payload: vec![9] });
        round_trip(Message::PutFile(PutFile {
            target: FileTarget::Package("background.local.converted.late-night.board".into()),
            offset: 262_144,
            total: 300_000,
            data: vec![1, 2, 3],
        }));
        round_trip(Message::PutFile(PutFile { target: FileTarget::Package("a.b.board".into()), offset: 0, total: 0, data: vec![] }));
        round_trip(Message::PutDone { target: FileTarget::Package("dev.glassdeck.cpu-meter.board".into()) });
        round_trip(Message::PutRefused { target: FileTarget::Package("a.b.board".into()), reason: "no space left".into() });
        round_trip(Message::WidgetResource { instance: 4, name: "cover".into(), data: vec![0x89, b'P', b'N', b'G'] });
        round_trip(Message::WidgetResource { instance: 4, name: "cover".into(), data: vec![] });
        round_trip(Message::BackgroundData { payload: options_sent(b'a', 1) });
        round_trip(Message::EffectData { payload: options_sent(b'b', 2) });
        round_trip(Message::SetKeyLayers { payload: br#"{"layers":{},"stacks":{}}"#.to_vec() });
        round_trip(Message::ScriptMessage { to: ScriptTarget::Effect, kind: ScriptKind::KeyboardState, message: 4, payload: vec![5] });
        round_trip(Message::ScriptMessage { to: ScriptTarget::Controller, kind: ScriptKind::KeyboardEvent, message: 1, payload: vec![6] });
        let line = |kind, ago_ms, text: &str| ScriptLine { kind, ago_ms, text: LineText::new(text.into()) };
        let lines = vec![line(ScriptLineKind::Print, 1500, "ready"), line(ScriptLineKind::Error, 0, "keyboard.luau:3: no"), line(ScriptLineKind::Failure, 2, "no picture")];
        round_trip(Message::ScriptLog(ScriptLog { from: "widget.local.user.clock".into(), lines, left_out: 7 }));
        round_trip(Message::ScriptMessage { to: ScriptTarget::Layer(0x0001_0002), kind: ScriptKind::KeyboardState, message: 5, payload: vec![7] });
        round_trip(Message::LayersRunning {
            running: vec![RunningLayer { layer: "layer.local.user.game".into(), run: 0x0102_0304 }],
            stopped: vec![StoppedLayer { layer: "layer.local.user.music".into(), error: LineText::new("keyboard.luau:3: no".into()) }],
        });
        round_trip(Message::LayersRunning { running: vec![], stopped: vec![] });
        round_trip(Message::LayerFailed { run: 9, error: LineText::new("host.luau:3: no".into()) });
        samples
    }

    /// `{ options = { [key] = value }, changed = { [key] = true } }` in MessagePack
    fn options_sent(key: u8, value: u8) -> Vec<u8> {
        let mut sent = vec![0x82, 0xa7];
        sent.extend(b"options");
        sent.extend([0x81, 0xa1, key, value, 0xa7]);
        sent.extend(b"changed");
        sent.extend([0x81, 0xa1, key, 0xc3]);
        sent
    }

    #[test]
    fn every_message_round_trips() {
        wire_samples().into_iter().for_each(round_trip);
    }

    /// FNV-1a over each message's encoding
    fn fingerprint(messages: &[Message]) -> u32 {
        messages.iter().flat_map(Message::encode).fold(0x811c_9dc5, |hash, byte| (hash ^ u32::from(byte)).wrapping_mul(0x0100_0193))
    }

    #[test]
    fn the_wire_fingerprint_is_recorded() {
        let samples = wire_samples();
        let sampled: std::collections::BTreeSet<MessageKind> = samples.iter().map(kind_of).collect();
        assert_eq!(sampled, MessageKind::ALL.into(), "every kind of message has a sample");
        let fingerprint = fingerprint(&samples);
        assert_eq!(WIRE, fingerprint, "the wire changed: set WIRE to {fingerprint:#010x}");
    }

    fn one_of_each_kind() -> Vec<Message> {
        vec![
            Message::StreamStart(StreamInfo {
                stream_id: 4,
                codec: Codec::H264,
                mode: Mode::Live { clock_offset_us: -1_093_250 },
                width: 1920,
                height: 1080,
                background: false,
            }),
            Message::Frame(Frame { stream_id: 3, seq: 9, time_us: 1_234_567, keyframe: true, payload: vec![0, 0, 0, 1, 0x65] }),
            Message::StreamEnd { stream_id: 3 },
            Message::ClockProbe { sent_us: 1_795_567_092_181_099 },
            Message::ClockReply { probe_sent_us: 1, received_us: 1_795_567_093_267_780 },
            Message::SelectBackground { name: "background.local.a.b".into(), runs_on: RunsOn::Keyboard },
            Message::WidgetData { instance: 3, payload: vec![0x81, 0xa3, b'c', b'p', b'u', 0x2a] },
            Message::PutFile(PutFile { target: FileTarget::Package("a.b.board".into()), offset: 262_144, total: 300_000, data: vec![1, 2, 3] }),
            Message::PutDone { target: FileTarget::Package("a.b.board".into()) },
            Message::PutRefused { target: FileTarget::Package("a.b.board".into()), reason: "no space left".into() },
            Message::WidgetResource { instance: 4, name: "cover".into(), data: vec![0x89, b'P', b'N', b'G'] },
            Message::BackgroundData { payload: vec![0x81, 0xa1, b'a', 1] },
            Message::SetWidgets { widgets: vec![WidgetSlot { package: "widget.local.user.clock".into(), x: 792, y: 16, w: 320, h: 160 }] },
            Message::Inventory { packages: vec![HeldPackage { name: "a.b.board".into(), digest: 0x0123_4567_89ab_cdef }] },
            Message::RemovePackages { names: vec!["a.b.board".into(), "c.d.board".into()] },
            Message::ScriptMessage { to: ScriptTarget::Widget(2), kind: ScriptKind::KeyboardEvent, message: 7, payload: vec![1, 6] },
            Message::HostTime { unix_ms: 1_795_852_800_123, utc_offset_s: -8 * 3600 },
            Message::Blocked {
                packages: vec![BlockedPackage {
                    package: "widget.a.b.c".into(),
                    deck: "0123456789abcdef".into(),
                    made_for: "0.1.0".into(),
                    crashed_on: "0.2.0".into(),
                    error: "gone".into(),
                }],
            },
            Message::SelectEffect { name: Some("effect.local.user.sparkle".into()) },
            Message::Hello { version: LinkVersion { release: [1, 2, 3], wire: 0x0405_0607 } },
            Message::EffectData { payload: vec![0x81, 0xa1, b'b', 2] },
            Message::HostLocale { language: "en-US".into(), hour24: false, fahrenheit: true, decimal: ".".into() },
            Message::CanvasFrame(CanvasFrame { seconds: 12.5, delta: 0.25, index: 750, inputs: vec![InputWords { input: 3, words: vec![7] }] }),
            Message::SetKeyLayers { payload: b"{}".to_vec() },
            Message::ScriptLog(ScriptLog {
                from: "a.b".into(),
                lines: vec![ScriptLine { kind: ScriptLineKind::Error, ago_ms: 258, text: LineText::new("no".into()) }],
                left_out: 3,
            }),
            Message::LayersRunning {
                running: vec![RunningLayer { layer: "layer.a.b.d".into(), run: 258 }],
                stopped: vec![StoppedLayer { layer: "layer.a.b.c".into(), error: LineText::new("no".into()) }],
            },
            Message::LayerFailed { run: 258, error: LineText::new("no".into()) },
        ]
    }

    /// What each of `one_of_each_kind` is on the wire, byte for byte.
    const GOLDEN: [&str; 27] = [
        "c7010000140000000400000001010000800738047e51efffffffffff",
        "c702000019000000030000000900000087d6120000000000010000000000000165",
        "c70300000400000003000000",
        "c7040000080000006b28b30a0f610600",
        "c705000010000000010000000000000044bdc30a0f610600",
        "c706000015000000006261636b67726f756e642e6c6f63616c2e612e62",
        "c70700000a0000000300000081a36370752a",
        "c708000020000000010900000000040000000000e093040000000000612e622e626f617264010203",
        "c70900000d00000001090000612e622e626f617264",
        "c70a00001a00000001090000612e622e626f6172646e6f207370616365206c656674",
        "c70b00000d00000004000500636f76657289504e47",
        "c70c00000400000081a16101",
        "c70d00002400000001000000180310004001a000177769646765742e6c6f63616c2e757365722e636c6f636b",
        "c70e00001600000001000000efcdab896745230109612e622e626f617264",
        "c70f0000180000000200000009612e622e626f61726409632e642e626f617264",
        "c710000009000000090200000007000106",
        "c71100000c0000007b102b21a2010000808fffff",
        "c712000038000000010000000c007769646765742e612e622e631000303132333435363738396162636465660500302e312e300500302e322e300400676f6e65",
        "c7130000190000006566666563742e6c6f63616c2e757365722e737061726b6c65",
        "c71400000a00000001000200030007060504",
        "c71500000400000081a16202",
        "c7160000080000000205656e2d55532e",
        "c717000018000000000048410000803eee020000010000000300010007000000",
        "c7180000020000007b7d",
        "c7190000110000000300000003612e62010201000002006e6f",
        "c71a00002a00000001000000020100000b006c617965722e612e622e64010000000b006c617965722e612e622e6302006e6f",
        "c71b000006000000020100006e6f",
    ];

    #[test]
    fn every_kind_of_message_keeps_its_bytes() {
        for (message, golden) in one_of_each_kind().into_iter().zip(GOLDEN) {
            let hex: String = message.encode().iter().map(|byte| format!("{byte:02x}")).collect();
            assert_eq!(hex, golden, "{message:?}");
            assert_eq!(Message::read_from(&mut message.encode().as_slice()).unwrap(), Some(message));
        }
    }

    #[test]
    fn clean_eof_between_messages_is_not_an_error() {
        assert!(Message::read_from(&mut [].as_slice()).unwrap().is_none());
    }

    #[test]
    fn refuses_messages_from_older_links() {
        let mut bytes = Message::StreamEnd { stream_id: 1 }.encode();
        bytes[0] = 18;
        assert!(matches!(Message::read_from(&mut bytes.as_slice()), Err(ProtoError::NotThisLink(18))));
    }

    #[test]
    fn link_versions_read_as_release_plus_wire() {
        let version = LinkVersion { release: [0, 1, 0], wire: 0x1a2b_3c4d };
        assert_eq!(version.to_string(), "0.1.0+1a2b3c4d");
        assert_eq!(LinkVersion::parse("0.1.0+1a2b3c4d"), Some(version));
        assert_eq!(LinkVersion::parse(&VERSION.to_string()), Some(VERSION));
        for bad in ["0.1.0", "0.1+1a2b3c4d", "0.1.0.0+1a2b3c4d", "0.1.0+1A2B3C4D", "0.1.0+1a2b3c4", "00.1.0+1a2b3c4d", "18.0", ""] {
            assert_eq!(LinkVersion::parse(bad), None, "{bad}");
        }
        let at = |release, wire| LinkVersion { release, wire };
        assert!(at([0, 2, 0], 1).newer_release_than(&at([0, 1, 9], 2)));
        assert!(!at([0, 1, 0], 1).newer_release_than(&at([0, 1, 0], 2)), "build metadata doesn't make a release newer");
    }

    #[test]
    fn refuses_unknown_kinds_codecs_and_bad_lengths() {
        let unknown = [MAGIC, 77, 0, 0, 0, 0, 0, 0];
        assert!(matches!(Message::read_from(&mut unknown.as_slice()), Err(ProtoError::UnknownKind(77))));

        let mut start = Message::StreamStart(StreamInfo {
            stream_id: 1,
            codec: Codec::H264,
            mode: Mode::Live { clock_offset_us: 0 },
            width: 2,
            height: 2,
            background: false,
        })
        .encode();
        let mut unknown_flag = start.clone();
        unknown_flag[Header::LEN + 6] = 0b10;
        assert!(matches!(
            Message::read_from(&mut unknown_flag.as_slice()),
            Err(ProtoError::BadBodyLength { kind: MessageKind::StreamStart, .. })
        ));
        start[Header::LEN + 4] = 9;
        assert!(matches!(Message::read_from(&mut start.as_slice()), Err(ProtoError::UnknownCodec(9))));

        let short = framed(MessageKind::StreamEnd, &[1, 0]);
        assert!(matches!(Message::read_from(&mut short.as_slice()), Err(ProtoError::BadBodyLength { kind: MessageKind::StreamEnd, len: 2 })));
    }

    #[test]
    fn frames_merge_into_one_with_the_latest_of_each_input() {
        let words = |input, word| InputWords { input, words: vec![word] };
        let first = CanvasFrame { seconds: 1.0, delta: 0.25, index: 4, inputs: vec![words(0, 1), words(3, 2)] };
        let second = CanvasFrame { seconds: 1.5, delta: 0.5, index: 5, inputs: vec![words(3, 9), words(1, 7)] };
        let merged = CanvasFrame { seconds: 1.5, delta: 0.75, index: 5, inputs: vec![words(0, 1), words(1, 7), words(3, 9)] };
        assert_eq!(first.then(second), merged);
    }

    #[test]
    fn refuses_malformed_canvas_frames_and_selections() {
        let bad_length = |bytes: &[u8], kind: MessageKind| {
            assert!(matches!(Message::read_from(&mut &bytes[..]), Err(ProtoError::BadBodyLength { kind: got, .. }) if got == kind));
        };
        let frame = Message::CanvasFrame(CanvasFrame { seconds: 1.0, delta: 0.5, index: 2, inputs: vec![InputWords { input: 1, words: vec![1, 2] }] });
        let body = &frame.encode()[Header::LEN..];
        bad_length(&framed(MessageKind::CanvasFrame, &body[..body.len() - 1]), MessageKind::CanvasFrame);
        bad_length(&framed(MessageKind::CanvasFrame, &[body, &[0]].concat()), MessageKind::CanvasFrame);

        let mut nowhere = Message::SelectBackground { name: "background.a.b.c".into(), runs_on: RunsOn::Host }.encode();
        nowhere[Header::LEN] = 7;
        bad_length(&nowhere, MessageKind::SelectBackground);
        bad_length(&framed(MessageKind::SelectBackground, &[]), MessageKind::SelectBackground);
    }

    #[test]
    fn refuses_malformed_file_targets() {
        let mut unknown_target = Message::PutDone { target: FileTarget::Package("a.b.board".into()) }.encode();
        unknown_target[Header::LEN] = 9;
        assert!(matches!(Message::read_from(&mut unknown_target.as_slice()), Err(ProtoError::BadFileTarget)));
        let widgets = Message::SetWidgets { widgets: vec![WidgetSlot { package: "a.b".into(), x: 0, y: 0, w: 8, h: 8 }] }.encode();
        let short_widgets = framed(MessageKind::SetWidgets, &widgets[Header::LEN..widgets.len() - 1]);
        assert!(matches!(Message::read_from(&mut short_widgets.as_slice()), Err(ProtoError::BadWidgetList)));

        let mut long_name = Message::PutDone { target: FileTarget::Package("a.b.board".into()) }.encode();
        long_name[Header::LEN + 1] = 200;
        assert!(matches!(Message::read_from(&mut long_name.as_slice()), Err(ProtoError::BadFileTarget)));
    }

    #[test]
    fn refuses_oversized_bodies() {
        let huge = Header { kind: MessageKind::StreamEnd, body_len: MAX_BODY_LEN + 1 }.encode();
        assert!(matches!(Message::read_from(&mut huge.as_slice()), Err(ProtoError::BodyTooLarge(_))));
    }
}
