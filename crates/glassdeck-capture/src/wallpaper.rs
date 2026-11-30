use std::path::Path;
use std::time::Duration;

use anyhow::{Result, bail};
use glassdeck_package::Deck;
use glassdeck_convert::EncodeSettings;
use glassdeck_wallpaper_engine::{self as we, Item, Project};

use crate::background_source::{self, WebEncoding};
use crate::pipeline::Source;

/// What streaming a wallpaper plays: video and web on a loop from their .deck (built on first use).
pub fn source(item: &str, rebuild: bool, mbps: u32, fps: u32, duration: Option<Duration>) -> Result<Source> {
    let item = we::find(item)?;
    let project = item.project()?;
    println!("{} ({}, {})", project.title, item.id, project.kind);
    let path = we::package_path(&glassdeck_convert::cache_dir()?, &item)?;
    let cached = if rebuild { None } else { cached(&path) };
    let background = cached.map_or_else(|| convert(&item, &project, &path, mbps), Ok)?;
    background_source::open(background, true, WebEncoding { fps, bitrate: mbps * 1_000_000, duration })
}

/// The .deck built before, unless it can't be used now, such as after an update.
fn cached(path: &Path) -> Option<Deck> {
    if !Deck::is_file(path) {
        return None;
    }
    Deck::open(path).inspect_err(|e| eprintln!("error: building {} again: {e:#}", path.display())).ok()
}

fn convert(item: &Item, project: &Project, out: &Path, mbps: u32) -> Result<Deck> {
    if let Some(why) = we::why_unsupported(&project.kind) {
        bail!("{}: {why}", item.id);
    }
    we::convert(item, project, out, EncodeSettings { bitrate: mbps * 1_000_000 })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_cached_deck_that_doesnt_open_is_built_again() {
        let path = std::env::temp_dir().join(format!("glassdeck-cached-{}.deck", std::process::id()));
        assert!(cached(&path).is_none());
        std::fs::write(&path, "from an old version").unwrap();
        let found = cached(&path);
        std::fs::remove_file(&path).unwrap();
        assert!(found.is_none());
    }
}
