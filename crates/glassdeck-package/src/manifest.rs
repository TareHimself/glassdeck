//! What every package says about itself in its `manifest.json`, with its type's own fields under
//! `details`. The manifest and each kind's `details` have their own `format`. A `format` only goes up
//! when older ones would have to be migrated, such as for a new required field. Fields a build doesn't
//! know are ignored, so new optional ones don't need a new `format`.

use std::fmt;

use anyhow::{Context, Result, bail, ensure};
use glassdeck_key_layers::details::LayerDetails;
use glassdeck_proto::Codec;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::{Format, PANEL};

/// What both formats say. `C` is what they say about a canvas, which is how they differ.
#[derive(Clone, Debug, PartialEq)]
pub struct Manifest<C> {
    pub id: PackageId,
    pub title: String,
    pub version: Version,
    pub kind: Kind<C>,
}

/// A manifest written in a newer format than this build reads. Callers find it in an error's chain with `downcast_ref`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NewerFormat {
    pub what: String,
    pub found: u64,
    pub ours: u32,
}

impl std::fmt::Display for NewerFormat {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let Self { what, found, ours } = self;
        write!(f, "{what} format {found} is from another version of Glassdeck (this one has {ours}): pack it again, or update Glassdeck")
    }
}

impl std::error::Error for NewerFormat {}

/// Checks a `format` against this build's.
pub(crate) fn check_format(what: &str, found: Option<&Value>, ours: u32) -> Result<()> {
    match found.and_then(Value::as_u64) {
        Some(found) if found == u64::from(ours) => Ok(()),
        Some(found) if found > u64::from(ours) => Err(NewerFormat { what: what.to_owned(), found, ours }.into()),
        Some(found) => bail!("{what} format {found} is too old (this Glassdeck has {ours})"),
        None => bail!("a format number is missing from the {what}, like \"format\": {ours}"),
    }
}

/// The `format` of a kind's `details`.
fn details_format<F: Format>(kind: PackageType, content: Option<&str>) -> Result<u32> {
    Ok(match (kind, content) {
        (PackageType::Widget, _) => 1,
        (PackageType::Effect, _) => 1,
        (PackageType::KeySet, _) => 1,
        (PackageType::Controller, _) => 1,
        (PackageType::Layer, _) => 1,
        (PackageType::Background, Some("canvas")) => F::CANVAS_DETAILS,
        (PackageType::Background, Some("video")) => 1,
        (PackageType::Background, Some("image")) => 2,
        (PackageType::Background, other) => bail!("a background's content is canvas, video or image, not {other:?}"),
    })
}

pub(crate) fn read_details<F: Format>(kind: PackageType, details: &Value) -> Result<Kind<F::Canvas>> {
    let ours = details_format::<F>(kind, details.get("content").and_then(Value::as_str))?;
    check_format("details", details.get("format"), ours)?;
    serde_json::from_value(json!({ "type": kind, "details": details })).context("reading its details")
}

/// A kind's `details`, with their `format`.
pub fn write_details<F: Format>(kind: &Kind<F::Canvas>) -> Result<Value> {
    let mut details = serde_json::to_value(kind)?["details"].take();
    let format = details_format::<F>(kind.package_type(), details.get("content").and_then(Value::as_str))?;
    details.as_object_mut().context("details are an object")?.insert("format".into(), format.into());
    Ok(details)
}

impl<C> Manifest<C> {
    /// What Glassdeck keys the package by: its type and its id.
    pub fn qualified_id(&self) -> QualifiedId {
        QualifiedId::new(self.kind.package_type(), &self.id)
    }
}

/// What the package is, which decides the layer it draws on.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", content = "details", rename_all = "snake_case")]
pub enum Kind<C> {
    /// Fills the panel behind everything
    Background(Content<C>),
    /// Sits anywhere on the panel, under the key labels
    Widget(WidgetSize),
    /// Draws around each key press, on the key effect layer
    Effect(EffectDetails),
    /// Keys its `keyboard.luau` declares with `script.key`, which layers place on the keyboard
    KeySet(KeySetDetails),
    /// Turns a theme's Controlled key layers on and off
    Controller(ControllerDetails),
    /// Puts keys of key sets on the keyboard, in sub-layers
    Layer(LayerDetails),
}

/// A key set's designed keys. Its scripted keys are what its script declares.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct KeySetDetails {
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub designed: Vec<DesignedKey>,
}

/// A key that only shows one of the set's keyboard resources, maybe tinted, and types as the slot's own key.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DesignedKey {
    pub id: String,
    pub title: String,
    /// A keyboard resource's name, such as `icons/replay.svg` or `gifs/brb.sprite.json`
    pub look: String,
    /// `#rrggbbaa`, multiplying the look's colours
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tint: Option<String>,
}

/// A controller says nothing about itself here either.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ControllerDetails {}

impl<C> Kind<C> {
    pub fn package_type(&self) -> PackageType {
        match self {
            Kind::Background(_) => PackageType::Background,
            Kind::Widget(_) => PackageType::Widget,
            Kind::Effect(_) => PackageType::Effect,
            Kind::KeySet(_) => PackageType::KeySet,
            Kind::Controller(_) => PackageType::Controller,
            Kind::Layer(_) => PackageType::Layer,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PackageType {
    Background,
    Widget,
    Effect,
    KeySet,
    Controller,
    Layer,
}

impl PackageType {
    pub fn as_str(self) -> &'static str {
        match self {
            PackageType::Background => "background",
            PackageType::Widget => "widget",
            PackageType::Effect => "effect",
            PackageType::KeySet => "key_set",
            PackageType::Controller => "controller",
            PackageType::Layer => "layer",
        }
    }

    const ALL: [Self; 6] = [Self::Background, Self::Widget, Self::Effect, Self::KeySet, Self::Controller, Self::Layer];

    fn parse(text: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|t| t.as_str() == text)
    }
}

impl fmt::Display for PackageType {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "content", rename_all = "snake_case")]
pub enum Content<C> {
    Video {
        file: String,
        #[serde(flatten)]
        format: VideoFormat,
    },
    /// Drawn on the keyboard's GPU by glassdeck-gpu. A `.deck` has its Slang, and a `.board` what that compiles to.
    Canvas(C),
    /// One still picture, a PNG at the panel's size, shown by glassdeck-gpu
    Image { file: String },
}

/// `{tld}.{entity}.{name}` in lowercase, such as `local.user.clock`: what a package calls itself.
/// Unique within its type; Glassdeck keys packages by `QualifiedId`.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct PackageId(String);

impl PackageId {
    pub fn parse(text: &str) -> Result<Self> {
        let part_ok = |part: &str| !part.is_empty() && part.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-');
        let parts: Vec<&str> = text.split('.').collect();
        ensure!(parts.len() == 3 && parts.iter().all(|p| part_ok(p)), "id {text:?} is not {{tld}}.{{entity}}.{{name}} in lowercase, like local.user.clock");
        Ok(Self(text.to_owned()))
    }

    /// An id under `prefix` (`{tld}.{entity}`) made from any name: lowercase, with runs of anything else as one `-`.
    pub fn from_name(prefix: &str, name: &str) -> Result<Self> {
        let mut slug = String::new();
        for c in name.chars() {
            match c.to_ascii_lowercase() {
                c @ ('a'..='z' | '0'..='9') => slug.push(c),
                _ if !slug.is_empty() && !slug.ends_with('-') => slug.push('-'),
                _ => {}
            }
        }
        Self::parse(&format!("{prefix}.{}", slug.trim_end_matches('-')))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl TryFrom<String> for PackageId {
    type Error = anyhow::Error;
    fn try_from(text: String) -> Result<Self> {
        Self::parse(&text)
    }
}

impl From<PackageId> for String {
    fn from(id: PackageId) -> Self {
        id.0
    }
}

impl fmt::Display for PackageId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// `{type}.{tld}.{entity}.{name}`, such as `widget.local.user.clock`: what Glassdeck keys a package by,
/// in packages folders, the library, themes and on the Link.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct QualifiedId(String);

impl QualifiedId {
    pub fn new(package_type: PackageType, id: &PackageId) -> Self {
        Self(format!("{package_type}.{id}"))
    }

    pub fn parse(text: &str) -> Result<Self> {
        let (package_type, id) = text.split_once('.').unwrap_or((text, ""));
        let package_type = PackageType::parse(package_type).with_context(|| {
            let types = PackageType::ALL.map(PackageType::as_str).join(", ");
            format!("{text:?} must start with a package type ({types}), for example widget.local.user.clock")
        })?;
        Ok(Self::new(package_type, &PackageId::parse(id)?))
    }

    pub fn package_type(&self) -> PackageType {
        PackageType::parse(self.parts().0).expect("checked when made")
    }

    pub fn id(&self) -> PackageId {
        PackageId(self.parts().1.to_owned())
    }

    fn parts(&self) -> (&str, &str) {
        self.0.split_once('.').expect("checked when made")
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl TryFrom<String> for QualifiedId {
    type Error = anyhow::Error;
    fn try_from(text: String) -> Result<Self> {
        Self::parse(&text)
    }
}

impl From<QualifiedId> for String {
    fn from(id: QualifiedId) -> Self {
        id.0
    }
}

impl fmt::Display for QualifiedId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// `major.minor.patch`
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct Version(String);

impl Version {
    pub fn parse(text: &str) -> Result<Self> {
        let parts: Vec<&str> = text.split('.').collect();
        let ok = parts.len() == 3 && parts.iter().all(|p| !p.is_empty() && p.bytes().all(|b| b.is_ascii_digit()));
        ensure!(ok, "version {text:?} is not major.minor.patch, like 1.0.0");
        Ok(Self(text.to_owned()))
    }
}

impl TryFrom<String> for Version {
    type Error = anyhow::Error;
    fn try_from(text: String) -> Result<Self> {
        Self::parse(&text)
    }
}

impl From<Version> for String {
    fn from(version: Version) -> Self {
        version.0
    }
}

impl fmt::Display for Version {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Size {
    pub w: u32,
    pub h: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Resize {
    Fixed,
    Between { min: Size, max: Size },
}

impl Resize {
    pub fn allows(self, default: Size, size: Size) -> bool {
        match self {
            Resize::Fixed => size == default,
            Resize::Between { min, max } => (min.w..=max.w).contains(&size.w) && (min.h..=max.h).contains(&size.h),
        }
    }
}

/// Where a key effect may draw each press.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EffectArea {
    /// The key and two keys of room on every side
    #[default]
    Key,
    /// Anywhere: for effects that use other keys, such as waves across the board
    Board,
}

/// What draws a key effect's presses.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EffectProgram {
    /// `keyboard.luau`'s `script.on_draw_press`, with `ui`
    #[default]
    Script,
    /// `effect.slang`'s `[Effect]` function, on the GPU
    Shader,
}

/// The longest a press may keep drawing after its key comes up
const MAX_LINGER_SECONDS: f32 = 10.0;
const DEFAULT_LINGER_SECONDS: f32 = 0.3;

/// A key effect's details: what draws it, where it draws each press, and how long a press lasts after
/// its key comes up.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(try_from = "RawEffectDetails", into = "RawEffectDetails")]
pub struct EffectDetails {
    pub program: EffectProgram,
    pub area: EffectArea,
    /// Seconds, from 0 to `MAX_LINGER_SECONDS`
    pub linger: f32,
}

impl EffectDetails {
    /// Refuses a linger out of range.
    pub fn new(program: EffectProgram, area: EffectArea, linger: f32) -> std::result::Result<Self, String> {
        Self::try_from(RawEffectDetails { program, area, linger })
    }

    /// A new effect of this kind, drawing around the key with the default linger.
    pub fn starting(program: EffectProgram) -> Self {
        Self { program, area: EffectArea::Key, linger: DEFAULT_LINGER_SECONDS }
    }
}

#[derive(Clone, Copy, Serialize, Deserialize)]
struct RawEffectDetails {
    #[serde(default)]
    program: EffectProgram,
    #[serde(default)]
    area: EffectArea,
    #[serde(default = "default_linger")]
    linger: f32,
}

fn default_linger() -> f32 {
    DEFAULT_LINGER_SECONDS
}

impl TryFrom<RawEffectDetails> for EffectDetails {
    type Error = String;
    fn try_from(raw: RawEffectDetails) -> std::result::Result<Self, String> {
        if !(0.0..=MAX_LINGER_SECONDS).contains(&raw.linger) {
            return Err(format!("an effect's linger is seconds from 0 to {MAX_LINGER_SECONDS}, not {}", raw.linger));
        }
        Ok(Self { program: raw.program, area: raw.area, linger: raw.linger })
    }
}

impl From<EffectDetails> for RawEffectDetails {
    fn from(details: EffectDetails) -> Self {
        Self { program: details.program, area: details.area, linger: details.linger }
    }
}

/// A widget's default size and how far it may be resized.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "RawWidgetSize", into = "RawWidgetSize")]
pub struct WidgetSize {
    pub size: Size,
    pub resize: Resize,
}

#[derive(Clone, Copy, Serialize, Deserialize)]
struct RawWidgetSize {
    size: Size,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    min: Option<Size>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    max: Option<Size>,
}

impl TryFrom<RawWidgetSize> for WidgetSize {
    type Error = anyhow::Error;
    fn try_from(raw: RawWidgetSize) -> Result<Self> {
        ensure!(raw.size.w > 0 && raw.size.h > 0, "size must not be zero");
        let resize = match (raw.min, raw.max) {
            (None, None) => Resize::Fixed,
            (Some(min), Some(max)) => {
                ensure!(min.w > 0 && min.h > 0, "min must not be zero");
                Resize::Between { min, max }
            }
            _ => bail!("give both min and max, or neither for a fixed size"),
        };
        ensure!(resize.allows(raw.size, raw.size), "size {}x{} is outside min and max", raw.size.w, raw.size.h);
        Ok(Self { size: raw.size, resize })
    }
}

impl From<WidgetSize> for RawWidgetSize {
    fn from(widget: WidgetSize) -> Self {
        let (min, max) = match widget.resize {
            Resize::Fixed => (None, None),
            Resize::Between { min, max } => (Some(min), Some(max)),
        };
        Self { size: widget.size, min, max }
    }
}

impl<C> Manifest<C> {
    pub fn widget(&self) -> Option<&WidgetSize> {
        match &self.kind {
            Kind::Widget(size) => Some(size),
            Kind::Background(_) | Kind::Effect(_) | Kind::KeySet(_) | Kind::Controller(_) | Kind::Layer(_) => None,
        }
    }

    pub fn effect(&self) -> Option<&EffectDetails> {
        match &self.kind {
            Kind::Effect(details) => Some(details),
            Kind::Background(_) | Kind::Widget(_) | Kind::KeySet(_) | Kind::Controller(_) | Kind::Layer(_) => None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct VideoFormat {
    #[serde(with = "codec_name")]
    pub codec: Codec,
    pub width: u16,
    pub height: u16,
    pub frame_rate: FrameRate,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct FrameRate {
    pub numerator: u32,
    pub denominator: u32,
}

impl FrameRate {
    pub fn per_second(self) -> f64 {
        self.numerator as f64 / self.denominator.max(1) as f64
    }
}

/// Why a video cannot go into a background as it is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SpecMismatch {
    Codec,
    Size { width: u16, height: u16 },
}

impl fmt::Display for SpecMismatch {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Codec => write!(f, "the codec is not H.264 or HEVC"),
            Self::Size { width, height } => write!(f, "{width}x{height} is not the panel's {}x{}", PANEL.0, PANEL.1),
        }
    }
}

/// A probed video's codec, before we know whether the keyboard can decode it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ProbedCodec {
    Known(Codec),
    Other,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ProbedVideo {
    pub codec: ProbedCodec,
    pub width: u16,
    pub height: u16,
    pub frame_rate: FrameRate,
}

/// The background video spec: H.264 or HEVC at the panel's size.
pub fn check(video: ProbedVideo) -> Result<VideoFormat, SpecMismatch> {
    let ProbedCodec::Known(codec) = video.codec else {
        return Err(SpecMismatch::Codec);
    };
    if (video.width, video.height) != PANEL {
        return Err(SpecMismatch::Size { width: video.width, height: video.height });
    }
    Ok(VideoFormat { codec, width: video.width, height: video.height, frame_rate: video.frame_rate })
}

mod codec_name {
    use glassdeck_proto::Codec;
    use serde::{Deserialize, Deserializer, Serializer, de::Error};

    pub fn serialize<S: Serializer>(codec: &Codec, s: S) -> Result<S::Ok, S::Error> {
        s.serialize_str(match codec {
            Codec::H264 => "h264",
            Codec::Hevc => "hevc",
        })
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<Codec, D::Error> {
        match String::deserialize(d)?.as_str() {
            "h264" => Ok(Codec::H264),
            "hevc" => Ok(Codec::Hevc),
            other => Err(D::Error::custom(format!("unknown codec {other:?}"))),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Board, BoardFormat, Deck, DeckFormat, SourceCanvas};

    const SIXTY: FrameRate = FrameRate { numerator: 60, denominator: 1 };

    fn probed(codec: ProbedCodec, width: u16, height: u16) -> ProbedVideo {
        ProbedVideo { codec, width, height, frame_rate: SIXTY }
    }

    #[test]
    fn panel_sized_h264_and_hevc_meet_the_spec() {
        for codec in [Codec::H264, Codec::Hevc] {
            assert_eq!(check(probed(ProbedCodec::Known(codec), 1920, 1080)).unwrap().codec, codec);
        }
    }

    #[test]
    fn other_sizes_and_codecs_need_re_encoding() {
        assert_eq!(check(probed(ProbedCodec::Known(Codec::Hevc), 3840, 2160)), Err(SpecMismatch::Size { width: 3840, height: 2160 }));
        assert_eq!(check(probed(ProbedCodec::Other, 1920, 1080)), Err(SpecMismatch::Codec));
    }

    #[test]
    fn details_follow_the_type_and_keep_their_format() {
        let video = json!({ "format": 1, "content": "video", "file": "video.mp4", "codec": "hevc", "width": 1920, "height": 1080,
            "frame_rate": { "numerator": 24, "denominator": 1 } });
        let kind = read_details::<DeckFormat>(PackageType::Background, &video).unwrap();
        let Kind::Background(Content::Video { file, format }) = &kind else { panic!("not video") };
        assert_eq!((file.as_str(), format.codec, format.frame_rate.numerator), ("video.mp4", Codec::Hevc, 24));
        assert_eq!(write_details::<DeckFormat>(&kind).unwrap(), video);
        assert!(read_details::<DeckFormat>(PackageType::Widget, &video).is_err());
    }

    #[test]
    fn each_kinds_details_say_what_is_wrong_with_their_format() {
        let kinds = [
            (PackageType::Widget, json!({ "size": { "w": 8, "h": 8 } }), 1),
            (PackageType::Background, json!({ "content": "canvas" }), 1),
            (PackageType::Background, json!({ "content": "image", "file": "image.png" }), 2),
        ];
        for (kind, details, ours) in kinds {
            let read = |format: Value| {
                let mut details = details.clone();
                details["format"] = format;
                read_details::<DeckFormat>(kind, &details).map_err(|e| format!("{e:#}"))
            };
            let written = write_details::<DeckFormat>(&read(json!(ours)).unwrap()).unwrap();
            assert_eq!((&written["format"], &written["content"]), (&json!(ours), &details["content"]));
            assert!(read(json!(ours + 1)).unwrap_err().contains(&format!("details format {} is from another version of Glassdeck", ours + 1)));
            assert!(read(json!(ours - 1)).unwrap_err().contains(&format!("details format {} is too old", ours - 1)));
            for bad in [json!("1"), json!(null), json!(1.5), json!(-1)] {
                assert!(read(bad).unwrap_err().contains("a format number is missing from the details"));
            }
        }
        let error = format!("{:#}", read_details::<DeckFormat>(PackageType::Background, &json!({ "format": 1, "content": "song" })).unwrap_err());
        assert!(error.contains("canvas, video or image"), "{error}");
    }

    #[test]
    fn details_can_have_new_optional_fields() {
        let widget = json!({ "format": 1, "size": { "w": 8, "h": 8, "new": 1 }, "new": { "a": 1 } });
        assert!(read_details::<DeckFormat>(PackageType::Widget, &widget).is_ok());
        let canvas = json!({ "format": 1, "content": "canvas", "new": true });
        assert_eq!(read_details::<DeckFormat>(PackageType::Background, &canvas).unwrap(), Kind::Background(Content::Canvas(SourceCanvas {})));
        let compiled = json!({ "format": 1, "content": "canvas", "scale": 1.0, "frame_rate": 60, "inputs": [], "new": true });
        assert!(read_details::<BoardFormat>(PackageType::Background, &compiled).is_ok());
    }

    #[test]
    fn widget_sizes_are_checked_when_read() {
        let widget = |details: &str| {
            let mut details: Value = serde_json::from_str(details).unwrap();
            details["format"] = json!(1);
            read_details::<DeckFormat>(PackageType::Widget, &details)
        };
        let read = widget(r#"{"size":{"w":240,"h":120},"min":{"w":160,"h":80},"max":{"w":480,"h":240}}"#).unwrap();
        let Kind::Widget(size) = read else { panic!("not a widget") };
        assert_eq!(size.resize, Resize::Between { min: Size { w: 160, h: 80 }, max: Size { w: 480, h: 240 } });
        assert!(widget(r#"{"size":{"w":8,"h":8},"min":{"w":8,"h":8}}"#).is_err());
        assert!(widget(r#"{"size":{"w":8,"h":8},"min":{"w":0,"h":8},"max":{"w":8,"h":8}}"#).is_err());
        assert!(widget(r#"{"size":{"w":8,"h":8},"min":{"w":8,"h":0},"max":{"w":8,"h":8}}"#).is_err());
        assert!(widget(r#"{"size":{"w":800,"h":8},"min":{"w":8,"h":8},"max":{"w":16,"h":16}}"#).is_err());
        assert!(widget(r#"{"size":{"w":0,"h":8}}"#).is_err());
    }

    #[test]
    fn ids_and_versions_are_checked_when_read() {
        assert!(PackageId::parse("local.user.clock").is_ok());
        assert!(PackageId::parse("com.wallpaperengine.1184945377").is_ok());
        for bad in ["clock", "me.clock", "a.b.c.d", "Local.Me.Clock", "a..b", "a.b/c.d", "a b.c.d"] {
            assert!(PackageId::parse(bad).is_err(), "{bad}");
        }
        assert_eq!(PackageId::from_name("local.converted", "Late Night (2) v2!").unwrap().as_str(), "local.converted.late-night-2-v2");
        assert!(PackageId::from_name("local.converted", "!!!").is_err());
        assert!(Version::parse("1.0.0").is_ok());
        assert!(Version::parse("1.0").is_err());
    }

    #[test]
    fn a_qualified_id_is_the_type_then_the_id() {
        let id = QualifiedId::parse("widget.local.user.clock").unwrap();
        assert_eq!(id.package_type(), PackageType::Widget);
        assert_eq!(id.id().as_str(), "local.user.clock");
        assert_eq!(Deck::file_name(&id), "widget.local.user.clock.deck");
        assert_eq!(Board::file_name(&id), "widget.local.user.clock.board");
        let gradient = PackageId::parse("local.user.gradient").unwrap();
        assert_eq!(QualifiedId::new(PackageType::Background, &gradient).as_str(), "background.local.user.gradient");
        for bad in ["local.user.clock", "canvas.local.user.clock", "widget.me.clock", "widget"] {
            assert!(QualifiedId::parse(bad).is_err(), "{bad}");
        }
    }
}
