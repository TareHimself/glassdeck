use std::path::Path;

use anyhow::{Result, bail};
use glassdeck_package::{Deck, PackageError};
use glassdeck_convert::EncodeSettings;
use glassdeck_wallpaper_engine::{self as we, Item, Project};

use crate::background_source;
use crate::pipeline::Source;
use crate::sources::SourceNote;

/// What streaming a wallpaper plays: its video on a loop, from its .deck (built on first use).
pub fn source(item: &str, rebuild: bool, mbps: u32, notes: &mut Vec<SourceNote>) -> Result<Source> {
    let item = we::find(item)?;
    let project = item.project()?;
    notes.push(SourceNote::Wallpaper { title: project.title.clone(), id: item.id.clone(), kind: project.kind.clone() });
    let path = we::package_path(&glassdeck_convert::cache_dir()?, &item)?;
    let cached = if rebuild { Ok(None) } else { cached(&path) };
    let background = match cached {
        Ok(Some(deck)) => deck,
        Ok(None) => convert(&item, &project, &path, mbps, notes)?,
        // Such as after an update.
        Err(why) => {
            notes.push(SourceNote::BuildingAgain { path: path.clone(), why });
            convert(&item, &project, &path, mbps, notes)?
        }
    };
    background_source::open(background, true, notes)
}

/// The .deck built before, if there is one.
fn cached(path: &Path) -> Result<Option<Deck>, PackageError> {
    if Deck::is_file(path) { Deck::open(path).map(Some) } else { Ok(None) }
}

fn convert(item: &Item, project: &Project, out: &Path, mbps: u32, notes: &mut Vec<SourceNote>) -> Result<Deck> {
    if let Some(why) = we::why_unsupported(&project.kind) {
        bail!("{}: {why}", item.id);
    }
    let converted = we::convert(item, project, out, EncodeSettings { bitrate: mbps * 1_000_000 })?;
    notes.push(SourceNote::Converted(converted.video));
    Ok(converted.deck)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_cached_deck_that_doesnt_open_says_why() {
        let path = std::env::temp_dir().join(format!("glassdeck-cached-{}.deck", std::process::id()));
        assert!(cached(&path).unwrap().is_none());
        std::fs::write(&path, "from an old version").unwrap();
        let found = cached(&path);
        std::fs::remove_file(&path).unwrap();
        assert!(found.is_err());
    }
}
