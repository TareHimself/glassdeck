//! Turns a video file or a web page folder into a background `.deck`. Knows nothing about where they came from:
//! importers such as the Wallpaper Engine converter call this with their own id and title.

pub mod video;
pub mod web_media;

use std::path::{Path, PathBuf};

use anyhow::{Context, Result, anyhow};
use glassdeck_package::{Content, Deck, DeckFormat, Kind, PackageId, PackageType, PackageWriter, SourceCanvas, Version, VideoFormat, WEB_ROOT, new_manifest, write_details};
use serde_json::{Map, Value};

pub use video::EncodeSettings;

const VIDEO_ENTRY: &str = "video.mp4";

/// What a background says about itself.
pub struct Details {
    pub id: PackageId,
    pub title: String,
}

/// Where streaming a wallpaper keeps the background it builds on first use: `cache\wallpapers` in Glassdeck's folder.
pub fn cache_dir() -> Result<PathBuf> {
    Ok(glassdeck_paths::DataFolder::find()?.cache().join("wallpapers"))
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
        let details = Details { id: PackageId::parse("local.converted.film").unwrap(), title: "Film".into() };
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
