//! The key effect layer's drawing, with Murrine, on a layer `scale` times the panel's size: the ring and
//! scripted effects as shapes, or a shader. glassdeck-gpu's key effect process draws with it, and
//! murrine-test times it.

use std::os::fd::BorrowedFd;
use std::path::Path;
use std::time::{Duration, Instant};

use anyhow::{Context, Result};
use fontdue::Font;
use glassdeck_draw::Clock;
use glassdeck_package::{Board, EffectArea, EffectProgram, EffectShaderFiles};
use glassdeck_proto::compositor::BufferLayout;
use glassdeck_widget::Drawn;

use crate::key_effects::{KeyEffect, Lifetime, Presses, draw_presses, drawing_area, press_values, shader_lifetime};
use crate::murrine_effect::MurrineEffect;
use crate::state::{CanvasState, ScriptSetup};
use crate::widgets::murrine_display::MurrineDisplay;
use crate::widgets::rect::Rect;
use crate::widgets::screen::Screen;

/// Longer than any key effect frame takes to draw
pub const FENCE_WAIT: Duration = Duration::from_secs(1);

/// What draws the key effect layer: shapes for the ring and scripts, or a shader.
#[expect(clippy::large_enum_variant, reason = "only one is in use at a time")]
pub enum LayerEffect {
    Shapes { effect: KeyEffect, scale: f32 },
    Shader { files: EffectShaderFiles, scale: f32, script: ScriptSetup },
}

impl LayerEffect {
    /// `font`: what a script effect draws text with, read only for one.
    pub fn open(board: &Path, script: ScriptSetup, scale: f32, font: impl FnOnce() -> Result<&'static Font>) -> Result<Self> {
        let package = Board::open(board)?;
        if package.manifest().effect().map(|details| details.program) == Some(EffectProgram::Shader) {
            return Ok(Self::Shader { files: EffectShaderFiles::read(&package)?, scale, script });
        }
        drop(package);
        Ok(Self::Shapes { effect: KeyEffect::scripted(board, script.layout, script.print, font()?)?, scale })
    }

    /// The ring, drawn when the theme has no key effect.
    pub fn built_in(scale: f32) -> Self {
        Self::Shapes { effect: KeyEffect::BuiltIn, scale }
    }
}

/// What draws the layer, and the GPU work it does that with. Each Murrine one is taken while it
/// redraws and put back once that's worked.
#[expect(clippy::large_enum_variant, reason = "only one is in use at a time")]
pub enum Painter {
    Shapes { effect: KeyEffect, scale: f32, murrine: Option<&'static mut MurrineDisplay> },
    Shader { area: EffectArea, linger: f32, scale: f32, state: CanvasState, started: Instant, clock: Clock, murrine: Option<&'static mut MurrineEffect> },
}

/// One of the layer's buffers, `size` big, and the parts of it to redraw.
pub struct StaleBuffer<'a> {
    pub index: usize,
    pub stale: &'a [Rect],
    pub size: (u32, u32),
    /// The panel is mounted upside down
    pub turned: bool,
}

impl Painter {
    pub fn open<const N: usize>(effect: LayerEffect, buffers: [(BorrowedFd, BufferLayout); N], size: (u32, u32)) -> Result<Self> {
        Ok(match effect {
            LayerEffect::Shapes { effect, scale } => Self::Shapes { effect, scale, murrine: Some(MurrineDisplay::open(buffers, Rect::of_size(size))?) },
            LayerEffect::Shader { files, scale, script } => Self::Shader {
                area: files.details.area,
                linger: files.details.linger,
                scale,
                state: CanvasState::for_effect(&files, script.print, script.layout)?,
                started: Instant::now(),
                clock: Clock { seconds: 0.0, delta: 0.0, index: 0 },
                murrine: Some(MurrineEffect::open(&files, buffers, Rect::of_size(size))?),
            },
        })
    }

    pub fn lifetime(&self) -> Lifetime {
        match self {
            Self::Shapes { effect, .. } => effect.lifetime(),
            Self::Shader { linger, .. } => shader_lifetime(*linger),
        }
    }

    /// Options from the effect's host half, for its script.
    pub fn deliver_options(&self, payload: &[u8]) -> Result<()> {
        match self {
            Self::Shapes { effect, .. } => effect.deliver_options(payload),
            Self::Shader { state, .. } => state.deliver_options(payload),
        }
    }

    /// A message from the effect's host half, for its script.
    pub fn deliver_message(&self, message: u16, payload: &[u8]) -> Result<()> {
        match self {
            Self::Shapes { effect, .. } => effect.deliver_message(message, payload),
            Self::Shader { state, .. } => state.deliver_message(message, payload),
        }
    }

    /// Key `key`, from 0 in the layout's order, went down or came up, for the effect's script.
    pub fn deliver_key(&self, key: u16, down: bool) -> Result<()> {
        match self {
            Self::Shapes { effect, .. } => effect.deliver_key(key, down),
            Self::Shader { state, .. } => state.deliver_key(key, down),
        }
    }

    /// Runs the effect script's timers that are due, between frames too.
    pub fn run_due_timers(&self, now: Instant) -> Result<()> {
        match self {
            Self::Shapes { effect, .. } => effect.run_due_timers(now),
            Self::Shader { state, .. } => state.run_due_timers(now),
        }
    }

    pub fn next_timer(&self) -> Option<Instant> {
        match self {
            Self::Shapes { effect, .. } => effect.next_timer(),
            Self::Shader { state, .. } => state.next_timer(),
        }
    }

    pub fn kind(&self) -> &'static str {
        match self {
            Self::Shapes { effect: KeyEffect::BuiltIn, .. } => "the built-in key effect",
            Self::Shapes { effect: KeyEffect::Scripted { .. }, .. } => "a scripted key effect",
            Self::Shader { .. } => "a shader key effect",
        }
    }

    /// Puts each live press on its layer of `screen`, so what changed is redrawn, and lets go of
    /// presses whose effect has finished.
    pub fn place(&mut self, presses: &mut Presses, screen: &mut Screen, now: Instant, size: (u32, u32)) -> Result<()> {
        match self {
            Self::Shapes { effect, scale, .. } => draw_presses(effect, presses, screen, now, size, *scale),
            Self::Shader { area, scale, .. } => {
                for (layer, press) in presses.iter() {
                    match drawing_area(*area, press, size, *scale) {
                        Some((at, _)) => screen.put(layer, at, Drawn::Scene(Vec::new()))?,
                        None => screen.remove(layer),
                    }
                }
                Ok(())
            }
        }
    }

    /// Redraws what's stale in `buffer`, and waits for the GPU.
    pub fn redraw(&mut self, screen: &mut Screen, presses: &Presses, now: Instant, buffer: &StaleBuffer) -> Result<()> {
        let &StaleBuffer { index, stale, size, turned } = buffer;
        const PUT_BACK: &str = "the painter is put back after every redraw that works";
        match self {
            Self::Shapes { murrine, .. } => {
                let unused = screen.take_unused();
                let (drawn, fence) = murrine.take().expect(PUT_BACK).redraw(index, &screen.scenes(), stale, &unused, turned)?;
                fence.wait(FENCE_WAIT).context("waiting for a key effect frame")?;
                *murrine = Some(drawn.finish()?);
            }
            Self::Shader { area, scale, state, started, clock, murrine, .. } => {
                if let Some(step) = state.step(now.saturating_duration_since(*started).as_secs_f32())? {
                    *clock = step.clock;
                }
                let drawn: Vec<_> = presses.iter().filter_map(|(_, press)| drawing_area(*area, press, size, *scale).map(|(at, _)| (at, press_values(press, now)))).collect();
                let (done, fence) = murrine.take().expect(PUT_BACK).redraw(index, &drawn, stale, *clock, state.inputs(), turned)?;
                fence.wait(FENCE_WAIT).context("waiting for a key effect frame")?;
                *murrine = Some(done.finish()?);
            }
        }
        Ok(())
    }
}
