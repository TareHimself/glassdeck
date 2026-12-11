//! Draws a scene off-screen, and checks every pixel of it.

use std::num::NonZeroU8;

use anyhow::{Context, Result, ensure};
use murrine::abi::CoreReq;
use murrine::framebuffer::{Area, Image};
use murrine::pass::{Draw, Pass, Recorded, Recorder};
use murrine::pipeline::Blending;
use murrine::program::Program;
use murrine::texture::Tables;
use murrine::{Frame, Kbase, LinkedWork, Memory};

use crate::checks::{self, HEIGHT, ROWS, STRIDE, UNTOUCHED, WIDTH};

pub const BACKGROUND: [u8; 4] = [0x10, 0x20, 0x30, 0x40];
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
        let Recorded { pilot, geometry, fragments } = self.record(scene)?;
        ensure!(pilot.is_none(), "this only runs programs with no pilot");
        let geometry = geometry.context("the scene has nothing to draw")?;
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

    /// Draws as `draw` does, but submits both jobs and a fence together, as atoms from `atom` on, and
    /// checks every pixel once the fence signals, before taking kbase's events.
    pub fn draw_linked(
        &mut self,
        scene: &Scene,
        atom: u8,
        expected: impl Fn([f32; 2]) -> Expected,
    ) -> Result<()> {
        let mut work = LinkedWork::from_atom(NonZeroU8::new(atom).context("atom 0 can't be waited for")?);
        work.extend(self.record(scene)?.work())?;
        // SAFETY: as in `draw`, until every event below. Any error before then exits.
        let (fence, running) = checks::or_exit(unsafe { self.gpu.submit_linked(&work) });
        checks::or_exit(fence.wait(checks::EVENT_WAIT));
        let checked = self.check(expected);

        checks::finish(running)?;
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
            area: Area::all(&image),
            background: BACKGROUND,
            draws: &[Draw {
                viewport: Area::all(&image),
                scissor: Area::all(&image),
                blending: self.blending,
                tables: self.tables,
                root: &[data as u32, (data >> 32) as u32, a, b, c, d],
                vertices: scene.vertices,
            }],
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
