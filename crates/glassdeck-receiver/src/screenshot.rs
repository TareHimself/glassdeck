//! Saves what's on the key layer as a PNG, when the glassdeck-screenshot package asks for it.

use std::fs;
use std::io::ErrorKind;
use std::path::Path;

use anyhow::{Context, Result, ensure};
use resvg::tiny_skia::Pixmap;

/// The package makes this. A reboot clears /run.
pub const REQUEST: &str = "/run/glassdeck-screenshot";
/// Where `glassdeck keyboard screenshot` looks for it
pub const PICTURE: &str = "/home/root/glassdeck-screenshot.png";

/// Whether a screenshot was asked for. This deletes the request, so it's only answered once.
pub fn take_request(request: &Path) -> Result<bool> {
    match fs::remove_file(request) {
        Ok(()) => Ok(true),
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(false),
        Err(e) => Err(e).with_context(|| format!("deleting {}", request.display())),
    }
}

/// Saves premultiplied ARGB pixels. It's written under another name first, so `picture` is always whole.
pub fn save(size: (u32, u32), pixels: &[u32], picture: &Path) -> Result<()> {
    let staging = picture.with_extension("png.tmp");
    fs::write(&staging, png(size, pixels)?).with_context(|| format!("writing {}", staging.display()))?;
    fs::rename(&staging, picture).with_context(|| format!("moving {} into place", picture.display()))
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

    #[test]
    fn a_request_is_only_answered_once() {
        let request = std::env::temp_dir().join(format!("glassdeck-screenshot-request-{}", std::process::id()));
        assert!(!take_request(&request).unwrap());
        fs::write(&request, "").unwrap();
        assert!(take_request(&request).unwrap());
        assert!(!take_request(&request).unwrap());
    }
}
