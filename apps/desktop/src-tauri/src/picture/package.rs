//! One package, run as an AI asks, and the picture of it.

use std::time::Duration;

use anyhow::{Result, bail, ensure};
use glassdeck_mcp::{OptionValues, PressedKey, TestMessage};
use glassdeck_package::Kind;

use super::background::Background;
use super::effect::Effect;
use super::keys::{self, KeySheet};
use super::messages::Schedule;
use super::one_layer::OneLayer;
use super::presses::Press;
use super::request::{self, Package};
use super::stack::Sheet;
use super::widget::Widget;
use super::{Encoded, Part, Studio, keyboard_presses, play};
use crate::library::Dims;

/// What a key effect is shown with when the AI names no keys
const EFFECT_KEY: &str = "J";

/// How to run it.
pub struct Asked<'a> {
    pub width: Option<u32>,
    pub height: Option<u32>,
    pub options: &'a OptionValues,
    pub keys: Option<&'a [PressedKey]>,
    /// Only for a layer
    pub messages: &'a [TestMessage],
    pub run_for: Duration,
}

/// A package at the end of its run.
pub enum Ran {
    Widget(Box<Widget>, Dims),
    Background(Box<Background>),
    Effect(Box<Effect>),
    KeySet(Box<KeySheet>),
    Layer(Box<OneLayer>),
}

/// Runs it in real time. A controller can't run this way.
pub fn run_package(package: &Package, asked: &Asked, studio: &mut Studio) -> Result<Ran> {
    let Asked { width, height, options, keys, messages, run_for } = *asked;
    let given = keys.unwrap_or_default();
    ensure!(matches!(package.kind, Kind::Widget(_)) || (width.is_none() && height.is_none()), "only a widget has a width and height to choose, and {} isn't one", package.id);
    Ok(match package.kind {
        Kind::Widget(size) => {
            let size = request::widget_size(&package.id, size, width, height)?;
            let presses = keyboard_presses(given, run_for)?;
            if !presses.is_empty() {
                studio.notes.push("a widget doesn't hear keys, so the ones given change nothing".to_owned());
            }
            let widget = Widget::start(package, size, &package.options(options)?, "widget", studio)?;
            Ran::Widget(Box::new(played(widget, &presses, run_for)?), size)
        }
        Kind::Background(_) => {
            let presses = keyboard_presses(given, run_for)?;
            let background = Background::start(package, &package.options(options)?, studio)?;
            if !presses.is_empty() && !background.hears_keys() {
                studio.notes.push("a picture or video background doesn't hear keys, so the ones given change nothing".to_owned());
            }
            Ran::Background(Box::new(played(background, &presses, run_for)?))
        }
        Kind::Effect(_) => {
            let held = [PressedKey { key: EFFECT_KEY.to_owned(), down_at: 0.0, up_at: None }];
            let presses = keyboard_presses(keys.unwrap_or(&held), run_for)?;
            Ran::Effect(Box::new(played(Effect::start(package, &package.options(options)?, studio)?, &presses, run_for)?))
        }
        Kind::KeySet(_) => {
            let sheet = KeySheet::start(package, options, studio)?;
            let presses = request::presses(given, run_for, |key| sheet.find(key))?;
            Ran::KeySet(Box::new(played(sheet, &presses, run_for)?))
        }
        Kind::Controller(_) => bail!("{} is a controller. `test_controller` runs one and says which key layers it turns on", package.id),
        Kind::Layer(_) => {
            ensure!(options.is_empty(), "{} has no options to choose. The options of its keys are in its manifest.json, and its script gives them to `set_keys`", package.id);
            let presses = keyboard_presses(given, run_for)?;
            let schedule = Schedule::for_run(package, messages, run_for, studio)?;
            Ran::Layer(Box::new(played(OneLayer::start(package, schedule, studio)?, &presses, run_for)?))
        }
    })
}

fn played<P: Part>(mut part: P, presses: &[Press], run_for: Duration) -> Result<P> {
    play(&mut part, presses, run_for)?;
    Ok(part)
}

impl Ran {
    pub fn picture(&self) -> Result<Encoded> {
        match self {
            Ran::Widget(widget, size) => {
                let mut sheet = Sheet::dark(size.w, size.h);
                sheet.lay(&widget.layer(0, 0));
                sheet.png()
            }
            Ran::Background(background) => background.sheet()?.jpeg(),
            Ran::Effect(effect) => {
                let mut sheet = Sheet::panel();
                sheet.lay_all(effect.layer().as_slice());
                sheet.lay_all(&keys::plain());
                sheet.jpeg()
            }
            Ran::KeySet(keys) => {
                let (w, h) = keys.size();
                let mut sheet = Sheet::dark(w, h);
                sheet.lay_all(&keys.layers());
                sheet.png()
            }
            Ran::Layer(layer) => layer.sheet().jpeg(),
        }
    }
}
