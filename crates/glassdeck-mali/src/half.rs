//! Half floats, which RGBA16F images are made of.

use anyhow::{Result, ensure};

/// How much larger a float's exponent is, in the bits of the float
const REBIAS: u32 = (127 - 15) << 23;
const SMALLEST: f32 = 1.0 / 16384.0;
const LARGEST: f32 = 65504.0;

/// The nearest half, or the even one of two as near. Only 0 can be closer to 0 than `SMALLEST`.
pub fn encode(value: f32) -> Result<u16> {
    let size = value.abs();
    ensure!(size == 0.0 || (SMALLEST..=LARGEST).contains(&size), "{value} doesn't fit a normal half float");
    let sign = (value.to_bits() >> 16) as u16 & 0x8000;
    if size == 0.0 {
        return Ok(sign);
    }
    let bits = size.to_bits() - REBIAS;
    let odd = bits >> 13 & 1;
    Ok(sign | ((bits + 0xfff + odd) >> 13) as u16)
}

pub fn decode(half: u16) -> f32 {
    let sign = if half & 0x8000 == 0 { 1.0 } else { -1.0 };
    let exponent = i32::from(half >> 10 & 0x1f);
    let fraction = f32::from(half & 0x3ff) / 1024.0;
    sign * match exponent {
        0 => fraction * SMALLEST,
        31 if fraction == 0.0 => f32::INFINITY,
        31 => f32::NAN,
        _ => (1.0 + fraction) * 2f32.powi(exponent - 15),
    }
}

/// An RGBA16F pixel, as the GPU reads it from memory.
pub fn encode_pixel(rgba: [f32; 4]) -> Result<[u32; 2]> {
    let [r, g, b, a] = rgba.map(encode);
    let pair = |low: u16, high: u16| u32::from(high) << 16 | u32::from(low);
    Ok([pair(r?, g?), pair(b?, a?)])
}

pub fn decode_pixel([rg, ba]: [u32; 2]) -> [f32; 4] {
    [rg, rg >> 16, ba, ba >> 16].map(|half| decode(half as u16))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn known_values_encode() {
        for (value, half) in [
            (0.0, 0),
            (1.0, 0x3c00),
            (-2.0, 0xc000),
            (0.5, 0x3800),
            (SMALLEST, 0x0400),
            (LARGEST, 0x7bff),
            (1.0 / 3.0, 0x3555),
        ] {
            assert_eq!(encode(value).unwrap(), half, "{value}");
        }
    }

    #[test]
    fn ties_go_to_the_even_half() {
        let half_a_step = 1.0 / 2048.0;
        assert_eq!(encode(1.0 + half_a_step).unwrap(), 0x3c00);
        assert_eq!(encode(1.0 + half_a_step * 3.0).unwrap(), 0x3c02);
    }

    #[test]
    fn every_normal_half_survives_a_round_trip() {
        for half in (0..=u16::MAX).filter(|half| (1..31).contains(&(half >> 10 & 0x1f))) {
            assert_eq!(encode(decode(half)).unwrap(), half);
        }
        assert_eq!(decode(1), SMALLEST / 1024.0);
        assert!(decode(0x7c00).is_infinite() && decode(0x7e00).is_nan());
    }

    #[test]
    fn values_that_dont_fit_are_refused() {
        for value in [65520.0, -1e9, 1e-6, f32::INFINITY, f32::NAN] {
            assert!(encode(value).is_err(), "{value}");
        }
    }

    #[test]
    fn a_pixel_is_red_first() {
        let pixel = [1.0, -2.0, 0.5, 0.0];
        assert_eq!(encode_pixel(pixel).unwrap(), [0xc000_3c00, 0x0000_3800]);
        assert_eq!(decode_pixel([0xc000_3c00, 0x0000_3800]), pixel);
    }
}
