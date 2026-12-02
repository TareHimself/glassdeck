use std::ffi::c_void;
use std::os::fd::BorrowedFd;
use std::ptr::{NonNull, null_mut};
use std::thread;
use std::time::Duration;

use anyhow::{Context, Result, bail, ensure};
use glassdeck_proto::{Codec, Mode, StreamInfo};

use super::rga::{Layout, Turned, Turner};
use crate::on_screen_test::FrameLayout;

/// A live access unit yields exactly one picture; this bounds how long we wait for the hardware.
const LIVE_PICTURE_WAIT_MS: i64 = 50;
const NO_WAIT_MS: i64 = 0;
const INPUT_FULL_RETRY: Duration = Duration::from_millis(1);

const PUT_DONE: i32 = 0;
const PUT_FULL: i32 = 1;
const FRAME_NONE: i32 = 0;
const FRAME_READY: i32 = 1;
const FRAME_DROPPED: i32 = 2;

#[repr(C)]
struct RawDecoder {
    _opaque: [u8; 0],
}

#[repr(C)]
struct RawFrame {
    frame: *mut c_void,
    fd: i32,
    width: u32,
    height: u32,
    hor_stride: u32,
    ver_stride: u32,
    pts: i64,
    format: u32,
    is_nv12: u32,
    is_afbc_420: u32,
    color_range: u32,
    colorspace: u32,
    offset_y: i64,
}

unsafe extern "C" {
    fn gd_mpp_open(hevc: i32, immediate_out: i32, afbc: i32, out: *mut *mut RawDecoder) -> i32;
    fn gd_mpp_put(dec: *mut RawDecoder, data: *const u8, len: usize, pts: i64) -> i32;
    fn gd_mpp_get(dec: *mut RawDecoder, timeout_ms: i64, out: *mut RawFrame) -> i32;
    fn gd_mpp_frame_release(frame: *mut c_void);
    fn gd_mpp_close(dec: *mut RawDecoder);
}

/// Rockchip's hardware decoder; pictures stay in decoder-owned DMA buffers so the display can scan them out directly.
pub struct Decoder {
    raw: NonNull<RawDecoder>,
    first_wait_ms: i64,
    dropped: u64,
    pub name: String,
}

// An MPP context may move between threads as long as one thread uses it at a time.
unsafe impl Send for Decoder {}

impl Decoder {
    pub fn new(info: &StreamInfo) -> Result<Self> {
        let live = matches!(info.mode, Mode::Live { .. });
        Self::open(info.codec, live, Output::Nv12)
    }

    /// For the on-screen test: each frame comes as soon as it's decoded, compressed as AFBC.
    pub fn compressed(codec: Codec) -> Result<Self> {
        Self::open(codec, true, Output::Afbc)
    }

    fn open(codec: Codec, live: bool, output: Output) -> Result<Self> {
        let mut raw = null_mut();
        let afbc = output == Output::Afbc;
        let ret = unsafe { gd_mpp_open((codec == Codec::Hevc) as i32, live as i32, afbc as i32, &mut raw) };
        ensure!(ret == 0, "MPP refused to open a {codec:?} decoder (error {ret})");
        Ok(Self {
            raw: NonNull::new(raw).context("MPP returned no decoder")?,
            first_wait_ms: if live { LIVE_PICTURE_WAIT_MS } else { NO_WAIT_MS },
            dropped: 0,
            name: format!("Rockchip MPP {codec:?}"),
        })
    }

    /// Feeds one access unit and returns every picture the decoder has ready, in display order.
    pub fn decode(&mut self, access_unit: &[u8], time_us: u64) -> Result<Vec<Picture>> {
        self.frames(access_unit, time_us)?.into_iter().map(Picture::from_decoder).collect()
    }

    /// As `decode`, for a decoder from `compressed`.
    pub fn decode_compressed(&mut self, access_unit: &[u8], time_us: u64) -> Result<Vec<Compressed>> {
        self.frames(access_unit, time_us)?.into_iter().map(Compressed::from_decoder).collect()
    }

    /// A frame the decoder still has, waiting up to `wait_ms` for one, for a decoder from `compressed`.
    pub fn next_compressed(&mut self, wait_ms: i64) -> Result<Option<Compressed>> {
        self.next_frame(wait_ms)?.map(Compressed::from_decoder).transpose()
    }

    /// How many damaged pictures MPP has dropped
    pub fn dropped(&self) -> u64 {
        self.dropped
    }

    fn frames(&mut self, access_unit: &[u8], time_us: u64) -> Result<Vec<Frame>> {
        let mut frames = Vec::new();
        loop {
            let ret = unsafe { gd_mpp_put(self.raw.as_ptr(), access_unit.as_ptr(), access_unit.len(), time_us as i64) };
            match ret {
                PUT_DONE => break,
                PUT_FULL => {
                    while let Some(frame) = self.next_frame(NO_WAIT_MS)? {
                        frames.push(frame);
                    }
                    thread::sleep(INPUT_FULL_RETRY);
                }
                error => bail!("MPP refused the access unit (error {error})"),
            }
        }
        let mut wait_ms = self.first_wait_ms;
        while let Some(frame) = self.next_frame(wait_ms)? {
            frames.push(frame);
            wait_ms = NO_WAIT_MS;
        }
        Ok(frames)
    }

    fn next_frame(&mut self, wait_ms: i64) -> Result<Option<Frame>> {
        loop {
            let mut raw = RawFrame::empty();
            match unsafe { gd_mpp_get(self.raw.as_ptr(), wait_ms, &mut raw) } {
                FRAME_NONE => return Ok(None),
                FRAME_DROPPED => {
                    self.dropped += 1;
                    eprintln!("warning: MPP dropped a corrupt picture ({} so far)", self.dropped);
                }
                FRAME_READY => return Ok(Some(Frame(raw))),
                error => bail!("MPP decode failed (error {error})"),
            }
        }
    }
}

impl Drop for Decoder {
    fn drop(&mut self) {
        unsafe { gd_mpp_close(self.raw.as_ptr()) };
    }
}

impl RawFrame {
    fn empty() -> Self {
        Self {
            frame: null_mut(),
            fd: -1,
            width: 0,
            height: 0,
            hor_stride: 0,
            ver_stride: 0,
            pts: 0,
            format: 0,
            is_nv12: 0,
            is_afbc_420: 0,
            color_range: 0,
            colorspace: 0,
            offset_y: 0,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Output {
    Nv12,
    Afbc,
}

struct Frame(RawFrame);

// The frame is a reference-counted handle to a DMA buffer; releasing it from another thread is allowed.
unsafe impl Send for Frame {}

impl Drop for Frame {
    fn drop(&mut self) {
        unsafe { gd_mpp_frame_release(self.0.frame) };
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Encoding {
    Bt601,
    Bt709,
    Bt2020,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Range {
    Limited,
    Full,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Color {
    pub encoding: Encoding,
    pub range: Range,
}

/// A decoded NV12 picture in a DMA buffer: luma rows `strides.0` bytes apart, chroma after `strides.1` luma rows.
pub struct Picture {
    pub time_us: u64,
    layout: Layout,
    color: Color,
    pixels: Pixels,
}

/// Where the picture's pixels are: MPP's own buffer, or a turned copy of it.
enum Pixels {
    Decoded(Frame),
    Turned(Turned),
}

impl Picture {
    fn from_decoder(frame: Frame) -> Result<Self> {
        let raw = &frame.0;
        ensure!(raw.is_nv12 != 0, "decoder produced format {:#x}; only 8-bit uncompressed NV12 is supported so far", raw.format);
        Ok(Self {
            time_us: raw.pts.max(0) as u64,
            layout: Layout { size: (raw.width, raw.height), strides: (raw.hor_stride, raw.ver_stride) },
            color: color_of(raw.colorspace, raw.color_range),
            pixels: Pixels::Decoded(frame),
        })
    }

    /// The picture turned 180 degrees by the RGA; MPP gets its buffer back as soon as it's copied.
    pub fn turned(self, turner: &Turner) -> Result<Self> {
        let turned = turner.turn(self.dma_buf(), self.layout)?;
        Ok(Self { pixels: Pixels::Turned(turned), ..self })
    }

    pub fn dma_buf(&self) -> BorrowedFd<'_> {
        match &self.pixels {
            // SAFETY: the frame owns this fd until it's released.
            Pixels::Decoded(frame) => unsafe { BorrowedFd::borrow_raw(frame.0.fd) },
            Pixels::Turned(turned) => turned.dma_buf(),
        }
    }

    pub fn size(&self) -> (u32, u32) {
        self.layout.size
    }

    pub fn strides(&self) -> (u32, u32) {
        self.layout.strides
    }

    pub fn color(&self) -> Color {
        self.color
    }
}

/// A picture compressed as AFBC in MPP's buffer. Only the on-screen test shows these so far.
pub struct Compressed {
    pub layout: FrameLayout,
    pub color: Color,
    frame: Frame,
}

impl Compressed {
    fn from_decoder(frame: Frame) -> Result<Self> {
        let raw = &frame.0;
        ensure!(raw.is_afbc_420 != 0, "asked for compressed 8-bit 4:2:0 frames, but the decoder's are {:#x}", raw.format);
        let layout = FrameLayout::new(raw.width, raw.height, raw.hor_stride, raw.ver_stride, raw.offset_y)?;
        Ok(Self { layout, color: color_of(raw.colorspace, raw.color_range), frame })
    }

    pub fn dma_buf(&self) -> BorrowedFd<'_> {
        // SAFETY: the frame owns this fd until it's released.
        unsafe { BorrowedFd::borrow_raw(self.frame.0.fd) }
    }
}

const MPP_SPC_BT470BG: u32 = 5;
const MPP_SPC_SMPTE170M: u32 = 6;
const MPP_SPC_BT2020_NCL: u32 = 9;
const MPP_SPC_BT2020_CL: u32 = 10;
const MPP_RANGE_JPEG: u32 = 2;

/// Untagged HD video is BT.709 limited range by convention, which is also what our encoder sends.
fn color_of(colorspace: u32, range: u32) -> Color {
    let encoding = match colorspace {
        MPP_SPC_BT470BG | MPP_SPC_SMPTE170M => Encoding::Bt601,
        MPP_SPC_BT2020_NCL | MPP_SPC_BT2020_CL => Encoding::Bt2020,
        _ => Encoding::Bt709,
    };
    let range = if range == MPP_RANGE_JPEG { Range::Full } else { Range::Limited };
    Color { encoding, range }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MPP_SPC_BT709: u32 = 1;

    #[test]
    fn untagged_video_is_bt709_limited() {
        assert_eq!(color_of(2, 0), Color { encoding: Encoding::Bt709, range: Range::Limited });
    }

    #[test]
    fn sd_matrices_map_to_bt601() {
        assert_eq!(color_of(MPP_SPC_SMPTE170M, 1).encoding, Encoding::Bt601);
        assert_eq!(color_of(MPP_SPC_BT470BG, 1).encoding, Encoding::Bt601);
    }

    #[test]
    fn jpeg_range_is_full() {
        assert_eq!(color_of(MPP_SPC_BT709, MPP_RANGE_JPEG).range, Range::Full);
    }
}
