//! A canvas the host draws as the keyboard's background. Its script runs on the keyboard, which sends
//! each frame's clock and changed inputs; a source worker draws them with the canvas's shaders and
//! encodes the pictures, which the keyboard shows as its background.

use std::path::Path;
use std::sync::mpsc::{Receiver, RecvTimeoutError, SyncSender};
use std::time::Duration;

use anyhow::{Context, Result};
use glassdeck_capture::both;
use glassdeck_capture::gpu::{self, GpuEncoder};
use glassdeck_capture::pipeline::{EncoderSettings, FrameSource, Produced, Timing, VideoFormat, stop_requested};
use glassdeck_draw::gl::GlCanvas;
use glassdeck_draw::{Values, render_size};
use glassdeck_gpu::host_frame::step_of;
use glassdeck_gpu::offscreen::Offscreen;
use glassdeck_package::{Board, CanvasFiles};
use glassdeck_proto::{CanvasFrame, Codec, unix_micros};
use windows::Win32::Graphics::Direct3D11::{
    D3D11_BIND_RENDER_TARGET, D3D11_BIND_SHADER_RESOURCE, D3D11_TEXTURE2D_DESC, D3D11_USAGE_DEFAULT, ID3D11Device, ID3D11DeviceContext,
    ID3D11Texture2D,
};
use windows::Win32::Graphics::Dxgi::Common::{DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_SAMPLE_DESC};

/// A still canvas sends no frames, so its last picture goes again this often: the keyboard takes a
/// silence of half a second as the host having stopped.
const REPEAT_EVERY: Duration = Duration::from_millis(250);
/// HEVC: fewer bits for the same picture, and the RK3566 decodes it faster
const CODEC: Codec = Codec::Hevc;
const MBPS: u32 = 15;
const OPAQUE: u32 = 0xFF00_0000;

pub struct HostCanvasSource {
    files: CanvasFiles,
    frames: Receiver<CanvasFrame>,
    size: (u32, u32),
}

impl HostCanvasSource {
    pub fn open(board: &Path, frames: Receiver<CanvasFrame>) -> Result<Self> {
        let files = CanvasFiles::read(&Board::open(board).with_context(|| format!("opening the canvas {}", board.display()))?)?;
        let size = render_size(files.canvas.scale);
        Ok(Self { files, frames, size })
    }
}

impl FrameSource for HostCanvasSource {
    fn format(&self) -> VideoFormat {
        VideoFormat { codec: CODEC, width: self.size.0 as u16, height: self.size.1 as u16 }
    }

    fn timing(&self) -> Timing {
        Timing::Live
    }

    /// Draws once every input has a value, then whenever a frame comes; frames that came while it drew
    /// are drawn as one.
    fn run(self: Box<Self>, out: SyncSender<Produced>) -> Result<()> {
        let Self { files, frames, size } = *self;
        let offscreen = Offscreen::new(size)?;
        let mut canvas = GlCanvas::new(&offscreen.gl, &files)?;
        let (device, context) = gpu::create_device()?;
        let texture = bgra_texture(&device, size)?;
        let rate = files.canvas.frame_rate;
        let settings = EncoderSettings {
            width: size.0,
            height: size.1,
            codec: CODEC,
            fps: rate,
            bitrate: MBPS * 1_000_000,
            keyframe_every: rate * 2,
            vbv_frames: None,
        };
        let mut encoder = GpuEncoder::start(&device, &context, settings, size, out)?;
        println!("Drawing the canvas on {} at {}x{}", offscreen.renderer_name(), size.0, size.1);
        let mut draw_until_stopped = || -> Result<()> {
            let mut values = Values::new();
            let mut drawn = false;
            while !stop_requested() {
                let frame = match frames.recv_timeout(REPEAT_EVERY) {
                    Ok(first) => frames.try_iter().fold(first, CanvasFrame::then),
                    Err(RecvTimeoutError::Timeout) => {
                        if drawn {
                            encoder.submit(&texture, unix_micros())?;
                        }
                        continue;
                    }
                    Err(RecvTimeoutError::Disconnected) => break,
                };
                let step = step_of(&files.canvas.inputs, &frame)?;
                values.extend(step.changes.clone());
                if values.len() < files.canvas.inputs.len() {
                    continue;
                }
                canvas.draw(&offscreen.gl, Some(offscreen.framebuffer()), size, &step, &values)?;
                let pixels: Vec<u32> = offscreen.read_rgb().into_iter().map(|pixel| pixel | OPAQUE).collect();
                upload(&context, &texture, &pixels, size.0);
                encoder.submit(&texture, unix_micros())?;
                drawn = true;
            }
            Ok(())
        };
        both(draw_until_stopped(), encoder.finish())
    }
}

fn bgra_texture(device: &ID3D11Device, (width, height): (u32, u32)) -> Result<ID3D11Texture2D> {
    let desc = D3D11_TEXTURE2D_DESC {
        Width: width,
        Height: height,
        MipLevels: 1,
        ArraySize: 1,
        Format: DXGI_FORMAT_B8G8R8A8_UNORM,
        SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
        Usage: D3D11_USAGE_DEFAULT,
        BindFlags: (D3D11_BIND_RENDER_TARGET.0 | D3D11_BIND_SHADER_RESOURCE.0) as u32,
        CPUAccessFlags: 0,
        MiscFlags: 0,
    };
    let mut texture = None;
    // SAFETY: the description and out parameter live through the call.
    unsafe { device.CreateTexture2D(&desc, None, Some(&mut texture)) }.context("creating the canvas's texture")?;
    texture.context("CreateTexture2D returned nothing")
}

/// `pixels` are 0RGB words, which are BGRA bytes in memory.
fn upload(context: &ID3D11DeviceContext, texture: &ID3D11Texture2D, pixels: &[u32], width: u32) {
    // SAFETY: `pixels` covers the whole texture, row after row of `width` pixels.
    unsafe { context.UpdateSubresource(texture, 0, None, pixels.as_ptr().cast(), width * 4, 0) };
}
