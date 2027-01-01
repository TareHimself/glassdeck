//! A package's `bridge.luau`: the messages between its two halves, as Luau types, one per line:
//!
//! ```lua
//! type Track = { title: string, artist: string }
//! export type nowPlaying = KeyboardState<Track>
//! export type tapped = HostEvent<{ key: number }>
//! ```
//!
//! It's ordinary Luau, so the language server checks it, but only this subset is read: exported types
//! are messages, local types are named shapes. Parsing it here, with no Luau library, lets the
//! keyboard read a package's messages too. Order matters: a message's number is its place in the file.

mod codec;
mod color;
mod definitions;
mod json;
mod parse;

pub use codec::{Malformed, Value, decode, encode};
pub use color::parse_color;
pub use definitions::{Half, definitions};
pub use json::from_json;
pub use parse::parse;

/// How a message travels, by the half it goes to and whether only its latest value matters.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ScriptKind {
    /// To the keyboard; only the latest matters, so a newer value replaces one not yet sent
    KeyboardState,
    /// To the keyboard; every one arrives, in order
    KeyboardEvent,
    /// To the host; every one arrives, in order
    HostEvent,
}

impl ScriptKind {
    pub const ALL: [ScriptKind; 3] = [ScriptKind::KeyboardState, ScriptKind::KeyboardEvent, ScriptKind::HostEvent];

    /// Its wrapper type's name in `bridge.luau`.
    pub fn wrapper(self) -> &'static str {
        match self {
            ScriptKind::KeyboardState => "KeyboardState",
            ScriptKind::KeyboardEvent => "KeyboardEvent",
            ScriptKind::HostEvent => "HostEvent",
        }
    }

    /// The half that receives it.
    pub fn to(self) -> Half {
        match self {
            ScriptKind::KeyboardState | ScriptKind::KeyboardEvent => Half::Keyboard,
            ScriptKind::HostEvent => Half::Host,
        }
    }
}

/// What a message carries, with every named shape resolved.
#[derive(Clone, Debug, PartialEq)]
pub enum Shape {
    Number,
    Boolean,
    String,
    /// `Color`: four numbers, as a Luau `vector`
    Color,
    Vector,
    List(Box<Shape>),
    /// Fields in the order they're written, which is the order they travel in
    Record(Vec<(String, Shape)>),
    Optional(Box<Shape>),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Message {
    pub name: String,
    pub kind: ScriptKind,
    pub shape: Shape,
}

/// A package's messages, in the order `bridge.luau` declares them; a message's number is its index.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Messages(pub Vec<Message>);

impl Messages {
    pub fn get(&self, name: &str) -> Option<(u16, &Message)> {
        self.0.iter().enumerate().find(|(_, m)| m.name == name).map(|(i, m)| (i as u16, m))
    }
}

/// A problem at a place in `bridge.luau`, 1-based.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Problem {
    pub line: u32,
    pub column: u32,
    pub message: String,
}

impl std::fmt::Display for Problem {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "bridge.luau:{}:{}: {}", self.line, self.column, self.message)
    }
}

/// Whether the packed values of the message `name` are few enough bytes.
pub fn check_size(name: &str, payload: &[u8], limit: usize) -> Result<(), String> {
    let len = payload.len();
    if len > limit { Err(format!("{name}: the message is {len} bytes, but it can be up to {limit}")) } else { Ok(()) }
}
