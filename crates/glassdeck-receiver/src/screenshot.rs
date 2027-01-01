//! Saves what's on the key layer as a PNG, when the glassdeck-screenshot package asks for it.

use std::path::Path;

use anyhow::{Context, Result, ensure};
use resvg::tiny_skia::Pixmap;

use crate::whole_file;

/// The package makes this. A reboot clears /run.
pub const REQUEST: &str = "/run/glassdeck-screenshot";
/// Where `glassdeck keyboard screenshot` looks for it
pub const PICTURE: &str = "/home/root/glassdeck-screenshot.png";

/// A picture the display wrote back, as the keyboard is seen: the panel is mounted turned, and alpha
/// isn't written.
pub fn as_seen(mut pixels: Vec<u32>, turned: bool) -> Vec<u32> {
    if turned {
        pixels.reverse();
    }
    for pixel in &mut pixels {
        *pixel |= 0xff00_0000;
    }
    pixels
}

/// Saves premultiplied ARGB pixels.
pub fn save(size: (u32, u32), pixels: &[u32], picture: &Path) -> Result<()> {
    whole_file::write(picture, &png(size, pixels)?)
}

fn png((width, height): (u32, u32), pixels: &[u32]) -> Result<Vec<u8>> {
    ensure!(pixels.len() as u64 == u64::from(width) * u64::from(height), "{} pixels don't make a {width}x{height} picture", pixels.len());
    let mut pixmap = Pixmap::new(width, height).with_context(|| format!("a picture can't be {width}x{height}"))?;
    for (rgba, pixel) in pixmap.data_mut().as_chunks_mut::<4>().0.iter_mut().zip(pixels) {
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
    fn a_written_back_picture_is_turned_back_and_opaque() {
        assert_eq!(as_seen(vec![0x0011_2233, 0x00aa_bbcc, 0x80dd_eeff], true), [0xffdd_eeff, 0xffaa_bbcc, 0xff11_2233]);
        assert_eq!(as_seen(vec![0x0011_2233, 0x00aa_bbcc], false), [0xff11_2233, 0xffaa_bbcc]);
    }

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
