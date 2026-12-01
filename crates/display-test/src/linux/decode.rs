//! Decodes a clip off-screen, and asks the display driver whether it could use its compressed frames.

use std::ffi::{CStr, c_char, c_int, c_void};
use std::fs::File;
use std::os::fd::{AsFd, BorrowedFd};
use std::ptr::{NonNull, null, null_mut};
use std::time::{Duration, Instant};

use anyhow::{Context, Result, bail, ensure};
use drm_ffi::{gem, mode};
use rustix::fs::{SeekFrom, seek};
use rustix::ioctl::{Setter, ioctl, opcode};
use rustix::mm::{MapFlags, ProtFlags, mmap, munmap};

use super::layers::yes;
use crate::afbc::{BLOCK, HEADER, header_count, read_headers};
use crate::clips::{Codec, frames};
use crate::layer::{DECODER_AFBC, Layer, YUV420_8BIT, format_name, modifier_name};

const PUT: c_int = 0;
const FULL: c_int = 1;
const NONE: c_int = 0;
const FRAME: c_int = 1;
const DAMAGED: c_int = 2;

/// How long one clip may take. The whole test has its own limit too.
const CLIP_LIMIT: Duration = Duration::from_secs(5);
/// Each look for a frame waits up to 20 ms. After this many with none, there are no more.
const EMPTY_LOOKS: u32 = 15;

const FORMAT: u32 = 0x000f_ffff;
const NV12: u32 = 0;
const FBC: u32 = 0x00f0_0000;
const AFBC_V2: u32 = 0x0020_0000;

/// `DRM_MODE_FB_MODIFIERS`
const WITH_MODIFIERS: u32 = 1 << 1;

/// `DMA_BUF_IOCTL_SYNC`, so the CPU sees what the decoder wrote
const DMA_BUF_SYNC: rustix::ioctl::Opcode = opcode::write::<u64>(b'b', 0);
const READ_START: u64 = 1;
const READ_END: u64 = 1 | 1 << 2;

#[repr(C)]
struct RawDecoder {
    _opaque: [u8; 0],
}

#[repr(C)]
#[derive(Debug)]
struct RawFrame {
    frame: *mut c_void,
    fd: i32,
    width: u32,
    height: u32,
    hor_stride: u32,
    ver_stride: u32,
    format: u32,
    /// These are -1 if the keyboard's MPP doesn't have them.
    hor_stride_pixel: i64,
    fbc_hdr_stride: i64,
    offset_x: i64,
    offset_y: i64,
}

unsafe extern "C" {
    fn dt_open(hevc: c_int, compressed: c_int, out: *mut *mut RawDecoder, step: *mut *const c_char) -> c_int;
    fn dt_put(decoder: *mut RawDecoder, data: *const u8, len: usize, pts: i64) -> c_int;
    fn dt_get(decoder: *mut RawDecoder, out: *mut RawFrame) -> c_int;
    fn dt_release(frame: *mut c_void);
    fn dt_close(decoder: *mut RawDecoder);
}

struct Decoder(NonNull<RawDecoder>);

impl Decoder {
    fn open(codec: Codec, compressed: bool) -> Result<Self> {
        let (mut decoder, mut step) = (null_mut(), null());
        // SAFETY: both pointers are to our own variables.
        let status = unsafe { dt_open((codec == Codec::H265).into(), compressed.into(), &mut decoder, &mut step) };
        // SAFETY: `step` is null or one of the shim's constants.
        let step = if step.is_null() { "starting".into() } else { unsafe { CStr::from_ptr(step) }.to_string_lossy() };
        ensure!(status == 0, "{step} failed ({status})");
        Ok(Self(NonNull::new(decoder).context("MPP gave no decoder")?))
    }

    fn put(&self, data: &[u8], number: usize) -> Result<bool> {
        // SAFETY: the decoder is open, and MPP copies `data` before this returns.
        match unsafe { dt_put(self.0.as_ptr(), data.as_ptr(), data.len(), number as i64) } {
            PUT => Ok(true),
            FULL => Ok(false),
            error => bail!("giving the decoder frame {number} failed ({error})"),
        }
    }

    fn get(&self) -> Result<Got> {
        let mut raw = RawFrame {
            frame: null_mut(),
            fd: -1,
            width: 0,
            height: 0,
            hor_stride: 0,
            ver_stride: 0,
            format: 0,
            hor_stride_pixel: -1,
            fbc_hdr_stride: -1,
            offset_x: -1,
            offset_y: -1,
        };
        // SAFETY: the decoder is open, and `raw` is ours.
        match unsafe { dt_get(self.0.as_ptr(), &mut raw) } {
            NONE => Ok(Got::Nothing),
            FRAME => Ok(Got::Frame(Frame(raw))),
            DAMAGED => Ok(Got::Damaged),
            error => bail!("getting a frame failed ({error})"),
        }
    }
}

impl Drop for Decoder {
    fn drop(&mut self) {
        // SAFETY: it's open, and only closed here.
        unsafe { dt_close(self.0.as_ptr()) };
    }
}

enum Got {
    Nothing,
    Frame(Frame),
    Damaged,
}

/// A decoded frame, which keeps its memory until it's dropped. Drop it before its decoder.
struct Frame(RawFrame);

impl Frame {
    fn dma_buf(&self) -> BorrowedFd<'_> {
        // SAFETY: the frame owns this until it's released.
        unsafe { BorrowedFd::borrow_raw(self.0.fd) }
    }

    /// Pixels in a row, with padding.
    fn row(&self) -> Result<u32> {
        match self.0.hor_stride_pixel {
            1.. => u32::try_from(self.0.hor_stride_pixel).context("the row's length is too big"),
            _ => Ok(self.0.hor_stride),
        }
    }
}

impl Drop for Frame {
    fn drop(&mut self) {
        // SAFETY: it's ours, and only released here.
        unsafe { dt_release(self.0.frame) };
    }
}

struct Decoded {
    // Fields are dropped in order, so the frame goes before its decoder.
    first: Frame,
    _decoder: Decoder,
}

pub fn check(card: &File, layers: &[Layer], codec: Codec) -> Result<()> {
    drop(decode(codec, false).context("decoding it uncompressed, to check the clip")?);
    let Decoded { first, _decoder } = decode(codec, true).context("decoding it compressed")?;
    if first.0.format & FBC != AFBC_V2 {
        println!("RESULT, {codec:?}: no. The decoder didn't make AFBC V2 frames");
        return Ok(());
    }
    println!("8-bit 4:2:0: {}", yes(first.0.format & FORMAT == NV12));
    describe_headers(&first).context("reading its headers")?;
    let usable = try_framebuffers(card, layers, &first)?;
    println!("RESULT, {codec:?}: the driver takes its frames, and a layer that can turn lists them: {}", yes(usable));
    Ok(())
}

fn decode(codec: Codec, compressed: bool) -> Result<Decoded> {
    let decoder = Decoder::open(codec, compressed)?;
    let started = Instant::now();
    let (mut first, mut decoded, mut damaged) = (None, 0, 0);
    let mut collect = || -> Result<bool> {
        match decoder.get()? {
            Got::Nothing => return Ok(false),
            Got::Damaged => damaged += 1,
            Got::Frame(frame) => {
                decoded += 1;
                first.get_or_insert(frame);
            }
        }
        Ok(true)
    };
    let clip = frames(codec);
    for (number, frame) in clip.iter().enumerate() {
        while !decoder.put(frame, number)? {
            ensure!(started.elapsed() < CLIP_LIMIT, "the decoder stayed full");
            collect()?;
        }
        while collect()? {
            ensure!(started.elapsed() < CLIP_LIMIT, "the decoder didn't stop making frames");
        }
    }
    let mut empty = 0;
    while empty < EMPTY_LOOKS && started.elapsed() < CLIP_LIMIT {
        empty = if collect()? { 0 } else { empty + 1 };
    }
    println!(
        "{}: {decoded} of {} frames, {damaged} damaged, in {:.0} ms",
        if compressed { "asked for compressed" } else { "uncompressed" },
        clip.len(),
        started.elapsed().as_secs_f64() * 1000.0
    );
    let first = first.context("the decoder made no frames")?;
    println!("  first frame: {:?}", first.0);
    let size = seek(first.dma_buf(), SeekFrom::End(0)).context("finding its buffer's size")?;
    println!("  its buffer is {size} bytes");
    Ok(Decoded { first, _decoder: decoder })
}

/// Only a few headers, as they're the part that says how the frame is laid out.
fn describe_headers(frame: &Frame) -> Result<()> {
    let row = match frame.0.fbc_hdr_stride {
        1.. => u32::try_from(frame.0.fbc_hdr_stride).context("the header row is too long")?,
        _ => frame.row()?,
    };
    let size = seek(frame.dma_buf(), SeekFrom::End(0)).context("finding its buffer's size")?;
    let wanted = header_count(row, frame.0.ver_stride) * HEADER;
    ensure!(wanted as u64 <= size, "its headers would take {wanted} bytes of a {size} byte buffer");
    let bytes = read(frame.dma_buf(), wanted)?;
    for (number, header) in bytes.chunks_exact(HEADER).take(3).enumerate() {
        println!("  header {number}: {}", header.iter().map(|byte| format!("{byte:02x}")).collect::<Vec<_>>().join(" "));
    }
    let headers = read_headers(&bytes);
    println!("  with {} headers in each row: {headers:?}", row.div_ceil(BLOCK));
    if let Some((first, last)) = headers.data {
        println!("  its data starts after the headers: {}", yes(first as usize >= wanted));
        println!("  its last data starts inside the buffer: {}", yes(u64::from(last) < size));
    }
    Ok(())
}

fn read(buffer: BorrowedFd<'_>, len: usize) -> Result<Vec<u8>> {
    let sync = |flags: u64| {
        // SAFETY: it's a dma-buf, and this only takes the flags.
        unsafe { ioctl(buffer, Setter::<DMA_BUF_SYNC, u64>::new(flags)) }
    };
    // SAFETY: it's a new, read-only mapping of at least `len` bytes, which the caller checked, and it's
    // copied before it's unmapped.
    unsafe {
        let start = mmap(null_mut(), len, ProtFlags::READ, MapFlags::SHARED, buffer, 0).context("mapping its buffer")?;
        let copied = sync(READ_START).context("getting its buffer ready to read").map(|()| {
            let copy = std::slice::from_raw_parts(start.cast::<u8>(), len).to_vec();
            (copy, sync(READ_END))
        });
        munmap(start, len).context("unmapping its buffer")?;
        let (copy, ended) = copied?;
        ended.context("finishing reading its buffer")?;
        Ok(copy)
    }
}

/// Whether the driver would take the frame in a layout that a layer which can turn lists. Each one it
/// takes is removed straight away, and never shown.
fn try_framebuffers(card: &File, layers: &[Layer], frame: &Frame) -> Result<bool> {
    let handle = gem::fd_to_handle(card.as_fd(), frame.dma_buf()).context("giving the frame to the display driver")?.handle;
    let usable = try_each_layout(card, layers, frame, handle);
    gem::close(card.as_fd(), handle).context("taking the frame back from the display driver")?;
    usable
}

fn try_each_layout(card: &File, layers: &[Layer], frame: &Frame, handle: u32) -> Result<bool> {
    let RawFrame { width, height, ver_stride, .. } = frame.0;
    let pitch = frame.row()? * 3 / 2;
    let heights = if ver_stride == height { vec![height] } else { vec![height, ver_stride] };
    let mut usable = false;
    for modifier in DECODER_AFBC {
        for &height in &heights {
            let name = format!("{} {}x{height}, {}, {pitch} bytes a row", format_name(YUV420_8BIT), width, modifier_name(modifier));
            let made = mode::add_fb2(
                card.as_fd(),
                width,
                height,
                YUV420_8BIT,
                &[handle, 0, 0, 0],
                &[pitch, 0, 0, 0],
                &[0; 4],
                &[modifier, 0, 0, 0],
                WITH_MODIFIERS,
            );
            match made {
                Err(e) => println!("  refused: {name}: {e}"),
                Ok(made) => {
                    mode::rm_fb(card.as_fd(), made.fb_id).with_context(|| format!("removing {name}"))?;
                    let listed: Vec<&Layer> = layers.iter().filter(|layer| layer.takes(YUV420_8BIT, modifier)).collect();
                    let names: Vec<String> =
                        listed.iter().map(|layer| format!("{} (turns: {})", layer.id, yes(layer.can_turn()))).collect();
                    println!("  taken, then removed: {name}; listed by layers: {}", if names.is_empty() { "none".into() } else { names.join(", ") });
                    usable |= listed.iter().any(|layer| layer.can_turn());
                }
            }
        }
    }
    Ok(usable)
}
