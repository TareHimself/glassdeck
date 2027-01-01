//! What glassdeckd's local API sends and takes, shared by glassdeckd, the CLI and the desktop app.
//! They derive `specta::Type`; the desktop app exports their TypeScript twins with its commands.
//!
//! | Route | Takes | Answers |
//! |---|---|---|
//! | `GET /status` | | [`Status`] |
//! | `GET /streams` | | [`Streams`] |
//! | `GET /theme` | | [`Theme`] |
//! | `PUT /theme` | [`ThemePush`] | [`ThemeApplied`] |
//! | `GET /script-log` | | [`ScriptLog`] |
//! | `GET /events` | | server-sent [`Event`]s, starting with [`Event::Status`] |
//!
//! `PUT /theme` makes a whole theme the active one; glassdeckd acts only on what differs from the
//! running one. glassdeckd is a bridge: the app keeps the library, and glassdeckd keeps copies of
//! only the active theme's packages, as does the keyboard. The options panel types are for the app,
//! which runs `config.luau` itself.
//!
//! Every request carries `Authorization: Bearer <token>`, with the token from [`ApiFile`]. A
//! refusal answers with an [`ApiError`] and the status code its [`ErrorCode`] names.

use std::path::PathBuf;

use anyhow::Result;
pub use glassdeck_key_layers::{LayerId, LayerPriority, StackEntry};
use glassdeck_paths::DataFolder;
use serde::{Deserialize, Serialize};
use serde_json::Value as Json;
use specta::Type;

pub const API_FORMAT_VERSION: u32 = 13;
pub const THEME_FORMAT_VERSION: u32 = 1;

/// glassdeckd exits with this when another glassdeckd already runs for the user, so a program that started
/// it knows to wait for that one instead.
pub const ALREADY_RUNNING_EXIT_CODE: u8 = 3;

/// Where glassdeckd writes [`ApiFile`] when it starts.
pub fn api_file() -> Result<PathBuf> {
    Ok(DataFolder::find()?.api())
}

/// Where glassdeckd keeps its copies of the active theme's packages, as `<id>.deck`. Clients may
/// read them, such as to run a package's `config.luau`; only glassdeckd writes here.
pub fn active_packages() -> Result<PathBuf> {
    Ok(DataFolder::find()?.active())
}

/// How to reach the running glassdeckd: `http://127.0.0.1:<port>` with the bearer token.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(deny_unknown_fields)]
pub struct ApiFile {
    pub format: u32,
    pub port: u16,
    /// Where programs attach streams with stream protocol v1 (the `glassdeck-stream` crate)
    pub stream_port: u16,
    pub token: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum ErrorCode {
    /// 401: no token, or the wrong one
    Unauthorized,
    /// 400: the request itself is wrong, such as a value an option can't hold
    BadRequest,
    /// 400: a package in the request can't be used; `package` is its id
    BrokenPackage,
    /// 404: no such route, stream, widget or option
    NotFound,
    /// 405: the route exists but doesn't take this method
    MethodNotAllowed,
    /// 409: glassdeckd is busy with something that has to finish first
    Conflict,
    /// 502: the keyboard was sent a package and refused it; `package` is its id
    KeyboardRefused,
    /// 503: the keyboard isn't connected
    Unavailable,
    /// 500: something failed that the request couldn't have avoided
    Internal,
}

impl ErrorCode {
    pub fn http_status(self) -> u16 {
        match self {
            Self::Unauthorized => 401,
            Self::BadRequest | Self::BrokenPackage => 400,
            Self::NotFound => 404,
            Self::MethodNotAllowed => 405,
            Self::Conflict => 409,
            Self::KeyboardRefused => 502,
            Self::Unavailable => 503,
            Self::Internal => 500,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
pub struct ApiError {
    pub code: ErrorCode,
    /// Says what went wrong, for a developer or a log
    pub error: String,
    /// The package it's about, such as `widget.local.user.clock`, if it's about one
    #[serde(default)]
    pub package: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
pub struct Status {
    /// The running glassdeckd's
    pub versions: HostVersions,
    pub link: LinkStatus,
    pub stream: StreamStatus,
    /// Why the theme kept from last time can't be shown. Until one is pushed, the keyboard is left as it is.
    pub theme_problem: Option<String>,
    pub blocked: Vec<BlockedPackage>,
    pub applied: AppliedTheme,
    /// The key layers the keyboard has turned off because their script failed; none while it isn't connected
    pub stopped_layers: Vec<StoppedLayer>,
}

/// A key layer that's off until it's changed and applied, or taken off the keyboard.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
pub struct StoppedLayer {
    pub layer: String,
    /// What its script did wrong
    pub error: String,
}

/// What the last theme that was applied uses.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize, Type)]
pub struct AppliedTheme {
    pub packages: Vec<AppliedPackage>,
}

/// A package as the last theme that was applied has it, the built-in background aside.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
pub struct AppliedPackage {
    pub package: String,
    /// The same as its library folder's, until that changes
    pub content_hash: String,
    /// Whether the keyboard has it. `None` until it says what it has, each time it connects
    pub on_keyboard: Option<bool>,
}

/// Which side of an incompatible Link needs updating.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum Behind {
    Keyboard,
    Glassdeck,
    /// Both are from the same release, and a release's builds can't be put in order.
    Unknown,
}

/// What has to match between glassdeckd and the keyboard.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
pub struct HostVersions {
    /// The Link's version: its release, then its wire as build metadata
    pub link: String,
    pub board: u32,
    pub canvas: u32,
    pub murrine: u32,
    pub api: String,
}

/// A package that isn't run any more. It was made for an older API, with no promise that it would work
/// on this one, and crashed. A change to it, or to the API, means it's tried again.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
pub struct BlockedPackage {
    pub package: String,
    /// The digest of the `.deck` that crashed
    pub deck: String,
    pub made_for: String,
    pub crashed_on: String,
    pub error: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
pub struct LinkStatus {
    /// The keyboard's address, such as `10.0.0.186:7878`
    pub keyboard: String,
    pub connection: KeyboardLink,
}

/// Whether glassdeckd can talk to the keyboard.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum KeyboardLink {
    Connected,
    /// Not answering yet
    #[default]
    Unreachable,
    /// Answering, but on another Link, so one side needs updating. The keyboard's version is `None` when
    /// its Link is from before receivers said theirs.
    Incompatible { keyboard: Option<String>, host: String, behind: Behind },
}

/// Everything the keyboard shows: the background, the stream to show when it's available, the widgets
/// and the key effect. Each entry names a package by id and carries its own chosen options.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Type)]
#[serde(deny_unknown_fields)]
pub struct Theme {
    pub format: u32,
    pub background: ThemeBackground,
    /// Shown whenever it's available; otherwise the keyboard plays `background`
    #[serde(default)]
    pub stream: Option<String>,
    #[serde(default)]
    pub widgets: Vec<ThemeWidget>,
    /// Drawn around each key press; none when left out
    #[serde(default)]
    pub effect: Option<ThemeEffect>,
    /// The key layers over each firmware layer; none when left out
    #[serde(default)]
    pub stacks: ThemeStacks,
}

/// Each firmware layer's library layers, top first. Keyboard is under both and isn't listed.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(deny_unknown_fields)]
pub struct ThemeStacks {
    /// Fn up
    #[serde(default)]
    pub base: Vec<StackEntry>,
    /// Fn down
    #[serde(default, rename = "fn")]
    pub fn_: Vec<StackEntry>,
    /// A controller's qualified id, such as `controller.local.user.my-keys`: the script that turns the
    /// Controlled layers on and off. Without one they stay off.
    #[serde(default)]
    pub controller: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Type)]
#[serde(deny_unknown_fields)]
pub struct ThemeBackground {
    /// A background's qualified id, such as `background.core.glassdeck.gradient`
    pub package: String,
    /// Chosen values by option path, as in [`OptionView::value`]
    #[serde(default)]
    pub options: serde_json::Map<String, Json>,
    /// Where it's drawn. Only a canvas can run on the host.
    #[serde(default)]
    pub runs_on: RunsOn,
}

/// Where a canvas background is drawn: on the keyboard, or on the host, which streams its pictures to
/// the keyboard. Its `keyboard.luau` runs on the keyboard either way.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum RunsOn {
    #[default]
    Keyboard,
    Host,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Type)]
#[serde(deny_unknown_fields)]
pub struct ThemeWidget {
    /// A widget's qualified id, such as `widget.local.user.clock`
    pub package: String,
    /// Where it sits on the panel, from its top left corner, in panel pixels
    pub x: u32,
    pub y: u32,
    pub w: u32,
    pub h: u32,
    #[serde(default)]
    pub options: serde_json::Map<String, Json>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Type)]
#[serde(deny_unknown_fields)]
pub struct ThemeEffect {
    /// A key effect's qualified id, such as `effect.local.user.sparkle`
    pub package: String,
    #[serde(default)]
    pub options: serde_json::Map<String, Json>,
}

impl Theme {
    /// The built-in gradient and key effect, and no widgets: what a fresh install shows.
    pub fn starting(built_in_background: &str, built_in_effect: &str) -> Self {
        Self {
            format: THEME_FORMAT_VERSION,
            background: ThemeBackground { package: built_in_background.to_owned(), options: Default::default(), runs_on: RunsOn::Keyboard },
            stream: None,
            widgets: Vec::new(),
            effect: Some(ThemeEffect { package: built_in_effect.to_owned(), options: Default::default() }),
            stacks: ThemeStacks::default(),
        }
    }
}

/// Which of a package's scripts a line is from.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ScriptFile {
    #[serde(rename = "host.luau")]
    Host,
    #[serde(rename = "keyboard.luau")]
    Keyboard,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ScriptOutput {
    Print,
    /// Why the script stopped
    Error,
}

/// A line an applied script printed, or its error. Secrets in it show as `***`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ScriptLogLine {
    /// Unix milliseconds on the PC's clock
    pub at_ms: u64,
    /// The package's id
    pub from: String,
    /// Left out when a package without a script failed
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub script: Option<ScriptFile>,
    pub kind: ScriptOutput,
    pub text: String,
}

/// The latest lines since glassdeckd started, oldest first.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ScriptLog {
    pub lines: Vec<ScriptLogLine>,
    /// How many lines came before them
    pub earlier: u64,
}

/// A theme to make active, with where each of its packages is in the app's library. A package
/// glassdeckd already holds the same copy of may be left out; one it doesn't hold must be given.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Type)]
#[serde(deny_unknown_fields)]
pub struct ThemePush {
    pub theme: Theme,
    /// Package id to its files
    #[serde(default)]
    pub packages: std::collections::BTreeMap<String, PushedPackage>,
}

/// The paths of one package's files, readable by glassdeckd. The client makes the `.board` from the `.deck`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(deny_unknown_fields)]
pub struct PushedPackage {
    /// glassdeckd runs its host side.
    pub deck: String,
    /// The keyboard gets this.
    pub board: String,
}

/// What `PUT /theme` did.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
pub struct ThemeApplied {
    /// Where the theme's stream got to, when it has one
    pub stream: Option<ShowState>,
}

/// What the CLI takes for no stream, so no program can attach one with this name.
pub const NO_STREAM: &str = "none";

/// Where a theme's stream got to by the time `PUT /theme` answered.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum ShowState {
    Shown,
    /// A stream starts once the keyboard connects
    WaitingForKeyboard,
    /// A stream starts once a large upload is answered
    AfterUpload,
    /// A stream is taking a while to start
    Starting,
    /// The stream isn't there now, such as an unplugged monitor; the theme keeps it for when it is
    Unavailable,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
pub struct Streams {
    pub streams: Vec<StreamEntry>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
pub struct StreamEntry {
    pub name: String,
    pub mode: StreamMode,
    /// What provides it, such as `built in`
    pub from: String,
    pub shown: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum StreamMode {
    /// Shown on arrival, as with mirroring
    Live,
}

/// The source runner, which plays at most one stream at a time. `playing` names the stream it's
/// playing, or will play once it can.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum StreamStatus {
    #[default]
    Idle,
    /// Its worker runs, but hasn't started the stream yet
    Starting {
        playing: String,
        #[specta(type = f64)]
        worker: u64,
    },
    Streaming {
        playing: String,
        #[specta(type = f64)]
        worker: u64,
    },
    /// The Link dropped mid-stream; it starts again once the keyboard is back
    WaitingForKeyboard { playing: String },
    PausedForUpload { playing: String },
    /// What it played ended by itself
    Ended {
        #[specta(type = f64)]
        worker: u64,
        /// How it ended, such as `finished` or `failed: ...`
        said: String,
    },
}

impl StreamStatus {
    pub fn worker(&self) -> Option<u64> {
        match self {
            Self::Starting { worker, .. } | Self::Streaming { worker, .. } => Some(*worker),
            Self::Idle | Self::WaitingForKeyboard { .. } | Self::PausedForUpload { .. } | Self::Ended { .. } => None,
        }
    }
}

/// Whose options a view or change is about.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum OptionsOwner {
    /// The theme's background
    Background { package: String },
    /// A widget, by its place in the theme
    Widget { index: u32, package: String },
}

impl std::fmt::Display for OptionsOwner {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Background { package } => f.write_str(package),
            Self::Widget { index, package } => write!(f, "widget {index} ({package})"),
        }
    }
}

/// An options panel as the user would see it now, with each option's current value.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Type)]
pub struct OptionsView {
    pub owner: OptionsOwner,
    pub items: Vec<PanelItem>,
    /// Stored values that no longer fit, with why; their defaults apply
    pub dropped: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Type)]
#[serde(tag = "item", rename_all = "snake_case")]
pub enum PanelItem {
    Section { path: String, label: String, items: Vec<PanelItem> },
    Heading { text: String },
    Option(OptionView),
    Secret(SecretView),
}

/// A secret, such as an API token. Its value never leaves the secret store, so only whether it's set shows.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Type)]
pub struct SecretView {
    pub path: String,
    pub label: String,
    pub set: bool,
    pub visible: bool,
    pub hint: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Type)]
pub struct OptionView {
    /// Its key with its sections', such as `motion.rings.speed`
    pub path: String,
    pub label: String,
    pub kind: OptionKind,
    /// A number, boolean or string; colours are `#rrggbbaa`
    pub value: Json,
    /// Hidden options still hold values; the panel just doesn't draw them
    pub visible: bool,
    pub hint: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Type)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum OptionKind {
    Color { default: String, alpha: bool },
    Range { default: f64, min: f64, max: f64, step: Option<f64>, unit: Option<String> },
    Number { default: f64, min: Option<f64>, max: Option<f64>, step: Option<f64>, unit: Option<String> },
    Toggle { default: bool },
    Text { default: String, placeholder: Option<String>, max_length: Option<u32> },
    Choice { default: String, values: Vec<String> },
}

/// What `GET /events` sends, each as one server-sent event's JSON data.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Type)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Event {
    /// Everything at once: first on connecting, and again if this client fell behind
    Status { status: Status },
    Link { connection: KeyboardLink },
    Stream { status: StreamStatus },
    /// A new active theme, which can always be shown
    Theme { theme: Theme },
    /// A program attached or detached a stream
    Streams { streams: Streams },
    /// Every blocked package, whenever another one is
    Blocked { packages: Vec<BlockedPackage> },
    /// After a theme is pushed or the keyboard is brought up to date
    Applied { applied: AppliedTheme },
    /// Every stopped key layer, on each connect and whenever one stops or starts again
    StoppedLayers { layers: Vec<StoppedLayer> },
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wire_shapes_are_tagged_and_snake_case() {
        let event = Event::Link { connection: KeyboardLink::Incompatible { keyboard: None, host: "0.1.0+1a2b3c4d".into(), behind: Behind::Keyboard } };
        assert_eq!(
            serde_json::to_value(&event).unwrap(),
            serde_json::json!({ "type": "link", "connection": { "state": "incompatible", "keyboard": null, "host": "0.1.0+1a2b3c4d", "behind": "keyboard" } })
        );
        let owner = OptionsOwner::Widget { index: 1, package: "widget.local.user.clock".into() };
        assert_eq!(serde_json::to_value(&owner).unwrap(), serde_json::json!({ "kind": "widget", "index": 1, "package": "widget.local.user.clock" }));
        let item = PanelItem::Heading { text: "Look".into() };
        assert_eq!(serde_json::to_value(&item).unwrap(), serde_json::json!({ "item": "heading", "text": "Look" }));
        let kind = OptionKind::Toggle { default: true };
        assert_eq!(serde_json::to_value(&kind).unwrap(), serde_json::json!({ "type": "toggle", "default": true }));
        let stream = StreamStatus::WaitingForKeyboard { playing: "monitor-1".into() };
        assert_eq!(serde_json::to_value(&stream).unwrap(), serde_json::json!({ "state": "waiting_for_keyboard", "playing": "monitor-1" }));
    }

    #[test]
    fn unknown_fields_in_requests_are_refused() {
        assert!(serde_json::from_str::<ThemePush>(r#"{"theme":{"format":1,"background":{"package":"a.b"}},"extra":1}"#).is_err());
        let theme: Theme = serde_json::from_str(r#"{"format":1,"background":{"package":"background.core.glassdeck.gradient"}}"#).unwrap();
        let starting = Theme::starting("background.core.glassdeck.gradient", "effect.core.glassdeck.ring");
        assert_eq!(theme, Theme { effect: None, ..starting }, "a theme without an effect has none");
        assert!(serde_json::from_str::<Theme>(r#"{"format":1,"background":{"package":"a.b"},"effects":[]}"#).is_err());
    }
}
