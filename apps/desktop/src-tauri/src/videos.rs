//! Video backgrounds: a video is cropped, trimmed and converted once, when it's made or replaced, and
//! only the result is kept. A folder holds `video.json` (where it came from and how it was cut),
//! `video.mp4` in the keyboard's spec once converted; its still is in the app's cache (see `stills`).

use std::collections::HashMap;
use std::fmt;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use anyhow::{Context, Result};
use base64::Engine;
use glassdeck_convert::video::{self, Cut, EncodeSettings};
use glassdeck_package::{Content, DeckFormat, Kind, ProbedCodec, QualifiedId, write_details};
use image::RgbImage;
use image::codecs::jpeg::JpegEncoder;
use serde::{Deserialize, Serialize};
use specta::Type;
use tauri::AppHandle;
use tauri_specta::Event as _;

use crate::backgrounds::{BackgroundSummary, VIDEO_RECORD, background_summary, typed_background};
use crate::library::{LibraryError, io, read_manifest, refused};
use crate::logged::logged;
use crate::quit::{Busy, Task};

pub const VIDEO_FILE: &str = "video.mp4";
/// The re-encode bitrate, as `glassdeck convert` uses by default.
const BITRATE: u32 = 12_000_000;
const FRAME_WIDTH: u32 = 960;
const PREVIEW_WIDTH: u32 = 480;
const JPEG_QUALITY: u8 = 85;

/// Which part of the video to keep: the crop's place along the side that overflows the panel, from 0
/// to 1, and the seconds the loop starts and ends at.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize, Type)]
pub struct VideoCut {
    pub crop: f32,
    pub start: f64,
    pub end: f64,
}

/// Why a video can't be cut like that. Times are in seconds.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Type)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum CutError {
    Crop { crop: f32 },
    EmptyLoop { start: f64, end: f64 },
    EndsAfterTheVideo { end: f64, length: f64 },
}

impl fmt::Display for CutError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Crop { crop } => write!(f, "crop is {crop}, but it must be 0 to 1"),
            Self::EmptyLoop { start, end } => write!(f, "the loop goes from {start} s to {end} s, but it must end after it starts"),
            Self::EndsAfterTheVideo { end, length } => write!(f, "the loop ends at {end} s, but the video is {length:.1} s long"),
        }
    }
}

impl std::error::Error for CutError {}

impl VideoCut {
    pub(crate) fn parse(self, length: Option<f64>) -> Result<Cut, LibraryError> {
        let bad = |problem: CutError| refused(problem, LibraryError::InvalidCut { problem });
        if !(0.0..=1.0).contains(&self.crop) {
            return Err(bad(CutError::Crop { crop: self.crop }));
        }
        if self.start < 0.0 || self.end <= self.start {
            return Err(bad(CutError::EmptyLoop { start: self.start, end: self.end }));
        }
        if let Some(length) = length
            && self.end > length + 0.5
        {
            return Err(bad(CutError::EndsAfterTheVideo { end: self.end, length }));
        }
        Ok(Cut { crop: self.crop, start: self.start, end: Some(self.end) })
    }
}

/// `video.json`: the file the video came from, by name, and how it was cut.
#[derive(Clone, Debug, Serialize, Deserialize, Type)]
pub struct VideoRecord {
    pub from: String,
    pub cut: VideoCut,
}

/// A video file's facts, as the New background dialog and the video page show them.
#[derive(Clone, Debug, Serialize, Type)]
pub struct VideoFacts {
    /// "H.264", "HEVC", or "Other"
    pub codec: String,
    pub width: u32,
    pub height: u32,
    pub fps: f64,
    pub length: Option<f64>,
    /// Already H.264 or HEVC at 1920x1080, so a whole-length cut is copied as it is
    pub fits_panel: bool,
}

pub fn facts(path: &Path) -> Result<VideoFacts, LibraryError> {
    let bad = |e: anyhow::Error| logged(&format!("reading the video {}", path.display()), &e, LibraryError::BadVideo);
    let probed = video::probe(path).map_err(bad)?;
    let length = video::duration(path).map_err(bad)?;
    let codec = match probed.codec {
        ProbedCodec::Known(glassdeck_proto::Codec::H264) => "H.264",
        ProbedCodec::Known(glassdeck_proto::Codec::Hevc) => "HEVC",
        ProbedCodec::Other => "Other",
    };
    let rate = probed.frame_rate;
    Ok(VideoFacts {
        codec: codec.into(),
        width: probed.width.into(),
        height: probed.height.into(),
        fps: rate.numerator as f64 / rate.denominator.max(1) as f64,
        length,
        fits_panel: glassdeck_package::check(probed).is_ok(),
    })
}

/// The frame at `seconds`, as a base64 JPEG at most `width` wide.
pub fn frame(path: &Path, seconds: f64, width: u32) -> Result<String, LibraryError> {
    let bad = |e: anyhow::Error| logged(&format!("reading a frame of {}", path.display()), &e, LibraryError::BadVideo);
    let (w, h, rgb) = video::frame_at(path, seconds).map_err(bad)?;
    Ok(base64::engine::general_purpose::STANDARD.encode(jpeg(w, h, rgb, width).map_err(bad)?))
}

pub fn source_frame(path: &Path, seconds: f64) -> Result<String, LibraryError> {
    frame(path, seconds, FRAME_WIDTH)
}

fn jpeg(width: u32, height: u32, rgb: Vec<u8>, at_most: u32) -> Result<Vec<u8>> {
    let mut image = RgbImage::from_raw(width, height, rgb).context("the frame's data doesn't match its size")?;
    if width > at_most {
        image = image::imageops::thumbnail(&image, at_most, height * at_most / width);
    }
    let mut bytes = Vec::new();
    JpegEncoder::new_with_quality(&mut bytes, JPEG_QUALITY).encode_image(&image).context("encoding a frame")?;
    Ok(bytes)
}

fn read_record(folder: &Path) -> Result<VideoRecord, LibraryError> {
    let path = folder.join(VIDEO_RECORD);
    let text = fs::read_to_string(&path).map_err(io(format!("reading {}", path.display())))?;
    serde_json::from_str(&text).map_err(|e| crate::library::unreadable_files(folder)(anyhow::Error::from(e).context(VIDEO_RECORD)))
}

pub fn record_text(record: &VideoRecord) -> String {
    format!("{}\n", serde_json::to_string_pretty(record).expect("a record serializes"))
}

/// What converting needs, once the library has the folder.
pub struct Conversion {
    pub id: String,
    pub folder: PathBuf,
    pub source: PathBuf,
    pub cut: Cut,
}

/// Checks `source` and `cut` before anything is written, and writes the record for them.
pub fn plan(id: &QualifiedId, folder: &Path, source: &Path, cut: VideoCut) -> Result<(VideoRecord, Conversion), LibraryError> {
    if !source.is_file() {
        return Err(logged("planning a video", &anyhow::anyhow!("{} isn't a file", source.display()), LibraryError::BadVideo));
    }
    let length = facts(source)?.length;
    let parsed = cut.parse(length)?;
    let from = source.file_name().map_or_else(|| source.display().to_string(), |n| n.to_string_lossy().into_owned());
    let conversion = Conversion { id: id.to_string(), folder: folder.to_path_buf(), source: source.to_path_buf(), cut: parsed };
    Ok((VideoRecord { from, cut }, conversion))
}

#[derive(Clone, Debug, Serialize, Type)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum ConversionState {
    Converting { fraction: f32 },
    /// The log says why
    Failed,
}

#[derive(Clone, Debug, Serialize, Type, tauri_specta::Event)]
pub struct VideoUpdate {
    pub id: String,
    /// `None` once the conversion is done
    pub state: Option<ConversionState>,
}

/// The conversions running or failed since the app started, by qualified id.
#[derive(Clone, Default)]
pub struct Conversions(Arc<Mutex<HashMap<String, ConversionState>>>);

impl Conversions {
    pub fn state(&self, id: &str) -> Option<ConversionState> {
        self.0.lock().expect("conversions aren't poisoned").get(id).cloned()
    }

    pub fn all(&self) -> std::collections::HashMap<String, ConversionState> {
        self.0.lock().expect("conversions aren't poisoned").clone()
    }

    /// Fails while `id` converts, as its files change until it's done.
    pub fn check_done(&self, id: &str) -> Result<(), LibraryError> {
        refuse_while_converting(id, self.state(id).as_ref())
    }

    /// Marks `id` as converting unless it already is, so two conversions never write one folder. Returns
    /// what it was before, to put back with `set` if the conversion never starts.
    pub fn claim(&self, app: &AppHandle, id: &str) -> Result<Option<ConversionState>, LibraryError> {
        let mut all = self.0.lock().expect("conversions aren't poisoned");
        let before = all.get(id).cloned();
        refuse_while_converting(id, before.as_ref())?;
        let state = ConversionState::Converting { fraction: 0.0 };
        all.insert(id.to_owned(), state.clone());
        drop(all);
        announce(app, id, Some(state));
        Ok(before)
    }

    pub fn set(&self, app: &AppHandle, id: &str, state: Option<ConversionState>) {
        let mut all = self.0.lock().expect("conversions aren't poisoned");
        match &state {
            Some(state) => all.insert(id.to_owned(), state.clone()),
            None => all.remove(id),
        };
        drop(all);
        announce(app, id, state);
    }

    /// Converts on its own thread into `video.mp4`, and draws its still.
    pub fn start(&self, app: AppHandle, conversion: Conversion) {
        let busy = Busy::start(&app, Task::VideoConversion);
        let jobs = self.clone();
        jobs.set(&app, &conversion.id, Some(ConversionState::Converting { fraction: 0.0 }));
        std::thread::spawn(move || {
            let reported = Mutex::new(0.0f32);
            let progress = |fraction: f32| {
                let mut last = reported.lock().expect("progress isn't poisoned");
                if fraction - *last >= 0.01 {
                    *last = fraction;
                    jobs.set(&app, &conversion.id, Some(ConversionState::Converting { fraction }));
                }
            };
            let state = match convert(&conversion, &progress) {
                Ok(()) => None,
                Err(e) => Some(logged(&format!("converting the video for {}", conversion.id), &e, ConversionState::Failed)),
            };
            let completed = state.is_none();
            jobs.set(&app, &conversion.id, state);
            if completed {
                busy.completed();
            }
        });
    }
}

fn refuse_while_converting(id: &str, state: Option<&ConversionState>) -> Result<(), LibraryError> {
    match state {
        Some(ConversionState::Converting { .. }) => Err(LibraryError::StillConverting { id: id.to_owned() }),
        Some(ConversionState::Failed) | None => Ok(()),
    }
}

fn announce(app: &AppHandle, id: &str, state: Option<ConversionState>) {
    if let Err(e) = (VideoUpdate { id: id.to_owned(), state }).emit(app) {
        eprintln!("emitting a video update: {e}");
    }
}

fn convert(conversion: &Conversion, progress: &dyn Fn(f32)) -> Result<()> {
    let Conversion { folder, source, cut, .. } = conversion;
    let partial = folder.join("video.converting.mp4");
    let video = glassdeck_convert::spec_video(source, &partial, EncodeSettings { bitrate: BITRATE }, *cut, progress)?;
    println!("{}: {video}", folder.display());
    let done = folder.join(VIDEO_FILE);
    fs::rename(&partial, &done).with_context(|| format!("moving {} into place", done.display()))?;
    crate::stills::draw_video(folder).map(drop)
}

/// The converted video's frame at `seconds`, as a JPEG still.
pub fn frame_jpeg(folder: &Path, seconds: f64) -> Result<Vec<u8>> {
    let (w, h, rgb) = video::frame_at(&folder.join(VIDEO_FILE), seconds)?;
    jpeg(w, h, rgb, PREVIEW_WIDTH)
}

/// A video background as its page shows it.
#[derive(Clone, Debug, Serialize, Type)]
pub struct VideoBackground {
    pub background: BackgroundSummary,
    pub record: VideoRecord,
    /// The converted video, once there is one
    pub video: Option<ConvertedVideo>,
    pub conversion: Option<ConversionState>,
}

#[derive(Clone, Debug, Serialize, Type)]
pub struct ConvertedVideo {
    pub path: String,
    pub facts: VideoFacts,
    /// Base64 JPEG
    pub preview: Option<String>,
}

pub fn read_video(root: &Path, id: &QualifiedId, conversions: &Conversions) -> Result<VideoBackground, LibraryError> {
    let folder = typed_background(root, id, crate::backgrounds::BackgroundKind::Video)?;
    let background = background_summary(&folder)?;
    let record = read_record(&folder)?;
    let conversion = conversions.state(&background.id);
    let file = folder.join(VIDEO_FILE);
    let video = if file.is_file() && conversion.is_none() {
        let preview = match background.preview.as_ref().map(|still| fs::read(&still.path)) {
            Some(Ok(bytes)) => Some(base64::engine::general_purpose::STANDARD.encode(bytes)),
            Some(Err(e)) => return Err(io("reading the video's still".into())(e)),
            None => None,
        };
        Some(ConvertedVideo { path: file.display().to_string(), facts: facts(&file)?, preview })
    } else {
        None
    };
    Ok(VideoBackground { background, record, video, conversion })
}

/// Makes the converted video's frame at `seconds` its still, keeping the time in `manifest.json`; the new image.
pub fn set_preview(root: &Path, id: &QualifiedId, seconds: f64) -> Result<String, LibraryError> {
    if !seconds.is_finite() || seconds < 0.0 {
        return Err(LibraryError::InvalidTime);
    }
    let folder = typed_background(root, id, crate::backgrounds::BackgroundKind::Video)?;
    let bad = |e: anyhow::Error| logged("setting a video's preview", &e, LibraryError::BadVideo);
    let jpeg = frame_jpeg(&folder, seconds).map_err(bad)?;
    let editing = crate::library::editing();
    let mut deck = read_manifest(&folder)?;
    deck.insert("preview_at".into(), serde_json::json!(seconds));
    crate::library::write_manifest(&folder, &deck)?;
    drop(editing);
    let still = crate::stills::store_video(&folder, &jpeg).map_err(bad)?;
    let bytes = fs::read(&still.path).map_err(io("reading the video's still".into()))?;
    Ok(base64::engine::general_purpose::STANDARD.encode(bytes))
}

/// Points the background at a new file and cut; the conversion to start.
pub fn replace(root: &Path, id: &QualifiedId, source: &Path, cut: VideoCut) -> Result<Conversion, LibraryError> {
    let folder = typed_background(root, id, crate::backgrounds::BackgroundKind::Video)?;
    let (record, conversion) = plan(id, &folder, source, cut)?;
    let path = folder.join(VIDEO_RECORD);
    let _editing = crate::library::editing();
    fs::write(&path, record_text(&record)).map_err(io(format!("writing {}", path.display())))?;
    Ok(conversion)
}

/// Puts the converted video's format in `manifest.json`, which its `.deck` needs. It's read from the video
/// itself, so it's right however the last conversion ended.
pub fn save_details(folder: &Path) -> Result<(), LibraryError> {
    let file = folder.join(VIDEO_FILE);
    if !file.is_file() {
        let id = folder.file_name().map(|name| name.to_string_lossy().into_owned()).unwrap_or_default();
        return Err(LibraryError::StillConverting { id });
    }
    let format = glassdeck_convert::video_format(&file).map_err(|e| logged("reading a converted video's format", &e, LibraryError::BadVideo))?;
    let content = Content::Video { file: VIDEO_FILE.into(), format };
    let details = write_details::<DeckFormat>(&Kind::Background(content)).expect("a video's details serialize");
    let _editing = crate::library::editing();
    let mut deck = read_manifest(folder)?;
    if deck.get("details") == Some(&details) {
        return Ok(());
    }
    deck.insert("details".into(), details);
    crate::library::write_manifest(folder, &deck)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_video_gets_its_details_from_the_finished_file() {
        let folder = std::env::temp_dir().join(format!("glassdeck-video-details-{}", std::process::id()));
        fs::create_dir_all(&folder).unwrap();
        let id = glassdeck_package::PackageId::parse("local.user.film").unwrap();
        let deck = glassdeck_package::new_manifest(&id, "Film", &crate::library::first_version(), None, glassdeck_package::PackageType::Background, None);
        crate::library::write_manifest(&folder, &deck).unwrap();
        fs::write(folder.join(VIDEO_RECORD), r#"{ "from": "me at home.mp4" }"#).unwrap();
        assert!(matches!(save_details(&folder), Err(LibraryError::StillConverting { .. })), "it isn't converted yet");

        let original = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../crates/glassdeck-convert/testdata/hidden-details.mp4");
        glassdeck_convert::spec_video(&original, &folder.join(VIDEO_FILE), EncodeSettings { bitrate: BITRATE }, Cut::WHOLE, &|_| {}).unwrap();
        save_details(&folder).unwrap();
        let saved = read_manifest(&folder).unwrap();
        assert_eq!((&saved["details"]["codec"], &saved["details"]["frame_rate"]["numerator"]), (&"h264".into(), &30.into()));
        let out = folder.with_extension("deck");
        let deck = glassdeck_package::pack_folder(&folder, &out).unwrap();
        let mut names: Vec<&str> = deck.entry_names().collect();
        names.sort();
        assert_eq!(names, [glassdeck_package::MANIFEST, VIDEO_FILE], "where it came from stays private");
        drop(deck);
        fs::remove_file(out).unwrap();
        fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn a_converted_video_without_details_gets_them_before_apply_hashes_it() {
        let folder = std::env::temp_dir().join(format!("glassdeck-video-no-details-{}", std::process::id()));
        fs::create_dir_all(&folder).unwrap();
        let id = glassdeck_package::PackageId::parse("local.user.film").unwrap();
        let deck = glassdeck_package::new_manifest(&id, "Film", &crate::library::first_version(), None, glassdeck_package::PackageType::Background, None);
        crate::library::write_manifest(&folder, &deck).unwrap();
        fs::write(folder.join(VIDEO_RECORD), r#"{ "from": "me at home.mp4" }"#).unwrap();
        let original = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../crates/glassdeck-convert/testdata/hidden-details.mp4");
        glassdeck_convert::spec_video(&original, &folder.join(VIDEO_FILE), EncodeSettings { bitrate: BITRATE }, Cut::WHOLE, &|_| {}).unwrap();
        assert!(glassdeck_package::content_hash(&folder).is_err(), "a hash needs the details");

        crate::backgrounds::save_converted_details(&folder).unwrap();
        glassdeck_package::content_hash(&folder).expect("the details are saved");
        fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn a_video_is_refused_only_while_it_converts() {
        let conversions = Conversions::default();
        let id = "background.local.user.film";
        assert!(conversions.check_done(id).is_ok(), "never converted");
        conversions.0.lock().unwrap().insert(id.into(), ConversionState::Failed);
        assert!(conversions.check_done(id).is_ok(), "a failed conversion can be replaced or applied as it was");
        conversions.0.lock().unwrap().insert(id.into(), ConversionState::Converting { fraction: 0.4 });
        assert!(matches!(conversions.check_done(id), Err(LibraryError::StillConverting { id: refused }) if refused == id));
        assert!(conversions.check_done("background.local.user.other").is_ok(), "only that video");
    }

    #[test]
    fn a_still_that_cant_be_drawn_leaves_the_preview_time_alone() {
        let root = std::env::temp_dir().join(format!("glassdeck-video-preview-{}", std::process::id()));
        let folder = root.join("background.local.user.film");
        fs::create_dir_all(&folder).unwrap();
        let id = glassdeck_package::PackageId::parse("local.user.film").unwrap();
        let deck = glassdeck_package::new_manifest(&id, "Film", &crate::library::first_version(), None, glassdeck_package::PackageType::Background, None);
        crate::library::write_manifest(&folder, &deck).unwrap();
        fs::write(folder.join(VIDEO_RECORD), r#"{ "from": "me at home.mp4" }"#).unwrap();
        assert!(matches!(set_preview(&root, &QualifiedId::parse("background.local.user.film").unwrap(), 2.0), Err(LibraryError::BadVideo)), "it isn't converted yet");
        assert_eq!(read_manifest(&folder).unwrap().get("preview_at"), None);
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn a_cut_must_be_a_real_loop_inside_the_video() {
        let cut = |crop, start, end| VideoCut { crop, start, end };
        assert!(cut(0.5, 0.0, 10.0).parse(Some(10.0)).is_ok());
        assert!(cut(1.5, 0.0, 10.0).parse(Some(10.0)).is_err(), "crop past the edge");
        assert!(cut(0.5, 4.0, 4.0).parse(Some(10.0)).is_err(), "an empty loop");
        assert!(cut(0.5, 0.0, 30.0).parse(Some(10.0)).is_err(), "past the end");
        assert!(cut(0.5, 0.0, 30.0).parse(None).is_ok(), "no length to check against");
    }
}
