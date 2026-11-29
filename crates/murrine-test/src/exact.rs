//! Reads exact 32-bit results out of a canvas's picture, and compares its square roots with the CPU's.
//! Each result is in two pixels: its high 16 bits in the left half, and its low 16 in the right half at
//! the same place. Red and green hold them, and blue says which pixel it is.

use anyhow::{Result, ensure};

const CHANNELS: usize = 3;
/// How many of a kind's worst results to print
const SHOWN: usize = 3;

const SPECIAL: [f32; 8] =
    [0.0, -0.0, f32::INFINITY, f32::NEG_INFINITY, f32::NAN, 1.0, f32::MAX, f32::MIN_POSITIVE];

/// What the canvas takes the square root of, for result `n`.
pub fn input(n: u32) -> f32 {
    SPECIAL.get(n as usize).copied().unwrap_or_else(|| f32::from_bits(n.wrapping_mul(2_654_435_761)))
}

fn tag(x: u32, y: u32) -> u8 {
    (x ^ (y * 3)) as u8
}

/// The results in a picture whose rows start at the top.
pub fn results(rgb: &[u8], (width, height): (u32, u32)) -> Result<Vec<f32>> {
    ensure!(width.is_multiple_of(2), "the picture is {width} pixels wide, which can't be halved");
    ensure!(rgb.len() == width as usize * height as usize * CHANNELS, "the picture is {} bytes", rgb.len());
    let half = |x: u32, y: u32| {
        let at = (y as usize * width as usize + x as usize) * CHANNELS;
        let [high, low, found] = [rgb[at], rgb[at + 1], rgb[at + 2]];
        ensure!(found == tag(x, y), "pixel {x}, {y} says {found}, not {}", tag(x, y));
        Ok(u32::from(high) << 8 | u32::from(low))
    };
    (0..height)
        .flat_map(|y| (0..width / 2).map(move |x| (x, y)))
        .map(|(x, y)| Ok(f32::from_bits(half(x, y)? << 16 | half(x + width / 2, y)?)))
        .collect()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Kind {
    Zero,
    Infinity,
    /// A normal negative number, -infinity or NaN, so the result should be NaN
    NotANumber,
    /// Either sign. GPUs can treat these as 0.
    Subnormal,
    Normal,
}

impl Kind {
    const ALL: [Self; 5] = [Self::Zero, Self::Infinity, Self::NotANumber, Self::Subnormal, Self::Normal];

    fn of(x: f32) -> Self {
        match x {
            _ if x == 0.0 => Self::Zero,
            _ if x.is_subnormal() => Self::Subnormal,
            _ if x.is_nan() || x < 0.0 => Self::NotANumber,
            _ if x.is_infinite() => Self::Infinity,
            _ => Self::Normal,
        }
    }
}

/// How many floats apart two results are: 0 if they have the same bits or are both NaN, and nothing if
/// only one is NaN or they have different signs.
pub fn steps(found: f32, expected: f32) -> Option<u32> {
    match (found.is_nan(), expected.is_nan()) {
        (true, true) => Some(0),
        (false, false) if found.is_sign_negative() == expected.is_sign_negative() => {
            Some(found.to_bits().abs_diff(expected.to_bits()))
        }
        _ => None,
    }
}

#[derive(Debug, PartialEq)]
pub struct Summary {
    pub kind: Kind,
    pub count: usize,
    pub exact: usize,
    pub one_step: usize,
    pub further: usize,
    /// NaN for a number, a number for NaN, or the wrong sign
    pub wrong: usize,
    worst: Vec<(f32, f32, f32)>,
}

pub fn summaries(found: &[f32]) -> Vec<Summary> {
    Kind::ALL.into_iter().map(|kind| summary(found, kind)).filter(|summary| summary.count > 0).collect()
}

fn summary(found: &[f32], kind: Kind) -> Summary {
    let checked: Vec<_> = (0u32..)
        .zip(found)
        .map(|(n, &found)| (input(n), found))
        .filter(|&(x, _)| Kind::of(x) == kind)
        .map(|(x, found)| (steps(found, x.sqrt()), (x, found, x.sqrt())))
        .collect();
    let count = |wanted: fn(Option<u32>) -> bool| checked.iter().filter(|&&(steps, _)| wanted(steps)).count();
    let mut worst: Vec<_> = checked.iter().filter(|(steps, _)| *steps != Some(0)).collect();
    worst.sort_by_key(|(steps, _)| std::cmp::Reverse(steps.unwrap_or(u32::MAX)));
    Summary {
        kind,
        count: checked.len(),
        exact: count(|steps| steps == Some(0)),
        one_step: count(|steps| steps == Some(1)),
        further: count(|steps| steps.is_some_and(|steps| steps > 1)),
        wrong: count(|steps| steps.is_none()),
        worst: worst.into_iter().take(SHOWN).map(|&(_, values)| values).collect(),
    }
}

impl std::fmt::Display for Summary {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let Self { kind, count, exact, one_step, further, wrong, worst } = self;
        write!(f, "{kind:?}: {count}, of which {exact} exact, {one_step} one step out, {further} further, {wrong} wrong")?;
        for (x, found, expected) in worst {
            write!(f, "; sqrt({x:e}) was {found:e} ({:#010x}), not {expected:e} ({:#010x})", found.to_bits(), expected.to_bits())?;
        }
        Ok(())
    }
}

#[cfg(target_os = "linux")]
pub fn run(folder: &std::path::Path) -> Result<()> {
    use anyhow::Context;
    use glassdeck_gpu::gpu::Gpu;
    use glassdeck_gpu::live::{ARMS, MURRINE, Wanted};
    use glassdeck_gpu::program::render_size;
    use glassdeck_package::{CanvasFiles, Package};

    use crate::bench::decks;
    use crate::takeover::{Reader, START, open};

    let gpu = Gpu::open()?;
    for deck in decks(folder)? {
        let name = deck.file_stem().context("a canvas has no name")?.to_string_lossy().into_owned();
        let package = Package::open(&deck)?;
        let size = render_size(CanvasFiles::read(&package)?.canvas.scale);
        let reader = Reader::new(&gpu, size)?;
        for (wanted, expected) in [(Wanted::Murrine, MURRINE), (Wanted::Arms, ARMS)] {
            let mut canvas = open(&gpu, &package, false, wanted)?;
            ensure!(canvas.draw(&gpu, 0, START, |_| ())?.is_some(), "{name} wasn't drawn");
            ensure!(canvas.driver() == expected, "{name} was drawn with {}", canvas.driver());
            let picture = reader.read(&gpu, canvas.targets()[0].framebuffer)?;
            let found = results(&picture, size).with_context(|| format!("reading {name}, drawn with {expected}"))?;
            for summary in summaries(&found) {
                println!("{name}, {expected}, {summary}");
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    const SIZE: (u32, u32) = (64, 40);

    fn picture(result: impl Fn(u32) -> f32) -> Vec<u8> {
        let (width, height) = SIZE;
        let mut rgb = Vec::new();
        for y in 0..height {
            for x in 0..width {
                let bits = result(y * (width / 2) + x % (width / 2)).to_bits();
                let half = if x < width / 2 { bits >> 16 } else { bits & 0xffff };
                rgb.extend([(half >> 8) as u8, half as u8, tag(x, y)]);
            }
        }
        rgb
    }

    fn wrong(summaries: &[Summary]) -> usize {
        summaries.iter().map(|summary| summary.further + summary.wrong).sum()
    }

    #[test]
    fn reads_back_every_bit() {
        let found = results(&picture(input), SIZE).unwrap();
        assert_eq!(found.len(), (SIZE.0 / 2 * SIZE.1) as usize);
        assert!((0u32..).zip(&found).all(|(n, found)| found.to_bits() == input(n).to_bits()));
    }

    #[test]
    fn refuses_pixels_in_the_wrong_place() {
        let mut moved = picture(input);
        moved.rotate_left(SIZE.0 as usize * CHANNELS);
        assert!(results(&moved, SIZE).is_err());
        assert!(results(&picture(input)[1..], SIZE).is_err());
    }

    #[test]
    fn finds_exact_close_and_wrong_square_roots() {
        let exact = summaries(&results(&picture(|n| input(n).sqrt()), SIZE).unwrap());
        assert_eq!(exact.iter().map(|summary| summary.kind).collect::<Vec<_>>(), Kind::ALL);
        assert!(exact.iter().all(|summary| summary.exact == summary.count));

        let close = summaries(&results(&picture(|n| f32::from_bits(input(n).sqrt().to_bits() + u32::from(n == 5))), SIZE).unwrap());
        assert_eq!(close.iter().map(|summary| summary.one_step).sum::<usize>(), 1);
        assert_eq!(wrong(&close), 0);

        // x * (1 / sqrt(x)) with no special cases
        let plain = summaries(&results(&picture(|n| input(n) * (1.0 / input(n).sqrt())), SIZE).unwrap());
        assert!(plain.iter().filter(|summary| matches!(summary.kind, Kind::Zero | Kind::Infinity)).all(|summary| summary.wrong == summary.count));
    }

    #[test]
    fn a_wrong_sign_or_nan_is_not_close() {
        assert_eq!(steps(0.0, -0.0), None);
        assert_eq!(steps(f32::NAN, 1.0), None);
        assert_eq!(steps(1.0, f32::NAN), None);
        assert_eq!(steps(f32::NAN, f32::from_bits(0xffff_ffff)), Some(0));
    }
}
