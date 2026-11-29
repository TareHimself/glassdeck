//! Draws a scene off-screen, and checks every pixel of it.

use anyhow::{Context, Result, ensure};
use glassdeck_mali::abi::CoreReq;
use glassdeck_mali::draw::{self, DrawJob, POSITION_STRIDE, Triangles};
use glassdeck_mali::framebuffer::{self, Area, Image};
use glassdeck_mali::job::{self, Job};
use glassdeck_mali::pipeline::{self, Blending};
use glassdeck_mali::program::Program;
use glassdeck_mali::texture::Tables;
use glassdeck_mali::{Code, Frame, GpuPtr, Kbase, Memory, Work, tiler};

use crate::checks::{self, HEIGHT, ROWS, STRIDE, UNTOUCHED, WIDTH};

pub const BACKGROUND: [u8; 4] = [0x10, 0x20, 0x30, 0x40];
const HEAP_PAGES: usize = 1024;
/// Keeps the end of the heap below the top of GPU memory, where `tiler::heap` refuses it.
const GAP_PAGES: usize = 1;
const FRAME_PAGES: usize = 128;

/// What to draw. Both test shaders' roots are a pointer to their data, then four more words.
pub struct Scene {
    pub vertices: u32,
    pub data: Vec<u32>,
    pub root: [u32; 4],
}

/// What a pixel should be.
#[derive(Clone, Copy)]
pub enum Expected {
    Background,
    /// Channels from 0 to 255, each within `tolerance`
    Drawn { colour: [f32; 4], tolerance: f32 },
    /// Its centre is exactly on an edge.
    Either,
}

pub struct Painter<'a> {
    gpu: &'a Kbase,
    pub blending: Blending,
    tables: Option<Tables>,
    recorder: Recorder<'a>,
    frame: Frame<'a>,
    pixels: Memory<'a>,
}

/// A recorded draw's jobs: vertex shading and tiling, then the fragments.
pub struct Recorded {
    pub geometry: GpuPtr<DrawJob>,
    pub fragments: GpuPtr<Job>,
}

/// One draw into all of `image`, once it's cleared to `background`
pub struct Pass<'a> {
    pub image: Image,
    pub background: [u8; 4],
    /// The only pixels the draw can change
    pub drawn_in: Area,
    pub blending: Blending,
    pub tables: Option<Tables>,
    pub root: &'a [u32],
    pub vertices: u32,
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

    pub fn record(&self, frame: &mut Frame, pass: &Pass) -> Result<Recorded> {
        let Self { gpu, program, .. } = self;
        let Pass { image, vertices, .. } = *pass;
        let push_uniforms = program.push_uniforms(pass.root, image.width(), image.height())?;

        let heap_bytes = (HEAP_PAGES * 4096) as u32;
        let heap = tiler::heap(self.heap.gpu_address(0), heap_bytes, gpu.props().va_bits)?;
        let heap = frame.push(&heap)?;
        let levels = gpu.props().tiler_max_active_levels;
        let tiler = frame.push(&tiler::context(&image, heap, levels)?)?;

        let [vertex_code, fragment_code] = self.code.addresses();
        let general = frame.reserve(program.info.varying_stride * vertices)?;
        let positions = frame.reserve(POSITION_STRIDE * vertices)?;
        let varying_buffers = draw::varying_buffers(program, vertices, general, positions)?;
        let vertex_varyings = pipeline::varyings(&program.info.vertex.varyings)?;
        let fragment_varyings = pipeline::varyings(&program.info.fragment.varyings)?;
        let fragment_state = pipeline::fragment_state(
            program,
            pass.blending,
            pass.tables.as_ref(),
            fragment_code,
        )?;
        let triangles = Triangles {
            vertices,
            vertex_state: frame.push(&pipeline::vertex_state(program, vertex_code)?)?,
            fragment_state: frame.push(&fragment_state)?,
            push_uniforms: frame.push_slice(&push_uniforms)?,
            vertex_varyings: frame.push_slice(&vertex_varyings)?,
            fragment_varyings: frame.push_slice(&fragment_varyings)?,
            varying_buffers: frame.push(&varying_buffers)?,
            positions,
            viewport: frame.push(&draw::viewport(pass.drawn_in)?)?,
            thread_storage: frame.push(&draw::no_thread_storage()?)?,
            tiler,
            tables: pass.tables,
        };
        let geometry = frame.push(&draw::job(program, &triangles)?)?;

        let samples = frame.push(&framebuffer::sample_locations())?;
        let all = Area::all(&image);
        let framebuffer =
            framebuffer::clear(&image, all, pass.background, samples, Some(tiler))?;
        let framebuffer = frame.push(&framebuffer)?;
        let fragments = frame.push(&job::fragment(framebuffer, all.tiles(), None)?)?;
        Ok(Recorded { geometry, fragments })
    }
}

impl<'a> Painter<'a> {
    pub fn new(gpu: &'a Kbase, program: Program, tables: Option<Tables>) -> Result<Self> {
        Ok(Self {
            gpu,
            blending: Blending::Opaque,
            tables,
            recorder: Recorder::new(gpu, program)?,
            frame: Frame::new(gpu, FRAME_PAGES)?,
            pixels: gpu.alloc(((STRIDE * ROWS) as usize).div_ceil(4096))?,
        })
    }

    /// Draws on a cleared image: first vertex shading and tiling as `atom`, then, only if that
    /// worked, the fragments as the next atom.
    pub fn draw(&mut self, scene: &Scene, atom: u8) -> Result<()> {
        let Recorded { geometry, fragments } = self.record(scene)?;
        let Self { gpu, frame, .. } = self;

        // SAFETY: the jobs only use `frame`, `recorder` and `pixels`, which all stay mapped and
        // untouched until each job's `wait` returns.
        unsafe { gpu.submit(geometry.address(), atom, CoreReq::Geometry) }?;
        let event = checks::wait(gpu);
        checks::print_job_status(&frame.read(geometry));
        checks::check_done(&event, atom).context("vertex shading and tiling")?;

        // SAFETY: as above.
        unsafe { gpu.submit(fragments.address(), atom + 1, CoreReq::Fragment) }?;
        let event = checks::wait(gpu);
        checks::print_job_status(&frame.read(fragments));
        checks::check_done(&event, atom + 1).context("fragments")
    }

    /// Draws as `draw` does, but submits both jobs and a fence together, as `atom` and the next two,
    /// and checks every pixel once the fence signals, before taking kbase's events.
    pub fn draw_linked(
        &mut self,
        scene: &Scene,
        atom: u8,
        expected: impl Fn([f32; 2]) -> Expected,
    ) -> Result<()> {
        let Recorded { geometry, fragments } = self.record(scene)?;
        let work = [
            Work { chain: geometry.address(), atom_number: atom, needs: CoreReq::Geometry },
            Work { chain: fragments.address(), atom_number: atom + 1, needs: CoreReq::Fragment },
        ];
        // SAFETY: as in `draw`, until all three events below. Any error before then exits.
        let fence = checks::or_exit(unsafe { self.gpu.submit_linked(&work, atom + 2) });
        checks::or_exit(fence.wait(checks::EVENT_WAIT));
        let checked = self.check(expected);

        let mut events = [(); 3].map(|()| checks::or_exit(self.gpu.next_event(checks::EVENT_WAIT)));
        events.sort_by_key(|event| event.atom_number);
        for (event, atom) in events.iter().zip(atom..) {
            checks::check_done(event, atom)?;
        }
        checked
    }

    fn record(&mut self, scene: &Scene) -> Result<Recorded> {
        // SAFETY: each draw waits for its jobs, so none is running.
        unsafe { self.frame.reset() };
        for offset in (0..(STRIDE * ROWS) as usize).step_by(4) {
            self.pixels.write_u32s(offset, &[UNTOUCHED]);
        }
        let image = Image::rgba8(self.pixels.gpu_address(0), WIDTH, HEIGHT, STRIDE)?;
        let data = self.frame.push_slice(&scene.data)?.address();
        let [a, b, c, d] = scene.root;
        let pass = Pass {
            image,
            background: BACKGROUND,
            drawn_in: Area::all(&image),
            blending: self.blending,
            tables: self.tables,
            root: &[data as u32, (data >> 32) as u32, a, b, c, d],
            vertices: scene.vertices,
        };
        self.recorder.record(&mut self.frame, &pass)
    }

    /// Checks every pixel against what's `expected` at its centre, and the memory around the image.
    pub fn check(&self, expected: impl Fn([f32; 2]) -> Expected) -> Result<()> {
        let (mut wrong, mut drawn) = (0, 0);
        for y in 0..ROWS {
            for x in 0..STRIDE / 4 {
                let got = self.pixels.read_u32((y * STRIDE + x * 4) as usize);
                let outside = x >= WIDTH || y >= HEIGHT;
                let right = if outside {
                    got == UNTOUCHED
                } else {
                    match expected([x as f32 + 0.5, y as f32 + 0.5]) {
                        Expected::Background => got == u32::from_le_bytes(BACKGROUND),
                        Expected::Either => true,
                        Expected::Drawn { colour, tolerance } => {
                            drawn += 1;
                            got.to_le_bytes()
                                .iter()
                                .zip(colour)
                                .all(|(&got, want)| (f32::from(got) - want).abs() <= tolerance)
                        }
                    }
                };
                if !right {
                    if wrong < 8 {
                        println!("({x}, {y}): {got:#010x}");
                    }
                    wrong += 1;
                }
            }
        }
        println!("{drawn} pixels should be drawn, and {wrong} in all are wrong");
        ensure!(drawn > 0, "nothing should have been drawn, so this checks nothing");
        ensure!(wrong == 0, "{wrong} pixels are wrong");
        Ok(())
    }
}
