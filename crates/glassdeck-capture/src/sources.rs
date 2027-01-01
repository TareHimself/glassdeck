//! What to play, as data: the CLI sends a `SourceRequest` to glassdeckd, whose source worker builds it.

use std::fmt;
use std::path::PathBuf;
use std::time::Duration;

use anyhow::{Result, bail};
use glassdeck_convert::SpecVideo;
use glassdeck_package::{Deck, PackageError};
use glassdeck_proto::Codec;
use serde::{Deserialize, Serialize};

use crate::background_source;
use crate::desktop::{DesktopSource, EncoderKind};
use crate::monitors::{self, MonitorInfo, MonitorQuery};
use crate::pipeline::{EncoderSettings, Source, VideoFormat};
use crate::play::{FileSource, Media};
use crate::wallpaper;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SourceRequest {
    pub play: Play,
    /// Stop a monitor after this long; it otherwise runs until stopped.
    pub seconds: Option<u64>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum Play {
    /// Mirror a monitor, live
    Monitor {
        monitor: MonitorQuery,
        encoder: EncoderKind,
        #[serde(with = "codec_name")]
        codec: Codec,
        mbps: u32,
        fps: u32,
        keyframe_every: u32,
        vbv_frames: Option<u32>,
        /// Scaled down to this width (GPU encoder only), keeping the monitor's shape
        #[serde(default)]
        max_width: Option<u32>,
    },
    /// An H.264 or HEVC file, sent without re-encoding
    File { path: PathBuf, looping: bool },
    /// A video background .deck, sent as it is
    Background { path: PathBuf, looping: bool },
    /// A Wallpaper Engine video item from this PC's workshop folder, re-encoded at `mbps` if it has to be
    Wallpaper { item: String, rebuild: bool, mbps: u32 },
}

impl fmt::Display for Play {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Play::Monitor { monitor, .. } => write!(f, "monitor {monitor}"),
            Play::File { path, .. } => write!(f, "file {}", path.display()),
            Play::Background { path, .. } => write!(f, "background {}", path.display()),
            Play::Wallpaper { item, .. } => write!(f, "wallpaper {item}"),
        }
    }
}

/// What the program that plays a source can log about it.
#[derive(Debug)]
pub enum SourceNote {
    Monitor(MonitorInfo),
    Background { title: String, id: String },
    Wallpaper { title: String, id: String, kind: glassdeck_wallpaper_engine::Kind },
    /// The wallpaper's .deck was there but didn't open
    BuildingAgain { path: PathBuf, why: PackageError },
    /// The wallpaper's video, now in a .deck
    Converted(SpecVideo),
    Playing { media: String, format: VideoFormat },
}

impl fmt::Display for SourceNote {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Monitor(info) => write!(f, "Streaming {info}"),
            Self::Background { title, id } => write!(f, "{title} ({id})"),
            Self::Wallpaper { title, id, kind } => write!(f, "{title} ({id}, {kind})"),
            Self::BuildingAgain { path, why } => write!(f, "building {} again: {why}", path.display()),
            Self::Converted(video) => write!(f, "Video: {video}"),
            Self::Playing { media, format } => write!(f, "Playing {media} ({:?} {}x{}) without encoding it again", format.codec, format.width, format.height),
        }
    }
}

/// `notes` gets what there is to log, even if this fails.
pub fn build(request: SourceRequest, notes: &mut Vec<SourceNote>) -> Result<Source> {
    let duration = request.seconds.map(Duration::from_secs);
    if duration.is_some() && !matches!(request.play, Play::Monitor { .. }) {
        bail!("--seconds only applies to monitors, not to {}", request.play);
    }
    Ok(match request.play {
        Play::Monitor { monitor, encoder, codec, mbps, fps, keyframe_every, vbv_frames, max_width } => {
            let found = monitors::find(&monitor)?;
            notes.push(SourceNote::Monitor(found.info.clone()));
            if max_width.is_some() && encoder != EncoderKind::Gpu {
                bail!("scaling a monitor down needs the GPU encoder");
            }
            let (width, height) = scaled_to(found.info.width, found.info.height, max_width);
            let settings = EncoderSettings {
                width,
                height,
                codec,
                fps,
                bitrate: mbps * 1_000_000,
                keyframe_every,
                vbv_frames,
            };
            Source::Frames(Box::new(DesktopSource::new(found, encoder, settings, duration)?))
        }
        Play::File { path, looping } => {
            let file = FileSource::open(Media::File(path), looping)?;
            notes.push(file.note());
            Source::Encoded(Box::new(file))
        }
        Play::Background { path, looping } => background_source::open(Deck::open(&path)?, looping, notes)?,
        Play::Wallpaper { item, rebuild, mbps } => wallpaper::source(&item, rebuild, mbps, notes)?,
    })
}

/// A codec as a `SourceRequest` names it.
mod codec_name {
    use glassdeck_proto::Codec;
    use serde::de::Error;
    use serde::{Deserialize, Deserializer, Serializer};

    const NAMES: [(Codec, &str); 2] = [(Codec::Hevc, "hevc"), (Codec::H264, "h264")];

    pub fn serialize<S: Serializer>(codec: &Codec, serializer: S) -> Result<S::Ok, S::Error> {
        let (_, name) = NAMES.iter().find(|(known, _)| known == codec).expect("every codec has a name");
        serializer.serialize_str(name)
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Codec, D::Error> {
        let name = String::deserialize(deserializer)?;
        let found = NAMES.iter().find(|(_, known)| *known == name);
        found.map(|(codec, _)| *codec).ok_or_else(|| D::Error::unknown_variant(&name, &["hevc", "h264"]))
    }
}

/// The size a `width` x `height` picture encodes at within `max_width`: same shape, even sides.
fn scaled_to(width: u32, height: u32, max_width: Option<u32>) -> (u32, u32) {
    match max_width {
        Some(max) if width > max => (max & !1, ((height as u64 * max as u64 / width as u64) as u32).max(2) & !1),
        _ => (width, height),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scaling_keeps_the_shape_with_even_sides() {
        assert_eq!(scaled_to(2560, 1440, Some(960)), (960, 540));
        assert_eq!(scaled_to(1920, 1200, Some(961)), (960, 600));
        assert_eq!(scaled_to(800, 600, Some(960)), (800, 600));
        assert_eq!(scaled_to(2560, 1440, None), (2560, 1440));
    }

    #[test]
    fn requests_read_as_tagged_json() {
        let json = r#"{ "play": { "kind": "file", "path": "C:/v.mp4", "looping": true }, "seconds": null }"#;
        let request: SourceRequest = serde_json::from_str(json).unwrap();
        assert_eq!(request.play, Play::File { path: "C:/v.mp4".into(), looping: true });
    }

    #[test]
    fn a_monitor_request_names_its_monitor_and_codec_as_text() {
        let json = r#"{"play":{"kind":"monitor","monitor":"2","encoder":"gpu","codec":"hevc","mbps":15,"fps":60,"keyframe_every":120,"vbv_frames":null,"max_width":null},"seconds":null}"#;
        let request: SourceRequest = serde_json::from_str(json).unwrap();
        let Play::Monitor { monitor, codec, .. } = &request.play else { panic!("{:?}", request.play) };
        assert_eq!((monitor, *codec), (&MonitorQuery::Index(2), Codec::Hevc));
        assert_eq!(serde_json::to_string(&request).unwrap(), json);
        let named = json.replace(r#""monitor":"2""#, r#""monitor":"DELL U2720Q""#).replace("hevc", "h264");
        let request: SourceRequest = serde_json::from_str(&named).unwrap();
        assert!(matches!(request.play, Play::Monitor { monitor: MonitorQuery::Name(_), codec: Codec::H264, .. }));
        assert!(serde_json::from_str::<SourceRequest>(&json.replace("hevc", "av1")).is_err());
    }
}
