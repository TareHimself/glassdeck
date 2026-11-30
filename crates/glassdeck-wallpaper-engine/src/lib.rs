//! Wallpaper Engine import, "bring your own install": reads items already in the local Steam workshop folder.
//! Nothing is downloaded, and converted backgrounds stay on this PC and its keyboard.

pub mod engine;
pub mod library;
pub mod project;
pub mod steam;

use std::path::{Path, PathBuf};

use anyhow::{Result, bail};
use glassdeck_convert::{Details, EncodeSettings};
use glassdeck_package::{Deck, PackageId, PackageType, Preview, QualifiedId};
use serde_json::{Map, Value};

pub use library::{Item, find, subscribed};
pub use project::{Kind, Project};

/// Why an item can't become a background, or `None` when it can.
pub fn why_unsupported(kind: &Kind) -> Option<String> {
    Some(match kind {
        Kind::Video { .. } | Kind::Web { .. } => return None,
        Kind::Scene => "scenes only render in Wallpaper Engine; show them live with the wallpaper-engine stream".into(),
        Kind::Application => "application wallpapers run a program and are not supported".into(),
        Kind::Preset { base_id } => format!("a preset for workshop item {base_id}; presets are not supported yet"),
        Kind::Unknown { declared: Some(t) } => format!("unknown wallpaper type {t:?}"),
        Kind::Unknown { declared: None } => "the project.json names no wallpaper type".into(),
    })
}

/// Wallpaper Engine items are `com.wallpaperengine.<workshop id>`.
pub fn package_id(item: &Item) -> Result<PackageId> {
    PackageId::parse(&format!("com.wallpaperengine.{}", item.id))
}

pub fn package_path(packages_dir: &Path, item: &Item) -> Result<PathBuf> {
    Ok(packages_dir.join(Deck::file_name(&QualifiedId::new(PackageType::Background, &package_id(item)?))))
}

/// The item's preview, if it has one that can be read. The wallpaper works without it.
fn preview(item: &Item, project: &Project) -> Option<Preview> {
    let path = item.dir.join(project.preview.as_ref()?);
    if !path.is_file() {
        return None;
    }
    glassdeck_convert::preview_image(&path).inspect_err(|e| eprintln!("error: leaving out {}'s preview: {e:#}", item.id)).ok()
}

/// Converts a video or web item into a background at `out`; other kinds are refused.
pub fn convert(item: &Item, project: &Project, out: &Path, settings: EncodeSettings) -> Result<Deck> {
    let details = Details {
        id: package_id(item)?,
        title: project.title.clone(),
        preview: preview(item, project),
    };
    match &project.kind {
        Kind::Video { file } => glassdeck_convert::video(&item.dir.join(file), out, details, settings),
        Kind::Web { file } => glassdeck_convert::web(&item.dir, file, project::user_properties(&project.properties), out, details),
        other => bail!("{} is a {other} wallpaper; only video and web wallpapers convert to a background", item.id),
    }
}

/// Stands in for Wallpaper Engine's JS hooks: user properties get their defaults, audio and media stay silent.
pub fn init_script(properties: &Map<String, Value>) -> String {
    let properties = Value::Object(properties.clone());
    format!(
        r#"(() => {{
  const userProperties = {properties};
  for (const name of ["wallpaperRegisterAudioListener", "wallpaperRegisterMediaStatusListener",
      "wallpaperRegisterMediaPropertiesListener", "wallpaperRegisterMediaThumbnailListener",
      "wallpaperRegisterMediaPlaybackListener", "wallpaperRegisterMediaTimelineListener"]) {{
    window[name] = () => {{}};
  }}
  window.addEventListener("load", () => setTimeout(() => {{
    const listener = window.wallpaperPropertyListener;
    if (listener && typeof listener.applyUserProperties === "function") listener.applyUserProperties(userProperties);
  }}, 0));
}})();"#
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_preview_that_cant_be_read_is_left_out() {
        let dir = std::env::temp_dir().join(format!("glassdeck-we-preview-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("broken.jpg"), "not a picture").unwrap();
        let item = Item { id: "1".into(), dir: dir.clone() };
        let project = |name: &str| project::parse(format!(r#"{{"type":"video","file":"v.mp4","preview":"{name}"}}"#).as_bytes()).unwrap();
        let (broken, missing) = (project("broken.jpg"), project("missing.jpg"));
        assert_eq!(broken.preview.as_deref(), Some("broken.jpg"));
        assert!(preview(&item, &broken).is_none() && preview(&item, &missing).is_none());
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn the_init_script_embeds_property_defaults() {
        let project = project::parse(br#"{"type":"web","file":"i.html","general":{"properties":{"speed":{"type":"slider","value":3}}}}"#).unwrap();
        let script = init_script(&project::user_properties(&project.properties));
        assert!(script.contains(r#"{"speed":{"type":"slider","value":3}}"#), "{script}");
        assert!(script.contains("wallpaperRegisterAudioListener"));
    }
}
