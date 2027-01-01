//! The streams a theme can show while the host is on: the built-in ones, one per monitor, and the
//! ones other programs attach (see `attached`).

use std::fmt;
use std::path::PathBuf;

use anyhow::{Result, ensure};
use glassdeck_capture::EncoderKind;
use glassdeck_capture::monitors::{MonitorInfo, MonitorQuery};
use glassdeck_capture::sources::{Play, SourceRequest};
use glassdeck_proto::Codec;

pub const MONITOR_PREFIX: &str = "monitor-";
const MAX_NAME_BYTES: usize = 64;
/// HEVC: fewer bits for the same picture, and the RK3566 decodes it faster
const STREAM_CODEC: Codec = Codec::Hevc;
const PREVIEW_WIDTH: u32 = 960;
const PREVIEW_FPS: u32 = 30;
const PREVIEW_MBPS: u32 = 3;

/// A stream's name: `a-z 0-9 . -`, up to 64 bytes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StreamName(String);

impl StreamName {
    pub fn parse(name: &str) -> Result<Self> {
        let plain = !name.is_empty() && name.len() <= MAX_NAME_BYTES && name.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b"-.".contains(&b));
        ensure!(plain, "{name:?} isn't a valid stream name. Use up to {MAX_NAME_BYTES} lowercase letters, digits, '-' and '.'");
        Ok(Self(name.to_owned()))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// Names programs can't attach as.
    pub fn is_reserved(&self) -> bool {
        self.0 == glassdeck_api::NO_STREAM || self.0.starts_with(MONITOR_PREFIX)
    }
}

/// A stream that's there now.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Stream {
    Monitor(MonitorStream),
    Attached { name: StreamName, codec: glassdeck_proto::Codec },
}

impl Stream {
    pub fn name(&self) -> &StreamName {
        match self {
            Self::Monitor(monitor) => &monitor.name,
            Self::Attached { name, .. } => name,
        }
    }

    pub fn from(&self) -> &'static str {
        match self {
            Self::Monitor(_) => "built in",
            Self::Attached { .. } => "attached",
        }
    }

    pub fn codec(&self) -> glassdeck_proto::Codec {
        match self {
            Self::Monitor(monitor) => monitor.codec(),
            Self::Attached { codec, .. } => *codec,
        }
    }

    /// What the runner plays to show it on the keyboard.
    pub fn playing(&self) -> Playing {
        match self {
            Self::Monitor(monitor) => Playing::Source(monitor.request()),
            Self::Attached { name, .. } => Playing::Attached(name.clone()),
        }
    }
}

/// What the runner plays: a source in a worker it starts, a stream a program attached, or the canvas
/// the host draws as the keyboard's background.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Playing {
    Source(SourceRequest),
    Attached(StreamName),
    Canvas(HostCanvas),
}

impl fmt::Display for Playing {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Source(request) => write!(f, "{}", request.play),
            Self::Attached(name) => write!(f, "attached stream {name}"),
            Self::Canvas(canvas) => write!(f, "canvas {}", canvas.board.display()),
        }
    }
}

/// A canvas the host draws as the keyboard's background: its board, and which copy of it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HostCanvas {
    pub board: PathBuf,
    pub digest: u64,
}

/// Every stream there now: monitors first, then attached streams.
pub fn all(monitors: Vec<MonitorStream>, attached: Vec<(StreamName, glassdeck_proto::Codec)>) -> Vec<Stream> {
    monitors.into_iter().map(Stream::Monitor).chain(attached.into_iter().map(|(name, codec)| Stream::Attached { name, codec })).collect()
}

impl fmt::Display for StreamName {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// A built-in stream: mirroring one monitor.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MonitorStream {
    pub name: StreamName,
    pub monitor: MonitorInfo,
}

impl MonitorStream {
    pub fn request(&self) -> SourceRequest {
        let play = Play::Monitor {
            monitor: MonitorQuery::Index(self.monitor.index),
            encoder: EncoderKind::Gpu,
            codec: STREAM_CODEC,
            mbps: 15,
            fps: 60,
            keyframe_every: 120,
            vbv_frames: None,
            max_width: Some(panel_width(&self.monitor)),
        };
        SourceRequest { play, seconds: None }
    }

    pub fn codec(&self) -> Codec {
        STREAM_CODEC
    }

    /// A small H.264 encoding of the monitor, for a viewer that can't decode the stream's own codec.
    pub fn preview_request(&self) -> SourceRequest {
        let play = Play::Monitor {
            monitor: MonitorQuery::Index(self.monitor.index),
            encoder: EncoderKind::Gpu,
            codec: Codec::H264,
            mbps: PREVIEW_MBPS,
            fps: PREVIEW_FPS,
            keyframe_every: PREVIEW_FPS * 2,
            vbv_frames: None,
            max_width: Some(PREVIEW_WIDTH),
        };
        SourceRequest { play, seconds: None }
    }
}

/// The widest a monitor's picture can be and still fit on the panel, so the keyboard decodes no more than
/// it shows. The GPU scales it down; a smaller monitor stays as it is.
fn panel_width(monitor: &MonitorInfo) -> u32 {
    let (width, height) = glassdeck_package::PANEL;
    let fits_height = u64::from(monitor.width) * u64::from(height) / u64::from(monitor.height.max(1));
    fits_height.min(u64::from(width)) as u32
}

/// `monitor-<name>` from each monitor's EDID name, lowercase, other characters as '-'. Two monitors
/// with the same name get their index added.
pub fn monitor_streams(monitors: &[MonitorInfo]) -> Vec<MonitorStream> {
    let base = |m: &MonitorInfo| {
        let slug: String = m.name.to_ascii_lowercase().chars().map(|c| if c.is_ascii_alphanumeric() { c } else { '-' }).collect();
        let slug = slug.split('-').filter(|part| !part.is_empty()).collect::<Vec<_>>().join("-");
        let slug = if slug.is_empty() { m.index.to_string() } else { slug };
        format!("{MONITOR_PREFIX}{slug}")
    };
    monitors
        .iter()
        .map(|m| {
            let shared = monitors.iter().filter(|other| base(other) == base(m)).count() > 1;
            let mut name = if shared { format!("{}-{}", base(m), m.index) } else { base(m) };
            name.truncate(MAX_NAME_BYTES);
            MonitorStream { name: StreamName(name), monitor: m.clone() }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn monitor(index: usize, name: &str) -> MonitorInfo {
        MonitorInfo { index, name: name.into(), width: 1920, height: 1080, refresh_hz: 60 }
    }

    #[test]
    fn monitors_come_first_and_attached_streams_play_by_name() {
        let name = StreamName::parse("wallpaper-engine").unwrap();
        let streams = all(monitor_streams(&[monitor(1, "Q27G4ZD")]), vec![(name.clone(), glassdeck_proto::Codec::H264)]);
        let names: Vec<&str> = streams.iter().map(|s| s.name().as_str()).collect();
        assert_eq!(names, ["monitor-q27g4zd", "wallpaper-engine"]);
        assert_eq!(streams[1].playing(), Playing::Attached(name));
        assert_eq!((streams[0].from(), streams[1].from()), ("built in", "attached"));
        assert!(matches!(streams[0].playing(), Playing::Source(_)));
        assert!(streams[0].name().is_reserved() && !streams[1].name().is_reserved());
    }

    #[test]
    fn a_monitor_is_scaled_to_fit_the_panel() {
        let sized = |width, height| MonitorInfo { width, height, ..monitor(1, "M") };
        for ((width, height), widest) in [
            ((2560, 1440), 1920),
            ((1920, 1080), 1920),
            ((3840, 2160), 1920),
            ((2560, 1600), 1728),
            ((3440, 1440), 1920),
            ((1440, 2560), 607),
            ((1280, 720), 1920),
        ] {
            assert_eq!(panel_width(&sized(width, height)), widest, "{width}x{height}");
            let fitted_height = u64::from(height) * u64::from(widest.min(width)) / u64::from(width);
            assert!(fitted_height <= 1080, "{width}x{height} would be {fitted_height} high");
        }
        let request = MonitorStream { name: StreamName("monitor-m".into()), monitor: sized(2560, 1440) }.request();
        assert!(matches!(request.play, Play::Monitor { max_width: Some(1920), .. }));
    }

    #[test]
    fn stream_names_are_plain() {
        assert!(StreamName::parse("monitor-q27g4zd").is_ok());
        for bad in ["", "Big", "a/b", "a b"] {
            assert!(StreamName::parse(bad).is_err(), "{bad:?}");
        }
    }

    #[test]
    fn monitor_names_are_readable_and_unique() {
        let names: Vec<String> = monitor_streams(&[monitor(1, "Q27G4ZD"), monitor(2, "BenQ EX270QM"), monitor(28, "VDD by MTT"), monitor(3, "Dell"), monitor(4, "Dell"), monitor(5, "")])
            .into_iter()
            .map(|s| s.name.0)
            .collect();
        assert_eq!(names, ["monitor-q27g4zd", "monitor-benq-ex270qm", "monitor-vdd-by-mtt", "monitor-dell-3", "monitor-dell-4", "monitor-5"]);
    }
}
