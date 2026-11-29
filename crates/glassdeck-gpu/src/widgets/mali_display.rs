//! Draws widgets into the display's buffers with our own driver, one redraw at a time.

use std::os::fd::BorrowedFd;
use std::time::Duration;

use anyhow::{Context, Result, ensure};
use drm::buffer::{DrmFourcc, DrmModifier};
use glassdeck_mali::abi::EventCode;
use glassdeck_mali::framebuffer::{Image, ImageFormat};
use glassdeck_mali::{Fence, Imported, Kbase};
use glassdeck_proto::compositor::BufferLayout;

use super::mali::{MaliPainter, Target};
use super::plan::Scene;
use super::rect::Rect;

const FIRST_ATOM: u8 = 1;
/// Longer than any redraw takes, even behind a canvas's
const JOB_WAIT: Duration = Duration::from_secs(1);

struct Buffer {
    target: Target,
    /// Keeps the target's memory
    _memory: Imported<'static>,
}

/// The GPU may still be using its memory, so it's never freed, and nothing can drop it.
pub struct MaliDisplay {
    gpu: &'static Kbase,
    painter: MaliPainter<'static>,
    buffers: [Buffer; 2],
    /// The last atom of the last redraw, whose events haven't been taken
    running: Option<u8>,
}

impl MaliDisplay {
    /// Draws into `buffers`, with the picture `at` a place in both.
    pub fn open(buffers: [(BorrowedFd, BufferLayout); 2], at: Rect) -> Result<&'static mut Self> {
        let gpu: &'static Kbase = Box::leak(Box::new(Kbase::open()?));
        let painter = MaliPainter::new(gpu)?;
        let [first, second] = buffers;
        let buffers = [import(gpu, first, at)?, import(gpu, second, at)?];
        Ok(Box::leak(Box::new(Self { gpu, painter, buffers, running: None })))
    }

    /// Redraws `parts` of the picture in buffer `index`, as `Planner::plan` plans it, once every job
    /// of the last redraw has worked, and lets go of the `unused` bitmaps. The fence is for the new
    /// jobs. After an error there's nothing left to draw with, and the buffers could hold anything.
    pub fn redraw(&'static mut self, index: usize, scenes: &[Scene], parts: &[Rect], unused: &[u64], turned: bool) -> Result<(&'static mut Self, Fence)> {
        ensure!(!parts.is_empty(), "there's nothing to redraw");
        let target = self.buffers.get(index).with_context(|| format!("there's no display buffer {index}"))?.target;
        self.finish().context("the last redraw")?;
        self.painter.forget(unused);
        // SAFETY: `finish` took every event of the last redraw's jobs. Nothing here is ever freed, and
        // only the next redraw touches it, after taking every event of these.
        let work = unsafe { self.painter.record(scenes, parts, turned, &target, FIRST_ATOM) }?;
        let fence_atom = u8::try_from(work.len()).ok().and_then(|jobs| FIRST_ATOM.checked_add(jobs)).context("there are too many jobs")?;
        // SAFETY: as above, and after an error too.
        let fence = unsafe { self.gpu.submit_linked(&work, fence_atom) }?;
        self.running = Some(fence_atom);
        Ok((self, fence))
    }

    /// Waits for the last redraw's jobs, and checks that they all worked.
    fn finish(&mut self) -> Result<()> {
        let Some(last) = self.running.take() else { return Ok(()) };
        let events = (FIRST_ATOM..=last).map(|_| self.gpu.next_event(JOB_WAIT)).collect::<Result<Vec<_>>>()?;
        for event in events {
            ensure!(event.code == EventCode::DONE, "GPU atom {} ended as {:?}", event.atom_number, event.code);
        }
        Ok(())
    }
}

fn import(gpu: &'static Kbase, (dma_buf, layout): (BorrowedFd, BufferLayout), at: Rect) -> Result<Buffer> {
    let BufferLayout { width, height, fourcc, stride, offset, modifier } = layout;
    let linear = modifier == u64::from(DrmModifier::Linear);
    ensure!(fourcc == DrmFourcc::Argb8888 as u32 && linear, "we can only draw into linear ARGB8888 buffers, not {layout:?}");
    ensure!(at.pixels() > 0 && Rect::of_size((width, height)).contains(at), "{at:?} isn't in a {width}x{height} buffer");
    let memory = gpu.import(dma_buf)?;
    let address = memory.gpu_address(offset as usize, stride as usize * height as usize)?;
    let image = Image::new(ImageFormat::Bgra8, address, width, height, stride)?;
    Ok(Buffer { target: Target { image, at }, _memory: memory })
}
