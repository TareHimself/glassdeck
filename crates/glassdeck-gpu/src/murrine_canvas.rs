//! Draws a canvas into the display's buffers with Murrine. Its shaders' root and inputs are as
//! `glassdeck_slang::murrine` writes them.

use std::os::fd::BorrowedFd;
use std::time::Duration;

use anyhow::{Context, Result, bail, ensure};
use drm::buffer::{DrmFourcc, DrmModifier};
use murrine::abi::EventCode;
use murrine::frame::ALIGN;
use murrine::framebuffer::{AFBC_MODIFIER, AfbcLayout, Area, Image, ImageFormat};
use murrine::pass::{Draw, Pass, Recorder};
use murrine::pipeline::Blending;
use murrine::program::Program;
use murrine::texture::{self, Tables};
use murrine::{Frame, Imported, Kbase, Memory, Work};
use glassdeck_draw::{Clock, PANEL, Values, input_word_count, input_words, render_size};
use glassdeck_package::{CANVAS_ROOT_WORDS, Canvas, MurrineCode, TargetFormat};
use glassdeck_proto::compositor::BufferLayout;


pub(crate) const PAGE: usize = 4096;
pub(crate) const ROW_ALIGN: u32 = 64;
pub(crate) const FIRST_ATOM: u8 = 1;
/// More of a frame than a stage's descriptors take
pub(crate) const STAGE_PAGES: usize = 2;
/// Longer than any canvas or image takes to draw
const DRAW_WAIT: Duration = Duration::from_secs(2);
/// For jobs' events once their fence has signalled
const EVENT_WAIT: Duration = Duration::from_secs(1);
pub(crate) const TRANSPARENT: [u8; 4] = [0; 4];

struct Picture {
    image: Image,
    /// Keeps the image's memory
    _memory: Memory<'static>,
}

impl Picture {
    /// Starts as zeros, as GL clears its targets.
    fn new(gpu: &'static Kbase, format: TargetFormat, (width, height): (u32, u32)) -> Result<Self> {
        let (format, pixel_bytes) = match format {
            TargetFormat::Rgba8 => (ImageFormat::Rgba8, 4),
            TargetFormat::Rgba16f => (ImageFormat::Rgba16F, 8),
        };
        let stride = (width * pixel_bytes).next_multiple_of(ROW_ALIGN);
        let bytes = stride as usize * height as usize;
        let mut memory = gpu.alloc(bytes.div_ceil(PAGE))?;
        memory.write_u32s(0, &vec![0; bytes / 4]);
        let image = Image::new(format, memory.gpu_address(0), width, height, stride)?;
        Ok(Self { image, _memory: memory })
    }
}

/// A target's picture, or with feedback the two it swaps between; `shown` is the one drawn last.
struct Surface {
    pictures: Vec<Picture>,
    shown: usize,
}

impl Surface {
    /// Where its pass draws this frame: with feedback, the one not shown, so it can read the one that is.
    fn drawing(&self) -> usize {
        (self.shown + 1) % self.pictures.len()
    }
}

/// A display buffer
pub(crate) struct Buffer<'a> {
    image: Image,
    /// Keeps the image's memory
    _memory: Imported<'a>,
}

impl Buffer<'_> {
    pub(crate) fn image(&self) -> Image {
        self.image
    }
}

/// The GPU may still be using its memory after an error, so it's never freed, and nothing can drop it.
pub struct MurrineCanvas {
    gpu: &'static Kbase,
    canvas: Canvas,
    /// Each pass, with the surface it draws into
    passes: Vec<(Recorder<'static>, usize)>,
    screen: Recorder<'static>,
    surfaces: Vec<Surface>,
    buffers: Vec<Buffer<'static>>,
    turned: bool,
    frame: Frame<'static>,
}

impl MurrineCanvas {
    /// Draws into `buffers`. `turned`: the panel is mounted upside down, so the picture is drawn a half
    /// turn round. `scripted`: the canvas has a `keyboard.luau`.
    pub fn open(canvas: &Canvas, scripted: bool, code: &MurrineCode, buffers: &[(BorrowedFd, BufferLayout)], turned: bool) -> Result<&'static mut Self> {
        let (screen, passes) = code.functions().split_last().context("there's no code")?;
        ensure!(passes.len() == canvas.passes.len(), "there's code for {} passes, but the canvas has {}", passes.len(), canvas.passes.len());
        let parse = |function: &glassdeck_package::MurrineFunction| {
            Program::parse_with_pilot(&function.json, &function.vertex, &function.fragment, function.pilot.as_deref())
        };
        // Checked before anything touches the GPU
        let input_bytes = input_word_count(canvas, scripted)? as usize * 4;
        let screen = parse(screen).context("the canvas's code")?;
        let passes = passes.iter().map(parse).collect::<Result<Vec<_>>>().context("a pass's code")?;

        let gpu: &'static Kbase = Box::leak(Box::new(Kbase::open()?));
        let screen = Recorder::new(gpu, screen)?;
        let passes = passes
            .into_iter()
            .zip(&canvas.passes)
            .map(|(program, pass)| {
                let surface = canvas.targets.iter().position(|target| target.name == pass.writes);
                Ok((Recorder::new(gpu, program)?, surface.with_context(|| format!("a pass writes {}, which isn't a target", pass.writes))?))
            })
            .collect::<Result<Vec<_>>>()?;
        let surfaces = canvas
            .targets
            .iter()
            .map(|target| {
                let count = if target.feedback { 2 } else { 1 };
                let pictures = (0..count).map(|_| Picture::new(gpu, target.format, render_size(target.scale)));
                Ok(Surface { pictures: pictures.collect::<Result<_>>()?, shown: 0 })
            })
            .collect::<Result<Vec<_>>>()?;
        let buffers = buffers.iter().map(|buffer| import(gpu, buffer)).collect::<Result<Vec<_>>>()?;
        let frame = Frame::new(gpu, (passes.len() + 1) * STAGE_PAGES + input_bytes.div_ceil(PAGE))?;
        let canvas = canvas.clone();
        Ok(Box::leak(Box::new(Self { gpu, canvas, passes, screen, surfaces, buffers, turned, frame })))
    }

    /// Draws a frame into buffer `index` and waits for the GPU. After an error there's nothing left to
    /// draw with, and the buffer could hold anything.
    pub fn draw(&'static mut self, index: usize, clock: Clock, values: &Values) -> Result<&'static mut Self> {
        let words = input_words(&self.canvas, values)?;
        let screen = self.buffers.get(index).with_context(|| format!("there's no display buffer {index}"))?.image;
        // SAFETY: every earlier draw that returned `self` took the events of all its jobs.
        unsafe { self.frame.reset() };
        let inputs = self.frame.push_slice(&words)?.address();
        ensure!(inputs.is_multiple_of(ALIGN as u64), "the inputs are at {inputs:#x}, which isn't aligned to {ALIGN}");

        let mut work = Vec::new();
        for (recorder, surface) in &self.passes {
            let drawing = self.surfaces[*surface].drawing();
            let target = self.surfaces[*surface].pictures[drawing].image;
            let stage = Stage { recorder, target, turned: false };
            let recorded = stage.record(&mut self.frame, &self.surfaces, inputs, clock)?;
            work.extend(recorded.work(next_atom(work.len())?));
            self.surfaces[*surface].shown = drawing;
        }
        let stage = Stage { recorder: &self.screen, target: screen, turned: self.turned };
        let recorded = stage.record(&mut self.frame, &self.surfaces, inputs, clock)?;
        work.extend(recorded.work(next_atom(work.len())?));

        // SAFETY: the jobs only use this canvas's memory, which is never freed. Nothing touches it until
        // they've finished, or ever again after an error.
        unsafe { run(self.gpu, &work) }?;
        Ok(self)
    }

    /// Checks that nothing wrote just outside a stack. For tests.
    pub fn check_stack_guards(&self) -> Result<()> {
        let recorders = self.passes.iter().map(|(recorder, _)| recorder).chain([&self.screen]);
        recorders.map(Recorder::check_stack_guards).collect()
    }
}

/// Runs `work`, numbered from `FIRST_ATOM`, and waits for all of it.
///
/// # Safety
/// As for `submit_linked`. After an error, some of it may still run until exit.
pub(crate) unsafe fn run(gpu: &Kbase, work: &[Work]) -> Result<()> {
    let fence_atom = next_atom(work.len())?;
    // SAFETY: as the caller promised.
    let fence = unsafe { gpu.submit_linked(work, fence_atom) }?;
    fence.wait(DRAW_WAIT).context("waiting for the GPU")?;
    let events = (FIRST_ATOM..=fence_atom).map(|_| gpu.next_event(EVENT_WAIT)).collect::<Result<Vec<_>>>()?;
    for event in events {
        ensure!(event.code == EventCode::DONE, "GPU atom {} ended as {:?}", event.atom_number, event.code);
    }
    Ok(())
}

fn next_atom(jobs: usize) -> Result<u8> {
    u8::try_from(jobs).ok().and_then(|jobs| FIRST_ATOM.checked_add(jobs)).context("there are too many jobs")
}

/// A full-screen draw of one of a canvas's functions
struct Stage<'a> {
    recorder: &'a Recorder<'static>,
    target: Image,
    turned: bool,
}

impl Stage<'_> {
    fn record(&self, frame: &mut Frame, surfaces: &[Surface], inputs: u64, clock: Clock) -> Result<murrine::pass::Recorded> {
        let mut textures = Vec::new();
        for surface in surfaces {
            let image = &surface.pictures[surface.shown].image;
            let pixels = frame.push(&texture::surface(image)?)?;
            textures.extend(texture::texture(image, pixels)?);
        }
        let tables = match surfaces.len() {
            0 => None,
            count => Some(Tables {
                textures: frame.push_slice(&textures)?,
                texture_count: u32::try_from(count)?,
                samplers: frame.push_slice(&texture::linear_sampler()?)?,
                sampler_count: 1,
            }),
        };
        let size = (self.target.width(), self.target.height());
        let all = Area::all(&self.target);
        let draws = [Draw {
            viewport: all,
            scissor: all,
            blending: Blending::Opaque,
            tables,
            root: &root(inputs, clock, size, self.turned),
            vertices: 3,
        }];
        self.recorder.record(frame, &Pass { image: self.target, area: all, background: TRANSPARENT, draws: &draws })
    }
}

/// `GdRoot` in `glassdeck_slang::murrine`
fn root(inputs: u64, clock: Clock, (width, height): (u32, u32), turned: bool) -> [u32; CANVAS_ROOT_WORDS] {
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
    ]
}

pub(crate) fn import<'a>(gpu: &'a Kbase, (dma_buf, layout): &(BorrowedFd, BufferLayout)) -> Result<Buffer<'a>> {
    let BufferLayout { width, height, fourcc, stride, offset, modifier } = *layout;
    ensure!(fourcc == DrmFourcc::Xrgb8888 as u32, "we can only draw into XRGB8888 buffers, not {layout:?}");
    let memory = gpu.import(*dma_buf)?;
    let image = if modifier == u64::from(DrmModifier::Linear) {
        let address = memory.gpu_address(offset as usize, stride as usize * height as usize)?;
        Image::new(ImageFormat::Bgra8, address, width, height, stride)?
    } else if modifier == AFBC_MODIFIER {
        let address = memory.gpu_address(offset as usize, AfbcLayout::new(width, height)?.size() as usize)?;
        Image::afbc(ImageFormat::Bgra8, address, width, height)?
    } else {
        bail!("we can only draw into linear or compressed (AFBC) buffers, not {layout:?}");
    };
    Ok(Buffer { image, _memory: memory })
}
