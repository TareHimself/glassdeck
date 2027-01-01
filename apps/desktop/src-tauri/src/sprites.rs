//! Sprites in the gallery: what a sprite's files say, a GIF added as a sprite or as its first frame, and
//! a sprite's timing.

use std::collections::BTreeMap;
use std::fs;
use std::io::Cursor;
use std::path::Path;

use glassdeck_package::{MAX_CELL_SIDE, SpriteFile, SpriteProblem, SpriteSheet, SpriteSheetName, png_size, ResourceName, path_key};
use image::codecs::gif::GifDecoder;
use image::codecs::png::PngEncoder;
use image::imageops::FilterType;
use image::{AnimationDecoder, ImageEncoder, RgbaImage};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};
use specta::Type;

use crate::library::{LibraryError, io};
use crate::logged::logged;
use crate::resources::{ResourceError, invalid};

/// Most a deck's sprite part is across and down, unless one cell is bigger
const PART_SIDE: u32 = 1024;
/// A GIF read whole, for its frames and for the dialog to play it
const MAX_GIF_BYTES: u64 = 8 * 1024 * 1024;
/// Browsers show a GIF frame of 10 ms or less for 100 ms, so GIFs are made for that
const SHORT_GIF_DELAY_MS: u32 = 10;
const SHORT_GIF_SHOWN_MS: u32 = 100;
const SHEET_SUFFIX: &str = ".sprite.json";

/// One part of a sprite, as the gallery draws it: `columns` by `rows` cells.
#[derive(Clone, Debug, Serialize, Type)]
pub struct SpritePart {
    pub path: String,
    pub columns: u32,
    pub rows: u32,
}

/// What a `.sprite.json` and its parts say, or why they can't be read.
#[derive(Clone, Debug, Serialize, Type)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum SpriteView {
    Ready {
        cell_w: u32,
        cell_h: u32,
        parts: Vec<SpritePart>,
        /// Every frame's delay, in ms
        delays: Vec<u32>,
        /// The delay most frames have, which the timing dialog edits as one
        delay: u32,
    },
    Broken {
        problem: BrokenSprite,
    },
}

#[derive(Clone, Debug, PartialEq, Serialize, Type)]
#[serde(tag = "why", rename_all = "snake_case")]
pub enum BrokenSprite {
    Mistake { problem: SpriteProblem },
    /// The log says why
    Unreadable,
}

/// The sprite whose sheet is at `path` in a half (`half_root`).
pub fn view(half_root: &Path, path: &str) -> SpriteView {
    match read_view(half_root, path) {
        Ok(view) => view,
        Err(e) => {
            let problem = e.downcast_ref::<SpriteProblem>().map_or(BrokenSprite::Unreadable, |problem| BrokenSprite::Mistake { problem: problem.clone() });
            logged(&format!("reading {path}"), &e, SpriteView::Broken { problem })
        }
    }
}

fn read_view(half_root: &Path, path: &str) -> anyhow::Result<SpriteView> {
    let sheet = SpriteSheet::parse(&fs::read(half_root.join(path))?)?;
    let name = SpriteSheetName::of(ResourceName::parse(path)?)?;
    let found = name.parts(|part| {
        let Ok(bytes) = fs::read(half_root.join(part.as_str())) else { return Ok(None) };
        let size = png_size(&bytes).ok_or_else(|| SpriteProblem::PartIsNoPng { part: part.as_str().to_owned() })?;
        Ok(Some((part.as_str().to_owned(), size)))
    });
    let (paths, sizes): (Vec<String>, Vec<(u32, u32)>) = found.collect::<anyhow::Result<Vec<_>>>()?.into_iter().unzip();
    let layout = sheet.layout(&sizes)?;
    let parts = paths.into_iter().zip(&layout.grids).map(|(path, &(columns, rows))| SpritePart { path, columns, rows }).collect();
    Ok(SpriteView::Ready { cell_w: layout.cell.0, cell_h: layout.cell.1, parts, delays: layout.delays, delay: sheet.delay_ms })
}

/// A sprite's parts, beside its sheet, numbered from 1 for as long as they're there.
pub fn part_paths(half_root: &Path, sheet: &str) -> Result<Vec<String>, LibraryError> {
    let name = SpriteSheetName::of(crate::resources::resource_path(sheet)?).map_err(|problem| invalid(ResourceError::Sprite { file: sheet.to_owned(), problem }))?;
    name.parts(|part| Ok(half_root.join(part.as_str()).is_file().then(|| part.as_str().to_owned()))).collect()
}

pub fn is_sheet(path: &str) -> bool {
    matches!(SpriteFile::of(path), Some(SpriteFile::Sheet { .. }))
}

/// A GIF's frames, each its whole picture with how long it's shown. Runs of the same picture are one frame.
struct GifFrames {
    width: u32,
    height: u32,
    frames: Vec<(RgbaImage, u32)>,
}

fn decode_gif(source: &Path) -> Result<GifFrames, LibraryError> {
    let bytes = read_gif(source)?;
    let unreadable = |e: image::ImageError| logged(&format!("reading {}", source.display()), &e.into(), LibraryError::InvalidResource { problem: ResourceError::GifUnreadable { file: name_of(source) } });
    let decoder = GifDecoder::new(Cursor::new(bytes)).map_err(unreadable)?;
    let mut frames: Vec<(RgbaImage, u32)> = Vec::new();
    for frame in decoder.into_frames() {
        let frame = frame.map_err(unreadable)?;
        let (numerator, denominator) = frame.delay().numer_denom_ms();
        let ms = (numerator as f64 / f64::from(denominator.max(1))).round() as u32;
        let ms = if ms <= SHORT_GIF_DELAY_MS { SHORT_GIF_SHOWN_MS } else { ms };
        let picture = frame.into_buffer();
        match frames.last_mut() {
            Some((last, delay)) if *last == picture => *delay += ms,
            _ => frames.push((picture, ms)),
        }
    }
    let (width, height) = frames.first().map(|(p, _)| p.dimensions()).ok_or_else(|| invalid(ResourceError::GifWithoutFrames { file: name_of(source) }))?;
    Ok(GifFrames { width, height, frames })
}

fn read_gif(source: &Path) -> Result<Vec<u8>, LibraryError> {
    let len = fs::metadata(source).map_err(io(format!("reading {}", source.display())))?.len();
    if len > MAX_GIF_BYTES {
        return Err(invalid(ResourceError::GifTooBig { file: name_of(source), megabytes: (MAX_GIF_BYTES / 1024 / 1024) as u32 }));
    }
    fs::read(source).map_err(io(format!("reading {}", source.display())))
}

fn png_bytes(picture: &RgbaImage) -> Result<Vec<u8>, LibraryError> {
    let mut bytes = Vec::new();
    PngEncoder::new(&mut bytes)
        .write_image(picture.as_raw(), picture.width(), picture.height(), image::ExtendedColorType::Rgba8)
        .map_err(crate::library::failed(crate::library::LibraryTask::SavePicture))?;
    Ok(bytes)
}

/// What the add-GIF dialog shows.
#[derive(Clone, Debug, Serialize, Type)]
pub struct GifFacts {
    /// The name it gets, without an extension
    pub name: String,
    pub width: u32,
    pub height: u32,
    /// After runs of the same picture are made one
    pub frames: u32,
    pub first_frame_bytes: u32,
    /// Where the GIF is, allowed for the dialog to play
    pub path: String,
}

pub fn gif_facts(half_dir: &Path, source: &Path) -> Result<GifFacts, LibraryError> {
    let gif = decode_gif(source)?;
    let first = png_bytes(&gif.frames[0].0)?;
    Ok(GifFacts {
        name: free_stem(half_dir, &stem_of(source)?),
        width: gif.width,
        height: gif.height,
        frames: gif.frames.len() as u32,
        first_frame_bytes: u32::try_from(first.len()).unwrap_or(u32::MAX),
        path: source.to_string_lossy().into_owned(),
    })
}

/// How a GIF goes in.
#[derive(Clone, Copy, Debug, Deserialize, Type)]
#[serde(tag = "as", rename_all = "snake_case")]
pub enum GifAs {
    /// Every frame, at this size, with the GIF's timing
    Sprite { width: u32, height: u32 },
    /// Only the first frame, as a PNG
    FirstFrame,
}

/// Adds the GIF at `source` to `half_dir`, and gives back the path it got there.
pub fn add_gif(half_dir: &Path, prefix: &str, source: &Path, how: GifAs) -> Result<String, LibraryError> {
    let gif = decode_gif(source)?;
    let stem = free_stem(half_dir, &stem_of(source)?);
    fs::create_dir_all(half_dir).map_err(io(format!("creating {}", half_dir.display())))?;
    let write = |name: &str, bytes: &[u8]| fs::write(half_dir.join(name), bytes).map_err(io(format!("writing {name}")));
    match how {
        GifAs::FirstFrame => {
            let name = format!("{stem}.png");
            write(&name, &png_bytes(&gif.frames[0].0)?)?;
            Ok(format!("{prefix}{name}"))
        }
        GifAs::Sprite { width, height } => {
            let cell = (width, height);
            if !(1..=MAX_CELL_SIDE).contains(&width) || !(1..=MAX_CELL_SIDE).contains(&height) {
                return Err(invalid(ResourceError::FrameSize { width, height, longest: MAX_CELL_SIDE }));
            }
            let frames: Vec<(RgbaImage, u32)> = gif
                .frames
                .into_iter()
                .map(|(picture, ms)| if picture.dimensions() == cell { (picture, ms) } else { (image::imageops::resize(&picture, width, height, FilterType::Triangle), ms) })
                .collect();
            let sheet = format!("{stem}{SHEET_SUFFIX}");
            for (number, part) in (1..).zip(parts_of(&frames, cell)) {
                write(&format!("{stem}.sprite.{number}.png"), &png_bytes(&part)?)?;
            }
            let delays: Vec<u32> = frames.iter().map(|(_, ms)| *ms).collect();
            write(&sheet, &sheet_json(cell, frames.len() as u32, &delays))?;
            Ok(format!("{prefix}{sheet}"))
        }
    }
}

/// Frames laid out left to right, then down, in parts of up to `PART_SIDE` square; only the last is part-full.
fn parts_of(frames: &[(RgbaImage, u32)], (w, h): (u32, u32)) -> Vec<RgbaImage> {
    let across = (PART_SIDE / w).max(1);
    let down = (PART_SIDE / h).max(1);
    frames
        .chunks((across * down) as usize)
        .map(|chunk| {
            let columns = (chunk.len() as u32).min(across);
            let rows = (chunk.len() as u32).div_ceil(columns);
            let mut part = RgbaImage::new(columns * w, rows * h);
            for (index, (picture, _)) in chunk.iter().enumerate() {
                let index = index as u32;
                image::imageops::replace(&mut part, picture, i64::from(index % columns * w), i64::from(index / columns * h));
            }
            part
        })
        .collect()
}

/// The delay most frames have (the shorter on a tie), and the frames that differ from it.
fn common_delay(delays: &[u32]) -> (u32, BTreeMap<u32, u32>) {
    let mut counts: BTreeMap<u32, u32> = BTreeMap::new();
    for &ms in delays {
        *counts.entry(ms).or_default() += 1;
    }
    let delay = counts.iter().max_by(|a, b| a.1.cmp(b.1).then(b.0.cmp(a.0))).map_or(glassdeck_package::DEFAULT_DELAY_MS, |(&ms, _)| ms);
    let differ = (1..).zip(delays).filter(|&(_, &ms)| ms != delay).map(|(frame, &ms)| (frame, ms)).collect();
    (delay, differ)
}

fn sheet_json((w, h): (u32, u32), cells: u32, delays: &[u32]) -> Vec<u8> {
    let (delay, differ) = common_delay(delays);
    let mut json = Map::new();
    json.insert("cell".into(), json!({ "w": w, "h": h }));
    json.insert("cells".into(), json!(cells));
    json.insert("delay".into(), json!(delay));
    if !differ.is_empty() {
        json.insert("delays".into(), Value::Object(differ.iter().map(|(frame, ms)| (frame.to_string(), json!(ms))).collect()));
    }
    serde_json::to_vec_pretty(&Value::Object(json)).expect("JSON of numbers")
}

/// Sets every frame's delay of the sprite at `path`: `delays` holds each frame's, from the first.
pub fn set_timing(half_root: &Path, path: &str, delays: &[u32]) -> Result<(), LibraryError> {
    let file = half_root.join(path);
    let read = fs::read(&file).map_err(io(format!("reading {path}")))?;
    SpriteSheet::parse(&read).map_err(|problem| invalid(ResourceError::Sprite { file: path.to_owned(), problem }))?;
    let before = match view(half_root, path) {
        SpriteView::Ready { delays, .. } => delays,
        SpriteView::Broken { problem } => return Err(invalid(broken(path, problem))),
    };
    if delays.len() != before.len() {
        return Err(invalid(ResourceError::DelayCount { file: path.to_owned(), frames: before.len() as u32, delays: delays.len() as u32 }));
    }
    if delays.contains(&0) {
        return Err(invalid(ResourceError::NoDelay));
    }
    let mut json: Map<String, Value> = serde_json::from_slice(&read).map_err(crate::library::internal("reading a sprite"))?;
    let (delay, differ) = common_delay(delays);
    json.insert("delay".into(), json!(delay));
    json.remove("delays");
    if !differ.is_empty() {
        json.insert("delays".into(), Value::Object(differ.iter().map(|(frame, ms)| (frame.to_string(), json!(ms))).collect()));
    }
    fs::write(&file, serde_json::to_vec_pretty(&Value::Object(json)).expect("JSON")).map_err(io(format!("writing {path}")))
}

/// How a PNG is cut into frames: `across` by `down` cells, of which the first `frames` play.
#[derive(Clone, Copy, Debug, Deserialize, Type)]
pub struct Cutting {
    pub across: u32,
    pub down: u32,
    pub frames: u32,
    /// ms, every frame
    pub delay: u32,
}

/// Makes the PNG at `path` a sprite: it becomes `<stem>.sprite.1.png`, beside a new `<stem>.sprite.json`.
/// Gives back the sheet's path.
pub fn use_as_sprite(half_root: &Path, path: &str, cutting: Cutting) -> Result<String, LibraryError> {
    let stem = path.strip_suffix(".png").filter(|_| SpriteFile::of(path).is_none()).ok_or_else(|| invalid(ResourceError::PartOfASprite { file: path.to_owned() }))?;
    let Cutting { across, down, frames, delay } = cutting;
    let source = half_root.join(path);
    let bytes = fs::read(&source).map_err(io(format!("reading {path}")))?;
    let (w, h) = png_size(&bytes).ok_or_else(|| invalid(ResourceError::NotAPng { file: path.to_owned() }))?;
    if across == 0 || down == 0 || w % across != 0 || h % down != 0 {
        return Err(invalid(ResourceError::UnevenSplit { file: path.to_owned(), width: w, height: h, across, down }));
    }
    let cells = across * down;
    if !(1..=cells).contains(&frames) {
        return Err(invalid(ResourceError::FrameCount { frames, cells }));
    }
    if delay == 0 {
        return Err(invalid(ResourceError::NoDelay));
    }
    let (sheet, part) = (format!("{stem}{SHEET_SUFFIX}"), format!("{stem}.sprite.1.png"));
    for taken in [&sheet, &part] {
        if half_root.join(taken).exists() {
            return Err(invalid(ResourceError::AlreadyExists { file: taken.clone() }));
        }
    }
    let mut json = Map::new();
    json.insert("cell".into(), json!({ "w": w / across, "h": h / down }));
    if frames != cells {
        json.insert("cells".into(), json!(frames));
    }
    json.insert("delay".into(), json!(delay));
    fs::rename(&source, half_root.join(&part)).map_err(io(format!("renaming {path}")))?;
    fs::write(half_root.join(&sheet), serde_json::to_vec_pretty(&Value::Object(json)).expect("JSON of numbers")).map_err(io(format!("writing {sheet}")))?;
    if let SpriteView::Broken { problem } = view(half_root, &sheet) {
        fs::remove_file(half_root.join(&sheet)).map_err(io(format!("removing {sheet}")))?;
        fs::rename(half_root.join(&part), &source).map_err(io(format!("renaming {part} back")))?;
        return Err(invalid(broken(&sheet, problem)));
    }
    Ok(sheet)
}

fn broken(sheet: &str, problem: BrokenSprite) -> ResourceError {
    match problem {
        BrokenSprite::Mistake { problem } => ResourceError::Sprite { file: sheet.to_owned(), problem },
        BrokenSprite::Unreadable => ResourceError::SpriteUnreadable { file: sheet.to_owned() },
    }
}

fn name_of(source: &Path) -> String {
    source.file_name().unwrap_or(source.as_os_str()).to_string_lossy().into_owned()
}

fn stem_of(source: &Path) -> Result<String, LibraryError> {
    let stem = source.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
    crate::resources::plain_name(&stem)
}

/// `stem`, or `stem-2`, `stem-3`..., whichever no file in `dir` has the key of.
fn free_stem(dir: &Path, stem: &str) -> String {
    let taken: Vec<String> = fs::read_dir(dir).into_iter().flatten().flatten().map(|e| path_key(&e.file_name().to_string_lossy())).collect();
    (1..)
        .map(|n| if n == 1 { stem.to_owned() } else { format!("{stem}-{n}") })
        .find(|candidate| !taken.contains(&path_key(&format!("{candidate}{SHEET_SUFFIX}"))))
        .expect("some name is free")
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::codecs::gif::GifEncoder;
    use image::{Delay, Frame, Rgba};

    struct Scratch(std::path::PathBuf);

    impl Drop for Scratch {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn scratch(name: &str) -> Scratch {
        let dir = std::env::temp_dir().join(format!("glassdeck-sprites-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        Scratch(dir)
    }

    /// A GIF of `colours`, each frame shown for its ms
    fn gif(path: &Path, size: (u32, u32), frames: &[([u8; 3], u32)]) {
        let mut bytes = Vec::new();
        {
            let mut encoder = GifEncoder::new(&mut bytes);
            for &(colour, ms) in frames {
                let picture = RgbaImage::from_pixel(size.0, size.1, Rgba([colour[0], colour[1], colour[2], 255]));
                encoder.encode_frame(Frame::from_parts(picture, 0, 0, Delay::from_numer_denom_ms(ms, 1))).unwrap();
            }
        }
        fs::write(path, bytes).unwrap();
    }

    #[test]
    fn a_gif_becomes_a_sprite_with_runs_merged_and_its_timing() {
        let dir = scratch("gif");
        let source = dir.0.join("Equalizer Bars.gif");
        let red = [255, 0, 0];
        let blue = [0, 0, 255];
        let green = [0, 255, 0];
        gif(&source, (8, 4), &[(red, 40), (red, 40), (blue, 40), (green, 500), (blue, 40)]);
        let half = dir.0.join("keyboard");
        let facts = gif_facts(&half, &source).unwrap();
        assert_eq!((facts.name.as_str(), facts.width, facts.height, facts.frames), ("equalizer-bars", 8, 4, 4));
        let path = add_gif(&half, "", &source, GifAs::Sprite { width: 8, height: 4 }).unwrap();
        assert_eq!(path, "equalizer-bars.sprite.json");
        let SpriteView::Ready { cell_w, cell_h, parts, delays, delay } = view(&half, &path) else { panic!("{:?}", view(&half, &path)) };
        assert_eq!((cell_w, cell_h, delay), (8, 4, 40));
        assert_eq!(delays, [80, 40, 500, 40], "the two reds are one frame shown for both");
        assert_eq!(parts.iter().map(|p| (p.path.as_str(), p.columns, p.rows)).collect::<Vec<_>>(), [("equalizer-bars.sprite.1.png", 4, 1)]);

        set_timing(&half, &path, &[100, 100, 100, 7]).unwrap();
        let SpriteView::Ready { delays, delay, .. } = view(&half, &path) else { panic!() };
        assert_eq!((delays, delay), (vec![100, 100, 100, 7], 100));
        assert!(set_timing(&half, &path, &[100, 100]).is_err(), "a delay for each frame");

        let again = add_gif(&half, "", &source, GifAs::FirstFrame).unwrap();
        assert_eq!(again, "equalizer-bars-2.png", "the first name's key is taken");
        assert_eq!(image::open(half.join(&again)).unwrap().to_rgba8().get_pixel(0, 0), &Rgba([255, 0, 0, 255]));
    }

    #[test]
    fn a_png_becomes_a_sprite_when_it_splits_evenly() {
        let dir = scratch("png");
        let half = dir.0.join("keyboard");
        fs::create_dir_all(half.join("fx")).unwrap();
        fs::write(half.join("fx/run.png"), png_bytes(&RgbaImage::new(384, 192)).unwrap()).unwrap();
        let cut = |across, down, frames| Cutting { across, down, frames, delay: 83 };
        assert!(use_as_sprite(&half, "fx/run.png", cut(5, 3, 15)).is_err(), "384 doesn't split into 5");
        assert!(use_as_sprite(&half, "fx/run.png", cut(4, 3, 13)).is_err(), "13 frames in 12 cells");
        assert!(half.join("fx/run.png").is_file(), "a refused cut changes nothing");
        assert_eq!(use_as_sprite(&half, "fx/run.png", cut(4, 3, 10)).unwrap(), "fx/run.sprite.json");
        let SpriteView::Ready { cell_w, cell_h, parts, delays, delay } = view(&half, "fx/run.sprite.json") else { panic!() };
        assert_eq!((cell_w, cell_h, delays.len(), delay), (96, 64, 10, 83));
        assert_eq!(parts.iter().map(|p| p.path.as_str()).collect::<Vec<_>>(), ["fx/run.sprite.1.png"]);
        assert!(!half.join("fx/run.png").exists());
        assert!(use_as_sprite(&half, "fx/run.sprite.1.png", cut(4, 3, 12)).is_err(), "a part is already a sprite's");
    }

    #[test]
    fn frames_are_scaled_and_fill_parts_of_up_to_1024() {
        let dir = scratch("parts");
        let source = dir.0.join("big.gif");
        let frames: Vec<([u8; 3], u32)> = (0..20).map(|i| ([i * 10, 0, 0], 50)).collect();
        gif(&source, (600, 300), &frames);
        let half = dir.0.join("keyboard");
        let path = add_gif(&half, "pets/", &source, GifAs::Sprite { width: 300, height: 150 }).unwrap();
        assert_eq!(path, "pets/big.sprite.json");
        let SpriteView::Ready { parts, delays, .. } = view(&half, "big.sprite.json") else { panic!() };
        assert_eq!(parts.iter().map(|p| (p.columns, p.rows)).collect::<Vec<_>>(), [(3, 6), (2, 1)], "3 by 6 fit 1024, then the 2 left");
        assert_eq!(delays.len(), 20);
    }
}
