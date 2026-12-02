//! Decoded video as the display reads it: compressed (AFBC) frames in the decoder's own buffers, on a
//! layer that turns them for the upside-down panel.

use anyhow::{Context, Result, ensure};

// The kernel's rotation bits, from uapi/drm/drm_mode.h
const ROTATE_0: u64 = 1 << 0;
const REFLECT_X: u64 = 1 << 4;
const REFLECT_Y: u64 = 1 << 5;

/// Both flips make 180 degrees, as the video layer has no 180 degree rotation of its own.
pub fn rotation(turned: bool) -> u64 {
    if turned { ROTATE_0 | REFLECT_X | REFLECT_Y } else { ROTATE_0 }
}

// ARM's AFBC modifiers, from uapi/drm/drm_fourcc.h
const ARM_AFBC: u64 = 0x08 << 56;
const BLOCK_16X16: u64 = 1;
const SPARSE: u64 = 1 << 6;

/// What the decoder writes, as other players read it. The display showed it right in the on-screen test.
pub const AFBC_16X16_SPARSE: u64 = ARM_AFBC | BLOCK_16X16 | SPARSE;

/// Where a compressed frame's picture is in its buffer, which holds `rows` rows of `row` pixels.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct FrameLayout {
    pub width: u32,
    pub height: u32,
    pub row: u32,
    pub rows: u32,
    pub offset_y: u32,
}

impl FrameLayout {
    /// From what the decoder says. Its `offset_y` is negative if its MPP can't say.
    pub fn new(width: u32, height: u32, row: u32, rows: u32, offset_y: i64) -> Result<Self> {
        let offset_y = u32::try_from(offset_y).ok().context("the decoder can't say which row the picture starts on")?;
        ensure!(width > 0 && height > 0, "the picture is {width}x{height}");
        ensure!(width <= row, "the picture is {width} pixels wide, but its rows have {row}");
        ensure!(
            u64::from(offset_y) + u64::from(height) <= u64::from(rows),
            "the picture's {height} rows from row {offset_y} don't fit in {rows}"
        );
        Ok(Self { width, height, row, rows, offset_y })
    }

    pub fn size(&self) -> (u32, u32) {
        (self.width, self.height)
    }

    /// 8-bit 4:2:0 takes 1.5 bytes a pixel.
    pub fn pitch(&self) -> u32 {
        self.row * 3 / 2
    }

    /// SRC_X, SRC_Y, SRC_W and SRC_H, in 16.16 fixed point
    pub fn source(&self) -> [u64; 4] {
        [0, u64::from(self.offset_y) << 16, u64::from(self.width) << 16, u64::from(self.height) << 16]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_turned_panel_flips_both_ways() {
        assert_eq!(rotation(true), 0b11_0001);
        assert_eq!(rotation(false), 1);
    }

    #[test]
    fn the_layout_is_arms_16x16_sparse_afbc() {
        assert_eq!(AFBC_16X16_SPARSE, 0x0800_0000_0000_0041);
    }

    #[test]
    fn the_keyboards_frames_start_four_rows_down() {
        for rows in [1104, 1096] {
            let layout = FrameLayout::new(1920, 1080, 1920, rows, 4).unwrap();
            assert_eq!(layout.source(), [0, 4 << 16, 1920 << 16, 1080 << 16]);
            assert_eq!((layout.pitch(), layout.size()), (2880, (1920, 1080)));
        }
    }

    #[test]
    fn a_frame_that_doesnt_fit_is_refused() {
        assert!(FrameLayout::new(1920, 1080, 1920, 1104, -1).is_err(), "MPP can't say");
        assert!(FrameLayout::new(1920, 1080, 1920, 1104, 25).is_err(), "past the last row");
        assert!(FrameLayout::new(1920, 1080, 1920, 1104, 24).is_ok());
        assert!(FrameLayout::new(1921, 1080, 1920, 1104, 4).is_err(), "wider than its rows");
        assert!(FrameLayout::new(0, 1080, 1920, 1104, 4).is_err());
        assert!(FrameLayout::new(1920, 0, 1920, 1104, 4).is_err());
        assert!(FrameLayout::new(1920, 1080, 1920, 1104, i64::from(u32::MAX) + 1).is_err());
        assert!(FrameLayout::new(1920, u32::MAX, 1920, 1104, i64::from(u32::MAX)).is_err(), "it doesn't wrap");
    }
}
