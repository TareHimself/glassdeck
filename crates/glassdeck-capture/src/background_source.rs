use std::sync::Arc;

use anyhow::{Context, Result, bail};
use glassdeck_package::{Content, Deck, Kind};

use crate::pipeline::Source;
use crate::play::{FileSource, Media};
use crate::sources::SourceNote;

/// A video background streams its MP4 entry in place.
pub fn open(background: Deck, looping: bool, notes: &mut Vec<SourceNote>) -> Result<Source> {
    let background = Arc::new(background);
    match background.manifest().kind.clone() {
        Kind::Widget(_) => bail!("{} is a widget, not a background", background.id()),
        Kind::Effect(_) => bail!("{} is a key effect, not a background", background.id()),
        Kind::KeySet(_) => bail!("{} is a key set, not a background", background.id()),
        Kind::Controller(_) => bail!("{} is a controller, not a background", background.id()),
        Kind::Layer(_) => bail!("{} is a layer, not a background", background.id()),
        Kind::Background(Content::Video { file, .. }) => {
            let entry = background.entry(&file).with_context(|| format!("the background has no {file}"))?;
            notes.push(SourceNote::Background { title: background.manifest().title.clone(), id: background.id().to_string() });
            let file = FileSource::open(Media::BackgroundEntry { background, entry }, looping)?;
            notes.push(file.note());
            Ok(Source::Encoded(Box::new(file)))
        }
        Kind::Background(Content::Canvas(_)) => bail!("{} is a canvas, which the keyboard draws itself; it can't be streamed", background.manifest().title),
        Kind::Background(Content::Image { .. }) => bail!("{} is an image, which the keyboard shows itself; it can't be streamed", background.manifest().title),
    }
}
