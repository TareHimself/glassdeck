//! Runs one widget as its preview does, and gives its pixels.

use std::rc::Rc;
use std::time::Instant;

use anyhow::Result;
use glassdeck_key_layers::Options;
use glassdeck_mcp::LogKind;
use glassdeck_widget::PackageScript;

use super::log::Log;
use super::presses::KeyChange;
use super::request::Package;
use super::stack::Layer;
use super::{Moment, Part, Studio};
use crate::library::Dims;
use crate::preview::{self, LogLevel, PreviewChange, Session, run_due};

pub struct Widget {
    id: String,
    session: Session,
    running: preview::Running,
    size: Dims,
    /// Premultiplied ARGB; empty until it has drawn
    pixels: Vec<u32>,
    stopped: bool,
    log: Log,
}

impl Widget {
    /// `slot` names its folder in the studio.
    pub fn start(package: &Package, size: Dims, options: &Options, slot: &str, studio: &Studio) -> Result<Self> {
        let (id, log) = (package.id.to_string(), studio.log.clone());
        let (from, heard) = (id.clone(), log.clone());
        let session = Session::without_media_in(studio.scratch.to_owned(), studio.internet, Rc::new(move |change| {
            if let PreviewChange::Log { level, text, .. } = change {
                let kind = match level {
                    LogLevel::Print => LogKind::Print,
                    LogLevel::Error => LogKind::Error,
                };
                heard.add(&from, kind, text);
            }
        }));
        let running = preview::show(&session, slot, &package.folder, &[], size, options).map_err(|e| package.unbuildable(&e))?;
        Ok(Self { id, session, running, size, pixels: Vec::new(), stopped: false, log })
    }

    /// What it shows, with its top left corner at `x`, `y`.
    pub fn layer(&self, x: u32, y: u32) -> Layer {
        let empty = vec![0; (self.size.w * self.size.h) as usize];
        let pixels = if self.pixels.is_empty() { &empty } else { &self.pixels };
        Layer::from_argb(x, y, (self.size.w, self.size.h), pixels)
    }
}

impl Part for Widget {
    /// Widgets don't hear keys.
    fn key(&mut self, _: KeyChange, _: Instant) -> Result<()> {
        Ok(())
    }

    fn step(&mut self, moment: Moment) -> Result<()> {
        if let Some(pixels) = run_due(&self.session, &mut self.running, moment.now) {
            self.pixels = pixels;
        }
        if !self.stopped && let Some(error) = self.running.instance.error() {
            self.log.add(&self.id, LogKind::Error, error.to_string());
            self.stopped = true;
        }
        Ok(())
    }
}
