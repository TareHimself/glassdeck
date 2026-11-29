//! Clears and draws into an RGBA16F image, then draws that image into an RGBA8 one, as a canvas with
//! several passes does.

use anyhow::{Context, Result, ensure};
use glassdeck_mali::framebuffer::{Area, Image, ImageFormat};
use glassdeck_mali::half;
use glassdeck_mali::pass::{Draw, Pass, Recorder};
use glassdeck_mali::pipeline::Blending;
use glassdeck_mali::program::Program;
use glassdeck_mali::texture::{self, Tables};
use glassdeck_mali::{Frame, Kbase, Memory};

use crate::checks::{self, UNTOUCHED};
use crate::painter::{Expected, Painter, Scene};
use crate::textures;

const ATOM: u8 = 1;
const WIDTH: u32 = 70;
const HEIGHT: u32 = 50;
/// Each row has space after it, and there's a row after the last, to check that nothing else is written.
const STRIDE: u32 = (WIDTH * 8).next_multiple_of(64) + 64;
const ROWS: u32 = HEIGHT + 1;
const CLEARED: [u8; 4] = [255, 0, 51, 128];
/// Starts and ends inside tiles
const CLEARED_AREA: ([u32; 2], [u32; 2]) = ([5, 3], [40, 33]);
const FRAME_PAGES: usize = 16;

const MASK: u32 = 0;
const SOURCE: u32 = 1;
const DRAWN: u32 = 2;

/// Far outside 0 to 1 in places, so clamping would show. Every value is exactly a half float.
fn source(x: u32, y: u32) -> [f32; 4] {
    [x as f32 * 0.25 - 8.0, y as f32 * 0.0625 - 1.0, 1000.0, 0.5]
}

struct Target<'a> {
    memory: Memory<'a>,
    image: Image,
}

impl<'a> Target<'a> {
    fn new(gpu: &'a Kbase) -> Result<Self> {
        let bytes = (STRIDE * ROWS) as usize;
        let mut memory = gpu.alloc(bytes.div_ceil(4096))?;
        memory.write_u32s(0, &vec![UNTOUCHED; bytes / 4]);
        let image = Image::new(ImageFormat::Rgba16F, memory.gpu_address(0), WIDTH, HEIGHT, STRIDE)?;
        Ok(Self { memory, image })
    }

    /// Checks each pixel `right` is told about, and that the rest are untouched.
    fn check(&self, area: Area, right: impl Fn(u32, u32, [u32; 2]) -> bool) -> Result<()> {
        let (min, max) = (area.min(), area.max());
        let mut wrong = 0;
        for y in 0..ROWS {
            for x in 0..STRIDE / 8 {
                let at = (y * STRIDE + x * 8) as usize;
                let got = [self.memory.read_u32(at), self.memory.read_u32(at + 4)];
                let inside = (min[0]..=max[0]).contains(&x) && (min[1]..=max[1]).contains(&y);
                let right = if inside { right(x, y, got) } else { got == [UNTOUCHED; 2] };
                if !right {
                    if wrong < 8 {
                        println!("({x}, {y}): {got:08x?}, {:?}", half::decode_pixel(got));
                    }
                    wrong += 1;
                }
            }
        }
        ensure!(wrong == 0, "{wrong} pixels are wrong");
        Ok(())
    }
}

fn program() -> Result<Program> {
    Program::parse(
        include_str!("../../../native/glassdeck-shaderc/compiled/textured.json"),
        include_bytes!("../../../native/glassdeck-shaderc/compiled/textured.vert.bin"),
        include_bytes!("../../../native/glassdeck-shaderc/compiled/textured.frag.bin"),
    )
}

/// `textured.slang`'s two triangles, showing all of `image` from the corner.
fn quad(image: u32) -> Vec<u32> {
    let [zero, one, width, height] = [0.0, 1.0, WIDTH as f32, HEIGHT as f32].map(f32::to_bits);
    let sampler = 0;
    vec![zero, zero, width, height, zero, zero, one, one, image, sampler]
}

fn root([width, height]: [u32; 2]) -> [u32; 4] {
    let opacity = 1.0f32.to_bits();
    [(2.0 / width as f32).to_bits(), (2.0 / height as f32).to_bits(), opacity, MASK]
}

pub fn run(gpu: &Kbase) -> Result<()> {
    let recorder = Recorder::new(gpu, program()?)?;
    let mut frame = Frame::new(gpu, FRAME_PAGES)?;

    let cleared = Target::new(gpu)?;
    let (min, max) = CLEARED_AREA;
    let area = Area::new(&cleared.image, min, max)?;
    let pass = Pass { image: cleared.image, area, background: CLEARED, draws: &[] };
    submit(gpu, &recorder, &mut frame, &pass, ATOM).context("clearing an RGBA16F image")?;
    let colour = half::encode_pixel(CLEARED.map(|channel| f32::from(channel) / 255.0))?;
    cleared.check(area, |_, _, got| got == colour).context("clearing part of an RGBA16F image")?;
    println!("milestone 5, clearing part of an RGBA16F image: PASS");

    let drawn = Target::new(gpu)?;
    let mut assets = Frame::new(gpu, FRAME_PAGES)?;
    let mut table = textures::upload(&mut assets, [1, 1], &[u32::MAX])?.to_vec();
    table.extend(upload_source(&mut assets)?);
    let surface = assets.push(&texture::surface(&drawn.image)?)?;
    table.extend(texture::texture(&drawn.image, surface)?);
    let tables = Tables {
        textures: assets.push_slice(&table)?,
        texture_count: 3,
        samplers: assets.push_slice(&texture::linear_sampler()?)?,
        sampler_count: 1,
    };

    let data = assets.push_slice(&quad(SOURCE))?.address();
    let [a, b, c, d] = root([WIDTH, HEIGHT]);
    let all = Area::all(&drawn.image);
    let draw = Draw {
        viewport: all,
        scissor: all,
        blending: Blending::Opaque,
        tables: Some(tables),
        root: &[data as u32, (data >> 32) as u32, a, b, c, d],
        vertices: 6,
    };
    let pass = Pass { image: drawn.image, area: all, background: CLEARED, draws: &[draw] };
    submit(gpu, &recorder, &mut frame, &pass, ATOM).context("drawing into an RGBA16F image")?;
    drawn
        .check(all, |x, y, got| {
            let close = |(got, want): (f32, f32)| (got - want).abs() <= 0.02;
            half::decode_pixel(got).into_iter().zip(source(x, y)).all(close)
        })
        .context("drawing into an RGBA16F image")?;
    println!("milestone 5, drawing values outside 0 to 1 into an RGBA16F image: PASS");

    let mut painter = Painter::new(gpu, program()?, Some(tables))?;
    let scene = Scene { vertices: 6, data: quad(DRAWN), root: root([checks::WIDTH, checks::HEIGHT]) };
    painter
        .draw_linked(&scene, ATOM, |[x, y]| {
            if x > WIDTH as f32 || y > HEIGHT as f32 {
                return Expected::Background;
            }
            let colour = source(x as u32, y as u32).map(|channel| channel.clamp(0.0, 1.0) * 255.0);
            Expected::Drawn { colour, tolerance: 3.0 }
        })
        .context("drawing an RGBA16F image into an RGBA8 one")?;
    println!("milestone 5, drawing an RGBA16F image into an RGBA8 one: PASS");
    Ok(())
}

fn upload_source(assets: &mut Frame) -> Result<texture::TextureWords> {
    let stride = (WIDTH * 8).next_multiple_of(64);
    let mut words = vec![0; (stride / 4 * HEIGHT) as usize];
    for (y, row) in (0..HEIGHT).zip(words.chunks_mut(stride as usize / 4)) {
        for (x, pixel) in (0..WIDTH).zip(row.chunks_mut(2)) {
            pixel.copy_from_slice(&half::encode_pixel(source(x, y))?);
        }
    }
    let base = assets.push_slice(&words)?.address();
    let image = Image::new(ImageFormat::Rgba16F, base, WIDTH, HEIGHT, stride)?;
    let surface = assets.push(&texture::surface(&image)?)?;
    texture::texture(&image, surface)
}

fn submit(gpu: &Kbase, recorder: &Recorder, frame: &mut Frame, pass: &Pass, atom: u8) -> Result<()> {
    // SAFETY: each call waits for its jobs, so none is running.
    unsafe { frame.reset() };
    let work = recorder.record(frame, pass)?.work(atom);
    let fence_atom = atom + work.len() as u8;
    // SAFETY: what the jobs use stays mapped and untouched until the events below. Any error before
    // then exits.
    let fence = checks::or_exit(unsafe { gpu.submit_linked(&work, fence_atom) });
    checks::or_exit(fence.wait(checks::EVENT_WAIT));
    checks::take_events(gpu, atom, fence_atom)
}
