//! Draws widgets into the display's buffers with Murrine, one redraw at a time.

use std::os::fd::BorrowedFd;
use std::time::Duration;

use anyhow::{Context, Result, ensure};
use drm::buffer::{DrmFourcc, DrmModifier};
use murrine::framebuffer::{Image, ImageFormat};
use murrine::{Fence, Imported, Kbase, LinkedWork, Running};
pub use murrine::take_unfreed;
use glassdeck_proto::compositor::BufferLayout;

use super::murrine::{MurrinePainter, Target};
use super::plan::Scene;
use super::rect::Rect;

/// Longer than any redraw takes, even behind a canvas's
const JOB_WAIT: Duration = Duration::from_secs(1);

pub(crate) struct Buffer {
    pub(crate) target: Target,
    /// Keeps the target's memory
    _memory: Imported<'static>,
}

/// The GPU may still be using its memory, so it's never freed, and nothing can drop it.
pub struct MurrineDisplay {
    gpu: &'static Kbase,
    painter: MurrinePainter<'static>,
    buffers: Vec<Buffer>,
    /// The last redraw's jobs, until their events are taken
    running: Option<Running<'static>>,
}

impl MurrineDisplay {
    /// Draws into `buffers`, with the picture `at` a place in both.
    pub fn open<const N: usize>(buffers: [(BorrowedFd, BufferLayout); N], at: Rect) -> Result<&'static mut Self> {
        let gpu: &'static Kbase = Box::leak(Box::new(Kbase::open()?));
        let painter = MurrinePainter::new(gpu)?;
        let buffers = buffers.into_iter().map(|buffer| import(gpu, buffer, at)).collect::<Result<Vec<_>>>()?;
        Ok(Box::leak(Box::new(Self { gpu, painter, buffers, running: None })))
    }

    /// Redraws `parts` of the picture in buffer `index`, as `Planner::plan` plans it, once every job
    /// of the last redraw has worked, and lets go of the `unused` bitmaps. The fence is for the new
    /// jobs, and `finish` checks that they worked. After an error there's nothing left to draw with,
    /// and the buffers could hold anything.
    pub fn redraw(&'static mut self, index: usize, scenes: &[Scene], parts: &[Rect], unused: &[u64], turned: bool) -> Result<(&'static mut Self, Fence)> {
        ensure!(!parts.is_empty(), "there's nothing to redraw");
        let target = self.buffers.get(index).with_context(|| format!("there's no display buffer {index}"))?.target;
        self.check_jobs().context("the last redraw")?;
        self.painter.forget(unused);
        // SAFETY: `check_jobs` took every event of the last redraw's jobs. Nothing here is ever freed, and
        // only the next redraw touches it, after every event of these has been taken.
        let mut work = LinkedWork::default();
        work.extend(unsafe { self.painter.record(scenes, parts, turned, &target) }?)?;
        // SAFETY: as above, and after an error too.
        let (fence, running) = unsafe { self.gpu.submit_linked(&work) }?;
        self.running = Some(running);
        Ok((self, fence))
    }

    /// Whether the last redraw's jobs haven't been checked yet.
    pub fn is_unchecked(&self) -> bool {
        self.running.is_some()
    }

    /// Waits for the last redraw's jobs, and checks that they all worked. It hardly waits once their
    /// fence has signalled. After an error, it's the same as for `redraw`.
    pub fn finish(&'static mut self) -> Result<&'static mut Self> {
        self.check_jobs()?;
        Ok(self)
    }

    fn check_jobs(&mut self) -> Result<()> {
        self.running.take().map_or(Ok(()), |running| running.finish(JOB_WAIT))
    }
}

pub(crate) fn import(gpu: &'static Kbase, (dma_buf, layout): (BorrowedFd, BufferLayout), at: Rect) -> Result<Buffer> {
    let BufferLayout { width, height, fourcc, stride, offset, modifier } = layout;
    let linear = modifier == u64::from(DrmModifier::Linear);
    ensure!(fourcc == DrmFourcc::Argb8888 as u32 && linear, "we can only draw into linear ARGB8888 buffers, not {layout:?}");
    ensure!(at.pixels() > 0 && Rect::of_size((width, height)).contains(at), "{at:?} isn't in a {width}x{height} buffer");
    let memory = gpu.import(dma_buf)?;
    let address = memory.gpu_address(offset as usize, stride as usize * height as usize)?;
    let image = Image::new(ImageFormat::Bgra8, address, width, height, stride)?;
    Ok(Buffer { target: Target { image, at }, _memory: memory })
}
