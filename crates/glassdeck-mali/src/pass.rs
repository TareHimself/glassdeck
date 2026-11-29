use anyhow::Result;

use crate::abi::CoreReq;
use crate::draw::{self, DrawJob, POSITION_STRIDE, Triangles};
use crate::frame::Frame;
use crate::framebuffer::{self, Area, Image};
use crate::job::{self, Job};
use crate::kbase::{Code, Kbase, Memory, Work};
use crate::pipeline::{self, Blending};
use crate::program::Program;
use crate::ptr::GpuPtr;
use crate::texture::Tables;
use crate::tiler;

const HEAP_PAGES: usize = 1024;
/// Keeps the end of the heap below the top of GPU memory, where `tiler::heap` refuses it.
const GAP_PAGES: usize = 1;

/// Clears an area to `background`, then draws into it. Nothing outside the area changes.
pub struct Pass<'a> {
    pub image: Image,
    pub area: Area,
    pub background: [u8; 4],
    pub draw: Option<Draw<'a>>,
}

pub struct Draw<'a> {
    /// The only pixels it can change, if they're also in the pass's area
    pub scissor: Area,
    pub blending: Blending,
    pub tables: Option<Tables>,
    pub root: &'a [u32],
    /// Three for each triangle
    pub vertices: u32,
}

/// A pass's jobs. The fragments need the geometry, if there is any, to have finished.
pub struct Recorded {
    /// Vertex shading and tiling
    pub geometry: Option<GpuPtr<DrawJob>>,
    pub fragments: GpuPtr<Job>,
}

impl Recorded {
    /// Its jobs in order, as atoms from `first_atom` on.
    pub fn work(&self, first_atom: u8) -> Vec<Work> {
        let geometry = self.geometry.map(|job| (job.address(), CoreReq::Geometry));
        let fragments = (self.fragments.address(), CoreReq::Fragment);
        geometry
            .into_iter()
            .chain([fragments])
            .zip(first_atom..)
            .map(|((chain, needs), atom_number)| Work { chain, atom_number, needs })
            .collect()
    }
}

/// A program, and the tiler heap its passes share, so each must wait for the one before.
pub struct Recorder<'a> {
    gpu: &'a Kbase,
    program: Program,
    code: Code<'a, 2>,
    heap: Memory<'a>,
}

impl<'a> Recorder<'a> {
    pub fn new(gpu: &'a Kbase, program: Program) -> Result<Self> {
        let code = gpu.load_code([&program.vertex_code, &program.fragment_code])?;
        Ok(Self { gpu, program, code, heap: gpu.alloc(HEAP_PAGES + GAP_PAGES)? })
    }

    /// Bytes of a frame that a vertex's outputs take.
    pub fn vertex_bytes(&self) -> u32 {
        self.program.info.varying_stride + POSITION_STRIDE
    }

    pub fn record(&self, frame: &mut Frame, pass: &Pass) -> Result<Recorded> {
        let image = &pass.image;
        let (geometry, tiler) = match &pass.draw {
            Some(draw) => {
                let (job, tiler) = self.geometry(frame, image, draw)?;
                (Some(job), Some(tiler))
            }
            None => (None, None),
        };
        let samples = frame.push(&framebuffer::sample_locations())?;
        let framebuffer = framebuffer::clear(image, pass.area, pass.background, samples, tiler)?;
        let framebuffer = frame.push(&framebuffer)?;
        let fragments = frame.push(&job::fragment(framebuffer, pass.area.tiles(), None)?)?;
        Ok(Recorded { geometry, fragments })
    }

    fn geometry(
        &self,
        frame: &mut Frame,
        image: &Image,
        draw: &Draw,
    ) -> Result<(GpuPtr<DrawJob>, GpuPtr<tiler::Context>)> {
        let Self { gpu, program, .. } = self;
        let vertices = draw.vertices;
        let push_uniforms = program.push_uniforms(draw.root, image.width(), image.height())?;

        let heap_bytes = (HEAP_PAGES * 4096) as u32;
        let heap = tiler::heap(self.heap.gpu_address(0), heap_bytes, gpu.props().va_bits)?;
        let heap = frame.push(&heap)?;
        let levels = gpu.props().tiler_max_active_levels;
        let tiler = frame.push(&tiler::context(image, heap, levels)?)?;

        let [vertex_code, fragment_code] = self.code.addresses();
        let general = frame.reserve(program.info.varying_stride * vertices)?;
        let positions = frame.reserve(POSITION_STRIDE * vertices)?;
        let varying_buffers = draw::varying_buffers(program, vertices, general, positions)?;
        let vertex_varyings = pipeline::varyings(&program.info.vertex.varyings)?;
        let fragment_varyings = pipeline::varyings(&program.info.fragment.varyings)?;
        let tables = draw.tables;
        let fragment_state =
            pipeline::fragment_state(program, draw.blending, tables.as_ref(), fragment_code)?;
        let triangles = Triangles {
            vertices,
            vertex_state: frame.push(&pipeline::vertex_state(program, vertex_code)?)?,
            fragment_state: frame.push(&fragment_state)?,
            push_uniforms: frame.push_slice(&push_uniforms)?,
            vertex_varyings: frame.push_slice(&vertex_varyings)?,
            fragment_varyings: frame.push_slice(&fragment_varyings)?,
            varying_buffers: frame.push(&varying_buffers)?,
            positions,
            viewport: frame.push(&draw::viewport(draw.scissor)?)?,
            thread_storage: frame.push(&draw::no_thread_storage()?)?,
            tiler,
            tables,
        };
        Ok((frame.push(&draw::job(program, &triangles)?)?, tiler))
    }
}
