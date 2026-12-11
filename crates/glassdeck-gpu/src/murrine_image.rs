//! Draws an image background into a display buffer with Murrine, once.

use std::mem::ManuallyDrop;
use std::os::fd::BorrowedFd;

use anyhow::{Context, Result};
use murrine::framebuffer::{Area, Image, ImageFormat};
use murrine::pass::{Draw, Pass, Recorder};
use murrine::pipeline::Blending;
use murrine::program::Program;
use murrine::texture::{self, Tables};
use murrine::{Frame, Kbase, LinkedWork};
use glassdeck_proto::compositor::BufferLayout;

use crate::image::Picture;
use crate::murrine_canvas::{PAGE, ROW_ALIGN, STAGE_PAGES, TRANSPARENT, import, run};

/// Draws `picture` over all of the buffer, a half turn round if `turned`, and waits for the GPU. After an
/// error, the GPU may still be using its memory and the buffer, so that memory stays until exit.
pub fn draw(picture: &Picture, (dma_buf, layout): (BorrowedFd, BufferLayout), turned: bool) -> Result<()> {
    let program = Program::parse(
        include_str!("../../../native/glassdeck-shaderc/compiled/image.json"),
        include_bytes!("../../../native/glassdeck-shaderc/compiled/image.vert.bin"),
        include_bytes!("../../../native/glassdeck-shaderc/compiled/image.frag.bin"),
    )?;
    let pixels = picture.rgba_rows(ROW_ALIGN)?;

    let gpu = ManuallyDrop::new(Kbase::open()?);
    let recorder = ManuallyDrop::new(Recorder::new(&gpu, program)?);
    let mut memory = ManuallyDrop::new(gpu.alloc(size_of_val(&pixels.words[..]).div_ceil(PAGE))?);
    memory.write_u32s(0, &pixels.words);
    let source = Image::new(ImageFormat::Rgba8, memory.gpu_address(0), picture.width, picture.height, pixels.stride)?;
    let buffer = ManuallyDrop::new(import(&gpu, &(dma_buf, layout))?);
    let mut frame = ManuallyDrop::new(Frame::new(&gpu, STAGE_PAGES)?);

    let surface = frame.push(&texture::surface(&source)?)?;
    let tables = Tables {
        textures: frame.push_slice(&texture::texture(&source, surface)?)?,
        texture_count: 1,
        samplers: frame.push_slice(&texture::linear_sampler()?)?,
        sampler_count: 1,
    };
    let target = buffer.image();
    let all = Area::all(&target);
    let root = [(target.width() as f32).to_bits(), (target.height() as f32).to_bits(), turned.into(), 0];
    let draws =
        [Draw { viewport: all, scissor: all, blending: Blending::Opaque, tables: Some(tables), root: &root, vertices: 3 }];
    let mut work = LinkedWork::default();
    work.extend(recorder.record(&mut frame, &Pass { image: target, area: all, background: TRANSPARENT, draws: &draws })?.work())?;

    // SAFETY: the jobs only use the memory above and the buffer. None of that memory is freed unless every
    // job has finished.
    unsafe { run(&gpu, &work) }.context("drawing the image")?;

    drop(ManuallyDrop::into_inner(frame));
    drop(ManuallyDrop::into_inner(buffer));
    drop(ManuallyDrop::into_inner(memory));
    drop(ManuallyDrop::into_inner(recorder));
    drop(ManuallyDrop::into_inner(gpu));
    Ok(())
}
