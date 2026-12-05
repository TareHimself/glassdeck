//! Draws, as indexed vertex (IDVS) jobs filled in as PanVK does.

use anyhow::{Result, ensure};

use crate::framebuffer::Area;
use crate::pipeline::{FragmentState, GENERAL_BUFFER, POSITION_BUFFER, PilotState, VertexState};
use crate::program::Program;
use crate::ptr::GpuPtr;
use crate::stack::ThreadStorage;
use crate::texture::Tables;
use crate::tiler;
use crate::v7::{
    AttributeBuffer, ComputeJob, ComputeJobParameters, Draw, DrawMode, IndexedVertexJob, Invocation, JobHeader, JobType,
    Primitive, PrimitiveSize, TilerPointer, Viewport,
};

pub type DrawJob = [u32; IndexedVertexJob::SIZE / 4];
pub type PilotJob = [u32; ComputeJob::SIZE / 4];

const BUFFER_WORDS: usize = AttributeBuffer::SIZE / 4;
/// The general and position buffers, then an empty one that stops the GPU reading further.
pub type VaryingBuffers = [u32; BUFFER_WORDS * 3];

pub const POSITION_STRIDE: u32 = 16;

/// What a draw's jobs point at. Its vertices are numbered from 0, three to a triangle.
pub struct Triangles {
    pub vertices: u32,
    pub vertex_state: GpuPtr<VertexState>,
    pub fragment_state: GpuPtr<FragmentState>,
    pub push_uniforms: GpuPtr<[u32]>,
    pub vertex_varyings: GpuPtr<[u32]>,
    pub fragment_varyings: GpuPtr<[u32]>,
    pub varying_buffers: GpuPtr<VaryingBuffers>,
    /// `POSITION_STRIDE` bytes for each vertex
    pub positions: GpuPtr<[u32]>,
    pub viewport: GpuPtr<[u32; Viewport::SIZE / 4]>,
    pub thread_storage: GpuPtr<ThreadStorage>,
    pub tiler: GpuPtr<tiler::Context>,
    /// The ones `fragment_state` was made for
    pub tables: Option<Tables>,
}

/// Where a job is in its chain.
#[derive(Clone, Copy, Debug)]
pub struct Link<J> {
    /// From 0
    pub position: u16,
    pub next: Option<GpuPtr<J>>,
}

/// A job that shades and bins `triangles`, after the one before it in its chain, as the tiler needs.
pub fn job(program: &Program, triangles: &Triangles, link: Link<DrawJob>) -> Result<DrawJob> {
    const TASK_SPLIT: u32 = 6;
    /// What ARM's driver sets without instancing, as Mesa does too.
    const NO_INSTANCES_SHIFT: u32 = 32;

    // Jobs are numbered from 1, as 0 means no dependency.
    let before = u32::from(link.position);
    ensure!(link.position < u16::MAX, "a chain can't have more than {} jobs", u16::MAX);
    let vertices = triangles.vertices;
    ensure!(
        vertices > 0 && vertices.is_multiple_of(3),
        "{vertices} vertices isn't whole triangles"
    );
    let shared = Draw {
        push_uniforms: triangles.push_uniforms.address(),
        varying_buffers: triangles.varying_buffers.address(),
        thread_storage: triangles.thread_storage.address(),
        ..Draw::default()
    };
    let job = IndexedVertexJob {
        header: JobHeader {
            r#type: JobType::IndexedVertex,
            index: before + 1,
            dependency_2: before,
            next: link.next.map_or(0, GpuPtr::address),
            ..JobHeader::default()
        },
        invocation: Invocation {
            invocations: vertices - 1,
            workgroups_z_shift: NO_INSTANCES_SHIFT,
            thread_group_split: Invocation::THREAD_GROUP_SPLIT_MIN_EFFICIENT,
            ..Invocation::default()
        },
        primitive: Primitive {
            draw_mode: DrawMode::Triangles,
            secondary_shader: program.info.vertex.varying_shader.is_some(),
            job_task_split: TASK_SPLIT,
            index_count: vertices,
            ..Primitive::default()
        },
        primitive_size: PrimitiveSize::FixedSized(1.0),
        tiler: TilerPointer { address: triangles.tiler.address() },
        fragment_draw: Draw {
            state: triangles.fragment_state.address(),
            varyings: triangles.fragment_varyings.address(),
            position: triangles.positions.address(),
            viewport: triangles.viewport.address(),
            textures: triangles.tables.map_or(0, |tables| tables.textures.address()),
            samplers: triangles.tables.map_or(0, |tables| tables.samplers.address()),
            ..shared
        },
        vertex_draw: Draw {
            state: triangles.vertex_state.address(),
            varyings: triangles.vertex_varyings.address(),
            ..shared
        },
    };
    Ok(job.pack()?)
}

/// What a pilot's job points at. It has no stack, so `thread_storage` has none.
pub struct PilotRun {
    pub state: GpuPtr<PilotState>,
    pub push_uniforms: GpuPtr<[u32]>,
    pub thread_storage: GpuPtr<ThreadStorage>,
}

/// A pilot, as one workgroup of one thread, filled in as PanVK does. Each draw's pilot writes only its
/// own draw's uniforms, so the pilots in a chain don't wait for each other.
pub fn pilot_job(run: &PilotRun, link: Link<PilotJob>) -> Result<PilotJob> {
    /// 1 for each dimension of a workgroup that's one thread
    const TASK_SPLIT: u32 = 3;

    ensure!(link.position < u16::MAX, "a chain can't have more than {} jobs", u16::MAX);
    let job = ComputeJob {
        header: JobHeader {
            r#type: JobType::Compute,
            index: u32::from(link.position) + 1,
            next: link.next.map_or(0, GpuPtr::address),
            ..JobHeader::default()
        },
        // Every size and count is stored less 1, so in no bits.
        invocation: Invocation::default(),
        parameters: ComputeJobParameters { job_task_split: TASK_SPLIT },
        draw: Draw {
            state: run.state.address(),
            push_uniforms: run.push_uniforms.address(),
            thread_storage: run.thread_storage.address(),
            ..Draw::default()
        },
    };
    Ok(job.pack()?)
}

pub fn varying_buffers(
    program: &Program,
    vertices: u32,
    general: GpuPtr<[u32]>,
    positions: GpuPtr<[u32]>,
) -> Result<VaryingBuffers> {
    let mut words = [0; BUFFER_WORDS * 3];
    for (index, pointer, stride) in [
        (GENERAL_BUFFER, general, program.info.varying_stride),
        (POSITION_BUFFER, positions, POSITION_STRIDE),
    ] {
        let buffer = AttributeBuffer {
            pointer: pointer.address(),
            stride,
            size: stride * vertices,
            ..AttributeBuffer::default()
        };
        let start = index as usize * BUFFER_WORDS;
        words[start..start + BUFFER_WORDS].copy_from_slice(&buffer.pack()?);
    }
    Ok(words)
}

/// Cuts a draw off at `area`.
pub fn viewport(area: Area) -> Result<[u32; Viewport::SIZE / 4]> {
    let ([min_x, min_y], [max_x, max_y]) = (area.min(), area.max());
    let viewport = Viewport {
        scissor_minimum_x: min_x,
        scissor_minimum_y: min_y,
        scissor_maximum_x: max_x,
        scissor_maximum_y: max_y,
        ..Viewport::default()
    };
    Ok(viewport.pack()?)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::program::tests::triangle;

    const ALONE: Link<DrawJob> = Link { position: 0, next: None };

    fn triangles(vertices: u32) -> Triangles {
        Triangles {
            vertices,
            vertex_state: GpuPtr::new(0x1000),
            fragment_state: GpuPtr::new(0x2000),
            push_uniforms: GpuPtr::new(0x3000),
            vertex_varyings: GpuPtr::new(0x4000),
            fragment_varyings: GpuPtr::new(0x5000),
            varying_buffers: GpuPtr::new(0x6000),
            positions: GpuPtr::new(0x7000),
            viewport: GpuPtr::new(0x8000),
            thread_storage: GpuPtr::new(0x9000),
            tiler: GpuPtr::new(0xa000),
            tables: None,
        }
    }

    #[test]
    fn a_draw_points_each_stage_at_its_own_descriptors() {
        let job = job(&triangle(), &triangles(3), ALONE).unwrap();
        assert_eq!(job[4], 1 | 10 << 1 | 1 << 16);
        assert_eq!(job[8..10], [2, 32 << 22 | 2 << 28]);
        assert_eq!(job[10], 8 | 0b1111 << 15 | 6 << 26);
        assert_eq!(job[13], 2);
        assert_eq!(job[16], 1.0f32.to_bits());
        assert_eq!(job[18], 0xa000);

        let (fragment, vertex) = (&job[32..64], &job[64..96]);
        let pointers = |draw: &[u32]| [4, 12, 14, 20, 22, 24, 28].map(|word| draw[word]);
        assert_eq!(
            pointers(fragment),
            [0x7000, 0x3000, 0x2000, 0x6000, 0x5000, 0x8000, 0x9000]
        );
        assert_eq!(pointers(vertex), [0, 0x3000, 0x1000, 0x6000, 0x4000, 0, 0x9000]);
    }

    #[test]
    fn each_job_in_a_chain_waits_for_the_one_before() {
        let header = |position, next| {
            let job = job(&triangle(), &triangles(3), Link { position, next }).unwrap();
            [job[4] >> 16, job[5] & 0xffff, job[5] >> 16, job[6], job[7]]
        };
        let next = Some(GpuPtr::new(0x7_0000_1000));
        assert_eq!(header(0, next), [1, 0, 0, 0x1000, 7]);
        assert_eq!(header(1, next), [2, 0, 1, 0x1000, 7]);
        assert_eq!(header(2, None), [3, 0, 2, 0, 0]);

        let full = Link { position: u16::MAX, next: None };
        assert!(job(&triangle(), &triangles(3), full).is_err());
    }

    #[test]
    fn a_pilot_is_one_thread_that_points_at_its_own_descriptors() {
        let job = pilot_job(&run(), Link { position: 0, next: None }).unwrap();
        let (is_64b, compute, first) = (1, 4 << 1, 1 << 16);
        assert_eq!(job[..8], [0, 0, 0, 0, is_64b | compute | first, 0, 0, 0]);
        assert_eq!(job[8..11], [0, 0, 3 << 26]);
        assert!(job[11..16].iter().all(|&word| word == 0));
        let draw = &job[16..];
        assert_eq!([12, 14, 28].map(|word| draw[word]), [0x2000, 0x1000, 0x3000]);
        assert_eq!([4, 20, 22, 24].map(|word| draw[word]), [0; 4]);
    }

    fn run() -> PilotRun {
        PilotRun { state: GpuPtr::new(0x1000), push_uniforms: GpuPtr::new(0x2000), thread_storage: GpuPtr::new(0x3000) }
    }

    #[test]
    fn pilots_in_a_chain_are_numbered_and_wait_for_nothing() {
        let header = |position, next| {
            let job = pilot_job(&run(), Link { position, next }).unwrap();
            [job[4] >> 16, job[5] & 0xffff, job[5] >> 16, job[6], job[7]]
        };
        let next = Some(GpuPtr::new(0x7_0000_1000));
        assert_eq!(header(0, next), [1, 0, 0, 0x1000, 7]);
        assert_eq!(header(1, next), [2, 0, 0, 0x1000, 7]);
        assert_eq!(header(2, None), [3, 0, 0, 0, 0]);
        assert!(pilot_job(&run(), Link { position: u16::MAX, next: None }).is_err());
    }

    #[test]
    fn part_triangles_are_refused() {
        assert!(job(&triangle(), &triangles(0), ALONE).is_err());
        assert!(job(&triangle(), &triangles(4), ALONE).is_err());
    }

    #[test]
    fn varying_buffers_end_with_an_empty_one() {
        let words =
            varying_buffers(&triangle(), 3, GpuPtr::new(0x1000), GpuPtr::new(0x2000)).unwrap();
        let buffer = |index: usize| &words[index * BUFFER_WORDS..][..BUFFER_WORDS];
        assert_eq!(buffer(0)[2..], [16, 48]);
        assert_eq!(buffer(1)[2..], [16, 48]);
        assert!(buffer(2).iter().all(|&word| word == 0));
    }
}
