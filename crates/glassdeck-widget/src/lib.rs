//! A widget's keyboard half: `keyboard.luau` in its own Luau VM, drawn on the CPU into a pixel tile.
//! The keyboard's receiver runs it for every placed widget; the desktop app runs it for its preview,
//! so the preview is exactly what the keyboard draws.

pub mod caps;
pub mod controller;
mod draw;
mod effect;
mod instance;
pub mod key_set;
pub mod keys;
pub mod layer_script;
mod layout;
mod live;
mod path;
mod run;
mod sprite;
mod svg;
mod text;
mod ui;
mod vectors;

use std::path::Path;
use std::rc::Rc;
use std::sync::LazyLock;
use std::time::SystemTime;

use anyhow::{Context, Result, anyhow};
use fontdue::{Font, FontSettings};
use glassdeck_package::Board;

pub use draw::{Align, Area, Bitmap, BitmapPart, Filter, Pixels, Color, Command, Effect, Paint, RAMP_SAMPLES, Shadow, Shape, Spread, VectorPath, rasterised_and_scene};
pub use effect::{EffectScript, PressDrawn, PressView};
pub use instance::{Drawing, Drawn, Instance};
pub use live::LiveCache;
pub use run::PackageScript;

/// Noto Sans JP Bold (SIL Open Font License, `fonts/OFL.txt`): Latin, Cyrillic and Japanese.
const BUILT_IN_FONT: &[u8] = include_bytes!("../fonts/NotoSansJP-Bold.otf");

static BUILT_IN: LazyLock<Font> = LazyLock::new(|| parse_font(BUILT_IN_FONT.to_vec()).expect("the built-in font parses"));

/// The built-in font, parsed on first use and shared: a parse takes about 100 ms and holds the whole font.
pub fn built_in_font() -> &'static Font {
    &BUILT_IN
}

/// The font file at `path`.
pub fn load_font(path: &Path) -> Result<Font> {
    parse_font(std::fs::read(path).with_context(|| format!("reading font {}", path.display()))?)
}

fn parse_font(bytes: Vec<u8>) -> Result<Font> {
    Font::from_bytes(bytes, FontSettings::default()).map_err(|e| anyhow!("parsing the font: {e}"))
}

/// A widget package, and when the file was written, so a rewrite counts as a new version.
#[derive(Clone)]
pub struct Installed {
    pub package: Rc<Board>,
    pub modified: SystemTime,
}

impl Installed {
    pub fn same_version(&self, other: &Installed) -> bool {
        self.package.path() == other.package.path() && self.modified == other.modified
    }
}
