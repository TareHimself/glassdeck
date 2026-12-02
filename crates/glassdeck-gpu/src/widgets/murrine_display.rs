//! Draws widgets into the display's buffers with Murrine, one redraw at a time.

use std::os::fd::BorrowedFd;
use std::time::Duration;

use anyhow::{Context, Result, bail, ensure};
use drm::buffer::{DrmFourcc, DrmModifier};
use murrine::abi::EventCode;
use murrine::framebuffer::{Image, ImageFormat};
use murrine::{Fence, Imported, Kbase};
use glassdeck_proto::compositor::BufferLayout;

use super::murrine::{MurrinePainter, Target};
use super::owed::Owed;
use super::plan::Scene;
use super::rect::Rect;

const FIRST_ATOM: u8 = 1;
/// Longer than any redraw takes, even behind a canvas's
const JOB_WAIT: Duration = Duration::from_secs(1);
/// Longer than kbase lets a job run: by default it stops one after 5 s, and resets the GPU after 5.5 s.
const IDLE_WAIT: Duration = Duration::from_secs(10);

struct Buffer {
    target: Target,
    /// Keeps the target's memory
    _memory: Imported<'static>,
}

/// The GPU may still be using its memory, so it's never freed, and nothing can drop it.
pub struct MurrineDisplay {
    gpu: &'static Kbase,
    painter: MurrinePainter<'static>,
    buffers: [Buffer; 2],
    /// Events of the last redraw's jobs that haven't been taken
    owed: Owed,
}

/// Murrine failed, and won't draw again. It's kept to wait until none of its jobs can still be drawing
/// into the buffers, so another driver can use them.
pub struct Stopped {
    display: &'static mut MurrineDisplay,
    pub why: anyhow::Error,
}

impl Stopped {
    /// Takes the events its jobs still owe. Once none comes for longer than kbase lets a job run, none of
    /// them can still be on the GPU, unless one that was certainly queued never sent its event.
    pub fn wait_until_idle(&mut self) -> Result<()> {
        let display = &mut *self.display;
        while display.owed.count() > 0 {
            match display.gpu.event_within(IDLE_WAIT)? {
                Some(_) => display.owed = display.owed.took_one(),
                None if display.owed.settled_by_silence() => return Ok(()),
                None => bail!("{} of its GPU jobs still hadn't finished after {IDLE_WAIT:?}", display.owed.count()),
            }
        }
        Ok(())
    }
}

impl MurrineDisplay {
    /// Draws into `buffers`, with the picture `at` a place in both.
    pub fn open(buffers: [(BorrowedFd, BufferLayout); 2], at: Rect) -> Result<&'static mut Self> {
        let gpu: &'static Kbase = Box::leak(Box::new(Kbase::open()?));
        let painter = MurrinePainter::new(gpu)?;
        let [first, second] = buffers;
        let buffers = [import(gpu, first, at)?, import(gpu, second, at)?];
        Ok(Box::leak(Box::new(Self { gpu, painter, buffers, owed: Owed::NONE })))
    }

    /// Redraws `parts` of the picture in buffer `index`, as `Planner::plan` plans it, once every job
    /// of the last redraw has worked, and lets go of the `unused` bitmaps. The fence is for the new
    /// jobs, and `finish` checks that they worked. After an error there's nothing left to draw with,
    /// and the buffers could hold anything.
    pub fn redraw(&'static mut self, index: usize, scenes: &[Scene], parts: &[Rect], unused: &[u64], turned: bool) -> Result<(&'static mut Self, Fence), Stopped> {
        match self.queue_redraw(index, scenes, parts, unused, turned) {
            Ok(fence) => Ok((self, fence)),
            Err(why) => Err(Stopped { display: self, why }),
        }
    }

    fn queue_redraw(&mut self, index: usize, scenes: &[Scene], parts: &[Rect], unused: &[u64], turned: bool) -> Result<Fence> {
        ensure!(!parts.is_empty(), "there's nothing to redraw");
        let target = self.buffers.get(index).with_context(|| format!("there's no display buffer {index}"))?.target;
        self.check_jobs().context("the last redraw")?;
        self.painter.forget(unused);
        // SAFETY: `check_jobs` took every event of the last redraw's jobs. Nothing here is ever freed, and
        // only the next redraw touches it, after every event of these has been taken.
        let work = unsafe { self.painter.record(scenes, parts, turned, &target, FIRST_ATOM) }?;
        let fence_atom = u8::try_from(work.len()).ok().and_then(|jobs| FIRST_ATOM.checked_add(jobs)).context("there are too many jobs")?;
        let atoms = fence_atom - FIRST_ATOM + 1;
        self.owed = Owed::AtMost(atoms);
        // SAFETY: as above, and after an error too.
        let fence = unsafe { self.gpu.submit_linked(&work, fence_atom) }?;
        self.owed = Owed::Exactly(atoms);
        Ok(fence)
    }

    /// Whether the last redraw's jobs haven't been checked yet.
    pub fn is_unchecked(&self) -> bool {
        self.owed.count() > 0
    }

    /// Waits for the last redraw's jobs, and checks that they all worked. It hardly waits once their
    /// fence has signalled. After an error, it's the same as for `redraw`.
    pub fn finish(&'static mut self) -> Result<&'static mut Self, Stopped> {
        match self.check_jobs() {
            Ok(()) => Ok(self),
            Err(why) => Err(Stopped { display: self, why }),
        }
    }

    /// Gives up on it, such as when its jobs take too long.
    pub fn stop(&'static mut self, why: anyhow::Error) -> Stopped {
        Stopped { display: self, why }
    }

    /// Takes every event the last redraw's jobs owe, even after one of them failed, and checks they all worked.
    fn check_jobs(&mut self) -> Result<()> {
        let mut failed = None;
        while self.owed.count() > 0 {
            let event = self.gpu.next_event(JOB_WAIT)?;
            self.owed = self.owed.took_one();
            if event.code != EventCode::DONE {
                failed.get_or_insert(format!("GPU atom {} ended as {:?}", event.atom_number, event.code));
            }
        }
        match failed {
            Some(why) => bail!(why),
            None => Ok(()),
        }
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
