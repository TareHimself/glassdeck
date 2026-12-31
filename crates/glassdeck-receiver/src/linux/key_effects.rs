//! Key effects: glassdeck-gpu draws them on their own layer, in its effect mode, from the key presses
//! it's sent. It's a separate program, as canvases are, so an effect that fails stops only itself.

use std::path::Path;
use std::sync::Arc;

use anyhow::{Context, Result};
use glassdeck_proto::compositor::KeyChange;

use super::compositor::Registrar;
use super::renderer::{RendererProcess, Shows, display};
use crate::effect_feed::EffectFeed;
use crate::key_effect::KeyEffectChoice;
use crate::script_log::PackageLog;

const RENDERER: &str = "glassdeck-gpu";
const LABEL: &str = "key effects";

pub struct KeyEffects(RendererProcess);

impl KeyEffects {
    /// `stopped` runs if it ends by itself.
    pub fn start(
        registrar: Registrar,
        feed: Arc<EffectFeed>,
        effect: &KeyEffectChoice,
        font: Option<&Path>,
        log: PackageLog,
        stopped: impl FnOnce(anyhow::Error) + Send + 'static,
    ) -> Result<Self> {
        let program = std::env::current_exe().context("finding the receiver")?.with_file_name(RENDERER);
        let font = font.context("key effects draw text with a font file, and the receiver has none")?;
        let job = effect.job(display(&registrar), font);
        RendererProcess::start(LABEL, &program.to_string_lossy(), &job, registrar, Shows::KeyEffects(feed), log, stopped).map(Self)
    }

    /// Options from the effect's host half, for its script.
    pub fn deliver(&self, payload: &[u8]) -> Result<()> {
        self.0.deliver(payload)
    }

    /// A message from the effect's host half, for its script.
    pub fn deliver_message(&self, message: u16, payload: &[u8]) -> Result<()> {
        self.0.deliver_message(message, payload)
    }

    pub fn stop(self) {
        self.0.stop();
    }

    /// Whether the renderer ended by itself, such as on a script error.
    pub fn has_ended(&self) -> bool {
        self.0.has_ended()
    }

    pub fn key(&self, change: KeyChange) -> Result<()> {
        self.0.send_key(change)
    }
}
