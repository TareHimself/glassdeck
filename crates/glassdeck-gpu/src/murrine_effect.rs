//! A shader effect drawn into the key effect layer's buffers with Murrine. Each part of the layer to
//! redraw is a pass that clears it, then one draw for each press there, cut to where that press draws,
//! with the press in the draw's root. The root and inputs are as `glassdeck_slang::murrine` writes them.

use std::os::fd::BorrowedFd;
use std::time::Duration;

use anyhow::{Context, Result, ensure};
use glassdeck_package::{EffectShaderFiles, InputField};
use glassdeck_proto::compositor::BufferLayout;
use murrine::abi::EventCode;
use murrine::frame::ALIGN;
use murrine::pass::{Draw, Pass, Recorder};
use murrine::pipeline::Blending;
use murrine::program::Program;
use murrine::{Fence, Frame, Kbase};

use crate::murrine_canvas::{FIRST_ATOM, PAGE, STAGE_PAGES, TRANSPARENT};
use crate::program::{PANEL, PressValues, words_of};
use crate::state::{Clock, Values};
use crate::widgets::murrine::area_of;
use crate::widgets::murrine_display::{Buffer, import};
use crate::widgets::rect::Rect;

/// Longer than any redraw takes
const JOB_WAIT: Duration = Duration::from_secs(1);
/// `GdRoot` for an effect: the canvas root's ten words, then the press's seven
const ROOT_WORDS: usize = 17;

/// The GPU may still be using its memory, so it's never freed, and nothing can drop it.
pub struct MurrineEffect {
    gpu: &'static Kbase,
    recorder: Recorder<'static>,
    inputs: Vec<InputField>,
    buffers: Vec<Buffer>,
    frame: Frame<'static>,
    frame_pages: usize,
    /// The last atom of the last redraw, whose events haven't been taken
    running: Option<u8>,
}

impl MurrineEffect {
    /// Draws into `buffers`, with the layer `at` a place in each.
    pub fn open<const N: usize>(files: &EffectShaderFiles, buffers: [(BorrowedFd, BufferLayout); N], at: Rect) -> Result<&'static mut Self> {
        let function = &files.murrine;
        ensure!(function.pilot.is_none(), "an effect's code can't have a pilot, as it draws once for each press");
        let program = Program::parse_with_pilot(&function.json, &function.vertex, &function.fragment, None).context("the effect's code")?;
        let gpu: &'static Kbase = Box::leak(Box::new(Kbase::open()?));
        let recorder = Recorder::new(gpu, program)?;
        let buffers = buffers.into_iter().map(|buffer| import(gpu, buffer, at)).collect::<Result<Vec<_>>>()?;
        let frame = Frame::new(gpu, 1)?;
        Ok(Box::leak(Box::new(Self { gpu, recorder, inputs: files.inputs.clone(), buffers, frame, frame_pages: 1, running: None })))
    }

    /// Redraws `parts` of buffer `index`: each cleared, then each of `presses` in it drawn, cut to its
    /// area. The fence is for the new jobs, and `finish` checks that they worked. After an error there's
    /// nothing left to draw with, and the buffers could hold anything.
    pub fn redraw(
        &'static mut self,
        index: usize,
        presses: &[(Rect, PressValues)],
        parts: &[Rect],
        clock: Clock,
        values: &Values,
        turned: bool,
    ) -> Result<(&'static mut Self, Fence)> {
        ensure!(!parts.is_empty(), "there's nothing to redraw");
        let target = self.buffers.get(index).with_context(|| format!("there's no display buffer {index}"))?.target;
        self.check_jobs().context("the last redraw")?;
        let words = words_of(&self.inputs, values)?;
        let draws: usize = parts.iter().map(|&part| presses.iter().filter(|(at, _)| at.intersection(part).is_some()).count()).sum();
        let pages = (words.len() * 4).div_ceil(PAGE).max(1) + (parts.len() + draws) * STAGE_PAGES;
        if pages > self.frame_pages {
            self.frame = Frame::new(self.gpu, pages)?;
            self.frame_pages = pages;
        } else {
            // SAFETY: `check_jobs` took every event of the last redraw's jobs.
            unsafe { self.frame.reset() };
        }
        let inputs = self.frame.push_slice(&words)?.address();
        ensure!(inputs.is_multiple_of(ALIGN as u64), "the inputs are at {inputs:#x}, which isn't aligned to {ALIGN}");

        let size = (target.at.w, target.at.h);
        let in_image = |rect: Rect| {
            let rect = if turned { rect.turned(size) } else { rect };
            area_of(&target.image, Rect { x: target.at.x + rect.x, y: target.at.y + rect.y, ..rect })
        };
        let mut work = Vec::new();
        for &part in parts {
            let shown: Vec<(Rect, [u32; ROOT_WORDS])> =
                presses.iter().filter_map(|(at, press)| at.intersection(part).map(|cut| (cut, root(inputs, clock, size, turned, press)))).collect();
            let draws = shown
                .iter()
                .map(|(cut, root)| {
                    Ok(Draw { viewport: in_image(Rect::of_size(size))?, scissor: in_image(*cut)?, blending: Blending::Premultiplied, tables: None, root, vertices: 3 })
                })
                .collect::<Result<Vec<_>>>()?;
            let recorded = self.recorder.record(&mut self.frame, &Pass { image: target.image, area: in_image(part)?, background: TRANSPARENT, draws: &draws })?;
            let atom = u8::try_from(work.len()).ok().and_then(|used| FIRST_ATOM.checked_add(used)).filter(|&atom| atom < u8::MAX);
            work.extend(recorded.work(atom.context("there are too many parts to redraw for the atoms left")?));
        }
        let fence_atom = u8::try_from(work.len()).ok().and_then(|jobs| FIRST_ATOM.checked_add(jobs)).context("there are too many jobs")?;
        // SAFETY: the jobs only use this effect's memory, which is never freed, and the buffer's; nothing
        // touches either until `check_jobs` has taken their events.
        let fence = unsafe { self.gpu.submit_linked(&work, fence_atom) }?;
        self.running = Some(fence_atom);
        Ok((self, fence))
    }

    /// Waits for the last redraw's jobs, and checks that they all worked.
    pub fn finish(&'static mut self) -> Result<&'static mut Self> {
        self.check_jobs()?;
        Ok(self)
    }

    fn check_jobs(&mut self) -> Result<()> {
        let Some(last) = self.running.take() else { return Ok(()) };
        let events = (FIRST_ATOM..=last).map(|_| self.gpu.next_event(JOB_WAIT)).collect::<Result<Vec<_>>>()?;
        for event in events {
            ensure!(event.code == EventCode::DONE, "GPU atom {} ended as {:?}", event.atom_number, event.code);
        }
        Ok(())
    }
}

/// `GdRoot` in `glassdeck_slang::murrine`, with a press.
fn root(inputs: u64, clock: Clock, (width, height): (u32, u32), turned: bool, press: &PressValues) -> [u32; ROOT_WORDS] {
    [
        inputs as u32,
        (inputs >> 32) as u32,
        clock.seconds.to_bits(),
        clock.delta.to_bits(),
        clock.index,
        (width as f32).to_bits(),
        (height as f32).to_bits(),
        PANEL.0.to_bits(),
        PANEL.1.to_bits(),
        turned.into(),
        press.key_index,
        press.key_center[0].to_bits(),
        press.key_center[1].to_bits(),
        press.key_size[0].to_bits(),
        press.key_size[1].to_bits(),
        press.age.to_bits(),
        press.released.to_bits(),
    ]
}
