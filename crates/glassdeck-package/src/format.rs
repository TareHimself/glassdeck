//! The two package formats. A `.deck` is for sharing: it's a package's source folder, with the same
//! `manifest.json`. A `.board` is what the keyboard runs: the app or CLI makes it from a `.deck`, with a
//! canvas's compiled code, and nothing imports one. Only a board's `manifest.json` has `deck`, the one it
//! was made from, which tells them apart. Each lists what it can hold, and a package with anything else
//! doesn't open.

use std::fmt::Debug;

use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};

use crate::{
    ApiVersion, Canvas, Content, DeckManifest, EFFECT_SOURCE, EffectDetails, EffectProgram, KEYBOARD_SCRIPT, Kind, MANIFEST, Manifest, PANEL, PackageId, PackageType, ResourceKind, SHADER,
    ScriptFile, SpecMismatch, Version, check_api, check_name, murrine, pass_shader,
};
use crate::canvas::CanvasProblem;
use crate::effect::EFFECT_INFO;
use crate::entry::{EntryKind, EntryName};
use crate::error::{PackageError, PackageProblem, Result, missing};
use crate::manifest::read_details;
use crate::manifest_fields::Fields;

/// A canvas's shader, in a `.deck` and in its source folder
pub const CANVAS_SOURCE: &str = "canvas.slang";
/// The full text of a package's licence
pub const LICENSE: &str = "LICENSE";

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
    const SCRIPTS: &'static [ScriptFile];
    const RESOURCES: &'static [ResourceKind];
    fn parse(manifest: &[u8]) -> Result<(Manifest<Self::Canvas>, Self::About)>;
    /// The API the package is made for
    fn api(about: &Self::About) -> Option<ApiVersion>;
    fn canvas_needs(canvas: &Self::Canvas) -> Result<Vec<String>, CanvasProblem>;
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
pub(crate) fn parse_manifest<F: Format>(text: &[u8]) -> Result<Fields<'_>> {
    let fields = Fields::of(text)?;
    let extension = if fields.has("deck") { BoardFormat::EXTENSION } else { DeckFormat::EXTENSION };
    if extension != F::EXTENSION {
        return Err(PackageProblem::OtherFormat { found: extension, needed: F::EXTENSION }.into());
    }
    fields.check_format(F::FORMAT)?;
    Ok(fields)
}

pub enum DeckFormat {}

impl Format for DeckFormat {
    type Canvas = SourceCanvas;
    type About = DeckManifest;
    const FORMAT: u32 = 1;
    const CANVAS_DETAILS: u32 = 1;
    const EXTENSION: &'static str = "deck";
    const EXTRAS: &'static [&'static str] = &[LICENSE];
    const SCRIPTS: &'static [ScriptFile] = &[ScriptFile::Keyboard, ScriptFile::Options, ScriptFile::Host, ScriptFile::Bridge];
    const RESOURCES: &'static [ResourceKind] = &ResourceKind::ALL;

    fn parse(manifest: &[u8]) -> Result<(Manifest<SourceCanvas>, DeckManifest)> {
        let source = DeckManifest::parse(manifest)?;
        Ok((source.manifest()?, source))
    }

    fn api(about: &DeckManifest) -> Option<ApiVersion> {
        about.api
    }

    fn canvas_needs(_: &SourceCanvas) -> Result<Vec<String>, CanvasProblem> {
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
#[derive(Serialize)]
pub(crate) struct BoardManifest {
    pub format: u32,
    /// The `.deck` it was made from, as [`Deck::digest`](crate::Deck::digest) gives it
    pub deck: String,
    #[serde(skip_serializing_if = "Option::is_none")]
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
    const SCRIPTS: &'static [ScriptFile] = &[ScriptFile::Keyboard, ScriptFile::Bridge];
    const RESOURCES: &'static [ResourceKind] = &[ResourceKind::Keyboard];

    fn parse(manifest: &[u8]) -> Result<(Manifest<Canvas>, MadeFrom)> {
        let fields = parse_manifest::<Self>(manifest)?;
        let details: serde_json::Value = fields.required("details")?;
        let kind = read_details::<Self>(fields.package_type()?, &details, fields.line("details"))?;
        let manifest = Manifest { id: fields.id()?, title: fields.required("title")?, version: fields.version()?, kind };
        Ok((manifest, MadeFrom { digest: fields.required("deck")?, api: fields.api()? }))
    }

    fn api(about: &MadeFrom) -> Option<ApiVersion> {
        about.api
    }

    fn canvas_needs(canvas: &Canvas) -> Result<Vec<String>, CanvasProblem> {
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
                return Err(SpecMismatch::Size { width: format.width, height: format.height }.into());
            }
            vec![file.clone()]
        }
        Kind::Background(Content::Image { file }) => vec![file.clone()],
        Kind::Background(Content::Canvas(canvas)) => F::canvas_needs(canvas)?,
        Kind::Widget(_) | Kind::Controller(_) | Kind::Effect(EffectDetails { program: EffectProgram::Script, .. }) => vec![KEYBOARD_SCRIPT.into()],
        // A set of only designed keys has no code
        Kind::KeySet(_) | Kind::Layer(_) => Vec::new(),
        Kind::Effect(EffectDetails { program: EffectProgram::Shader, .. }) => F::shader_effect_needs(),
    })
}

/// Whether a package of this kind can hold `name`, besides what it needs.
pub(crate) fn may_hold<F: Format>(kind: &Kind<F::Canvas>, name: &EntryName) -> bool {
    match name.kind() {
        EntryKind::Manifest => false,
        EntryKind::Script(script) => F::SCRIPTS.contains(script) || (matches!(kind, Kind::KeySet(_) | Kind::Layer(_)) && *script == ScriptFile::Options),
        EntryKind::Resource(resource) => holds_resources(kind) && F::RESOURCES.contains(&resource.kind),
        EntryKind::ShaderSource | EntryKind::Other => {
            F::EXTRAS.contains(&name.as_str())
                || match kind {
                    Kind::Background(Content::Canvas(canvas)) => F::canvas_may_hold(canvas, name.as_str()),
                    Kind::Effect(EffectDetails { program: EffectProgram::Shader, .. }) => F::shader_effect_may_hold(name.as_str()),
                    Kind::Background(Content::Video { .. } | Content::Image { .. }) | Kind::Widget(_) | Kind::KeySet(_) | Kind::Controller(_) | Kind::Layer(_) | Kind::Effect(EffectDetails { program: EffectProgram::Script, .. }) => false,
                }
        }
    }
}

fn holds_resources<C>(kind: &Kind<C>) -> bool {
    matches!(kind, Kind::Widget(_) | Kind::KeySet(_) | Kind::Layer(_) | Kind::Effect(EffectDetails { program: EffectProgram::Script, .. }))
}

/// Checks that a package holds everything it needs, and nothing else it can't, and that it isn't made
/// for a newer API. One made for an older API can be tried.
pub(crate) fn check_entries<'a, F: Format>(manifest: &Manifest<F::Canvas>, about: &F::About, names: impl IntoIterator<Item = &'a EntryName>) -> Result<()> {
    let names: Vec<&EntryName> = names.into_iter().collect();
    let held: std::collections::HashSet<&str> = names.iter().map(|name| name.as_str()).collect();
    let needed = needed::<F>(&manifest.kind)?;
    let unexpected = |name: &str| PackageError::from(PackageProblem::UnexpectedFile { id: manifest.id.clone(), extension: F::EXTENSION, name: name.to_owned() });
    for name in &needed {
        check_name(name)?;
        if name == MANIFEST {
            return Err(unexpected(name));
        }
        if !held.contains(name.as_str()) {
            return Err(missing(&manifest.id, name).into());
        }
    }
    for name in &names {
        let known = *name.kind() == EntryKind::Manifest || needed.iter().any(|n| n == name.as_str());
        if !known && !may_hold::<F>(&manifest.kind, name) {
            return Err(unexpected(name.as_str()));
        }
    }
    if names.iter().any(|name| name.uses_api()) {
        check_api(F::api(about))?;
    }
    Ok(())
}
