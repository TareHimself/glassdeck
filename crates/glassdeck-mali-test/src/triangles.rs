//! Draws triangles off-screen and checks every pixel. Their corners are on whole pixels, so which
//! pixel centres they cover can be worked out exactly.

use std::time::Instant;

use anyhow::{Context, Result, ensure};
use glassdeck_mali::abi::CoreReq;
use glassdeck_mali::draw::{self, DrawJob, POSITION_STRIDE, Triangles};
use glassdeck_mali::framebuffer::{self, Area, Image};
use glassdeck_mali::pipeline::{self, Blending};
use glassdeck_mali::program::Program;
use glassdeck_mali::job::{self, Job};
use glassdeck_mali::{Code, Frame, GpuPtr, Kbase, Memory, Work, tiler};

use crate::checks::{self, HEIGHT, ROWS, STRIDE, UNTOUCHED, WIDTH};

const BACKGROUND: [u8; 4] = [0x10, 0x20, 0x30, 0x40];
const HEAP_PAGES: usize = 256;
/// Keeps the end of the heap below the top of GPU memory, where `tiler::heap` refuses it.
const GAP_PAGES: usize = 1;
const FRAME_PAGES: usize = 4;
const LINKED_FRAMES: u8 = 40;
const FIRST_LINKED_ATOM: u8 = 20;
const BLENDED_ATOM: u8 = 150;

const RED: [f32; 4] = [1.0, 0.0, 0.0, 1.0];
const GREEN: [f32; 4] = [0.0, 1.0, 0.0, 1.0];
const BLUE: [f32; 4] = [0.0, 0.0, 1.0, 1.0];
const WHITE: [f32; 4] = [1.0; 4];

#[derive(Clone, Copy)]
struct Corner {
    at: [i32; 2],
    colour: [f32; 4],
}

/// What a pixel should be.
#[derive(Clone, Copy)]
enum Expected {
    Background,
    /// Channels from 0 to 255, each within `tolerance`
    Drawn { colour: [f32; 4], tolerance: f32 },
    /// Its centre is exactly on an edge.
    Either,
}

pub fn run(gpu: &Kbase) -> Result<()> {
    let program = Program::parse(
        include_str!("../../../native/glassdeck-shaderc/compiled/triangle.json"),
        include_bytes!("../../../native/glassdeck-shaderc/compiled/triangle.vert.bin"),
        include_bytes!("../../../native/glassdeck-shaderc/compiled/triangle.frag.bin"),
    )?;
    let code = gpu.load_code([&program.vertex_code, &program.fragment_code])?;
    let [vertex, fragment] = code.addresses();
    println!("vertex code at {vertex:#x}, fragment code at {fragment:#x}");

    let bytes = (STRIDE * ROWS) as usize;
    let mut painter = Painter {
        gpu,
        blending: Blending::Opaque,
        program,
        code,
        heap: gpu.alloc(HEAP_PAGES + GAP_PAGES)?,
        frame: Frame::new(gpu, FRAME_PAGES)?,
        pixels: gpu.alloc(bytes.div_ceil(4096))?,
    };

    let corners = [[20, 10], [170, 30], [60, 110]];
    let half_green = [1.0, 0.5, 1.0, 1.0];
    let tint = [0.2, 0.8, 0.6, 1.0];
    painter.draw(&corners.map(|at| Corner { at, colour: half_green }), tint, 7)?;
    let flat = Expected::Drawn { colour: [51.0, 102.0, 153.0, 255.0], tolerance: 0.5 };
    painter
        .check(|centre| match weights(corners, centre) {
            Some(weights) if weights.contains(&0.0) => Expected::Either,
            Some(_) => flat,
            None => Expected::Background,
        })
        .context("drawing one triangle")?;
    println!("milestone 3, one triangle: PASS");

    let colours = [RED, GREEN, BLUE];
    let blended: [Corner; 3] =
        std::array::from_fn(|i| Corner { at: corners[i], colour: colours[i] });
    painter.draw(&blended, WHITE, 9)?;
    painter
        .check(|centre| match weights(corners, centre) {
            Some(weights) if weights.contains(&0.0) => Expected::Either,
            Some([r, g, b]) => Expected::Drawn {
                colour: [r, g, b, 1.0].map(|channel| channel * 255.0),
                tolerance: 1.5,
            },
            None => Expected::Background,
        })
        .context("blending a triangle's corner colours")?;
    println!("milestone 3, colours across a triangle: PASS");

    let rectangle = Rectangle { min: [33, 17], max: [150, 101], colour: WHITE };
    painter.draw(&rectangle.corners(), tint, 11)?;
    let colour = [51.0, 204.0, 153.0, 255.0];
    painter
        .check(|centre| match rectangle.covers(centre) {
            true => Expected::Drawn { colour, tolerance: 0.5 },
            false => Expected::Background,
        })
        .context("drawing two triangles as a rectangle")?;
    println!("milestone 3, two triangles with no gap: PASS");

    let started = Instant::now();
    let mirrored = corners.map(|[x, y]| [WIDTH as i32 - x, y]);
    for frame in 0..LINKED_FRAMES {
        let corners = if frame % 2 == 0 { corners } else { mirrored };
        let atom = FIRST_LINKED_ATOM + frame * 3;
        painter
            .draw_linked(
                &corners.map(|at| Corner { at, colour: half_green }),
                tint,
                atom,
                |centre| match weights(corners, centre) {
                    Some(weights) if weights.contains(&0.0) => Expected::Either,
                    Some(_) => flat,
                    None => Expected::Background,
                },
            )
            .with_context(|| format!("drawing linked frame {frame}"))?;
    }
    println!("{LINKED_FRAMES} linked frames, with their checks, took {:?}", started.elapsed());
    println!("milestone 4, linked jobs: PASS");

    painter.blending = Blending::Premultiplied;
    let corners: Vec<Corner> = BLENDED.iter().flat_map(Rectangle::corners).collect();
    painter
        .draw_linked(&corners, WHITE, BLENDED_ATOM, |centre| {
            let covering = BLENDED.iter().filter(|rectangle| rectangle.covers(centre));
            match covering.clone().next() {
                None => Expected::Background,
                Some(_) => Expected::Drawn {
                    colour: covering.fold(BACKGROUND.map(f32::from), Rectangle::over),
                    tolerance: 1.0,
                },
            }
        })
        .context("blending rectangles")?;
    println!("milestone 4, blending: PASS");
    Ok(())
}

struct Rectangle {
    min: [i32; 2],
    max: [i32; 2],
    /// Premultiplied
    colour: [f32; 4],
}

/// Overlapping, and drawn in this order in one draw.
const BLENDED: [Rectangle; 5] = [
    Rectangle { min: [20, 10], max: [120, 80], colour: [0.5, 0.25, 0.0, 0.5] },
    Rectangle { min: [70, 40], max: [180, 110], colour: [0.0, 0.2, 0.6, 0.75] },
    // Opaque, then one that only adds light, then one that does nothing
    Rectangle { min: [90, 30], max: [130, 100], colour: [1.0, 0.8, 0.2, 1.0] },
    Rectangle { min: [10, 60], max: [110, 90], colour: [0.2, 0.0, 0.1, 0.0] },
    Rectangle { min: [5, 5], max: [190, 115], colour: [0.0; 4] },
];

impl Rectangle {
    fn corners(&self) -> [Corner; 6] {
        let ([left, top], [right, bottom]) = (self.min, self.max);
        [
            [left, top],
            [right, top],
            [left, bottom],
            [left, bottom],
            [right, top],
            [right, bottom],
        ]
        .map(|at| Corner { at, colour: self.colour })
    }

    fn covers(&self, point: [f32; 2]) -> bool {
        (0..2).all(|i| (self.min[i] as f32..self.max[i] as f32).contains(&point[i]))
    }

    /// It over `below`, whose channels are from 0 to 255, rounded as the target stores it.
    fn over(below: [f32; 4], rectangle: &Self) -> [f32; 4] {
        let [.., alpha] = rectangle.colour;
        std::array::from_fn(|i| {
            (rectangle.colour[i] * 255.0 + below[i] * (1.0 - alpha)).min(255.0).round()
        })
    }
}

struct Painter<'a> {
    gpu: &'a Kbase,
    blending: Blending,
    program: Program,
    code: Code<'a, 2>,
    heap: Memory<'a>,
    frame: Frame<'a>,
    pixels: Memory<'a>,
}

/// A recorded draw's jobs: vertex shading and tiling, then the fragments.
struct Recorded {
    geometry: GpuPtr<DrawJob>,
    fragments: GpuPtr<Job>,
}

impl Painter<'_> {
    /// Draws on a cleared image: first vertex shading and tiling as `atom`, then, only if that
    /// worked, the fragments as the next atom.
    fn draw(&mut self, corners: &[Corner], tint: [f32; 4], atom: u8) -> Result<()> {
        let Recorded { geometry, fragments } = self.record(corners, tint)?;
        let Self { gpu, frame, .. } = self;

        // SAFETY: the jobs only use `frame`, `code`, `heap` and `pixels`, which all stay mapped and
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
    fn draw_linked(
        &mut self,
        corners: &[Corner],
        tint: [f32; 4],
        atom: u8,
        expected: impl Fn([f32; 2]) -> Expected,
    ) -> Result<()> {
        let Recorded { geometry, fragments } = self.record(corners, tint)?;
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

    fn record(&mut self, corners: &[Corner], tint: [f32; 4]) -> Result<Recorded> {
        // SAFETY: each draw waits for its jobs, so none is running.
        unsafe { self.frame.reset() };
        for offset in (0..(STRIDE * ROWS) as usize).step_by(4) {
            self.pixels.write_u32s(offset, &[UNTOUCHED]);
        }
        let Self { gpu, blending, program, frame, .. } = self;
        let image = Image::rgba8(self.pixels.gpu_address(0), WIDTH, HEIGHT, STRIDE)?;
        let all = Area::all(&image);
        let vertices = corners.len() as u32;

        let data: Vec<u32> = corners.iter().flat_map(vertex_words).collect();
        let data = frame.push_slice(&data)?.address();
        let mut root = vec![data as u32, (data >> 32) as u32];
        root.extend(tint.map(f32::to_bits));
        let push_uniforms = program.push_uniforms(&root, WIDTH, HEIGHT)?;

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
        let fragment_state = pipeline::fragment_state(program, *blending, fragment_code)?;
        let triangles = Triangles {
            vertices,
            vertex_state: frame.push(&pipeline::vertex_state(program, vertex_code)?)?,
            fragment_state: frame.push(&fragment_state)?,
            push_uniforms: frame.push_slice(&push_uniforms)?,
            vertex_varyings: frame.push_slice(&vertex_varyings)?,
            fragment_varyings: frame.push_slice(&fragment_varyings)?,
            varying_buffers: frame.push(&varying_buffers)?,
            positions,
            viewport: frame.push(&draw::viewport(all)?)?,
            thread_storage: frame.push(&draw::no_thread_storage()?)?,
            tiler,
        };
        let geometry = frame.push(&draw::job(program, &triangles)?)?;

        let samples = frame.push(&framebuffer::sample_locations())?;
        let framebuffer = framebuffer::clear(&image, all, BACKGROUND, samples, Some(tiler))?;
        let framebuffer = frame.push(&framebuffer)?;
        let fragments = frame.push(&job::fragment(framebuffer, all.tiles(), None)?)?;
        Ok(Recorded { geometry, fragments })
    }

    /// Checks every pixel against what's `expected` at its centre, and the memory around the image.
    fn check(&self, expected: impl Fn([f32; 2]) -> Expected) -> Result<()> {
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

/// A vertex as `triangle.slang` reads it, in clip space, where -1 is the left and top.
fn vertex_words(corner: &Corner) -> [u32; 6] {
    let [x, y] = corner.at.map(|side| side as f32);
    let [r, g, b, a] = corner.colour;
    [x / WIDTH as f32 * 2.0 - 1.0, y / HEIGHT as f32 * 2.0 - 1.0, r, g, b, a].map(f32::to_bits)
}

/// How much each corner counts towards `point`, or `None` if it's outside the triangle. One is
/// exactly 0 on an edge: every number here is a multiple of 0.5 until the division.
fn weights([a, b, c]: [[i32; 2]; 3], point: [f32; 2]) -> Option<[f32; 3]> {
    let [a, b, c] = [a, b, c].map(|corner| corner.map(|side| side as f32));
    let cross = |from: [f32; 2], to: [f32; 2], at: [f32; 2]| {
        (to[0] - from[0]) * (at[1] - from[1]) - (to[1] - from[1]) * (at[0] - from[0])
    };
    let area = cross(a, b, c);
    let weights = [cross(b, c, point), cross(c, a, point), cross(a, b, point)];
    let weights = weights.map(|weight| weight / area);
    weights.iter().all(|&weight| weight >= 0.0).then_some(weights)
}
