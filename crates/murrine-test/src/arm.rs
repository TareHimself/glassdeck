//! Draws the same frames as `canvases`, off-screen with ARM's GL driver, for `canvases` to compare with.
//! It's a run of its own, so the two drivers never share a process.

use std::fs;
use std::path::Path;

use anyhow::{Context, Result, anyhow, ensure};
use glassdeck_gpu::gpu::{BufferFormat, Gpu};
use glassdeck_gpu::program::{CanvasProgram, input_words};
use glow::HasContext;

use crate::canvases::{self, FOLDER, Replay};

/// The postinst makes this for us, in memory, and deletes it afterwards.
pub const PICTURES: &str = "/run/murrine-test";

pub fn run() -> Result<()> {
    let folder = Path::new(FOLDER);
    let gpu = Gpu::open().context("opening the GPU with ARM's driver")?;
    println!("ARM's driver: {}", gpu.renderer_name());
    afbc(&gpu);
    for name in canvases::names(folder)? {
        let rgb = draw(&gpu.gl, folder, &name).with_context(|| format!("drawing {name} with ARM's driver"))?;
        let path = Path::new(PICTURES).join(format!("{name}.rgb"));
        fs::write(&path, rgb).with_context(|| format!("writing {}", path.display()))?;
        println!("ARM's driver drew {name}");
    }
    Ok(())
}

/// The compressed (AFBC) layouts the display's video layer takes for RGB, from display-test
const ARM_AFBC: u64 = 0x08 << 56;
const BLOCK_16X16: u64 = 1;
const YTR: u64 = 1 << 4;
const SPARSE: u64 = 1 << 6;
const LAYOUTS: [(u64, &str); 4] = [
    (ARM_AFBC | BLOCK_16X16, "AFBC 16x16"),
    (ARM_AFBC | BLOCK_16X16 | SPARSE, "AFBC 16x16, sparse"),
    (ARM_AFBC | BLOCK_16X16 | YTR, "AFBC 16x16, YTR"),
    (ARM_AFBC | BLOCK_16X16 | YTR | SPARSE, "AFBC 16x16, YTR, sparse"),
];
const SIZE: (u32, u32) = (1920, 1080);

/// Whether ARM's driver can draw into each compressed layout the video layer takes, which a canvas
/// would need to go on it. Only prints: it's a question, not a check that fails.
fn afbc(gpu: &Gpu) {
    for (format, name) in [(BufferFormat::Xrgb8888, "XR24"), (BufferFormat::Argb8888, "AR24")] {
        for (modifier, layout) in LAYOUTS {
            match afbc_layout(gpu, format, modifier) {
                Ok(()) => println!("AFBC with ARM's driver, {name} {layout}: YES, drawn, read back right, and the display takes it"),
                Err(e) => println!("AFBC with ARM's driver, {name} {layout}: no: {e:#}"),
            }
        }
    }
}

/// Left half green, right half red, read back through GL, then handed to the display driver.
fn afbc_layout(gpu: &Gpu, format: BufferFormat, modifier: u64) -> Result<()> {
    let target = gpu.target_with_modifiers(SIZE.0, SIZE.1, format, &[modifier])?;
    ensure!(target.layout.modifier == modifier, "the allocator picked {:#x} instead", target.layout.modifier);
    let gl = &gpu.gl;
    // SAFETY: the context is current, and the framebuffer is live and this size.
    unsafe {
        gl.bind_framebuffer(glow::FRAMEBUFFER, Some(target.framebuffer));
        gl.viewport(0, 0, SIZE.0 as i32, SIZE.1 as i32);
        gl.clear_color(1.0, 0.0, 0.0, 1.0);
        gl.clear(glow::COLOR_BUFFER_BIT);
        gl.enable(glow::SCISSOR_TEST);
        gl.scissor(0, 0, SIZE.0 as i32 / 2, SIZE.1 as i32);
        gl.clear_color(0.0, 1.0, 0.0, 1.0);
        gl.clear(glow::COLOR_BUFFER_BIT);
        gl.disable(glow::SCISSOR_TEST);
        gl.finish();
        let error = gl.get_error();
        ensure!(error == glow::NO_ERROR, "GL error {error:#x} while drawing");
    }
    let rgb = read_rgb(gl, target.framebuffer, SIZE)?;
    let at = |x: u32, y: u32| {
        let i = ((y * SIZE.0 + x) * 3) as usize;
        [rgb[i], rgb[i + 1], rgb[i + 2]]
    };
    for y in [0, SIZE.1 / 2, SIZE.1 - 1] {
        ensure!(at(10, y) == [0, 255, 0] && at(SIZE.0 - 10, y) == [255, 0, 0], "read back {:?} and {:?} at row {y}", at(10, y), at(SIZE.0 - 10, y));
    }
    gpu.display_wraps(&target)
}

/// Every frame's picture, in order.
fn draw(gl: &glow::Context, folder: &Path, name: &str) -> Result<Vec<u8>> {
    let Replay { files, frames, .. } = Replay::read(folder, name)?;
    let canvas = files.canvas.clone();
    let size = frames.screen.into();
    let mut program = CanvasProgram::new(gl, files, None)?;
    let framebuffer = target(gl, size)?;
    let mut pictures = Vec::new();
    for frame in &frames.frames {
        let drawn = program.draw(gl, framebuffer, size, f32::from_bits(frame.time))?;
        ensure!(drawn.is_some(), "frame {} wasn't drawn", frame.index);
        let inputs = input_words(&canvas, program.state.inputs())?;
        ensure!(inputs == frame.inputs, "frame {}'s inputs aren't the same bits", frame.index);
        pictures.extend(read_rgb(gl, framebuffer, size)?);
    }
    Ok(pictures)
}

pub fn read_rgb(gl: &glow::Context, framebuffer: glow::Framebuffer, (width, height): (u32, u32)) -> Result<Vec<u8>> {
    let mut rgba = vec![0; (width * height * 4) as usize];
    // SAFETY: the context is current, and the framebuffer is live and this size.
    unsafe {
        gl.bind_framebuffer(glow::FRAMEBUFFER, Some(framebuffer));
        let into = glow::PixelPackData::Slice(Some(&mut rgba));
        gl.read_pixels(0, 0, width as i32, height as i32, glow::RGBA, glow::UNSIGNED_BYTE, into);
        let error = gl.get_error();
        ensure!(error == glow::NO_ERROR, "GL error {error:#x}");
    }
    Ok(rgba.as_chunks::<4>().0.iter().flat_map(|&[r, g, b, _]| [r, g, b]).collect())
}

pub fn target(gl: &glow::Context, (width, height): (u32, u32)) -> Result<glow::Framebuffer> {
    // SAFETY: the context is current, and completeness is checked.
    unsafe {
        let colour = gl.create_renderbuffer().map_err(|e| anyhow!("creating a renderbuffer: {e}"))?;
        gl.bind_renderbuffer(glow::RENDERBUFFER, Some(colour));
        gl.renderbuffer_storage(glow::RENDERBUFFER, glow::RGBA8, width as i32, height as i32);
        let framebuffer = gl.create_framebuffer().map_err(|e| anyhow!("creating a framebuffer: {e}"))?;
        gl.bind_framebuffer(glow::FRAMEBUFFER, Some(framebuffer));
        gl.framebuffer_renderbuffer(glow::FRAMEBUFFER, glow::COLOR_ATTACHMENT0, glow::RENDERBUFFER, Some(colour));
        let status = gl.check_framebuffer_status(glow::FRAMEBUFFER);
        ensure!(status == glow::FRAMEBUFFER_COMPLETE, "the framebuffer isn't complete ({status:#x})");
        Ok(framebuffer)
    }
}
