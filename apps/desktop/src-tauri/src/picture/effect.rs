//! Runs one key effect, and gives its pixels.

use std::time::Instant;

use anyhow::{Context, Result};
use glassdeck_gpu::key_effects::Presses;
use glassdeck_host::{HostSide, Services};
use glassdeck_key_layers::Options;
use glassdeck_layout::Layout;
use glassdeck_mcp::LogKind;
use glassdeck_proto::BUILT_IN_EFFECT;
use glassdeck_proto::compositor::MAX_SCRIPT_PAYLOAD_LEN;
use image::RgbaImage;
use image::imageops::{FilterType, resize};

use super::log::Log;
use super::presses::KeyChange;
use super::request::Package;
use super::stack::Layer;
use super::{Moment, Part, Studio};
use crate::effect_preview::{Boards, Canvas, EffectPixels, EffectSource, LAYOUT, PreviewEffect, host_half, key_at, layer_size, open};
use crate::host_half::{HostStart, KeyboardHalf, step_host};
use crate::images::PANEL;

pub struct Effect {
    id: String,
    canvas: Canvas,
    /// None once it has stopped, which leaves nothing on the keyboard
    running: Option<Running>,
    presses: Presses,
    layout: Layout,
    drawn: Option<EffectPixels>,
    log: Log,
}

struct Running {
    effect: PreviewEffect,
    host: Option<HostSide>,
}

impl Effect {
    pub fn start(package: &Package, options: &Options, studio: &Studio) -> Result<Self> {
        let (id, log) = (package.id.to_string(), studio.log.clone());
        let mut boards = Boards { scratch: studio.scratch.to_owned(), native: Some(studio.native.to_owned()), compilers: None };
        let board = boards.make("effect", EffectSource::Folder { folder: package.folder.clone(), edit: None }).map_err(|e| package.unbuildable(&e))?.context("a package's effect has a board")?;
        let canvas = Canvas::new()?;
        let print = log.printer(&id);
        let effect = open(Some(&board), &canvas, print.clone()).inspect_err(|e| log.error(&id, e)).ok();
        let running = effect.map(|effect| {
            let services = Services::silent(studio.internet);
            let start = HostStart { services: &services, message_limit: Some(MAX_SCRIPT_PAYLOAD_LEN), print, wake: None, options };
            let host = host_half(&board.with_extension("deck"), start).unwrap_or_else(|e| {
                log.error(&id, &e.context("couldn't start host.luau"));
                None
            });
            Running { effect, host }
        });
        Ok(Self::running(id, canvas, running, log))
    }

    /// Glassdeck's own, the ring.
    pub fn built_in(studio: &Studio) -> Result<Self> {
        let canvas = Canvas::new()?;
        let effect = open(None, &canvas, glassdeck_luau::no_print())?;
        Ok(Self::running(BUILT_IN_EFFECT.to_owned(), canvas, Some(Running { effect, host: None }), studio.log.clone()))
    }

    fn running(id: String, canvas: Canvas, running: Option<Running>, log: Log) -> Self {
        let lifetime = running.as_ref().map(|running| running.effect.lifetime());
        let presses = Presses::new(lifetime.unwrap_or_else(|| glassdeck_gpu::key_effects::KeyEffect::BuiltIn.lifetime()));
        Self { id, canvas, running, presses, layout: Layout::new(LAYOUT), drawn: None, log }
    }

    /// What it draws on the key area; `None` for nothing.
    pub fn layer(&self) -> Option<Layer> {
        let EffectPixels { at, rgba } = self.drawn.as_ref()?;
        let picture = RgbaImage::from_raw(at.w, at.h, rgba.clone()).expect("one pixel for each place");
        let larger = PANEL.0 / layer_size().0;
        Some(Layer { x: at.x * larger, y: at.y * larger, picture: resize(&picture, at.w * larger, at.h * larger, FilterType::Triangle) })
    }

    /// Does `act`, which stops the effect if it fails.
    fn try_to<T>(&mut self, act: impl FnOnce(&mut Running, &mut Presses, &mut Canvas) -> Result<T>) -> Option<T> {
        match act(self.running.as_mut()?, &mut self.presses, &mut self.canvas) {
            Ok(done) => Some(done),
            Err(e) => {
                self.log.error(&self.id, &e);
                self.running = None;
                None
            }
        }
    }
}

impl Part for Effect {
    fn key(&mut self, KeyChange { key, down, .. }: KeyChange, now: Instant) -> Result<()> {
        let slot = key as u16;
        let place = key_at(&self.layout, slot).context("a key that isn't on the keyboard")?;
        self.try_to(|running, presses, _| {
            running.effect.deliver_key(slot, down)?;
            if down { presses.down(slot, place, now) } else { presses.up(slot, now) }
            Ok(())
        });
        Ok(())
    }

    fn step(&mut self, moment: Moment) -> Result<()> {
        self.canvas.offscreen.make_current()?;
        let (id, log) = (self.id.clone(), self.log.clone());
        let drawn = self.try_to(|Running { effect, host }, presses, canvas| {
            effect.run_due_timers(moment.now)?;
            step_host(host, &*effect as &dyn KeyboardHalf, &|text| log.add(&id, LogKind::Error, text))?;
            effect.frame(presses, canvas, moment.now)
        });
        self.drawn = drawn.flatten();
        Ok(())
    }
}
