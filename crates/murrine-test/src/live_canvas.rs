//! Canvases drawn as glassdeck-gpu draws them, off-screen, and read back to compare.

use anyhow::Result;
use glassdeck_gpu::gpu::{BufferFormat, Gpu};
use glassdeck_gpu::live::{Buffers, GpuDriver, LiveCanvas};
use glassdeck_gpu::state::ScriptSetup;
use glassdeck_draw::render_size;
use glassdeck_package::{Board, CanvasFiles};
use glow::HasContext;

use crate::arm;

pub const BUFFERS: usize = 3;
pub const START: f32 = 10.0;
pub const FRAME_SECONDS: f32 = 1.0 / 30.0;

/// Reads display buffers through a copy in ordinary memory, as the CPU may read them slowly.
pub struct Reader {
    copy: glow::Framebuffer,
    size: (u32, u32),
}

impl Reader {
    pub fn new(gpu: &Gpu, size: (u32, u32)) -> Result<Self> {
        Ok(Self { copy: arm::target(&gpu.gl, size)?, size })
    }

    pub fn read(&self, gpu: &Gpu, shown: glow::Framebuffer) -> Result<Vec<u8>> {
        let (gl, width, height) = (&gpu.gl, self.size.0 as i32, self.size.1 as i32);
        // SAFETY: the context is current, and both framebuffers are its own, live and this size.
        unsafe {
            gl.bind_framebuffer(glow::READ_FRAMEBUFFER, Some(shown));
            gl.bind_framebuffer(glow::DRAW_FRAMEBUFFER, Some(self.copy));
            gl.blit_framebuffer(0, 0, width, height, 0, 0, width, height, glow::COLOR_BUFFER_BIT, glow::NEAREST);
        }
        arm::read_rgb(gl, self.copy, self.size)
    }
}

pub fn open(gpu: &Gpu, package: &Board, turned: bool, driver: GpuDriver) -> Result<LiveCanvas> {
    let size = render_size(CanvasFiles::read(package)?.canvas.scale);
    let targets = (0..BUFFERS).map(|_| gpu.target(size.0, size.1, BufferFormat::Xrgb8888)).collect::<Result<Vec<_>>>()?;
    LiveCanvas::new(gpu, package, Buffers::Linear(targets), size, turned, driver, ScriptSetup { layout: glassdeck_layout::Variant::Ansi, print: std::rc::Rc::new(|text| println!("keyboard.luau: {text}")) })
}
