//! Draws the same frames as `canvases`, off-screen with ARM's GL driver, for `canvases` to compare with.
//! It's a run of its own, so the two drivers never share a process.

use std::fs;
use std::path::Path;

use anyhow::{Context, Result, anyhow, ensure};
use glassdeck_gpu::gpu::Gpu;
use glassdeck_gpu::program::{CanvasProgram, input_words, render_size};
use glassdeck_package::{CanvasFiles, Package};
use glow::HasContext;

use crate::canvases::{self, Canvas, FOLDER};

/// The postinst makes this for us, in memory, and deletes it afterwards.
pub const PICTURES: &str = "/run/glassdeck-mali-test";

pub fn run() -> Result<()> {
    let folder = Path::new(FOLDER);
    let gpu = Gpu::open().context("opening the GPU with ARM's driver")?;
    println!("ARM's driver: {}", gpu.renderer_name());
    for name in canvases::names(folder)? {
        let rgb = draw(&gpu.gl, folder, &name).with_context(|| format!("drawing {name} with ARM's driver"))?;
        let path = Path::new(PICTURES).join(format!("{name}.rgb"));
        fs::write(&path, rgb).with_context(|| format!("writing {}", path.display()))?;
        println!("ARM's driver drew {name}");
    }
    Ok(())
}

/// Every frame's picture, in order.
fn draw(gl: &glow::Context, folder: &Path, name: &str) -> Result<Vec<u8>> {
    let frames = Canvas::read(folder, name)?;
    let files = CanvasFiles::read(&Package::open(&folder.join(format!("{name}.deck")))?)?;
    let canvas = files.canvas.clone();
    let size = render_size(canvas.scale);
    ensure!(size == frames.screen.into(), "the deck draws at {size:?}, not {:?}", frames.screen);
    let replay = folder.join(format!("{name}.replay.luau"));
    let script = fs::read_to_string(&replay).with_context(|| format!("reading {}", replay.display()))?;
    let files = CanvasFiles { script: Some(script), messages: None, ..files };
    let mut program = CanvasProgram::new(gl, files, None)?;
    let framebuffer = target(gl, size)?;
    let mut pictures = Vec::new();
    for frame in &frames.frames {
        let drawn = program.draw(gl, framebuffer, size, f32::from_bits(frame.time))?;
        ensure!(drawn.is_some(), "frame {} wasn't drawn", frame.index);
        let inputs = input_words(&canvas, program.inputs())?;
        ensure!(inputs == frame.inputs, "frame {}'s inputs aren't the same bits", frame.index);
        pictures.extend(read_rgb(gl, framebuffer, size)?);
    }
    Ok(pictures)
}

fn read_rgb(gl: &glow::Context, framebuffer: glow::Framebuffer, (width, height): (u32, u32)) -> Result<Vec<u8>> {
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

fn target(gl: &glow::Context, (width, height): (u32, u32)) -> Result<glow::Framebuffer> {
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
