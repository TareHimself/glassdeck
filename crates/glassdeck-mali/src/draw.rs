//! Draws, as indexed vertex (IDVS) jobs filled in as PanVK does.

use anyhow::{Result, ensure};

use crate::framebuffer::Area;
use crate::pipeline::{FragmentState, GENERAL_BUFFER, POSITION_BUFFER, VertexState};
use crate::program::Program;
use crate::ptr::GpuPtr;
use crate::texture::Tables;
use crate::tiler;
use crate::v7::{
    AttributeBuffer, Draw, DrawMode, IndexedVertexJob, Invocation, JobHeader, JobType,
    LocalStorage, Primitive, PrimitiveSize, TilerPointer, Viewport,
};

pub type DrawJob = [u32; IndexedVertexJob::SIZE / 4];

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
    pub thread_storage: GpuPtr<[u32; LocalStorage::SIZE / 4]>,
    pub tiler: GpuPtr<tiler::Context>,
    /// The ones `fragment_state` was made for
    pub tables: Option<Tables>,
}

/// A one-job chain that shades and bins `triangles`.
pub fn job(program: &Program, triangles: &Triangles) -> Result<DrawJob> {
    const FIRST_INDEX: u32 = 1;
    const TASK_SPLIT: u32 = 6;
    /// What ARM's driver sets without instancing, as Mesa does too.
    const NO_INSTANCES_SHIFT: u32 = 32;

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
            index: FIRST_INDEX,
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

pub fn no_thread_storage() -> Result<[u32; LocalStorage::SIZE / 4]> {
    Ok(LocalStorage::default().pack()?)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::program::tests::triangle;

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
        let job = job(&triangle(), &triangles(3)).unwrap();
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
    fn part_triangles_are_refused() {
        assert!(job(&triangle(), &triangles(0)).is_err());
        assert!(job(&triangle(), &triangles(4)).is_err());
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
