//! Draws image backgrounds as glassdeck-gpu does, off-screen, and compares ours with the picture itself
//! and with ARM's. It's a run of its own, as both drivers share its process, as they do in glassdeck-gpu.

use anyhow::{Context, Result, ensure};
use glassdeck_gpu::gpu::{BufferFormat, Gpu};
use glassdeck_gpu::image::Picture;
use glassdeck_gpu::live::{ARMS, MURRINE, Wanted, draw_image};

use crate::canvases::verdict;
use crate::compare::Differences;
use crate::takeover::Reader;

/// The panel's size, then one whose rows need padding.
const SIZES: [(u32, u32); 2] = [(1920, 1080), (301, 199)];
/// Each pixel is read at its centre, so only rounding can differ.
const TOLERANCE: u8 = 1;

pub fn run() -> Result<()> {
    let gpu = Gpu::open()?;
    let mut failed = Vec::new();
    for size in SIZES {
        let picture = picture(size);
        for turned in [false, true] {
            let name = format!("{}x{}, turned {turned}", size.0, size.1);
            let passed = draw(&gpu, &picture, turned).with_context(|| name.clone())?;
            println!("an image, {name}: {}", verdict(passed));
            if !passed {
                failed.push(name);
            }
        }
    }
    ensure!(failed.is_empty(), "these images are wrong: {}", failed.join("; "));
    Ok(())
}

/// No two neighbouring pixels match, and every side is different, so any mix-up shows.
fn picture((width, height): (u32, u32)) -> Picture {
    let pixel = |x: u32, y: u32| [(x * 7 + y * 3) as u8, (y * 11 + x / 16) as u8, (x * 13 + y * 5 + 40) as u8];
    let rgb = (0..height).flat_map(|y| (0..width).flat_map(move |x| pixel(x, y))).collect();
    Picture { width, height, rgb }
}

fn draw(gpu: &Gpu, picture: &Picture, turned: bool) -> Result<bool> {
    let size = (picture.width, picture.height);
    let reader = Reader::new(gpu, size)?;
    let mut pictures = Vec::new();
    for (wanted, expected) in [(Wanted::Murrine, MURRINE), (Wanted::Arms, ARMS)] {
        let target = gpu.target(size.0, size.1, BufferFormat::Xrgb8888)?;
        let driver = draw_image(gpu, picture, &target, turned, wanted, |_| ())?;
        ensure!(driver == expected, "it was drawn with {driver}, not {expected}");
        pictures.push(reader.read(gpu, target.framebuffer)?);
    }
    let mut passed = true;
    let source = if turned { half_turn(&picture.rgb) } else { picture.rgb.clone() };
    for (name, a, b) in [
        ("ours and the picture", &pictures[0], &source),
        ("ARM's and the picture", &pictures[1], &source),
        ("ours and ARM's", &pictures[0], &pictures[1]),
    ] {
        let found = Differences::between(a, b)?;
        println!("{name}: {found}, allowed {TOLERANCE}");
        passed &= found.largest <= TOLERANCE;
    }
    Ok(passed)
}

fn half_turn(rgb: &[u8]) -> Vec<u8> {
    rgb.as_chunks::<3>().0.iter().rev().flatten().copied().collect()
}
