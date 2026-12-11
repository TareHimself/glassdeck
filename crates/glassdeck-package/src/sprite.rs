//! Sprites: `<name>.sprite.json` says how its parts, `<name>.sprite.1.png`, `<name>.sprite.2.png`, ...,
//! are cut into frames and how long each is shown. Frames fill part 1, then part 2, left to right, then
//! down, so only the last part can be part-full.

use std::collections::BTreeMap;

use anyhow::{Context, Result, ensure};
use serde::Deserialize;

use crate::resource::ResourceName;

const SHEET_SUFFIX: &str = ".sprite.json";
const PART_INFIX: &str = ".sprite.";
const PNG_SIGNATURE: &[u8] = b"\x89PNG\r\n\x1a\n";
/// 12 frames a second
pub const DEFAULT_DELAY_MS: u32 = 83;
/// A cell and its one-pixel edge copy fit in 2048 pixels.
pub const MAX_CELL_SIDE: u32 = 2046;

/// What a file is to a sprite, by its name.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SpriteFile<'a> {
    /// `<stem>.sprite.json`
    Sheet { stem: &'a str },
    /// `<stem>.sprite.<number>.png`, from 1
    Part { stem: &'a str, number: u32 },
}

impl<'a> SpriteFile<'a> {
    pub fn of(name: &'a str) -> Option<Self> {
        let named = |stem: &str| !stem.is_empty() && !stem.ends_with('/');
        if let Some(stem) = name.strip_suffix(SHEET_SUFFIX) {
            return named(stem).then_some(Self::Sheet { stem });
        }
        let (stem, number) = name.strip_suffix(".png")?.rsplit_once(PART_INFIX)?;
        let counted = !number.starts_with('0') && number.bytes().all(|b| b.is_ascii_digit());
        let number = number.parse().ok().filter(|&n| counted && n >= 1)?;
        named(stem).then_some(Self::Part { stem, number })
    }
}

/// A sprite's `.sprite.json`, which its parts are named after.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct SpriteSheetName(ResourceName);

impl SpriteSheetName {
    pub fn of(name: ResourceName) -> Result<Self> {
        ensure!(matches!(SpriteFile::of(name.as_str()), Some(SpriteFile::Sheet { .. })), "{} isn't a .sprite.json", name.as_str());
        Ok(Self(name))
    }

    pub fn name(&self) -> &ResourceName {
        &self.0
    }

    /// Part `number`, counting from 1.
    pub fn part(&self, number: u32) -> ResourceName {
        let stem = self.0.as_str().strip_suffix(SHEET_SUFFIX).expect("a sheet's name ends in .sprite.json");
        ResourceName::parse(&format!("{stem}{PART_INFIX}{number}.png")).expect("a sheet's parts have resource names too")
    }

    /// What `read` makes of each part from 1, until it finds no part with that number.
    pub fn parts<T>(&self, mut read: impl FnMut(ResourceName) -> Result<Option<T>>) -> impl Iterator<Item = Result<T>> {
        (1..).map_while(move |number| read(self.part(number)).transpose())
    }
}

/// The width and height in a PNG's header.
pub fn png_size(bytes: &[u8]) -> Option<(u32, u32)> {
    let header = bytes.strip_prefix(PNG_SIGNATURE)?;
    let field = |at: usize| Some(u32::from_be_bytes(header.get(at..at + 4)?.try_into().ok()?));
    (header.get(4..8)? == b"IHDR").then_some(())?;
    Some((field(8)?, field(12)?))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct CellFile {
    w: u32,
    h: u32,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SheetFile {
    cell: CellFile,
    slot: Option<CellFile>,
    cells: Option<u32>,
    delay: Option<u32>,
    #[serde(default)]
    delays: BTreeMap<String, u32>,
}

/// A `.sprite.json`, before its parts are known.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SpriteSheet {
    pub cell: (u32, u32),
    /// Only in a board: each cell sits 1 pixel in from the corner of a slot this big
    pub slot: Option<(u32, u32)>,
    /// `None`: every cell of every part
    pub cells: Option<u32>,
    pub delay_ms: u32,
    /// Frames, from 1, shown for other than `delay_ms`
    pub delays: BTreeMap<u32, u32>,
}

impl SpriteSheet {
    pub fn parse(bytes: &[u8]) -> Result<Self> {
        let file: SheetFile = serde_json::from_slice(bytes).context("reading a .sprite.json")?;
        let CellFile { w, h } = file.cell;
        ensure!((1..=MAX_CELL_SIDE).contains(&w) && (1..=MAX_CELL_SIDE).contains(&h), "a cell can't be {w}x{h}: each side is 1 to {MAX_CELL_SIDE}");
        ensure!(file.cells != Some(0), "a sprite needs at least one cell");
        let slot = file.slot.map(|CellFile { w: sw, h: sh }| (sw, sh));
        ensure!(slot.is_none_or(|(sw, sh)| sw >= w + 2 && sh >= h + 2), "a slot holds its cell and a pixel round it");
        let delay_ms = file.delay.unwrap_or(DEFAULT_DELAY_MS);
        ensure!(delay_ms >= 1, "a frame's delay is at least 1 ms");
        let mut delays = BTreeMap::new();
        for (frame, ms) in file.delays {
            let number = frame.parse::<u32>().ok().filter(|&n| n >= 1 && n.to_string() == frame).with_context(|| format!("delays: {frame:?} isn't a frame number from 1"))?;
            ensure!(ms >= 1, "delays: frame {number}'s delay is at least 1 ms");
            delays.insert(number, ms);
        }
        Ok(Self { cell: (w, h), slot, cells: file.cells, delay_ms, delays })
    }

    /// Lays its frames out over parts of these sizes, in order.
    pub fn layout(&self, parts: &[(u32, u32)]) -> Result<SpriteLayout> {
        ensure!(!parts.is_empty(), "a sprite has at least one part");
        let (w, h) = self.slot.unwrap_or(self.cell);
        let mut grids = Vec::new();
        for (index, &(width, height)) in parts.iter().enumerate() {
            ensure!(width % w == 0 && height % h == 0, "part {} is {width}x{height}, which isn't a whole number of {w}x{h} cells", index + 1);
            grids.push((width / w, height / h));
        }
        let room: u64 = grids.iter().map(|&(c, r)| u64::from(c) * u64::from(r)).sum();
        let last = grids.last().map_or(0, |&(c, r)| u64::from(c) * u64::from(r));
        let frames = u64::from(self.cells.unwrap_or(u32::MAX)).min(room);
        ensure!(self.cells.is_none_or(|cells| u64::from(cells) <= room), "its parts have room for {room} cells, not {}", self.cells.unwrap_or_default());
        ensure!(frames > room - last, "only the last part can be part-full, but {frames} cells leave more than the last part empty");
        let frames = u32::try_from(frames).context("a sprite has too many frames")?;
        if let Some((&frame, _)) = self.delays.range(frames + 1..).next() {
            anyhow::bail!("delays: frame {frame} is past its {frames} frames");
        }
        let delays = (1..=frames).map(|frame| self.delays.get(&frame).copied().unwrap_or(self.delay_ms)).collect();
        Ok(SpriteLayout { cell: self.cell, grids, delays })
    }
}

/// A sprite's frames: where each is and how long it's shown.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SpriteLayout {
    pub cell: (u32, u32),
    /// Each part's columns and rows
    pub grids: Vec<(u32, u32)>,
    /// Each frame's, in ms
    pub delays: Vec<u32>,
}

impl SpriteLayout {
    pub fn frames(&self) -> u32 {
        self.delays.len() as u32
    }

    /// Frame `index` (from 0): its part (from 0), column and row.
    pub fn place_of(&self, index: u32) -> (usize, u32, u32) {
        let mut left = index;
        for (part, &(columns, rows)) in self.grids.iter().enumerate() {
            let room = columns * rows;
            if left < room {
                return (part, left % columns, left / columns);
            }
            left -= room;
        }
        unreachable!("frame {index} is past the sprite's frames")
    }

    pub fn duration_ms(&self) -> u64 {
        self.delays.iter().map(|&ms| u64::from(ms)).sum()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sheets_and_parts_are_known_by_name() {
        assert_eq!(SpriteFile::of("run.sprite.json"), Some(SpriteFile::Sheet { stem: "run" }));
        assert_eq!(SpriteFile::of("pets/run.sprite.12.png"), Some(SpriteFile::Part { stem: "pets/run", number: 12 }));
        for other in ["run.png", "run.sprite.0.png", "run.sprite.01.png", "run.sprite.x.png", ".sprite.json", "a/.sprite.1.png", "run.sprite.1.jpg"] {
            assert_eq!(SpriteFile::of(other), None, "{other}");
        }
        let sheet = SpriteSheetName::of(ResourceName::parse("a/run.sprite.json").unwrap()).unwrap();
        assert_eq!(sheet.part(2).as_str(), "a/run.sprite.2.png");
        let held = ["a/run.sprite.1.png", "a/run.sprite.2.png", "a/run.sprite.4.png"];
        let parts: Vec<String> = sheet.parts(|part| Ok(held.contains(&part.as_str()).then(|| part.as_str().to_owned()))).collect::<Result<_>>().unwrap();
        assert_eq!(parts, ["a/run.sprite.1.png", "a/run.sprite.2.png"], "parts stop at the first one missing");
        let failing: Result<Vec<()>> = sheet.parts(|part| anyhow::bail!("can't read {}", part.as_str())).collect();
        assert!(failing.unwrap_err().to_string().contains("can't read a/run.sprite.1.png"));
        assert!(SpriteSheetName::of(ResourceName::parse("a/run.sprite.1.png").unwrap()).is_err());
    }

    #[test]
    fn a_png_header_gives_its_size() {
        let mut png = PNG_SIGNATURE.to_vec();
        png.extend([0, 0, 0, 13]);
        png.extend(b"IHDR");
        png.extend(256u32.to_be_bytes());
        png.extend(64u32.to_be_bytes());
        assert_eq!(png_size(&png), Some((256, 64)));
        assert_eq!(png_size(b"\x89PNG\r\n\x1a\n\0\0\0\x0dIHDR\0\0"), None);
        assert_eq!(png_size(b"GIF89a"), None);
    }

    #[test]
    fn delays_default_and_override_by_frame() {
        let sheet = SpriteSheet::parse(br#"{ "cell": { "w": 8, "h": 4 }, "cells": 5, "delay": 40, "delays": { "1": 1000, "5": 7 } }"#).unwrap();
        let layout = sheet.layout(&[(16, 8), (16, 4)]).unwrap();
        assert_eq!(layout.delays, [1000, 40, 40, 40, 7]);
        assert_eq!(layout.duration_ms(), 1127);
        assert_eq!([0, 3, 4].map(|i| layout.place_of(i)), [(0, 0, 0), (0, 1, 1), (1, 0, 0)]);
        let plain = SpriteSheet::parse(br#"{ "cell": { "w": 8, "h": 8 } }"#).unwrap().layout(&[(16, 8)]).unwrap();
        assert_eq!(plain.delays, [DEFAULT_DELAY_MS; 2]);
    }

    #[test]
    fn bad_sheets_are_refused() {
        let layout = |json: &str, parts: &[(u32, u32)]| SpriteSheet::parse(json.as_bytes()).and_then(|s| s.layout(parts));
        for (json, parts) in [
            (r#"{ "cell": { "w": 0, "h": 4 } }"#, &[(8, 8)][..]),
            (r#"{ "cell": { "w": 4, "h": 4 }, "cells": 0 }"#, &[(8, 8)]),
            (r#"{ "cell": { "w": 4, "h": 4 }, "delay": 0 }"#, &[(8, 8)]),
            (r#"{ "cell": { "w": 4, "h": 4 }, "fps": 12 }"#, &[(8, 8)]),
            (r#"{ "cell": { "w": 4, "h": 4 }, "delays": { "01": 5 } }"#, &[(8, 8)]),
            (r#"{ "cell": { "w": 4, "h": 4 }, "delays": { "5": 5 } }"#, &[(8, 8)]),
            (r#"{ "cell": { "w": 3, "h": 4 } }"#, &[(8, 8)]),
            (r#"{ "cell": { "w": 4, "h": 4 }, "cells": 5 }"#, &[(8, 8)]),
            (r#"{ "cell": { "w": 4, "h": 4 }, "cells": 3 }"#, &[(8, 8), (4, 4)]),
            (r#"{ "cell": { "w": 4, "h": 4 } }"#, &[]),
        ] {
            assert!(layout(json, parts).is_err(), "{json} {parts:?}");
        }
    }
}
