//! What to play, as data: the CLI sends a `SourceRequest` to glassdeckd, whose source worker builds it.

use std::fmt;
use std::path::PathBuf;
use std::time::Duration;

use anyhow::{Result, bail};
use glassdeck_package::Deck;
use serde::{Deserialize, Serialize};

use crate::background_source;
use crate::desktop::{DesktopSource, EncoderKind};
use crate::monitors::{self, MonitorQuery};
use crate::pipeline::{EncoderSettings, Source, VideoCodec};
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
        monitor: String,
        encoder: EncoderKind,
        codec: VideoCodec,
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

pub fn build(request: SourceRequest) -> Result<Source> {
    let duration = request.seconds.map(Duration::from_secs);
    if duration.is_some() && !matches!(request.play, Play::Monitor { .. }) {
        bail!("--seconds only applies to monitors, not to {}", request.play);
    }
    Ok(match request.play {
        Play::Monitor { monitor, encoder, codec, mbps, fps, keyframe_every, vbv_frames, max_width } => {
            let query: MonitorQuery = monitor.parse().expect("any text is a monitor query");
            let found = monitors::find(&query)?;
            println!("Streaming {}", found.info);
            if max_width.is_some() && encoder != EncoderKind::Gpu {
                bail!("scaling a monitor down needs the GPU encoder");
            }
            let (width, height) = scaled_to(found.info.width, found.info.height, max_width);
            let settings = EncoderSettings {
                width,
                height,
                codec: codec.into(),
                fps,
                bitrate: mbps * 1_000_000,
                keyframe_every,
                vbv_frames,
            };
            Source::Frames(Box::new(DesktopSource::new(found, encoder, settings, duration)?))
        }
        Play::File { path, looping } => Source::Encoded(Box::new(FileSource::open(Media::File(path), looping)?)),
        Play::Background { path, looping } => background_source::open(Deck::open(&path)?, looping)?,
        Play::Wallpaper { item, rebuild, mbps } => wallpaper::source(&item, rebuild, mbps)?,
    })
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
}
