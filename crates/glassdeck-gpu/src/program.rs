//! A canvas drawn with GL: its script, clock and inputs (`CanvasState`) and glassdeck-draw's `GlCanvas`.

use std::time::{Duration, Instant};

use anyhow::Result;
use glassdeck_draw::gl::GlCanvas;
use glassdeck_luau::Print;
use glassdeck_package::CanvasFiles;
use glow::HasContext;

use crate::state::CanvasState;

/// A canvas drawn with GL.
pub struct CanvasProgram {
    pub state: CanvasState,
    gl: GlCanvas,
}

impl CanvasProgram {
    /// `print`: where `keyboard.luau`'s `print` goes, instead of the process's own output. `layout`
    /// places the script's `script.keys`.
    pub fn new(gl: &glow::Context, files: CanvasFiles, print: Option<Print>, layout: glassdeck_layout::Variant) -> Result<Self> {
        Ok(Self { gl: GlCanvas::new(gl, &files)?, state: CanvasState::new(&files, print, layout)? })
    }

    /// Draws a frame if anything changed, and waits for the GPU, so the time returned is the frame's real cost.
    pub fn draw(&mut self, gl: &glow::Context, framebuffer: glow::Framebuffer, size: (u32, u32), seconds: f32) -> Result<Option<Duration>> {
        let started = Instant::now();
        let Some(step) = self.state.step(seconds)? else { return Ok(None) };
        self.gl.draw(gl, Some(framebuffer), size, &step, self.state.inputs())?;
        // SAFETY: the context is current.
        unsafe { gl.finish() };
        Ok(Some(started.elapsed()))
    }

    /// Frees its GL objects, on a context that goes on to draw other things.
    pub fn delete(self, gl: &glow::Context) {
        self.gl.delete(gl);
    }
}
