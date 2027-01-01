//! Reading and converting videos, with Media Foundation on Windows. Other platforms fail every call for now.

use std::path::Path;
use std::time::Duration;

use anyhow::Result;
use glassdeck_package::ProbedVideo;

#[cfg(windows)]
mod media_foundation;
#[cfg(windows)]
use media_foundation as platform;
#[cfg(not(windows))]
mod unsupported;
#[cfg(not(windows))]
use unsupported as platform;

#[cfg(all(test, windows))]
pub(crate) use platform::picture_samples;

#[derive(Clone, Copy, Debug)]
pub struct EncodeSettings {
    pub bitrate: u32,
}

/// What encoding a video took.
#[derive(Clone, Copy, Debug)]
pub struct Encoded {
    pub frames: u64,
    pub took: Duration,
}

/// Which part of a video to keep: where the panel-shaped crop sits along the side that overflows, from
/// 0 (left or top) to 1, and the seconds the loop starts and ends at.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Cut {
    pub crop: f32,
    pub start: f64,
    pub end: Option<f64>,
}

impl Cut {
    /// The whole video, cropped from the middle.
    pub const WHOLE: Self = Self { crop: 0.5, start: 0.0, end: None };

    /// Keeps every frame of a video `length` seconds long.
    pub fn keeps_all_of(self, length: Option<f64>) -> bool {
        self.start <= 0.0 && self.end.is_none_or(|end| length.is_some_and(|length| end >= length))
    }
}

/// A part of a picture, in pixels. The right and bottom edges are outside it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Region {
    pub left: u32,
    pub top: u32,
    pub right: u32,
    pub bottom: u32,
}

/// The part of a `src`-sized picture that fills `dst` without stretching: centred, the overflow cut off.
pub fn cover(src: (u32, u32), dst: (u32, u32), position: f32) -> Region {
    let (sw, sh) = (src.0 as u64, src.1 as u64);
    let (dw, dh) = (dst.0 as u64, dst.1 as u64);
    let even = |v: u64| (v & !1) as u32;
    let along = |overflow: u64| (overflow as f64 * position.clamp(0.0, 1.0) as f64) as u64;
    if sw * dh > dw * sh {
        let w = sh * dw / dh;
        let left = along(sw - w);
        Region { left: even(left), top: 0, right: even(left) + even(w), bottom: sh as u32 }
    } else {
        let h = sw * dh / dw;
        let top = along(sh - h);
        Region { left: 0, top: even(top), right: sw as u32, bottom: even(top) + even(h) }
    }
}

pub fn probe(path: &Path) -> Result<ProbedVideo> {
    platform::probe(path)
}

/// How long the video runs, in seconds, when the file says.
pub fn duration(path: &Path) -> Result<Option<f64>> {
    platform::duration(path)
}

/// The frame showing at `seconds`, as top-down RGB with its size.
pub fn frame_at(path: &Path, seconds: f64) -> Result<(u32, u32, Vec<u8>)> {
    platform::frame_at(path, seconds)
}

/// Decodes `src`, keeps `cut` of it, crops and scales that to fill the panel, and encodes HEVC into the
/// MP4 `dst`. `progress` hears how far it is, 0 to 1, as frames are written.
pub fn transcode(src: &Path, dst: &Path, settings: EncodeSettings, cut: Cut, progress: &dyn Fn(f32)) -> Result<Encoded> {
    platform::transcode(src, dst, settings, cut, progress)
}

/// Copies `src`'s picture into the MP4 `dst` without encoding it again. Its sound, its other tracks and
/// its details, such as where it was filmed, are left behind.
pub fn copy_picture(src: &Path, dst: &Path) -> Result<()> {
    platform::copy_picture(src, dst)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn same_aspect_keeps_everything() {
        assert_eq!(cover((3840, 2160), (1920, 1080), 0.5), Region { left: 0, top: 0, right: 3840, bottom: 2160 });
    }

    #[test]
    fn ultrawide_loses_its_sides() {
        assert_eq!(cover((2560, 1080), (1920, 1080), 0.5), Region { left: 320, top: 0, right: 2240, bottom: 1080 });
        assert_eq!(cover((2560, 1080), (1920, 1080), 0.0), Region { left: 0, top: 0, right: 1920, bottom: 1080 });
        assert_eq!(cover((2560, 1080), (1920, 1080), 1.0), Region { left: 640, top: 0, right: 2560, bottom: 1080 });
    }

    #[test]
    fn tall_video_loses_top_and_bottom_on_even_rows() {
        let r = cover((1080, 1920), (1920, 1080), 0.5);
        assert_eq!((r.left, r.right), (0, 1080));
        assert_eq!(r.bottom - r.top, 606);
        assert_eq!(r.top % 2, 0);
    }
}
