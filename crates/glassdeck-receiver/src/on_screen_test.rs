//! The on-screen test, which the display-test-on-screen package asks for. It shows the decoder's
//! compressed frames on a layer that the display turns, for someone to look at.

use std::time::Duration;

use anyhow::{Context, Result, ensure};
use glassdeck_proto::Codec;

/// The package makes this. A reboot clears /run.
pub const REQUEST: &str = "/run/glassdeck-display-test-on-screen";
/// Where `glassdeck keyboard display-test-on-screen` looks for it
pub const REPORT: &str = "/home/root/display-test-on-screen.txt";
/// Where the package puts the clips
pub const CLIPS: &str = "/usr/lib/display-test-on-screen";
/// Long enough to look at each clip's picture
pub const SHOW_FOR: Duration = Duration::from_secs(5);
/// Every one has to decode, as in display-test.
pub const CLIP_FRAMES: usize = 8;
pub const CODECS: [Codec; 2] = [Codec::H264, Codec::Hevc];

/// In front of the video layer (0), and behind the key labels, which move up for the test.
pub const TEST_ZPOS: u64 = 1;
pub const LABELS_ABOVE_TEST_ZPOS: u64 = 2;

pub fn clip(codec: Codec) -> &'static str {
    match codec {
        Codec::H264 => "quarters.avc",
        Codec::Hevc => "quarters.hevc",
    }
}

/// What the display showed for `codec`, from its writeback output. `glassdeck keyboard display-test-on-screen`
/// fetches these too.
pub fn picture(codec: Codec) -> String {
    let name = match codec {
        Codec::H264 => "h264",
        Codec::Hevc => "hevc",
    };
    format!("/home/root/display-test-on-screen-{name}.png")
}

/// How long the picture has been on screen when it's written back
pub const PICTURE_AFTER: Duration = Duration::from_secs(1);

/// A written back picture as the keyboard shows it: the panel is mounted turned, and alpha isn't written.
pub fn as_seen(mut pixels: Vec<u32>, turned: bool) -> Vec<u32> {
    if turned {
        pixels.reverse();
    }
    for pixel in &mut pixels {
        *pixel |= 0xff00_0000;
    }
    pixels
}

// The kernel's rotation bits, from uapi/drm/drm_mode.h
const ROTATE_0: u64 = 1 << 0;
const REFLECT_X: u64 = 1 << 4;
const REFLECT_Y: u64 = 1 << 5;

/// Both flips make 180 degrees, as the layer has no 180 degree rotation of its own.
pub fn rotation(turned: bool) -> u64 {
    if turned { ROTATE_0 | REFLECT_X | REFLECT_Y } else { ROTATE_0 }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Layout {
    pub name: &'static str,
    pub modifier: u64,
}

// ARM's AFBC modifiers, from uapi/drm/drm_fourcc.h
const ARM_AFBC: u64 = 0x08 << 56;
const BLOCK_16X16: u64 = 1;
const SPARSE: u64 = 1 << 6;

/// Sparse first, as other players use it. The driver took both off-screen.
pub const LAYOUTS: [Layout; 2] = [
    Layout { name: "AFBC 16x16, sparse", modifier: ARM_AFBC | BLOCK_16X16 | SPARSE },
    Layout { name: "AFBC 16x16", modifier: ARM_AFBC | BLOCK_16X16 },
];

/// Where a compressed frame's picture is in its buffer, which holds `rows` rows of `row` pixels.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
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

    /// 8-bit 4:2:0 takes 1.5 bytes a pixel, as display-test gave the driver.
    pub fn pitch(&self) -> u32 {
        self.row * 3 / 2
    }

    /// SRC_X, SRC_Y, SRC_W and SRC_H, in 16.16 fixed point
    pub fn source(&self) -> [u64; 4] {
        [0, u64::from(self.offset_y) << 16, u64::from(self.width) << 16, u64::from(self.height) << 16]
    }
}

/// The clip's access units, which the decoder takes one at a time. Each starts with an access unit
/// delimiter.
pub fn access_units(codec: Codec, clip: &[u8]) -> Vec<&[u8]> {
    let is_delimiter = |header: u8| match codec {
        Codec::H264 => header & 0x1f == 9,
        Codec::Hevc => (header >> 1) & 0x3f == 35,
    };
    let starts: Vec<usize> = clip
        .windows(4)
        .enumerate()
        .filter(|(_, bytes)| bytes[..3] == [0, 0, 1] && is_delimiter(bytes[3]))
        .map(|(at, _)| if at > 0 && clip[at - 1] == 0 { at - 1 } else { at })
        .collect();
    let ends = starts.iter().skip(1).copied().chain([clip.len()]);
    starts.iter().zip(ends).map(|(&start, end)| &clip[start..end]).collect()
}

/// The last `last` of the kernel's lines about the display and decoder, without any that could have a
/// serial in them.
pub fn kernel_lines(dmesg: &str, last: usize) -> Vec<&str> {
    let lines: Vec<&str> = dmesg
        .lines()
        .filter(|line| {
            let line = line.to_ascii_lowercase();
            ["vop", "drm", "mpp", "rkvdec", "iommu"].iter().any(|word| line.contains(word))
                && !["serial", "command line"].iter().any(|word| line.contains(word))
        })
        .collect();
    lines[lines.len().saturating_sub(last)..].to_vec()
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
    fn the_test_goes_between_the_video_and_the_labels() {
        assert!(TEST_ZPOS > 0, "in front of the video");
        assert!(LABELS_ABOVE_TEST_ZPOS > TEST_ZPOS);
    }

    #[test]
    fn a_written_back_picture_is_turned_back_and_opaque() {
        assert_eq!(as_seen(vec![0x0011_2233, 0x00aa_bbcc, 0x80dd_eeff], true), [0xffdd_eeff, 0xffaa_bbcc, 0xff11_2233]);
        assert_eq!(as_seen(vec![0x0011_2233, 0x00aa_bbcc], false), [0xff11_2233, 0xffaa_bbcc]);
        assert_eq!(picture(Codec::Hevc), "/home/root/display-test-on-screen-hevc.png");
        assert!(PICTURE_AFTER < SHOW_FOR);
    }

    #[test]
    fn the_layouts_are_arms_16x16_afbc() {
        assert_eq!(LAYOUTS.map(|layout| layout.modifier), [0x0800_0000_0000_0041, 0x0800_0000_0000_0001]);
    }

    #[test]
    fn the_keyboards_frames_start_four_rows_down() {
        for rows in [1104, 1096] {
            let layout = FrameLayout::new(1920, 1080, 1920, rows, 4).unwrap();
            assert_eq!(layout.source(), [0, 4 << 16, 1920 << 16, 1080 << 16]);
            assert_eq!(layout.pitch(), 2880);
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

    #[test]
    fn clips_split_at_each_delimiter() {
        let h264 = [&[0, 0, 0, 1, 0x09, 0xf0][..], &[0, 0, 1, 0x65, 1, 2], &[0, 0, 1, 0x09, 0x10], &[0, 0, 0, 1, 0x41, 3]].concat();
        let units = access_units(Codec::H264, &h264);
        assert_eq!(units, [&h264[..12], &h264[12..]]);

        let hevc = [&[7, 7][..], &[0, 0, 0, 1, 0x46, 1, 0x50], &[0, 0, 1, 0x26, 1, 9], &[0, 0, 1, 0x46, 1, 0x50]].concat();
        let units = access_units(Codec::Hevc, &hevc);
        assert_eq!(units, [&hevc[2..15], &hevc[15..]], "anything before the first one is left out");
        assert!(access_units(Codec::Hevc, &h264).is_empty());
    }

    #[test]
    fn kernel_lines_leave_out_serials() {
        let dmesg = "[1] rockchip-vop2 fe040000.vop: bound\n[2] usb 1-1: SerialNumber: X\n[3] Kernel command line: root=/dev/mmcblk0 drm.debug=0\n[4] mpp_rkvdec2: probing finish\n[5] eth0: up\n[6] [drm] Initialized rockchip\n[7] IOMMU fault";
        assert_eq!(kernel_lines(dmesg, 10), ["[1] rockchip-vop2 fe040000.vop: bound", "[4] mpp_rkvdec2: probing finish", "[6] [drm] Initialized rockchip", "[7] IOMMU fault"]);
        assert_eq!(kernel_lines(dmesg, 2), ["[6] [drm] Initialized rockchip", "[7] IOMMU fault"]);
        assert!(kernel_lines("[1] drm: serial 123", 5).is_empty());
    }
}
