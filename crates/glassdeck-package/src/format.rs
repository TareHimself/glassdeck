//! The two package formats. A `.deck` is for sharing: it's a package's source folder, with the same
//! `manifest.json`. A `.board` is what the keyboard runs: the app or CLI makes it from a `.deck`, with a
//! canvas's compiled code, and nothing imports one. Only a board's `manifest.json` has `deck`, the one it
//! was made from, which tells them apart. Each lists what it can hold, and a package with anything else
//! doesn't open.

use std::fmt::Debug;

use anyhow::{Context, Result, bail, ensure};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};

use crate::{
    ASSETS_FOLDER, ApiVersion, BRIDGE_SCRIPT, Canvas, Content, DeckManifest, EFFECT_SOURCE, EffectDetails, EffectProgram, HOST_SCRIPT, KEYBOARD_SCRIPT, Kind, MANIFEST, Manifest, OPTIONS_SCRIPT, PANEL, PREVIEWS,
    PackageId, PackageType, ResourceKind, ResourceName, SHADER, SpecMismatch, Version, check_api, check_name, murrine, pass_shader,
};
use crate::effect::EFFECT_INFO;
use crate::manifest::{check_format, read_details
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
    /// The manifest's `format`
    const FORMAT: u32;
    /// The `format` of a canvas's `details`. Other kinds' are the same in both formats
    const CANVAS_DETAILS: u32;
    const EXTENSION: &'static str;
    /// What a package of any kind can hold, besides its scripts
    const EXTRAS: &'static [&'static str];
    const SCRIPTS: &'static [&'static str];
    const RESOURCES: &'static [ResourceKind];
    fn parse(manifest: &[u8]) -> Result<(Manifest<Self::Canvas>, Self::About)>;
    /// The API the package is made for
    fn api(about: &Self::About) -> Option<ApiVersion>;
    fn canvas_needs(canvas: &Self::Canvas) -> Result<Vec<String>>;
    /// Whether a canvas can hold `name` too.
    fn canvas_may_hold(canvas: &Self::Canvas, name: &str) -> bool;
    /// What a shader effect needs besides its manifest: its source in a deck, its code in a board.
    fn shader_effect_needs() -> Vec<String>;
    fn shader_effect_may_hold(name: &str) -> bool;
}

/// A `.deck`'s manifest says no more about a canvas, as it's all in `canvas.slang`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SourceCanvas {}

/// Parses a manifest, after checking what it's for and its format, so another kind or version says so.
pub(crate) fn parse_manifest<F: Format>(text: &[u8]) -> Result<serde_json::Value> {
    let manifest: serde_json::Value = serde_json::from_slice(text)?;
    let extension = if manifest.get("deck").is_some() { BoardFormat::EXTENSION } else { DeckFormat::EXTENSION };
    ensure!(extension == F::EXTENSION, "this is a .{extension}, not a .{}", F::EXTENSION);
    check_format("manifest", manifest.get("format"), F::FORMAT)?;
    Ok(manifest)
}

pub enum DeckFormat {}

impl Format for DeckFormat {
    type Canvas = SourceCanvas;
    type About = DeckManifest;
    const FORMAT: u32 = 1;
    const CANVAS_DETAILS: u32 = 1;
    const EXTENSION: &'static str = "deck";
    const EXTRAS: &'static [&'static str] = &[LICENSE, PREVIEWS[0], PREVIEWS[1]];
    const SCRIPTS: &'static [&'static str] = &[KEYBOARD_SCRIPT, OPTIONS_SCRIPT, HOST_SCRIPT, BRIDGE_SCRIPT];
    const RESOURCES: &'static [ResourceKind] = &ResourceKind::ALL;

    fn parse(manifest: &[u8]) -> Result<(Manifest<SourceCanvas>, DeckManifest)> {
        let source = DeckManifest::parse(manifest)?;
        Ok((source.manifest()?, source))
    }

    fn api(about: &DeckManifest) -> Option<ApiVersion> {
        about.api
    }

    fn canvas_needs(_: &SourceCanvas) -> Result<Vec<String>> {
        Ok(vec![CANVAS_SOURCE.into()])
    }

    fn canvas_may_hold(_: &SourceCanvas, _: &str) -> bool {
        false
    }

    fn shader_effect_needs() -> Vec<String> {
        vec![EFFECT_SOURCE.into()]
    }

    fn shader_effect_may_hold(_: &str) -> bool {
        false
    }
}

pub enum BoardFormat {}

/// A `.board`'s `manifest.json`.
#[derive(Serialize, Deserialize)]
pub(crate) struct BoardManifest {
    pub format: u32,
    /// The `.deck` it was made from, as [`Deck::digest`](crate::Deck::digest) gives it
    pub deck: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub api: Option<ApiVersion>,
    pub id: PackageId,
    pub title: String,
    pub version: Version,
    #[serde(rename = "type")]
    pub kind: PackageType,
    pub details: serde_json::Value,
}

/// What a board keeps from the `.deck` it was made from.
pub struct MadeFrom {
    pub(crate) digest: String,
    pub(crate) api: Option<ApiVersion>,
}

impl Format for BoardFormat {
    type Canvas = Canvas;
    type About = MadeFrom;
    const FORMAT: u32 = 1;
    const CANVAS_DETAILS: u32 = 1;
    const EXTENSION: &'static str = "board";
    const EXTRAS: &'static [&'static str] = &[];
    const SCRIPTS: &'static [&'static str] = &[KEYBOARD_SCRIPT, BRIDGE_SCRIPT];
    const RESOURCES: &'static [ResourceKind] = &[ResourceKind::Keyboard];

    fn parse(manifest: &[u8]) -> Result<(Manifest<Canvas>, MadeFrom)> {
        let board: BoardManifest = serde_json::from_value(parse_manifest::<Self>(manifest)?).context("reading its fields")?;
        let kind = read_details::<Self>(board.kind, &board.details)?;
        Ok((Manifest { id: board.id, title: board.title, version: board.version, kind }, MadeFrom { digest: board.deck, api: board.api }))
    }

    fn api(about: &MadeFrom) -> Option<ApiVersion> {
        about.api
    }

    fn canvas_needs(canvas: &Canvas) -> Result<Vec<String>> {
        canvas.validate()?;
        Ok((0..canvas.passes.len()).map(pass_shader).chain([SHADER.to_owned()]).collect())
    }

    fn canvas_may_hold(canvas: &Canvas, name: &str) -> bool {
        murrine::may_hold(canvas, name)
    }

    fn shader_effect_needs() -> Vec<String> {
        vec![SHADER.into(), EFFECT_INFO.into()]
    }

    fn shader_effect_may_hold(name: &str) -> bool {
        murrine::may_hold_effect(name)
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
        Kind::Widget(_) | Kind::Effect(EffectDetails { program: EffectProgram::Script, .. }) => vec![KEYBOARD_SCRIPT.into()],
        Kind::Effect(EffectDetails { program: EffectProgram::Shader, .. }) => F::shader_effect_needs(),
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
            Kind::Widget(_) | Kind::Effect(EffectDetails { program: EffectProgram::Script, .. }) => F::RESOURCES.iter().any(|kind| resource(&kind)),
            Kind::Effect(EffectDetails { program: EffectProgram::Shader, .. }) => F::shader_effect_may_hold(name),
        }
}

fn in_web_root(name: &str) -> bool {
    name.strip_prefix(WEB_ROOT).is_some_and(|rest| rest.starts_with('/'))
}

/// What's written for an API version. A board's canvas is already compiled, so only its script is.
pub(crate) const USES_API: [&str; 6] = [KEYBOARD_SCRIPT, OPTIONS_SCRIPT, HOST_SCRIPT, BRIDGE_SCRIPT, CANVAS_SOURCE, EFFECT_SOURCE];

/// Checks that a package holds everything it needs, and nothing else it can't, and that it isn't made
/// for a newer API. One made for an older API can be tried.
pub(crate) fn check_entries<'a, F: Format>(manifest: &Manifest<F::Canvas>, about: &F::About, names: impl Iterator<Item = &'a str>) -> Result<()> {
    let names: std::collections::HashSet<&str> = names.collect();
    let needed = needed::<F>(&manifest.kind)?;
    for name in &needed {
        check_name(name)?;
        ensure!(name != MANIFEST, "{} can't use its {name} as another file", manifest.id);
        ensure!(names.contains(name.as_str()), "{} needs {name:?}, which it does not hold", manifest.id);
    }
    for &name in &names {
        let known = name == MANIFEST || needed.iter().any(|n| n == name);
        ensure!(known || may_hold::<F>(&manifest.kind, name), "a .{} like {} can't hold {name:?}", F::EXTENSION, manifest.id);
    }
    if USES_API.iter().any(|name| names.contains(name)) {
        check_api(F::api(about)).with_context(|| format!("{} can't be used here", manifest.id))?;
    }
    Ok(())
}
