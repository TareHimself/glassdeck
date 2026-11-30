//! Turns a video file or a web page folder into a background `.deck`. Knows nothing about where they came from:
//! importers such as the Wallpaper Engine converter call this with their own id and title.

pub mod video;
pub mod web_media;

use std::path::{Path, PathBuf};

use anyhow::{Context, Result, anyhow};
use glassdeck_package::{Content, Deck, DeckFormat, Kind, PackageId, PackageType, PackageWriter, Preview, SourceCanvas, Version, VideoFormat, WEB_ROOT, new_manifest, write_details};
use image::codecs::jpeg::JpegEncoder;
use serde_json::{Map, Value};

pub use video::EncodeSettings;

const VIDEO_ENTRY: &str = "video.mp4";
const PREVIEW_WIDTH: u32 = 480;
const PREVIEW_QUALITY: u8 = 85;

/// What a background says about itself.
pub struct Details {
    pub id: PackageId,
    pub title: String,
    pub preview: Option<Preview>,
}

/// Where streaming a wallpaper keeps the background it builds on first use: `%LOCALAPPDATA%\Glassdeck\cache`.
pub fn cache_dir() -> Result<PathBuf> {
    let local = std::env::var_os("LOCALAPPDATA").context("LOCALAPPDATA is not set")?;
    Ok(PathBuf::from(local).join("Glassdeck").join("cache"))
}

/// A picture as a package's preview. It's drawn again from its pixels, so hidden details such as where
/// it was taken are left behind.
pub fn preview_image(source: &Path) -> Result<Preview> {
    let reading = || format!("reading {}", source.display());
    let picture = image::ImageReader::open(source).with_context(reading)?.with_guessed_format().with_context(reading)?.decode().with_context(reading)?;
    let picture = if picture.width() > PREVIEW_WIDTH { picture.thumbnail(PREVIEW_WIDTH, u32::MAX) } else { picture };
    let mut bytes = std::io::Cursor::new(Vec::new());
    Ok(if picture.color().has_alpha() {
        picture.to_rgba8().write_to(&mut bytes, image::ImageFormat::Png)?;
        Preview::Png(bytes.into_inner())
    } else {
        JpegEncoder::new_with_quality(&mut bytes, PREVIEW_QUALITY).encode_image(&picture.to_rgb8())?;
        Preview::Jpeg(bytes.into_inner())
    })
}

/// A finished video's format, or why it doesn't meet the background spec.
pub fn video_format(path: &Path) -> Result<VideoFormat> {
    video::start_media_foundation()?;
    glassdeck_package::check(video::probe(path)?).map_err(|why| anyhow!("{} can't be a background: {why}", path.display()))
}

/// Writes `cut` of `source` to `out` as an MP4 in the background spec, with only its picture. The
/// picture is copied as it is when it already meets the spec and nothing is trimmed, and encoded again
/// otherwise, with `progress` hearing how far, 0 to 1.
pub fn spec_video(source: &Path, out: &Path, settings: EncodeSettings, cut: video::Cut, progress: &dyn Fn(f32)) -> Result<VideoFormat> {
    video::start_media_foundation()?;
    let whole = cut.keeps_all_of(video::duration(source)?);
    if whole && glassdeck_package::check(video::probe(source)?).is_ok() {
        video::copy_picture(source, out).with_context(|| format!("copying {} to {}", source.display(), out.display()))?;
    } else {
        video::transcode(source, out, settings, cut, progress)?;
    }
    video_format(out)
}

/// A video as a background, as `spec_video` writes it.
pub fn video(source: &Path, out: &Path, details: Details, settings: EncodeSettings) -> Result<Deck> {
    let converted = out.with_extension("converting.mp4");
    if let Some(parent) = converted.parent() {
        std::fs::create_dir_all(parent).with_context(|| format!("creating {}", parent.display()))?;
    }
    let background = spec_video(source, &converted, settings, video::Cut::WHOLE, &|_| {}).and_then(|format| {
        println!("The background's video is {:?}, {}x{}", format.codec, format.width, format.height);
        write_background(details, Content::Video { file: VIDEO_ENTRY.into(), format }, out, |w| w.add_file(VIDEO_ENTRY, &converted))
    });
    if converted.exists() {
        std::fs::remove_file(&converted).with_context(|| format!("removing {}", converted.display()))?;
    }
    background
}

/// The whole folder goes under `web/`, so its relative URLs keep working from `background://`.
/// `entry` is the page to open, relative to the folder. Media goes through `web_media` first: VP9
/// where needed, and no sound.
pub fn web(folder: &Path, entry: &str, properties: Map<String, Value>, out: &Path, details: Details) -> Result<Deck> {
    let files = folder_files(folder)?;
    let content = Content::Web { entry: format!("{WEB_ROOT}/{}", entry.replace('\\', "/")), properties };
    let converted_dir = out.with_extension("media");
    let sources = web_sources(folder, &files, &converted_dir)?;
    println!("Packing {} files from {}", files.len(), folder.display());
    let background = write_background(details, content, out, |w| {
        for (relative, source) in files.iter().zip(&sources) {
            w.add_file(&format!("{WEB_ROOT}/{relative}"), source)?;
        }
        Ok(())
    });
    if converted_dir.exists() {
        std::fs::remove_dir_all(&converted_dir).with_context(|| format!("removing {}", converted_dir.display()))?;
    }
    background
}

/// Where each file's bytes come from: the folder, or a converted copy under `converted_dir`.
fn web_sources(folder: &Path, files: &[String], converted_dir: &Path) -> Result<Vec<PathBuf>> {
    let mut sources = Vec::with_capacity(files.len());
    for relative in files {
        let original = folder.join(relative);
        if web_media::MediaKind::of(relative).is_none() {
            sources.push(original);
            continue;
        }
        let plan = web_media::plan(&web_media::probe(&original)?).with_context(|| format!("planning {relative}"))?;
        if plan == web_media::Plan::Keep {
            sources.push(original);
            continue;
        }
        println!("{relative}: {plan:?}");
        let converted = converted_dir.join(relative);
        if let Some(parent) = converted.parent() {
            std::fs::create_dir_all(parent).with_context(|| format!("creating {}", parent.display()))?;
        }
        web_media::convert(&original, &converted, plan)?;
        sources.push(converted);
    }
    Ok(sources)
}

/// Converted backgrounds start at this version; converting again replaces them whole.
const CONVERTED_VERSION: &str = "1.0.0";

fn write_background(details: Details, content: Content<SourceCanvas>, out: &Path, add_content: impl FnOnce(&mut PackageWriter<DeckFormat>) -> Result<()>) -> Result<Deck> {
    let version = Version::parse(CONVERTED_VERSION)?;
    let content = write_details::<DeckFormat>(&Kind::Background(content))?;
    let manifest = new_manifest(&details.id, &details.title, &version, None, PackageType::Background, Some(content));
    let mut writer = PackageWriter::create(out, &serde_json::to_vec_pretty(&manifest)?)?;
    if let Some(preview) = &details.preview {
        writer.add_preview(preview)?;
    }
    add_content(&mut writer)?;
    writer.finish()
}

/// Every file under `root`, as sorted `/`-separated relative paths.
fn folder_files(root: &Path) -> Result<Vec<String>> {
    let mut files = Vec::new();
    let mut pending = vec![root.to_path_buf()];
    while let Some(dir) = pending.pop() {
        for entry in std::fs::read_dir(&dir).with_context(|| format!("listing {}", dir.display()))? {
            let entry = entry?;
            let kind = entry.file_type()?;
            if kind.is_dir() {
                pending.push(entry.path());
            } else if kind.is_file() {
                let relative = entry.path().strip_prefix(root)?.to_str().context("a file name is not UTF-8")?.replace('\\', "/");
                files.push(relative);
            }
        }
    }
    files.sort();
    Ok(files)
}

#[cfg(test)]
mod tests {
    use super::*;

    const HIDDEN_DETAILS: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/testdata/hidden-details.mp4");

    fn holds(bytes: &[u8], text: &str) -> bool {
        bytes.windows(text.len()).any(|window| window == text.as_bytes())
    }

    #[test]
    fn a_video_background_only_has_its_picture() {
        let dir = std::env::temp_dir().join(format!("glassdeck-convert-video-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let original = std::fs::read(HIDDEN_DETAILS).unwrap();
        for hidden in ["SECRET", "+12.3456+065.4321/", "soun"] {
            assert!(holds(&original, hidden), "the test video has {hidden}");
        }
        let details = Details { id: PackageId::parse("local.converted.film").unwrap(), title: "Film".into(), preview: None };
        let deck = video(Path::new(HIDDEN_DETAILS), &dir.join("film.deck"), details, EncodeSettings { bitrate: 1_000_000 }).unwrap();
        let film = deck.bytes(VIDEO_ENTRY).unwrap();
        for hidden in ["SECRET", "+12.3456+065.4321/", "soun"] {
            assert!(!holds(&film, hidden), "the background still has {hidden}");
        }
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 1, "it clears up after itself");

        let copy = dir.join("film.mp4");
        std::fs::write(&copy, &film).unwrap();
        let picture = |path: &Path| video::picture_samples(path).unwrap();
        let samples = picture(Path::new(HIDDEN_DETAILS));
        assert_eq!(samples.len(), 30);
        assert!(samples.windows(2).any(|pair| pair[0].0 > pair[1].0), "the test video has frames out of order");
        assert_eq!(picture(&copy), samples, "every frame is the same, at the same time");
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_preview_is_drawn_again_without_hidden_details() {
        let dir = std::env::temp_dir().join(format!("glassdeck-convert-preview-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("photo.jpg");
        let mut jpeg = std::io::Cursor::new(Vec::new());
        image::RgbImage::new(1920, 1080).write_to(&mut jpeg, image::ImageFormat::Jpeg).unwrap();
        // A comment after the start marker
        let mut photo = jpeg.into_inner();
        photo.splice(2..2, [&[0xFF, 0xFE, 0, 8][..], b"SECRET"].concat());
        std::fs::write(&path, photo).unwrap();
        let Preview::Jpeg(preview) = preview_image(&path).unwrap() else { panic!("not a JPEG") };
        assert!(!holds(&preview, "SECRET"));
        let drawn = image::load_from_memory(&preview).unwrap();
        assert_eq!((drawn.width(), drawn.height()), (480, 270));

        let clear = dir.join("clear.png");
        image::RgbaImage::new(64, 32).save(&clear).unwrap();
        assert!(matches!(preview_image(&clear).unwrap(), Preview::Png(_)));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn folder_files_are_relative_and_sorted() {
        let root = std::env::temp_dir().join(format!("glassdeck-convert-files-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join("js")).unwrap();
        std::fs::write(root.join("index.html"), "").unwrap();
        std::fs::write(root.join("js").join("app.js"), "").unwrap();
        assert_eq!(folder_files(&root).unwrap(), ["index.html", "js/app.js"]);
        std::fs::remove_dir_all(&root).unwrap();
    }
}
