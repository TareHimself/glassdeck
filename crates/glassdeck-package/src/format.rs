//! The two package formats. A `.deck` is for sharing: it's a package's source folder, with the same
//! `deck.json`. A `.board` is what the keyboard runs: the app or CLI makes it from a `.deck`, with a
//! canvas's compiled code, and nothing imports one. Each lists what it can hold, and a package with
//! anything else doesn't open.

use std::fmt::Debug;

use anyhow::{Context, Result, bail, ensure};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};

use crate::{
    ASSETS_FOLDER, BRIDGE_SCRIPT, Canvas, Content, DECK_SOURCE, DeckSource, HOST_SCRIPT, KEYBOARD_SCRIPT, Kind, Manifest, OPTIONS_SCRIPT, PANEL, PREVIEWS, ResourceKind,
    ResourceName, SHADER, SpecMismatch, check_name, murrine, pass_shader,
};

/// A canvas's shader, in a `.deck` and in its source folder
pub const CANVAS_SOURCE: &str = "canvas.slang";
/// The full text of a package's licence
pub const LICENSE: &str = "LICENSE";
/// Every file of a web background is in here.
pub const WEB_ROOT: &str = "web";

mod sealed {
    pub trait Sealed {}
    impl Sealed for super::DeckFormat {}
    impl Sealed for super::BoardFormat {}
}

pub trait Format: sealed::Sealed + 'static {
    /// What the manifest says about a canvas
    type Canvas: Clone + Debug + PartialEq + Serialize + DeserializeOwned;
    /// What only this format's manifest says
    type About;
    /// The manifest's file
    const MANIFEST: &'static str;
    /// The manifest's `format`
    const TAG: &'static str;
    const EXTENSION: &'static str;
    /// What a package of any kind can hold, besides its scripts
    const EXTRAS: &'static [&'static str];
    const SCRIPTS: &'static [&'static str];
    const RESOURCES: &'static [ResourceKind];
    fn parse(manifest: &[u8]) -> Result<(Manifest<Self::Canvas>, Self::About)>;
    fn canvas_needs(canvas: &Self::Canvas) -> Result<Vec<String>>;
    /// Whether a canvas can hold `name` too.
    fn canvas_may_hold(canvas: &Self::Canvas, name: &str) -> bool;
}

/// A `.deck`'s manifest says no more about a canvas, as it's all in `canvas.slang`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SourceCanvas {}

/// Parses a manifest, after checking its format, so one of another format or version says so.
pub(crate) fn parse_manifest(text: &[u8], tag: &str) -> Result<serde_json::Value> {
    let manifest: serde_json::Value = serde_json::from_slice(text)?;
    let format = manifest.get("format").unwrap_or(&serde_json::Value::Null);
    ensure!(format == tag, "its format is {format}, not \"{tag}\"");
    Ok(manifest)
}

pub enum DeckFormat {}

impl Format for DeckFormat {
    type Canvas = SourceCanvas;
    type About = DeckSource;
    const MANIFEST: &'static str = DECK_SOURCE;
    const TAG: &'static str = "deck 5";
    const EXTENSION: &'static str = "deck";
    const EXTRAS: &'static [&'static str] = &[LICENSE, PREVIEWS[0], PREVIEWS[1]];
    const SCRIPTS: &'static [&'static str] = &[KEYBOARD_SCRIPT, OPTIONS_SCRIPT, HOST_SCRIPT, BRIDGE_SCRIPT];
    const RESOURCES: &'static [ResourceKind] = &ResourceKind::ALL;

    fn parse(manifest: &[u8]) -> Result<(Manifest<SourceCanvas>, DeckSource)> {
        let source = DeckSource::parse(manifest)?;
        Ok((source.manifest()?, source))
    }

    fn canvas_needs(_: &SourceCanvas) -> Result<Vec<String>> {
        Ok(vec![CANVAS_SOURCE.into()])
    }

    fn canvas_may_hold(_: &SourceCanvas, _: &str) -> bool {
        false
    }
}

pub enum BoardFormat {}

/// A `.board`'s `manifest.json`.
#[derive(Serialize, Deserialize)]
pub(crate) struct BoardManifest {
    pub format: String,
    /// The `.deck` it was made from, as [`Deck::digest`](crate::Deck::digest) gives it
    pub deck: String,
    #[serde(flatten)]
    pub manifest: Manifest<Canvas>,
}

/// The digest of the `.deck` a board was made from.
pub struct MadeFrom(pub(crate) String);

impl Format for BoardFormat {
    type Canvas = Canvas;
    type About = MadeFrom;
    const MANIFEST: &'static str = "manifest.json";
    const TAG: &'static str = "board 1";
    const EXTENSION: &'static str = "board";
    const EXTRAS: &'static [&'static str] = &[];
    const SCRIPTS: &'static [&'static str] = &[KEYBOARD_SCRIPT, BRIDGE_SCRIPT];
    const RESOURCES: &'static [ResourceKind] = &[ResourceKind::Keyboard];

    fn parse(manifest: &[u8]) -> Result<(Manifest<Canvas>, MadeFrom)> {
        let board: BoardManifest = serde_json::from_value(parse_manifest(manifest, Self::TAG)?).context("reading its fields")?;
        Ok((board.manifest, MadeFrom(board.deck)))
    }

    fn canvas_needs(canvas: &Canvas) -> Result<Vec<String>> {
        canvas.validate()?;
        Ok((0..canvas.passes.len()).map(pass_shader).chain([SHADER.to_owned()]).collect())
    }

    fn canvas_may_hold(canvas: &Canvas, name: &str) -> bool {
        murrine::may_hold(canvas, name)
    }
}

/// What a package of this kind must hold, besides its manifest.
pub(crate) fn needed<F: Format>(kind: &Kind<F::Canvas>) -> Result<Vec<String>> {
    Ok(match kind {
        Kind::Background(Content::Video { file, format }) => {
            if (format.width, format.height) != PANEL {
                bail!("{}", SpecMismatch::Size { width: format.width, height: format.height });
            }
            vec![file.clone()]
        }
        Kind::Background(Content::Web { entry, .. }) => {
            ensure!(in_web_root(entry), "a web background's page must be in {WEB_ROOT}/, not {entry:?}");
            vec![entry.clone()]
        }
        Kind::Background(Content::Image { file }) => vec![file.clone()],
        Kind::Background(Content::Canvas(canvas)) => F::canvas_needs(canvas)?,
        Kind::Widget(_) => vec![KEYBOARD_SCRIPT.into()],
    })
}

/// Whether a package of this kind can hold `name`, besides what it needs.
pub(crate) fn may_hold<F: Format>(kind: &Kind<F::Canvas>, name: &str) -> bool {
    let resource = |kind: &&ResourceKind| {
        let file = name.strip_prefix(&format!("{ASSETS_FOLDER}/{}/", kind.folder()));
        file.is_some_and(|file| ResourceName::parse(file).is_ok())
    };
    F::SCRIPTS.contains(&name)
        || F::EXTRAS.contains(&name)
        || match kind {
            Kind::Background(Content::Web { .. }) => in_web_root(name),
            Kind::Background(Content::Canvas(canvas)) => F::canvas_may_hold(canvas, name),
            Kind::Background(Content::Video { .. } | Content::Image { .. }) => false,
            Kind::Widget(_) => F::RESOURCES.iter().any(|kind| resource(&kind)),
        }
}

fn in_web_root(name: &str) -> bool {
    name.strip_prefix(WEB_ROOT).is_some_and(|rest| rest.starts_with('/'))
}

/// Checks that a package holds everything it needs, and nothing else it can't.
pub(crate) fn check_entries<'a, F: Format>(manifest: &Manifest<F::Canvas>, names: impl Iterator<Item = &'a str>) -> Result<()> {
    let names: std::collections::HashSet<&str> = names.collect();
    let needed = needed::<F>(&manifest.kind)?;
    for name in &needed {
        check_name(name)?;
        ensure!(name != F::MANIFEST, "{} can't use its {name} as another file", manifest.id);
        ensure!(names.contains(name.as_str()), "{} needs {name:?}, which it does not hold", manifest.id);
    }
    for &name in &names {
        let known = name == F::MANIFEST || needed.iter().any(|n| n == name);
        ensure!(known || may_hold::<F>(&manifest.kind, name), "a .{} like {} can't hold {name:?}", F::EXTENSION, manifest.id);
    }
    Ok(())
}
