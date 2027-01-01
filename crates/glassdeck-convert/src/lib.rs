//! Turns a video file into a background `.deck`. Knows nothing about where it came from:
//! importers such as the Wallpaper Engine converter call this with their own id and title.

pub mod video;

use std::fmt;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, anyhow};
use glassdeck_package::{Content, Deck, DeckFormat, Kind, PackageId, PackageType, PackageWriter, SourceCanvas, Version, VideoFormat, new_manifest, write_details};

pub use video::{EncodeSettings, Encoded};

const VIDEO_ENTRY: &str = "video.mp4";

/// What a background says about itself.
pub struct Details {
    pub id: PackageId,
    pub title: String,
}

/// A video in the background spec, and how it got there.
#[derive(Clone, Copy, Debug)]
pub struct SpecVideo {
    pub format: VideoFormat,
    /// `None` when its picture was copied as it is
    pub encoded: Option<Encoded>,
}

impl fmt::Display for SpecVideo {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        let VideoFormat { codec, width, height, .. } = self.format;
        write!(f, "{codec:?}, {width}x{height}, ")?;
        match self.encoded {
            Some(Encoded { frames, took }) => write!(f, "{frames} frames encoded in {:.1} s", took.as_secs_f64()),
            None => write!(f, "copied without encoding it again"),
        }
    }
}

/// A video as a background.
pub struct Converted {
    pub deck: Deck,
    pub video: SpecVideo,
}

/// Where streaming a wallpaper keeps the background it builds on first use: `cache\wallpapers` in Glassdeck's folder.
pub fn cache_dir() -> Result<PathBuf> {
    Ok(glassdeck_paths::DataFolder::find()?.cache().join("wallpapers"))
}

/// A finished video's format, or why it doesn't meet the background spec.
pub fn video_format(path: &Path) -> Result<VideoFormat> {
    glassdeck_package::check(video::probe(path)?).map_err(|why| anyhow!("{} can't be a background: {why}", path.display()))
}

/// Writes `cut` of `source` to `out` as an MP4 in the background spec, with only its picture. The
/// picture is copied as it is when it already meets the spec and nothing is trimmed, and encoded again
/// otherwise, with `progress` hearing how far, 0 to 1.
pub fn spec_video(source: &Path, out: &Path, settings: EncodeSettings, cut: video::Cut, progress: &dyn Fn(f32)) -> Result<SpecVideo> {
    let whole = cut.keeps_all_of(video::duration(source)?);
    let encoded = if whole && glassdeck_package::check(video::probe(source)?).is_ok() {
        video::copy_picture(source, out).with_context(|| format!("copying {} to {}", source.display(), out.display()))?;
        None
    } else {
        Some(video::transcode(source, out, settings, cut, progress)?)
    };
    Ok(SpecVideo { format: video_format(out)?, encoded })
}

/// A video as a background, as `spec_video` writes it.
pub fn video(source: &Path, out: &Path, details: Details, settings: EncodeSettings) -> Result<Converted> {
    let converted = out.with_extension("converting.mp4");
    if let Some(parent) = converted.parent() {
        std::fs::create_dir_all(parent).with_context(|| format!("creating {}", parent.display()))?;
    }
    let background = spec_video(source, &converted, settings, video::Cut::WHOLE, &|_| {}).and_then(|video| {
        let content = Content::Video { file: VIDEO_ENTRY.into(), format: video.format };
        let deck = write_background(details, content, out, |w| Ok(w.add_file(VIDEO_ENTRY, &converted)?))?;
        Ok(Converted { deck, video })
    });
    if converted.exists() {
        std::fs::remove_file(&converted).with_context(|| format!("removing {}", converted.display()))?;
    }
    background
}

/// Converted backgrounds start at this version; converting again replaces them whole.
const CONVERTED_VERSION: &str = "1.0.0";

fn write_background(details: Details, content: Content<SourceCanvas>, out: &Path, add_content: impl FnOnce(&mut PackageWriter<DeckFormat>) -> Result<()>) -> Result<Deck> {
    let version = Version::parse(CONVERTED_VERSION)?;
    let content = write_details::<DeckFormat>(&Kind::Background(content))?;
    let manifest = new_manifest(&details.id, &details.title, &version, None, PackageType::Background, Some(content));
    let mut writer = PackageWriter::create(out, &serde_json::to_vec_pretty(&manifest)?)?;
    add_content(&mut writer)?;
    Ok(writer.finish()?)
}

#[cfg(all(test, windows))]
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
        let deck = video(Path::new(HIDDEN_DETAILS), &dir.join("film.deck"), details, EncodeSettings { bitrate: 1_000_000 }).unwrap().deck;
        let film = deck.bytes(VIDEO_ENTRY).unwrap();
        for hidden in ["SECRET", "+12.3456+065.4321/", "soun"] {
            assert!(!holds(&film, hidden), "the background still has {hidden}");
        }
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 1, "it clears up after itself");

        let copy = dir.join("film.mp4");
        std::fs::write(&copy, &film).unwrap();
        // Times count from the first frame: Windows 11 24H2 reads the original through its edit list, and
        // the copy has none.
        let picture = |path: &Path| {
            let samples = video::picture_samples(path).unwrap();
            let first = samples.first().map_or(0, |(time, _)| *time);
            samples.into_iter().map(|(time, bytes)| (time - first, bytes)).collect::<Vec<_>>()
        };
        let samples = picture(Path::new(HIDDEN_DETAILS));
        assert_eq!(samples.len(), 30);
        assert!(samples.windows(2).any(|pair| pair[0].0 > pair[1].0), "the test video has frames out of order");
        assert_eq!(picture(&copy), samples, "every frame is the same, as long after the first");
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
