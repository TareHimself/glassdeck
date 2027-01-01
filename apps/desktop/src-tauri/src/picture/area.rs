//! The whole key area while it runs: every part, bottom to top.

use std::time::Instant;

use anyhow::{Context, Result};

use super::background::Background;
use super::effect::Effect;
use super::layer_scripts::Hosts;
use super::layered_keys::LayeredKeys;
use super::presses::KeyChange;
use super::setup::{Chosen, Setup};
use super::stack::Sheet;
use super::widget::Widget;
use super::{Moment, Part, Studio};
use crate::library::Dims;

pub struct KeyArea {
    background: Option<Background>,
    effect: Option<Effect>,
    /// With their top left corners
    widgets: Vec<(Widget, u32, u32)>,
    keys: LayeredKeys,
}

impl KeyArea {
    pub fn start(setup: Setup, studio: &mut Studio) -> Result<Self> {
        studio.notes.extend(setup.notes);
        let background = setup.background.map(|chosen| match chosen {
            Chosen::BuiltIn => Background::built_in(studio),
            Chosen::Package(package, options) => Background::start(&package, &options, studio),
        });
        let effect = setup.effect.map(|chosen| match chosen {
            Chosen::BuiltIn => Effect::built_in(studio),
            Chosen::Package(package, options) => Effect::start(&package, &options, studio),
        });
        let widgets = setup.widgets.iter().enumerate().map(|(n, placed)| {
            let place = placed.placement;
            let widget = Widget::start(&placed.package, Dims { w: place.w, h: place.h }, &placed.options, &format!("widget-{n}"), studio)?;
            Ok((widget, place.x, place.y))
        });
        let widgets = widgets.collect::<Result<Vec<_>>>()?;
        let keys = LayeredKeys::start(&setup.layers, Hosts::Run, studio).context("couldn't draw the keys")?;
        Ok(Self { background: background.transpose()?, effect: effect.transpose()?, widgets, keys })
    }

    pub fn sheet(&self) -> Result<Sheet> {
        let mut sheet = self.background.as_ref().map_or_else(|| Ok(Sheet::panel()), Background::sheet)?;
        sheet.lay_all(self.effect.as_ref().and_then(Effect::layer).as_slice());
        self.widgets.iter().for_each(|(widget, x, y)| sheet.lay(&widget.layer(*x, *y)));
        sheet.lay_all(&self.keys.layers());
        Ok(sheet)
    }

    fn parts(&mut self) -> impl Iterator<Item = &mut dyn Part> {
        let background = self.background.iter_mut().map(|part| part as &mut dyn Part);
        let effect = self.effect.iter_mut().map(|part| part as &mut dyn Part);
        let widgets = self.widgets.iter_mut().map(|(part, ..)| part as &mut dyn Part);
        background.chain(effect).chain(widgets).chain([&mut self.keys as &mut dyn Part])
    }
}

impl Part for KeyArea {
    fn key(&mut self, change: KeyChange, now: Instant) -> Result<()> {
        self.parts().try_for_each(|part| part.key(change, now))
    }

    fn step(&mut self, moment: Moment) -> Result<()> {
        self.parts().try_for_each(|part| part.step(moment))
    }
}
