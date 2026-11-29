//! Compares pictures of the same frame, each as RGB bytes with the top row first.

use std::fmt;

use anyhow::{Result, ensure};

/// How far apart a channel can be before its pixel counts as different.
pub const TOLERANCE: u8 = 4;
const LIMITS: [u8; 4] = [1, 2, TOLERANCE, 16];

fn pixels(rgb: &[u8]) -> &[[u8; 3]] {
    rgb.as_chunks().0
}

fn apart(a: &[u8; 3], b: &[u8; 3]) -> u8 {
    a.iter().zip(b).map(|(a, b)| a.abs_diff(*b)).max().unwrap_or(0)
}

fn check_sizes(pictures: &[&[u8]]) -> Result<()> {
    let len = pictures.first().map_or(0, |picture| picture.len());
    let same = pictures.iter().all(|picture| picture.len() == len);
    ensure!(len > 0 && len.is_multiple_of(3) && same, "the pictures aren't the same size, or aren't RGB");
    Ok(())
}

/// How two pictures differ, by each pixel's furthest channel.
#[derive(Debug, PartialEq)]
pub struct Differences {
    over: [usize; LIMITS.len()],
    average: f64,
    pub largest: u8,
    /// Where the largest is, counting pixels from the top left
    at: usize,
}

impl Differences {
    pub fn between(a: &[u8], b: &[u8]) -> Result<Self> {
        check_sizes(&[a, b])?;
        let (mut over, mut total, mut largest, mut largest_at) = ([0; LIMITS.len()], 0u64, 0, 0);
        for (at, (a, b)) in pixels(a).iter().zip(pixels(b)).enumerate() {
            let furthest = apart(a, b);
            total += u64::from(furthest);
            for (over, limit) in over.iter_mut().zip(LIMITS) {
                *over += usize::from(furthest > limit);
            }
            if furthest > largest {
                (largest, largest_at) = (furthest, at);
            }
        }
        Ok(Self { over, average: total as f64 / pixels(a).len() as f64, largest, at: largest_at })
    }

    pub fn at(&self, width: u32) -> (usize, usize) {
        (self.at % width as usize, self.at / width as usize)
    }
}

impl fmt::Display for Differences {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        let Self { over, average, largest, .. } = self;
        write!(f, "pixels out by more than {LIMITS:?}: {over:?}; average {average:.3}, largest {largest}")
    }
}

/// Which drawings are alone in differing from two that agree, in pixels.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct OddOneOut {
    pub ours: usize,
    pub arm: usize,
    pub pc: usize,
    /// No two agree, or one agrees with two that don't agree with each other.
    pub unclear: usize,
}

impl OddOneOut {
    pub fn among(ours: &[u8], arm: &[u8], pc: &[u8]) -> Result<Self> {
        check_sizes(&[ours, arm, pc])?;
        let mut odd = Self::default();
        for ((ours, arm), pc) in pixels(ours).iter().zip(pixels(arm)).zip(pixels(pc)) {
            let agree = |a, b| apart(a, b) <= TOLERANCE;
            match (agree(ours, arm), agree(ours, pc), agree(arm, pc)) {
                (true, true, true) => {}
                (false, false, true) => odd.ours += 1,
                (false, true, false) => odd.arm += 1,
                (true, false, false) => odd.pc += 1,
                _ => odd.unclear += 1,
            }
        }
        Ok(odd)
    }
}

impl fmt::Display for OddOneOut {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        let Self { ours, arm, pc, unclear } = self;
        write!(f, "pixels where one differs from the other two by more than {TOLERANCE}: only ours {ours}, only ARM's {arm}, only the PC's {pc}; unclear {unclear}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const GREY: [u8; 3] = [100; 3];
    const NEAR: [u8; 3] = [100, 104, 100];
    const FAR: [u8; 3] = [100, 100, 105];

    #[test]
    fn differences_use_each_pixels_furthest_channel() {
        let a = [GREY, GREY, GREY, GREY].concat();
        let b = [GREY, NEAR, FAR, [80, 100, 100]].concat();
        let found = Differences::between(&a, &b).unwrap();
        assert_eq!(found, Differences { over: [3, 3, 2, 1], average: 29.0 / 4.0, largest: 20, at: 3 });
        assert_eq!(found.at(2), (1, 1));
    }

    #[test]
    fn only_a_drawing_that_two_others_agree_against_is_the_odd_one_out() {
        let far = [50; 3];
        let among = |ours: [u8; 3], arm: [u8; 3], pc: [u8; 3]| OddOneOut::among(&ours, &arm, &pc).unwrap();
        let none = OddOneOut::default;
        assert_eq!(among(GREY, NEAR, GREY), none());
        assert_eq!(among(far, GREY, NEAR), OddOneOut { ours: 1, ..none() });
        assert_eq!(among(GREY, far, NEAR), OddOneOut { arm: 1, ..none() });
        assert_eq!(among(GREY, NEAR, far), OddOneOut { pc: 1, ..none() });
        assert_eq!(among(GREY, far, [200; 3]), OddOneOut { unclear: 1, ..none() });
        assert_eq!(among([104; 3], GREY, [108; 3]), OddOneOut { unclear: 1, ..none() });
    }

    #[test]
    fn pictures_of_different_sizes_are_refused() {
        assert!(Differences::between(&GREY, &[GREY, GREY].concat()).is_err());
        assert!(Differences::between(&[], &[]).is_err());
        assert!(OddOneOut::among(&GREY, &GREY, &[0; 4]).is_err());
    }
}
