use anyhow::{Context, Result, ensure};

use crate::abi::CoreReq;
use crate::draw::{self, DrawJob, Link, POSITION_STRIDE, PilotJob, PilotRun, Triangles};
use crate::frame::Frame;
use crate::framebuffer::{self, Area, Image, ImageFormat};
use crate::job::{self, Job};
use crate::kbase::{Code, Kbase, Memory};
use crate::linked::Work;
use crate::pipeline::{self, Blending};
use crate::program::{Pilot, Program, Root};
use crate::ptr::GpuPtr;
use crate::stack::{self, StackSize, ThreadStorage};
use crate::texture::Tables;
use crate::tiler;

const HEAP_PAGES: usize = 1024;
/// Keeps the end of the heap below the top of GPU memory, where `tiler::heap` refuses it.
const GAP_PAGES: usize = 1;
const PAGE: usize = 4096;
/// What fills the page on each side of a stack, which nothing should write.
const GUARD: u32 = 0x5afe_57ac;

/// Clears an area to `background`, which is RGBA with 255 as 1, then draws into it. Nothing outside
/// the area changes.
pub struct Pass<'a> {
    pub image: Image,
    pub area: Area,
    pub background: [u8; 4],
    /// In order, so later ones go on top
    pub draws: &'a [Draw<'a>],
}

pub struct Draw<'a> {
    /// What clip space, from -1 to 1, covers. It doesn't cut anything off.
    pub viewport: Area,
    /// The only pixels it can change, if they're also in the pass's area
    pub scissor: Area,
    pub blending: Blending,
    pub tables: Option<Tables>,
    pub root: &'a [u32],
    /// Three for each triangle
    pub vertices: u32,
}

/// A pass's jobs. Each needs the ones before it, if there are any, to have finished.
pub struct Recorded {
    /// Only if the program has one, and the pass has a draw: the first of a chain with one for each draw
    pub pilot: Option<GpuPtr<PilotJob>>,
    /// Vertex shading and tiling: the first of a chain with a job for each draw
    pub geometry: Option<GpuPtr<DrawJob>>,
    pub fragments: GpuPtr<Job>,
}

impl Recorded {
    /// Its jobs in order, as atoms from `first_atom` on.
    pub fn work(&self, first_atom: u8) -> Vec<Work> {
        let pilot = self.pilot.map(|job| (job.address(), CoreReq::Compute));
        let geometry = self.geometry.map(|job| (job.address(), CoreReq::Geometry));
        let fragments = (self.fragments.address(), CoreReq::Fragment);
        pilot
            .into_iter()
            .chain(geometry)
            .chain([fragments])
            .zip(first_atom..)
            .map(|((chain, needs), atom_number)| Work { chain, atom_number, needs })
            .collect()
    }
}

struct RecordedDraw {
    pilot: Option<GpuPtr<PilotJob>>,
    geometry: GpuPtr<DrawJob>,
}

/// A program's stack, for all its threads, with a guard page on each side.
struct Stack<'a> {
    size: StackSize,
    memory: Memory<'a>,
}

impl<'a> Stack<'a> {
    fn new(gpu: &'a Kbase, size: StackSize) -> Result<Self> {
        let pages = size.total_bytes(gpu.props())?.div_ceil(PAGE);
        let mut memory = gpu.alloc(pages + 2)?;
        for guard in [0, memory.len() - PAGE] {
            memory.write_u32s(guard, &[GUARD; PAGE / 4]);
        }
        Ok(Self { size, memory })
    }

    fn storage(&self) -> Result<ThreadStorage> {
        self.size.storage(self.memory.gpu_address(PAGE))
    }

    fn check_guards(&self) -> Result<()> {
        for (side, guard) in [("before", 0), ("after", self.memory.len() - PAGE)] {
            let written = (guard..guard + PAGE).step_by(4).find(|&at| self.memory.read_u32(at) != GUARD);
            ensure!(written.is_none(), "something wrote {side} the stack");
        }
        Ok(())
    }
}

/// A program, and the tiler heap and stack its passes share, so each must wait for the one before.
pub struct Recorder<'a> {
    gpu: &'a Kbase,
    program: Program,
    code: Code<'a, 2>,
    /// The pilot's, if the program has one
    pilot_code: Option<Code<'a, 1>>,
    heap: Memory<'a>,
    stack: Option<Stack<'a>>,
}

impl<'a> Recorder<'a> {
    pub fn new(gpu: &'a Kbase, program: Program) -> Result<Self> {
        let code = gpu.load_code([&program.vertex_code, &program.fragment_code])?;
        let pilot_code = program.pilot.as_ref().map(|pilot| gpu.load_code([&pilot.code])).transpose()?;
        let stack = program.stack.map(|size| Stack::new(gpu, size)).transpose()?;
        Ok(Self { gpu, program, code, pilot_code, heap: gpu.alloc(HEAP_PAGES + GAP_PAGES)?, stack })
    }

    /// Checks that nothing wrote just outside the stack, if there is one. For tests, once every pass
    /// has finished.
    pub fn check_stack_guards(&self) -> Result<()> {
        self.stack.as_ref().map_or(Ok(()), Stack::check_guards)
    }

    /// Bytes of a frame that a vertex's outputs take.
    pub fn vertex_bytes(&self) -> u32 {
        self.program.info.varying_stride + POSITION_STRIDE
    }

    pub fn record(&self, frame: &mut Frame, pass: &Pass) -> Result<Recorded> {
        let image = &pass.image;
        let mut pilot = None;
        let tiler = match pass.draws {
            [] => None,
            _ => Some(self.tiler(frame, image)?),
        };
        let mut geometry = None;
        if let Some(tiler) = tiler {
            // Backwards, as each job needs the next one's address
            for (position, draw) in pass.draws.iter().enumerate().rev() {
                let position = u16::try_from(position)?;
                let links = (Link { position, next: geometry }, Link { position, next: pilot });
                let recorded = self.draw(frame, image.format(), draw, tiler, links)?;
                geometry = Some(recorded.geometry);
                pilot = recorded.pilot;
            }
        }
        let samples = frame.push(&framebuffer::sample_locations())?;
        let framebuffer = framebuffer::clear(image, pass.area, pass.background, samples, tiler)?;
        let framebuffer = frame.push(&framebuffer)?;
        let fragments = frame.push(&job::fragment(framebuffer, pass.area.tiles(), None)?)?;
        Ok(Recorded { pilot, geometry, fragments })
    }

    fn tiler(&self, frame: &mut Frame, image: &Image) -> Result<GpuPtr<tiler::Context>> {
        let gpu = self.gpu;
        let heap_bytes = (HEAP_PAGES * 4096) as u32;
        let heap = tiler::heap(self.heap.gpu_address(0), heap_bytes, gpu.props().va_bits)?;
        let heap = frame.push(&heap)?;
        let levels = gpu.props().tiler_max_active_levels;
        frame.push(&tiler::context(image, heap, levels)?)
    }

    fn draw(
        &self,
        frame: &mut Frame,
        target: ImageFormat,
        draw: &Draw,
        tiler: GpuPtr<tiler::Context>,
        (link, pilot_link): (Link<DrawJob>, Link<PilotJob>),
    ) -> Result<RecordedDraw> {
        let program = &self.program;
        let vertices = draw.vertices;
        let (min, max) = (draw.viewport.min(), draw.viewport.max());
        let size = std::array::from_fn(|i| max[i] - min[i] + 1);
        let root = program.root(draw.root)?;
        let push_uniforms = frame.push_slice(&program.push_uniforms(root, min, size))?;
        let pilot = program.pilot.as_ref().map(|pilot| self.pilot(frame, pilot, root, push_uniforms, pilot_link)).transpose()?;

        let [vertex_code, fragment_code] = self.code.addresses();
        let general = frame.reserve(program.info.varying_stride * vertices)?;
        let positions = frame.reserve(POSITION_STRIDE * vertices)?;
        let varying_buffers = draw::varying_buffers(program, vertices, general, positions)?;
        let vertex_varyings = pipeline::varyings(&program.info.vertex.varyings)?;
        let fragment_varyings = pipeline::varyings(&program.info.fragment.varyings)?;
        let tables = draw.tables;
        let fragment_state =
            pipeline::fragment_state(program, target, draw.blending, tables.as_ref(), fragment_code)?;
        let thread_storage = self.stack.as_ref().map_or_else(stack::no_storage, Stack::storage)?;
        let triangles = Triangles {
            vertices,
            vertex_state: frame.push(&pipeline::vertex_state(program, vertex_code)?)?,
            fragment_state: frame.push(&fragment_state)?,
            push_uniforms,
            vertex_varyings: frame.push_slice(&vertex_varyings)?,
            fragment_varyings: frame.push_slice(&fragment_varyings)?,
            varying_buffers: frame.push(&varying_buffers)?,
            positions,
            viewport: frame.push(&draw::viewport(draw.scissor)?)?,
            thread_storage: frame.push(&thread_storage)?,
            tiler,
            tables,
        };
        Ok(RecordedDraw { pilot, geometry: frame.push(&draw::job(program, &triangles, link)?)? })
    }

    /// `uniforms` is the block the draw reads, which has room for the results.
    fn pilot(&self, frame: &mut Frame, pilot: &Pilot, root: Root, uniforms: GpuPtr<[u32]>, link: Link<PilotJob>) -> Result<GpuPtr<PilotJob>> {
        let code = self.pilot_code.as_ref().context("the pilot's code isn't loaded")?;
        let [code] = code.addresses();
        let results = uniforms.address() + u64::from(pilot.info.results_offset);
        let run = PilotRun {
            state: frame.push(&pipeline::pilot_state(pilot, code)?)?,
            push_uniforms: frame.push_slice(&pilot.push_uniforms(root, results))?,
            thread_storage: frame.push(&stack::no_storage()?)?,
        };
        frame.push(&draw::pilot_job(&run, link)?)
    }
}
