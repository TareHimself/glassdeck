//! A board's pictures: each PNG a widget or effect draws goes in as what the keyboard's GPU reads, and a
//! sprite's cells are cut again into slots of their own, each with a copy of its edge round it.

use std::fmt;

use serde_json::{Map, Value, json};

use crate::error::{OtherError, Result};
use crate::sprite::{SpriteLayout, SpriteProblem, SpriteSheet};

/// Most a sprite's part is across and down, unless one slot is bigger.
pub const PART_SIDE: u32 = 1024;
/// A cell's edge copy, and the rounding that keeps an ASTC block inside one slot
const EDGE: u32 = 1;
const BLOCK: u32 = 4;

/// Why a picture can't be read.
#[derive(Debug)]
pub enum PictureProblem {
    Decoding(png::DecodingError),
    TooLarge,
}

impl fmt::Display for PictureProblem {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Decoding(error) => write!(f, "couldn't read the PNG: {error}"),
            Self::TooLarge => write!(f, "the PNG is too large"),
        }
    }
}

impl std::error::Error for PictureProblem {}

impl From<png::DecodingError> for PictureProblem {
    fn from(error: png::DecodingError) -> Self {
        Self::Decoding(error)
    }
}

/// Makes the bytes a board holds for a picture, from premultiplied RGBA.
pub trait PictureEncoder {
    fn encode(&self, rgba: &[u8], width: u32, height: u32) -> Result<Vec<u8>, OtherError>;
}

/// What a board's pictures are.
#[derive(Clone, Copy)]
pub enum BoardPictures<'a> {
    /// The deck's PNGs and sprites as they are, for a board drawn on the PC
    AsTheyAre,
    /// Encoded for the keyboard's GPU, with sprites cut again into slots
    ForTheKeyboard(&'a dyn PictureEncoder),
}

/// Premultiplied RGBA, row by row
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Picture {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

impl Picture {
    pub fn decode_png(bytes: &[u8]) -> Result<Self, PictureProblem> {
        let mut decoder = png::Decoder::new(std::io::Cursor::new(bytes));
        decoder.set_transformations(png::Transformations::EXPAND | png::Transformations::STRIP_16);
        let mut reader = decoder.read_info()?;
        let mut buffer = vec![0; reader.output_buffer_size().ok_or(PictureProblem::TooLarge)?];
        let info = reader.next_frame(&mut buffer)?;
        let pixels = &buffer[..info.buffer_size()];
        let rgba: Vec<u8> = match info.color_type {
            png::ColorType::Rgba => pixels.to_vec(),
            png::ColorType::Rgb => pixels.as_chunks::<3>().0.iter().flat_map(|p| [p[0], p[1], p[2], 255]).collect(),
            png::ColorType::GrayscaleAlpha => pixels.as_chunks::<2>().0.iter().flat_map(|p| [p[0], p[0], p[0], p[1]]).collect(),
            png::ColorType::Grayscale => pixels.iter().flat_map(|&g| [g, g, g, 255]).collect(),
            png::ColorType::Indexed => unreachable!("EXPAND turns a palette into colours"),
        };
        Ok(Self { width: info.width, height: info.height, rgba: premultiplied(rgba) })
    }

    fn pixel(&self, x: u32, y: u32) -> [u8; 4] {
        let at = ((y * self.width + x) * 4) as usize;
        self.rgba[at..at + 4].try_into().expect("four bytes")
    }
}

fn premultiplied(mut rgba: Vec<u8>) -> Vec<u8> {
    for pixel in rgba.as_chunks_mut::<4>().0 {
        let alpha = u16::from(pixel[3]);
        for channel in &mut pixel[..3] {
            *channel = ((u16::from(*channel) * alpha + 127) / 255) as u8;
        }
    }
    rgba
}

/// Where a sprite's cells go in the board: each in a slot rounded up to whole ASTC blocks, with its
/// edge copied round it so filtering never reaches the next.
pub fn slot_of(cell: (u32, u32)) -> (u32, u32) {
    ((cell.0 + 2 * EDGE).next_multiple_of(BLOCK), (cell.1 + 2 * EDGE).next_multiple_of(BLOCK))
}

/// A sprite's frames cut again into parts of slots, and the board's `.sprite.json` for them.
pub fn recut_sprite(sheet: &SpriteSheet, layout: &SpriteLayout, parts: &[Picture]) -> Result<(Vec<u8>, Vec<Picture>)> {
    if sheet.slot.is_some() {
        return Err(SpriteProblem::HasSlots.into());
    }
    let (cw, ch) = layout.cell;
    let slot = slot_of(layout.cell);
    let across = (PART_SIDE / slot.0).max(1);
    let down = (PART_SIDE / slot.1).max(1);
    let frames = layout.frames();
    let mut out = Vec::new();
    for first in (0..frames).step_by((across * down) as usize) {
        let count = (frames - first).min(across * down);
        let columns = count.min(across);
        let rows = count.div_ceil(columns);
        let mut part = Picture { width: columns * slot.0, height: rows * slot.1, rgba: vec![0; (columns * slot.0 * rows * slot.1 * 4) as usize] };
        for index in 0..count {
            let (from, column, row) = layout.place_of(first + index);
            let source = &parts[from];
            let (left, top) = (column * cw, row * ch);
            let (x0, y0) = (index % columns * slot.0, index / columns * slot.1);
            for y in 0..slot.1 {
                let sy = top + y.saturating_sub(EDGE).min(ch - 1);
                for x in 0..slot.0 {
                    let sx = left + x.saturating_sub(EDGE).min(cw - 1);
                    let at = (((y0 + y) * part.width + x0 + x) * 4) as usize;
                    part.rgba[at..at + 4].copy_from_slice(&source.pixel(sx, sy));
                }
            }
        }
        out.push(part);
    }
    let mut json = Map::new();
    json.insert("cell".into(), json!({ "w": cw, "h": ch }));
    json.insert("slot".into(), json!({ "w": slot.0, "h": slot.1 }));
    json.insert("cells".into(), json!(frames));
    json.insert("delay".into(), json!(sheet.delay_ms));
    let delays: Map<String, Value> = sheet.delays.iter().map(|(frame, ms)| (frame.to_string(), json!(ms))).collect();
    if !delays.is_empty() {
        json.insert("delays".into(), Value::Object(delays));
    }
    Ok((serde_json::to_vec(&Value::Object(json))?, out))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn png(width: u32, height: u32, pixel: impl Fn(u32, u32) -> [u8; 4]) -> Vec<u8> {
        let mut bytes = Vec::new();
        let mut encoder = png::Encoder::new(&mut bytes, width, height);
        encoder.set_color(png::ColorType::Rgba);
        let rgba: Vec<u8> = (0..height).flat_map(|y| (0..width).map(move |x| (x, y))).flat_map(|(x, y)| pixel(x, y)).collect();
        encoder.write_header().unwrap().write_image_data(&rgba).unwrap();
        bytes
    }

    #[test]
    fn a_png_decodes_premultiplied() {
        let picture = Picture::decode_png(&png(2, 1, |x, _| if x == 0 { [200, 100, 50, 255] } else { [200, 100, 50, 128] })).unwrap();
        assert_eq!((picture.width, picture.height), (2, 1));
        assert_eq!(picture.rgba, [200, 100, 50, 255, 100, 50, 25, 128]);
    }

    #[test]
    fn slots_hold_a_cell_and_its_edge_in_whole_blocks() {
        assert_eq!(slot_of((64, 64)), (68, 68));
        assert_eq!(slot_of((5, 2)), (8, 4));
        assert_eq!(slot_of((2, 6)), (4, 8));
    }

    #[test]
    fn a_sprite_is_cut_again_into_slots_with_its_edges_copied() {
        let colour = |frame: u32, x: u32, y: u32| [frame as u8 * 40, x as u8, y as u8, 255];
        let deck = png(4, 2, |x, y| colour(x / 2 + 2 * y, x % 2, 0));
        let sheet = SpriteSheet::parse(br#"{ "cell": { "w": 2, "h": 1 }, "cells": 3, "delay": 50, "delays": { "2": 70 } }"#).unwrap();
        let layout = sheet.layout(&[(4, 2)]).unwrap();
        let (json, parts) = recut_sprite(&sheet, &layout, &[Picture::decode_png(&deck).unwrap()]).unwrap();
        let board = SpriteSheet::parse(&json).unwrap();
        assert_eq!((board.slot, board.cells, board.delay_ms, board.delays.get(&2)), (Some((4, 4)), Some(3), 50, Some(&70)));
        let [part] = &parts[..] else { panic!("one part") };
        assert_eq!((part.width, part.height), (12, 4), "three slots in a row");
        assert_eq!(board.layout(&[(part.width, part.height)]).unwrap().delays, [50, 70, 50]);
        for frame in 0..3 {
            for y in 0..4 {
                for x in 0..4 {
                    let inside = (x.clamp(1, 2) - 1, 0);
                    assert_eq!(part.pixel(frame * 4 + x, y), colour(frame, inside.0, inside.1), "frame {frame} at ({x}, {y})");
                }
            }
        }
    }

    #[test]
    fn parts_hold_at_most_a_side_of_slots() {
        let sheet = SpriteSheet::parse(br#"{ "cell": { "w": 254, "h": 510 } }"#).unwrap();
        let frames = 12;
        let picture = Picture { width: 254 * frames, height: 510, rgba: vec![9; (254 * frames * 510 * 4) as usize] };
        let layout = sheet.layout(&[(picture.width, picture.height)]).unwrap();
        let (_, parts) = recut_sprite(&sheet, &layout, &[picture]).unwrap();
        let sizes: Vec<_> = parts.iter().map(|p| (p.width, p.height)).collect();
        assert_eq!(sizes, [(1024, 1024), (1024, 512)], "4 by 2 slots of 256x512, then the 4 left");
    }
}
