//! The two package formats. A `.deck` is for sharing and only holds sources. A `.board` is what the
//! keyboard runs: the app or CLI makes it from a `.deck`, with a canvas's compiled code, and nothing
//! imports one. Each lists what it can hold, and a package with anything else doesn't open.

use std::fmt::Debug;

use anyhow::{Result, bail, ensure};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};

use crate::{
    ASSETS_FOLDER, BRIDGE_SCRIPT, Canvas, Content, HOST_SCRIPT, KEYBOARD_SCRIPT, Kind, MANIFEST, Manifest, OPTIONS_SCRIPT, PANEL, ResourceKind, ResourceName, SHADER,
    SpecMismatch, check_name, murrine, pass_shader,
};

/// A canvas's shader, in a `.deck` and in its source folder
pub const CANVAS_SOURCE: &str = "canvas.slang";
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
    /// The manifest's `format`
    const TAG: &'static str;
    const EXTENSION: &'static str;
    const SCRIPTS: &'static [&'static str];
    const RESOURCES: &'static [ResourceKind];
    fn canvas_needs(canvas: &Self::Canvas) -> Result<Vec<String>>;
    /// Whether a canvas can hold `name` too.
    fn canvas_may_hold(canvas: &Self::Canvas, name: &str) -> bool;
}

/// A `.deck`'s manifest says no more about a canvas, as it's all in `canvas.slang`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SourceCanvas {}

pub enum DeckFormat {}

impl Format for DeckFormat {
    type Canvas = SourceCanvas;
    const TAG: &'static str = "deck 5";
    const EXTENSION: &'static str = "deck";
    const SCRIPTS: &'static [&'static str] = &[KEYBOARD_SCRIPT, OPTIONS_SCRIPT, HOST_SCRIPT, BRIDGE_SCRIPT];
    const RESOURCES: &'static [ResourceKind] = &ResourceKind::ALL;

    fn canvas_needs(_: &SourceCanvas) -> Result<Vec<String>> {
        Ok(vec![CANVAS_SOURCE.into()])
    }

    fn canvas_may_hold(_: &SourceCanvas, _: &str) -> bool {
        false
    }
}

pub enum BoardFormat {}

impl Format for BoardFormat {
    type Canvas = Canvas;
    const TAG: &'static str = "board 1";
    const EXTENSION: &'static str = "board";
    const SCRIPTS: &'static [&'static str] = &[KEYBOARD_SCRIPT, BRIDGE_SCRIPT];
    const RESOURCES: &'static [ResourceKind] = &[ResourceKind::Keyboard];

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
    for name in needed.iter().map(String::as_str).chain(manifest.preview.as_deref()) {
        check_name(name)?;
        ensure!(names.contains(name), "{} needs {name:?}, which it does not hold", manifest.id);
    }
    for &name in &names {
        let known = name == MANIFEST || needed.iter().any(|n| n == name) || manifest.preview.as_deref() == Some(name);
        ensure!(known || may_hold::<F>(&manifest.kind, name), "a .{} like {} can't hold {name:?}", F::EXTENSION, manifest.id);
    }
    Ok(())
}
