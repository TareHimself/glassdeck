//! Saves what's on the key layer as a PNG, when the glassdeck-screenshot package asks for it.

use std::path::Path;

use anyhow::{Context, Result, ensure};
use resvg::tiny_skia::Pixmap;

use crate::request;

/// The package makes this. A reboot clears /run.
pub const REQUEST: &str = "/run/glassdeck-screenshot";
/// Where `glassdeck keyboard screenshot` looks for it
pub const PICTURE: &str = "/home/root/glassdeck-screenshot.png";

/// Saves premultiplied ARGB pixels.
pub fn save(size: (u32, u32), pixels: &[u32], picture: &Path) -> Result<()> {
    request::write_whole(picture, &png(size, pixels)?)
}

fn png((width, height): (u32, u32), pixels: &[u32]) -> Result<Vec<u8>> {
    ensure!(pixels.len() as u64 == u64::from(width) * u64::from(height), "{} pixels aren't {width}x{height}", pixels.len());
    let mut pixmap = Pixmap::new(width, height).with_context(|| format!("a picture can't be {width}x{height}"))?;
    for (rgba, pixel) in pixmap.data_mut().chunks_exact_mut(4).zip(pixels) {
        let [b, g, r, a] = pixel.to_le_bytes();
        rgba.copy_from_slice(&[r, g, b, a]);
    }
    pixmap.encode_png().context("making the PNG")
}

#[cfg(test)]
mod tests {
    use super::*;

    use std::fs;

    #[test]
    fn a_screenshot_is_saved_whole_with_the_right_colours() {
        let folder = std::env::temp_dir().join(format!("glassdeck-screenshot-{}", std::process::id()));
        fs::create_dir_all(&folder).unwrap();
        let picture = folder.join("picture.png");
        save((2, 1), &[0xff11_2233, 0], &picture).unwrap();
        let read = Pixmap::decode_png(&fs::read(&picture).unwrap()).unwrap();
        assert_eq!((read.width(), read.height()), (2, 1));
        assert_eq!(read.data(), [0x11, 0x22, 0x33, 0xff, 0, 0, 0, 0]);
        assert_eq!(fs::read_dir(&folder).unwrap().count(), 1);
        assert!(save((2, 2), &[0], &picture).is_err());
        fs::remove_dir_all(&folder).unwrap();
    }
}
