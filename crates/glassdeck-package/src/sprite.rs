//! Sprites: `<name>.sprite.json` says how its parts, `<name>.sprite.1.png`, `<name>.sprite.2.png`, ...,
//! are cut into frames and how long each is shown. Frames fill part 1, then part 2, left to right, then
//! down, so only the last part can be part-full.

use std::collections::BTreeMap;
use std::fmt;

use serde::{Deserialize, Serialize};
use specta::Type;

use crate::resource::ResourceName;

const SHEET_SUFFIX: &str = ".sprite.json";
const PART_INFIX: &str = ".sprite.";
const PNG_SIGNATURE: &[u8] = b"\x89PNG\r\n\x1a\n";
/// 12 frames a second
pub const DEFAULT_DELAY_MS: u32 = 83;
/// A cell and its one-pixel edge copy fit in 2048 pixels.
pub const MAX_CELL_SIDE: u32 = 2046;

/// What is wrong with a sprite's `.sprite.json` or parts. Parts and frames count from 1.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum SpriteProblem {
    /// The `.sprite.json` has a field that is missing or of the wrong type, in serde's words
    Malformed { message: String },
    NotASheet { name: String },
    CellSize { w: u32, h: u32 },
    NoCells,
    /// Only the sprites that Glassdeck writes for the keyboard have a slot
    HasSlots,
    SlotTooSmall,
    /// `frame` is left out for the delay of every frame
    NoDelay { frame: Option<u32> },
    NotAFrame { frame: String },
    DelayPastTheEnd { frame: u32, frames: u32 },
    NoParts { first: String },
    /// The parts before `part` are there, but not the one just before it
    PartMissing { missing: String },
    PartWithoutSheet { sheet: String },
    PartIsNoPng { part: String },
    PartSize { part: u32, width: u32, height: u32, w: u32, h: u32 },
    TooFewCells { room: u32, cells: u32 },
    /// Only the last part can have empty cells
    EmptyPart { frames: u32 },
    TooManyFrames,
}

impl fmt::Display for SpriteProblem {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Malformed { message } => f.write_str(message),
            Self::NotASheet { name } => write!(f, "{name} isn't a .sprite.json"),
            Self::CellSize { w, h } => write!(f, "the cell is {w}x{h}, but each side must be 1 to {MAX_CELL_SIDE}"),
            Self::NoCells => write!(f, "\"cells\" must be at least 1"),
            Self::HasSlots => write!(f, "\"slot\" is only for the sprites that Glassdeck makes for the keyboard. Leave it out"),
            Self::SlotTooSmall => write!(f, "\"slot\" must be at least 2 pixels wider and higher than \"cell\""),
            Self::NoDelay { frame: None } => write!(f, "\"delay\" must be at least 1 ms"),
            Self::NoDelay { frame: Some(frame) } => write!(f, "the delay of frame {frame} must be at least 1 ms"),
            Self::NotAFrame { frame } => write!(f, "{frame:?} in \"delays\" must be a frame number, counting from 1"),
            Self::DelayPastTheEnd { frame, frames } => write!(f, "\"delays\" has frame {frame}, but the sprite has {frames} frames"),
            Self::NoParts { first } => write!(f, "the sprite has no pictures. The first must be {first}"),
            Self::PartMissing { missing } => write!(f, "the sprite is missing {missing}"),
            Self::PartWithoutSheet { sheet } => write!(f, "this picture is part of a sprite, but {sheet} is missing"),
            Self::PartIsNoPng { part } => write!(f, "{part} isn't a PNG"),
            Self::PartSize { part, width, height, w, h } => write!(f, "picture {part} is {width}x{height}, which isn't a whole number of {w}x{h} cells"),
            Self::TooFewCells { room, cells } => write!(f, "\"cells\" is {cells}, but the pictures have room for {room}"),
            Self::EmptyPart { frames } => write!(f, "the {frames} frames don't reach the last picture. Delete the empty pictures"),
            Self::TooManyFrames => write!(f, "the sprite has too many frames"),
        }
    }
}

impl std::error::Error for SpriteProblem {}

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
    pub fn of(name: ResourceName) -> Result<Self, SpriteProblem> {
        match SpriteFile::of(name.as_str()) {
            Some(SpriteFile::Sheet { .. }) => Ok(Self(name)),
            _ => Err(SpriteProblem::NotASheet { name: name.as_str().to_owned() }),
        }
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
    pub fn parts<T, E>(&self, mut read: impl FnMut(ResourceName) -> Result<Option<T>, E>) -> impl Iterator<Item = Result<T, E>> {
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
    pub fn parse(bytes: &[u8]) -> Result<Self, SpriteProblem> {
        let refuse_if = |wrong: bool, problem| if wrong { Err(problem) } else { Ok(()) };
        let file: SheetFile = serde_json::from_slice(bytes).map_err(|e| SpriteProblem::Malformed { message: e.to_string() })?;
        let CellFile { w, h } = file.cell;
        refuse_if(![w, h].iter().all(|side| (1..=MAX_CELL_SIDE).contains(side)), SpriteProblem::CellSize { w, h })?;
        refuse_if(file.cells == Some(0), SpriteProblem::NoCells)?;
        let slot = file.slot.map(|CellFile { w: sw, h: sh }| (sw, sh));
        refuse_if(slot.is_some_and(|(sw, sh)| sw < w + 2 || sh < h + 2), SpriteProblem::SlotTooSmall)?;
        let delay_ms = file.delay.unwrap_or(DEFAULT_DELAY_MS);
        refuse_if(delay_ms == 0, SpriteProblem::NoDelay { frame: None })?;
        let mut delays = BTreeMap::new();
        for (frame, ms) in file.delays {
            let number = frame.parse::<u32>().ok().filter(|&n| n >= 1 && n.to_string() == frame).ok_or(SpriteProblem::NotAFrame { frame })?;
            refuse_if(ms == 0, SpriteProblem::NoDelay { frame: Some(number) })?;
            delays.insert(number, ms);
        }
        Ok(Self { cell: (w, h), slot, cells: file.cells, delay_ms, delays })
    }

    /// Lays its frames out over parts of these sizes, in order. There's at least one.
    pub fn layout(&self, parts: &[(u32, u32)]) -> Result<SpriteLayout, SpriteProblem> {
        let (w, h) = self.slot.unwrap_or(self.cell);
        let mut grids = Vec::new();
        for (index, &(width, height)) in parts.iter().enumerate() {
            if width % w != 0 || height % h != 0 {
                return Err(SpriteProblem::PartSize { part: index as u32 + 1, width, height, w, h });
            }
            grids.push((width / w, height / h));
        }
        let room: u64 = grids.iter().map(|&(c, r)| u64::from(c) * u64::from(r)).sum();
        let last = grids.last().map_or(0, |&(c, r)| u64::from(c) * u64::from(r));
        let count = |cells: u64| u32::try_from(cells).map_err(|_| SpriteProblem::TooManyFrames);
        let (room, room_before_the_last) = (count(room)?, count(room - last)?);
        let frames = self.cells.unwrap_or(room);
        if frames > room {
            return Err(SpriteProblem::TooFewCells { room, cells: frames });
        }
        if frames <= room_before_the_last {
            return Err(SpriteProblem::EmptyPart { frames });
        }
        if let Some((&frame, _)) = self.delays.range(frames + 1..).next() {
            return Err(SpriteProblem::DelayPastTheEnd { frame, frames });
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
        let parts: Vec<String> = sheet.parts(|part| Ok(held.contains(&part.as_str()).then(|| part.as_str().to_owned()))).collect::<Result<_, ()>>().unwrap();
        assert_eq!(parts, ["a/run.sprite.1.png", "a/run.sprite.2.png"], "parts stop at the first one missing");
        let failing: Result<Vec<()>, String> = sheet.parts(|part| Err(part.as_str().to_owned())).collect();
        assert_eq!(failing, Err("a/run.sprite.1.png".to_owned()));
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
