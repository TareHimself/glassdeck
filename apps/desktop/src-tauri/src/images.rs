//! Image backgrounds: a picture is cropped to the panel's shape and scaled to its size once, when it's
//! made or replaced, and only the result is kept. A folder holds `image.json` (the file it came
//! from) and `image.png`, which the keyboard shows as it is.

use std::fmt;
use std::fs;
use std::io::Cursor;
use std::path::Path;

use image::codecs::jpeg::JpegEncoder;
use image::codecs::png::PngEncoder;
use image::{ImageEncoder, RgbImage};
use image::imageops::FilterType;
use glassdeck_package::QualifiedId;
use serde::{Deserialize, Serialize};
use specta::Type;

use crate::backgrounds::{BackgroundKind, BackgroundSummary, background_summary, typed_background};
use crate::library::{LibraryError, io};
use crate::logged::logged;

pub const IMAGE_RECORD: &str = "image.json";
pub const IMAGE_FILE: &str = "image.png";
/// The keyboard's panel, which the picture fills.
pub const PANEL: (u32, u32) = (1920, 1080);
/// For the quick preview of a picked picture, which isn't kept
const PREVIEW_JPEG_QUALITY: u8 = 90;

/// Where an image background's picture came from.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Type)]
pub struct ImageRecord {
    /// The file's name, as it was picked
    pub from: String,
}

/// An image background as its page shows it.
#[derive(Clone, Debug, Serialize, Type)]
pub struct ImageBackground {
    pub background: BackgroundSummary,
    pub record: ImageRecord,
    /// The picture as the keyboard shows it
    pub path: String,
    pub width: u32,
    pub height: u32,
}

/// Why a picked file can't be an image background.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum ImageProblem {
    CantOpen,
    /// Not a picture, or in a format the app doesn't read
    NotAPicture,
}

impl fmt::Display for ImageProblem {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::CantOpen => "couldn't open the picture",
            Self::NotAPicture => "the file isn't a picture that Glassdeck can read",
        })
    }
}

/// A picked picture, ready for a folder: its record and the panel-sized PNG.
pub struct PreparedImage {
    pub record: ImageRecord,
    pub png: Vec<u8>,
}

/// Reads any picture the app can decode; its file name and the decoded picture.
fn open(source: &Path) -> Result<(String, image::DynamicImage), LibraryError> {
    let from = source.file_name().unwrap_or(source.as_os_str()).to_string_lossy().into_owned();
    let bad = |problem| LibraryError::BadImage { file: from.clone(), problem };
    let picture = image::ImageReader::open(source)
        .and_then(image::ImageReader::with_guessed_format)
        .map_err(|e| logged(&format!("opening {}", source.display()), &e.into(), bad(ImageProblem::CantOpen)))?
        .decode()
        .map_err(|e| logged(&format!("decoding {}", source.display()), &e.into(), bad(ImageProblem::NotAPicture)))?;
    Ok((from, picture))
}

/// The picture's middle at the panel's shape, scaled to `size`.
fn filled(picture: &image::DynamicImage, size: (u32, u32), filter: FilterType) -> RgbImage {
    picture.resize_to_fill(size.0, size.1, filter).to_rgb8()
}

fn encoding_failed(e: image::ImageError) -> LibraryError {
    crate::library::failed(crate::library::LibraryTask::SavePicture)(e)
}

fn png_of(picture: &RgbImage) -> Result<Vec<u8>, LibraryError> {
    let mut png = Vec::new();
    PngEncoder::new(Cursor::new(&mut png)).write_image(picture, picture.width(), picture.height(), image::ExtendedColorType::Rgb8).map_err(encoding_failed)?;
    Ok(png)
}

fn jpeg_of(picture: &RgbImage) -> Result<Vec<u8>, LibraryError> {
    let mut jpeg = Vec::new();
    JpegEncoder::new_with_quality(Cursor::new(&mut jpeg), PREVIEW_JPEG_QUALITY).encode_image(picture).map_err(encoding_failed)?;
    Ok(jpeg)
}

/// Reads any picture the app can decode, crops its middle to the panel's shape and scales it to the panel.
pub fn prepare(source: &Path) -> Result<PreparedImage, LibraryError> {
    let (from, picture) = open(source)?;
    Ok(PreparedImage { record: ImageRecord { from }, png: png_of(&filled(&picture, PANEL, FilterType::Lanczos3))? })
}

/// How a picked picture will look on the panel, as a base64 JPEG half the panel's size. Scaled with a
/// quicker filter than the real one: it's shown at once, and small.
pub fn preview(source: &Path) -> Result<String, LibraryError> {
    use base64::Engine;
    let (_, picture) = open(source)?;
    Ok(base64::engine::general_purpose::STANDARD.encode(jpeg_of(&filled(&picture, (PANEL.0 / 2, PANEL.1 / 2), FilterType::Triangle))?))
}

/// The picture formats the app reads, for the file dialog.
pub const EXTENSIONS: [&str; 7] = ["jpg", "jpeg", "png", "webp", "gif", "bmp", "jfif"];

/// Writes a prepared picture into a background's folder.
pub fn write(folder: &Path, image: &PreparedImage) -> Result<(), LibraryError> {
    let record = folder.join(IMAGE_RECORD);
    fs::write(&record, record_text(&image.record)).map_err(io(format!("writing {}", record.display())))?;
    let file = folder.join(IMAGE_FILE);
    fs::write(&file, &image.png).map_err(io(format!("writing {}", file.display())))
}

pub fn record_text(record: &ImageRecord) -> String {
    format!("{}\n", serde_json::to_string_pretty(record).expect("a record serializes"))
}

fn read_record(folder: &Path) -> Result<ImageRecord, LibraryError> {
    let path = folder.join(IMAGE_RECORD);
    let text = fs::read_to_string(&path).map_err(io(format!("reading {}", path.display())))?;
    serde_json::from_str(&text).map_err(|e| crate::library::unreadable_files(folder)(anyhow::Error::from(e).context(IMAGE_RECORD)))
}

pub fn read_image(root: &Path, id: &QualifiedId) -> Result<ImageBackground, LibraryError> {
    let folder = typed_background(root, id, BackgroundKind::Image)?;
    let path = folder.join(IMAGE_FILE).display().to_string();
    Ok(ImageBackground { background: background_summary(&folder)?, record: read_record(&folder)?, path, width: PANEL.0, height: PANEL.1 })
}

/// Puts a new picture in place of the background's.
pub fn replace(root: &Path, id: &QualifiedId, source: &Path) -> Result<ImageBackground, LibraryError> {
    let folder = typed_background(root, id, BackgroundKind::Image)?;
    let picture = prepare(source)?;
    let editing = crate::library::editing();
    write(&folder, &picture)?;
    drop(editing);
    read_image(root, id)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_picture_fills_the_panel_from_its_middle() {
        let dir = std::env::temp_dir().join(format!("glassdeck-images-test-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let source = dir.join("tall.png");
        let tall = image::RgbImage::from_fn(400, 900, |_, y| if (300..600).contains(&y) { image::Rgb([20, 200, 20]) } else { image::Rgb([200, 20, 20]) });
        tall.save(&source).unwrap();
        let prepared = prepare(&source).unwrap();
        assert_eq!(prepared.record.from, "tall.png");
        let out = image::load_from_memory_with_format(&prepared.png, image::ImageFormat::Png).unwrap().to_rgb8();
        assert_eq!(out.dimensions(), PANEL);
        assert_eq!(out.get_pixel(960, 540), &image::Rgb([20, 200, 20]), "the middle of a tall picture is kept, exactly");
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn something_that_isnt_a_picture_is_refused() {
        let dir = std::env::temp_dir().join(format!("glassdeck-images-bad-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let source = dir.join("notes.txt");
        fs::write(&source, "hello").unwrap();
        assert!(matches!(prepare(&source), Err(LibraryError::BadImage { .. })));
        fs::remove_dir_all(&dir).unwrap();
    }
}
