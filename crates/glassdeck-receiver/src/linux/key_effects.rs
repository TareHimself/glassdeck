//! Key effects: glassdeck-gpu draws them on their own layer, in its effect mode, from the key presses
//! it's sent. It's a separate program, as canvases are, so an effect that fails stops only itself.

use std::sync::Arc;

use anyhow::{Context, Result};

use super::compositor::Registrar;
use super::renderer::{RendererProcess, Shows, rotation_arg};
use crate::effect_feed::EffectFeed;
use crate::key_effect::KeyEffectChoice;

const RENDERER: &str = "glassdeck-gpu";
const LABEL: &str = "key effects";

pub struct KeyEffects(RendererProcess);

impl KeyEffects {
    /// `stopped` runs if it ends by itself.
    pub fn start(registrar: Registrar, feed: Arc<EffectFeed>, effect: &KeyEffectChoice, stopped: impl FnOnce(anyhow::Error) + Send + 'static) -> Result<Self> {
        let program = std::env::current_exe().context("finding the receiver")?.with_file_name(RENDERER);
        let mut args = effect.renderer_args();
        args.push(rotation_arg(&registrar));
        RendererProcess::start(LABEL, &program.to_string_lossy(), &args, registrar, Shows::KeyEffects(feed), None, stopped).map(Self)
    }

    pub fn stop(self) {
        self.0.stop();
    }

    /// `key` went down or up; `at` is where it is in upright panel pixels.
    pub fn key(&self, key: u16, down: bool, at: [u16; 4]) -> Result<()> {
        self.0.send_key(key, down, at)
    }
}
