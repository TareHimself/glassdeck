//! Media Foundation: probe a video, and re-encode one into the background spec (HEVC at the panel's size).

use std::mem::ManuallyDrop;
use std::path::Path;
use std::time::Instant;

use anyhow::{Context, Result, bail, ensure};
use glassdeck_package::{FrameRate, PANEL, ProbedCodec, ProbedVideo};
use glassdeck_proto::Codec;
use windows::Win32::Foundation::RECT;
use windows::Win32::Media::MediaFoundation::{
    CLSID_VideoProcessorMFT, CODECAPI_AVEncCommonMeanBitRate, CODECAPI_AVEncMPVGOPSize, ICodecAPI, IMFAttributes,
    IMFMediaType, IMFSample, IMFSinkWriter, IMFSourceReader, IMFTransform, IMFVideoProcessorControl,
    MF_E_ATTRIBUTENOTFOUND, MF_E_TRANSFORM_NEED_MORE_INPUT, MF_MT_AVG_BITRATE, MF_MT_FRAME_RATE, MF_MT_FRAME_SIZE, MF_MT_INTERLACE_MODE,
    MF_MT_MAJOR_TYPE, MF_MT_MINIMUM_DISPLAY_APERTURE, MF_MT_PIXEL_ASPECT_RATIO, MF_MT_SUBTYPE, MF_READWRITE_ENABLE_HARDWARE_TRANSFORMS,
    MF_SOURCE_READER_ALL_STREAMS, MF_SOURCE_READER_ENABLE_ADVANCED_VIDEO_PROCESSING,
    MF_SOURCE_READER_FIRST_VIDEO_STREAM, MF_SOURCE_READERF_ENDOFSTREAM, MF_VERSION, MFCreateAttributes,
    MFCreateMediaType, MFCreateMemoryBuffer, MFCreateSample, MFCreateSinkWriterFromURL,
    MFCreateSourceReaderFromURL, MFMediaType_Video, MFSTARTUP_FULL, MFStartup, MFT_MESSAGE_COMMAND_DRAIN,
    MFT_MESSAGE_NOTIFY_BEGIN_STREAMING, MFT_MESSAGE_NOTIFY_END_OF_STREAM, MFT_OUTPUT_DATA_BUFFER,
    MFT_OUTPUT_STREAM_PROVIDES_SAMPLES, MFVideoFormat_H264, MFVideoFormat_HEVC, MFVideoFormat_NV12, MFVideoFormat_RGB32,
    MF_MT_DEFAULT_STRIDE, MF_PD_DURATION, MF_SOURCE_READER_MEDIASOURCE, MFSampleExtension_DecodeTimestamp,
    MFVideoArea, MFVideoInterlace_Progressive,
};
use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx};
use windows::Win32::System::Com::StructuredStorage::PROPVARIANT;
use windows::Win32::System::Variant::{VARIANT, VARIANT_0, VARIANT_0_0, VARIANT_0_0_0, VT_UI4};
use windows::core::{GUID, HSTRING, Interface};

const VIDEO: u32 = MF_SOURCE_READER_FIRST_VIDEO_STREAM.0 as u32;
const KEYFRAME_SECONDS: u32 = 2;
/// Media Foundation counts time in 100 ns ticks.
const TICKS_PER_SECOND: f64 = 10_000_000.0;

#[derive(Clone, Copy, Debug)]
pub struct EncodeSettings {
    pub bitrate: u32,
}

/// Media Foundation needs COM on the calling thread and the platform started. Both count their
/// starts, so starting again on a thread is harmless.
fn start_media_foundation() -> Result<()> {
    unsafe {
        CoInitializeEx(None, COINIT_MULTITHREADED).ok()?;
        MFStartup(MF_VERSION, MFSTARTUP_FULL)?;
    }
    Ok(())
}

pub fn probe(path: &Path) -> Result<ProbedVideo> {
    unsafe {
        let reader = open_reader(path, None)?;
        let native = reader.GetNativeMediaType(VIDEO, 0).context("the file has no video stream")?;
        let subtype = native.GetGUID(&MF_MT_SUBTYPE)?;
        let codec = match subtype {
            s if s == MFVideoFormat_H264 => ProbedCodec::Known(Codec::H264),
            s if s == MFVideoFormat_HEVC => ProbedCodec::Known(Codec::Hevc),
            _ => ProbedCodec::Other,
        };
        let (width, height) = visible_size(&native)?;
        let (numerator, denominator) = unpack(native.GetUINT64(&MF_MT_FRAME_RATE).context("the video has no frame rate")?);
        Ok(ProbedVideo {
            codec,
            width: u16::try_from(width)?,
            height: u16::try_from(height)?,
            frame_rate: FrameRate { numerator, denominator },
        })
    }
}

/// The part of a `src`-sized picture that fills `dst` without stretching: centred, the overflow cut off.
pub fn cover(src: (u32, u32), dst: (u32, u32), position: f32) -> RECT {
    let (sw, sh) = (src.0 as u64, src.1 as u64);
    let (dw, dh) = (dst.0 as u64, dst.1 as u64);
    let even = |v: u64| (v & !1) as i32;
    let along = |overflow: u64| (overflow as f64 * position.clamp(0.0, 1.0) as f64) as u64;
    if sw * dh > dw * sh {
        let w = sh * dw / dh;
        let left = along(sw - w);
        RECT { left: even(left), top: 0, right: even(left) + even(w), bottom: sh as i32 }
    } else {
        let h = sw * dh / dw;
        let top = along(sh - h);
        RECT { left: 0, top: even(top), right: sw as i32, bottom: even(top) + even(h) }
    }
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

/// How long the video runs, in seconds, when the file says.
pub fn duration(path: &Path) -> Result<Option<f64>> {
    unsafe { Ok(reader_duration(&open_reader(path, None)?)) }
}

unsafe fn reader_duration(reader: &IMFSourceReader) -> Option<f64> {
    unsafe {
        let value = reader.GetPresentationAttribute(MF_SOURCE_READER_MEDIASOURCE.0 as u32, &MF_PD_DURATION).ok()?;
        u64::try_from(&value).ok().map(|ticks| ticks as f64 / TICKS_PER_SECOND)
    }
}

/// The frame showing at `seconds`, as top-down RGB with its size.
pub fn frame_at(path: &Path, seconds: f64) -> Result<(u32, u32, Vec<u8>)> {
    unsafe {
        let mut attributes = None;
        MFCreateAttributes(&mut attributes, 1)?;
        let attributes = attributes.context("MFCreateAttributes returned nothing")?;
        attributes.SetUINT32(&MF_SOURCE_READER_ENABLE_ADVANCED_VIDEO_PROCESSING, 1)?;
        let reader = open_reader(path, Some(&attributes))?;
        let native = reader.GetNativeMediaType(VIDEO, 0).context("the file has no video stream")?;
        let (width, height) = visible_size(&native)?;
        let rate = native.GetUINT64(&MF_MT_FRAME_RATE).context("the video has no frame rate")?;
        reader.SetCurrentMediaType(VIDEO, None, &video_type(&MFVideoFormat_RGB32, (width, height), rate)?).context("no decoder turns this video into RGB")?;
        let target = (seconds.max(0.0) * TICKS_PER_SECOND) as i64;
        reader.SetCurrentPosition(&GUID::zeroed(), &PROPVARIANT::from(target)).context("seeking")?;
        let mut last = None;
        loop {
            let mut flags = 0;
            let mut timestamp = 0;
            let mut sample = None;
            reader.ReadSample(VIDEO, 0, None, Some(&mut flags), Some(&mut timestamp), Some(&mut sample))?;
            if let Some(sample) = sample {
                let reached = timestamp >= target;
                last = Some(sample);
                if reached {
                    break;
                }
            }
            if flags & MF_SOURCE_READERF_ENDOFSTREAM.0 as u32 != 0 {
                break;
            }
        }
        let sample = last.context("the video has no frame there")?;
        let stride = reader.GetCurrentMediaType(VIDEO)?.GetUINT32(&MF_MT_DEFAULT_STRIDE).map_or((width * 4) as i32, |s| s as i32);
        let buffer = sample.ConvertToContiguousBuffer()?;
        let mut data = std::ptr::null_mut();
        let mut len = 0;
        buffer.Lock(&mut data, None, Some(&mut len))?;
        let bytes = std::slice::from_raw_parts(data, len as usize);
        let row = (width * 4) as usize;
        let mut rgb = Vec::with_capacity((width * height * 3) as usize);
        for y in 0..height as usize {
            let source_row = if stride < 0 { height as usize - 1 - y } else { y };
            let start = source_row * stride.unsigned_abs() as usize;
            for pixel in bytes[start..start + row].as_chunks::<4>().0 {
                rgb.extend_from_slice(&[pixel[2], pixel[1], pixel[0]]);
            }
        }
        buffer.Unlock()?;
        Ok((width, height, rgb))
    }
}

/// Decodes `src`, keeps `cut` of it, crops and scales that to fill the panel, and encodes HEVC into the
/// MP4 `dst`. `progress` hears how far it is, 0 to 1, as frames are written.
pub fn transcode(src: &Path, dst: &Path, settings: EncodeSettings, cut: Cut, progress: &dyn Fn(f32)) -> Result<FrameRate> {
    unsafe {
        let mut attributes = None;
        MFCreateAttributes(&mut attributes, 1)?;
        let attributes = attributes.context("MFCreateAttributes returned nothing")?;
        attributes.SetUINT32(&MF_SOURCE_READER_ENABLE_ADVANCED_VIDEO_PROCESSING, 1)?;
        let reader = open_reader(src, Some(&attributes))?;
        let start = (cut.start.max(0.0) * TICKS_PER_SECOND) as i64;
        let end = cut.end.map(|end| (end * TICKS_PER_SECOND) as i64);
        let length = end.map(|end| (end - start) as f64 / TICKS_PER_SECOND).or_else(|| reader_duration(&reader).map(|l| l - cut.start));
        if start > 0 {
            reader.SetCurrentPosition(&GUID::zeroed(), &PROPVARIANT::from(start)).context("seeking to the loop's start")?;
        }

        let native = reader.GetNativeMediaType(VIDEO, 0).context("the file has no video stream")?;
        let display = visible_size(&native)?;
        let rate = native.GetUINT64(&MF_MT_FRAME_RATE).context("the video has no frame rate")?;
        let decoded_type = nv12_type(display, rate)?;
        reader.SetCurrentMediaType(VIDEO, None, &decoded_type).context("no decoder turns this video into NV12")?;
        let decoded = unpack(reader.GetCurrentMediaType(VIDEO)?.GetUINT64(&MF_MT_FRAME_SIZE)?);

        let panel = (PANEL.0 as u32, PANEL.1 as u32);
        let scaler = Scaler::new(decoded, cover(display, panel, cut.crop), panel, rate)?;
        let (writer, stream) = hevc_writer(dst, panel, rate, settings)?;
        writer.BeginWriting()?;

        let started = Instant::now();
        let mut first_time = None;
        let mut frames = 0u64;
        loop {
            let mut flags = 0;
            let mut timestamp = 0;
            let mut sample = None;
            reader.ReadSample(VIDEO, 0, None, Some(&mut flags), Some(&mut timestamp), Some(&mut sample))?;
            if end.is_some_and(|end| timestamp >= end) {
                break;
            }
            if let Some(sample) = sample
                && timestamp >= start
            {
                let first = *first_time.get_or_insert(timestamp);
                sample.SetSampleTime(timestamp - first)?;
                if let Some(length) = length {
                    progress(((timestamp - first) as f64 / TICKS_PER_SECOND / length).clamp(0.0, 1.0) as f32);
                }
                for scaled in scaler.push(&sample)? {
                    writer.WriteSample(stream, &scaled)?;
                    frames += 1;
                }
            }
            if flags & MF_SOURCE_READERF_ENDOFSTREAM.0 as u32 != 0 {
                break;
            }
        }
        for scaled in scaler.drain()? {
            writer.WriteSample(stream, &scaled)?;
            frames += 1;
        }
        writer.Finalize().context("finishing the MP4")?;
        if frames == 0 {
            bail!("{} decoded to no frames", src.display());
        }
        println!("Encoded {frames} frames in {:.1}s", started.elapsed().as_secs_f64());
        let (numerator, denominator) = unpack(rate);
        Ok(FrameRate { numerator, denominator })
    }
}

/// Copies `src`'s picture into the MP4 `dst` without encoding it again. Its sound, its other tracks and
/// its details, such as where it was filmed, are left behind. Each frame's times are worked out here, not
/// passed on as read: Windows 11 24H2 reads an MP4's times through its edit list and 25H2 doesn't, and
/// the MP4 sink drops frames whose decode time it can't trust.
pub fn copy_picture(src: &Path, dst: &Path) -> Result<()> {
    unsafe {
        let mut times = timeline(&presentation_times(src)?).into_iter();
        let reader = open_reader(src, None)?;
        let picture = reader.GetNativeMediaType(VIDEO, 0).context("the file has no video stream")?;
        reader.SetCurrentMediaType(VIDEO, None, &picture)?;
        let url = HSTRING::from(std::path::absolute(dst)?.as_os_str());
        let writer = MFCreateSinkWriterFromURL(&url, None, None).context("creating the MP4")?;
        let stream = writer.AddStream(&picture).context("an MP4 can't hold this video")?;
        writer.SetInputMediaType(stream, &picture, None).context("this video can't be copied")?;
        writer.BeginWriting()?;
        loop {
            let mut flags = 0;
            let mut sample = None;
            reader.ReadSample(VIDEO, 0, None, Some(&mut flags), None, Some(&mut sample))?;
            if let Some(sample) = sample {
                let (shown, decoded) = times.next().context("the video has more frames than it had a moment ago")?;
                sample.SetSampleTime(shown)?;
                sample.SetUINT64(&MFSampleExtension_DecodeTimestamp, decoded as u64)?;
                writer.WriteSample(stream, &sample)?;
            }
            if flags & MF_SOURCE_READERF_ENDOFSTREAM.0 as u32 != 0 {
                break;
            }
        }
        ensure!(times.next().is_none(), "the video has fewer frames than it had a moment ago");
        writer.Finalize().context("finishing the MP4")
    }
}

/// Each frame's presentation time, in the order the frames are stored.
unsafe fn presentation_times(src: &Path) -> Result<Vec<i64>> {
    unsafe {
        let reader = open_reader(src, None)?;
        reader.SetCurrentMediaType(VIDEO, None, &reader.GetNativeMediaType(VIDEO, 0).context("the file has no video stream")?)?;
        let mut times = Vec::new();
        loop {
            let (mut flags, mut time, mut sample) = (0, 0, None);
            reader.ReadSample(VIDEO, 0, None, Some(&mut flags), Some(&mut time), Some(&mut sample))?;
            if sample.is_some() {
                times.push(time);
            }
            if flags & MF_SOURCE_READERF_ENDOFSTREAM.0 as u32 != 0 {
                return Ok(times);
            }
        }
    }
}

/// When to show and when to decode each frame, in storage order, from when each is shown. Decoding starts
/// at 0 and steps through the shown times in order; showing moves later just enough that no frame is
/// shown before it's decoded. However a reader shifted the times, the result is the same.
fn timeline(shown: &[i64]) -> Vec<(i64, i64)> {
    let mut decoded = shown.to_vec();
    decoded.sort_unstable();
    let Some(&first) = decoded.first() else { return Vec::new() };
    let delay = decoded.iter().zip(shown).map(|(d, s)| d - s).max().unwrap_or(0).max(0);
    shown.iter().zip(&decoded).map(|(&s, &d)| (s - first + delay, d - first)).collect()
}

/// The video processor MFT, cropping to `source` and scaling to `out`, in system memory.
struct Scaler {
    transform: IMFTransform,
    out_bytes: u32,
    provides_samples: bool,
}

impl Scaler {
    unsafe fn new(input: (u32, u32), source: RECT, out: (u32, u32), rate: u64) -> Result<Self> {
        unsafe {
            let transform: IMFTransform =
                CoCreateInstance(&CLSID_VideoProcessorMFT, None, CLSCTX_INPROC_SERVER).context("creating the video processor")?;
            transform.SetInputType(0, &nv12_type(input, rate)?, 0).context("video processor input")?;
            transform.SetOutputType(0, &nv12_type(out, rate)?, 0).context("video processor output")?;
            let control: IMFVideoProcessorControl = transform.cast()?;
            control.SetSourceRectangle(Some(&source))?;
            control.SetDestinationRectangle(Some(&RECT { left: 0, top: 0, right: out.0 as i32, bottom: out.1 as i32 }))?;
            transform.ProcessMessage(MFT_MESSAGE_NOTIFY_BEGIN_STREAMING, 0)?;
            let info = transform.GetOutputStreamInfo(0)?;
            Ok(Self {
                transform,
                out_bytes: info.cbSize.max(out.0 * out.1 * 3 / 2),
                provides_samples: info.dwFlags & MFT_OUTPUT_STREAM_PROVIDES_SAMPLES.0 as u32 != 0,
            })
        }
    }

    unsafe fn push(&self, sample: &IMFSample) -> Result<Vec<IMFSample>> {
        unsafe {
            self.transform.ProcessInput(0, sample, 0).context("scaling a frame")?;
            self.collect()
        }
    }

    unsafe fn drain(&self) -> Result<Vec<IMFSample>> {
        unsafe {
            self.transform.ProcessMessage(MFT_MESSAGE_NOTIFY_END_OF_STREAM, 0)?;
            self.transform.ProcessMessage(MFT_MESSAGE_COMMAND_DRAIN, 0)?;
            self.collect()
        }
    }

    unsafe fn collect(&self) -> Result<Vec<IMFSample>> {
        let mut out = Vec::new();
        unsafe {
            loop {
                let provided = if self.provides_samples { None } else { Some(self.blank()?) };
                let mut buffers = [MFT_OUTPUT_DATA_BUFFER {
                    dwStreamID: 0,
                    pSample: ManuallyDrop::new(provided),
                    dwStatus: 0,
                    pEvents: ManuallyDrop::new(None),
                }];
                let mut status = 0;
                let result = self.transform.ProcessOutput(0, &mut buffers, &mut status);
                let [buffer] = &mut buffers;
                let sample = ManuallyDrop::take(&mut buffer.pSample);
                drop(ManuallyDrop::take(&mut buffer.pEvents));
                match result {
                    Ok(()) => out.push(sample.context("the video processor returned no frame")?),
                    Err(e) if e.code() == MF_E_TRANSFORM_NEED_MORE_INPUT => return Ok(out),
                    Err(e) => return Err(e).context("scaling a frame"),
                }
            }
        }
    }

    unsafe fn blank(&self) -> Result<IMFSample> {
        unsafe {
            let sample = MFCreateSample()?;
            sample.AddBuffer(&MFCreateMemoryBuffer(self.out_bytes)?)?;
            Ok(sample)
        }
    }
}

unsafe fn hevc_writer(dst: &Path, size: (u32, u32), rate: u64, settings: EncodeSettings) -> Result<(IMFSinkWriter, u32)> {
    unsafe {
        let mut attributes = None;
        MFCreateAttributes(&mut attributes, 1)?;
        let attributes: IMFAttributes = attributes.context("MFCreateAttributes returned nothing")?;
        attributes.SetUINT32(&MF_READWRITE_ENABLE_HARDWARE_TRANSFORMS, 1)?;
        let url = HSTRING::from(std::path::absolute(dst)?.as_os_str());
        let writer = MFCreateSinkWriterFromURL(&url, None, &attributes).context("creating the MP4")?;

        let (numerator, denominator) = unpack(rate);
        let gop = (numerator * KEYFRAME_SECONDS).div_ceil(denominator.max(1));
        let encoded = video_type(&MFVideoFormat_HEVC, size, rate)?;
        encoded.SetUINT32(&MF_MT_AVG_BITRATE, settings.bitrate)?;
        let stream = writer.AddStream(&encoded).context("this PC has no HEVC encoder")?;
        writer.SetInputMediaType(stream, &nv12_type(size, rate)?, None).context("the HEVC encoder refuses NV12")?;

        let mut codec: Option<ICodecAPI> = None;
        let found = writer.GetServiceForStream(stream, &GUID::zeroed(), &ICodecAPI::IID, (&mut codec as *mut Option<ICodecAPI>).cast());
        if let (Ok(()), Some(codec)) = (found, codec) {
            codec.SetValue(&CODECAPI_AVEncMPVGOPSize, &variant_u32(gop)).context("setting the keyframe interval")?;
            codec.SetValue(&CODECAPI_AVEncCommonMeanBitRate, &variant_u32(settings.bitrate)).context("setting the bitrate")?;
        } else {
            bail!("the HEVC encoder offers no ICodecAPI, so the keyframe interval cannot be set");
        }
        Ok((writer, stream))
    }
}

/// Every use of Media Foundation opens a reader first, so this starts it on the calling thread.
unsafe fn open_reader(path: &Path, attributes: Option<&IMFAttributes>) -> Result<IMFSourceReader> {
    start_media_foundation()?;
    unsafe {
        let url = HSTRING::from(std::path::absolute(path).context("finding the video file")?.as_os_str());
        let reader = MFCreateSourceReaderFromURL(&url, attributes).with_context(|| format!("opening {}", path.display()))?;
        reader.SetStreamSelection(MF_SOURCE_READER_ALL_STREAMS.0 as u32, false)?;
        reader.SetStreamSelection(VIDEO, true)?;
        Ok(reader)
    }
}

unsafe fn nv12_type(size: (u32, u32), rate: u64) -> Result<IMFMediaType> {
    unsafe { video_type(&MFVideoFormat_NV12, size, rate) }
}

unsafe fn video_type(subtype: &GUID, size: (u32, u32), rate: u64) -> Result<IMFMediaType> {
    unsafe {
        let t = MFCreateMediaType()?;
        t.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video)?;
        t.SetGUID(&MF_MT_SUBTYPE, subtype)?;
        t.SetUINT64(&MF_MT_FRAME_SIZE, pack(size))?;
        t.SetUINT64(&MF_MT_FRAME_RATE, rate)?;
        t.SetUINT64(&MF_MT_PIXEL_ASPECT_RATIO, pack((1, 1)))?;
        t.SetUINT32(&MF_MT_INTERLACE_MODE, MFVideoInterlace_Progressive.0 as u32)?;
        Ok(t)
    }
}

/// Encoders pad to whole macroblocks (1080 rows code as 1088); the display aperture holds the picture's real size.
unsafe fn visible_size(media_type: &IMFMediaType) -> Result<(u32, u32)> {
    unsafe {
        let mut area = MFVideoArea::default();
        let bytes = size_of::<MFVideoArea>() as u32;
        match media_type.GetBlob(&MF_MT_MINIMUM_DISPLAY_APERTURE, std::slice::from_raw_parts_mut((&mut area as *mut MFVideoArea).cast(), bytes as usize), None) {
            Ok(()) => Ok((u32::try_from(area.Area.cx)?, u32::try_from(area.Area.cy)?)),
            Err(e) if e.code() == MF_E_ATTRIBUTENOTFOUND => Ok(unpack(media_type.GetUINT64(&MF_MT_FRAME_SIZE)?)),
            Err(e) => Err(e).context("reading the display aperture"),
        }
    }
}

fn pack((high, low): (u32, u32)) -> u64 {
    ((high as u64) << 32) | low as u64
}

fn unpack(value: u64) -> (u32, u32) {
    ((value >> 32) as u32, value as u32)
}

fn variant_u32(value: u32) -> VARIANT {
    VARIANT {
        Anonymous: VARIANT_0 {
            Anonymous: ManuallyDrop::new(VARIANT_0_0 {
                vt: VT_UI4,
                wReserved1: 0,
                wReserved2: 0,
                wReserved3: 0,
                Anonymous: VARIANT_0_0_0 { ulVal: value },
            }),
        },
    }
}

/// Each frame's time and encoded bytes, in the order they're stored.
#[cfg(test)]
pub(crate) fn picture_samples(path: &Path) -> Result<Vec<(i64, Vec<u8>)>> {
    unsafe {
        let reader = open_reader(path, None)?;
        reader.SetCurrentMediaType(VIDEO, None, &reader.GetNativeMediaType(VIDEO, 0)?)?;
        let mut samples = Vec::new();
        loop {
            let (mut flags, mut time, mut sample) = (0, 0, None);
            reader.ReadSample(VIDEO, 0, None, Some(&mut flags), Some(&mut time), Some(&mut sample))?;
            if let Some(sample) = sample {
                let buffer = sample.ConvertToContiguousBuffer()?;
                let (mut data, mut len) = (std::ptr::null_mut(), 0);
                buffer.Lock(&mut data, None, Some(&mut len))?;
                samples.push((time, std::slice::from_raw_parts(data, len as usize).to_vec()));
                buffer.Unlock()?;
            }
            if flags & MF_SOURCE_READERF_ENDOFSTREAM.0 as u32 != 0 {
                return Ok(samples);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decoding_starts_at_zero_and_never_comes_after_showing() {
        // Five frames stored as shown frames 0, 4, 2, 1 and 3: read late by two frames (25H2) or not (24H2)
        let stored = [0, 4, 2, 1, 3];
        let expected = [(20, 0), (60, 10), (40, 20), (30, 30), (50, 40)];
        for start in [20, 0] {
            let shown: Vec<i64> = stored.iter().map(|frame| frame * 10 + start).collect();
            assert_eq!(timeline(&shown), expected, "read from {start}");
        }
        assert_eq!(timeline(&[]), []);
    }

    #[test]
    fn same_aspect_keeps_everything() {
        assert_eq!(cover((3840, 2160), (1920, 1080), 0.5), RECT { left: 0, top: 0, right: 3840, bottom: 2160 });
    }

    #[test]
    fn ultrawide_loses_its_sides() {
        assert_eq!(cover((2560, 1080), (1920, 1080), 0.5), RECT { left: 320, top: 0, right: 2240, bottom: 1080 });
        assert_eq!(cover((2560, 1080), (1920, 1080), 0.0), RECT { left: 0, top: 0, right: 1920, bottom: 1080 });
        assert_eq!(cover((2560, 1080), (1920, 1080), 1.0), RECT { left: 640, top: 0, right: 2560, bottom: 1080 });
    }

    #[test]
    fn tall_video_loses_top_and_bottom_on_even_rows() {
        let r = cover((1080, 1920), (1920, 1080), 0.5);
        assert_eq!((r.left, r.right), (0, 1080));
        assert_eq!(r.bottom - r.top, 606);
        assert_eq!(r.top % 2, 0);
    }
}
