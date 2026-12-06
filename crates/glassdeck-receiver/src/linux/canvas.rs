//! glassdeck-gpu: the built-in canvas, drawn whenever nothing else owns the screen, and canvas backgrounds.

use std::path::Path;
use std::sync::Arc;

use anyhow::{Context, Result};
use glassdeck_layout::Variant;

use super::compositor::Registrar;
use super::renderer::{KeySink, RendererProcess, Shows, rotation_arg};
use crate::key_effect::layout_name;
use crate::mailbox::Mailbox;

const RENDERER: &str = "glassdeck-gpu";

pub struct FallbackCanvas(RendererProcess);

impl FallbackCanvas {
    pub fn start(
        registrar: Registrar,
        mailbox: Arc<Mailbox>,
        layout: Variant,
        stopped: impl FnOnce(anyhow::Error) + Send + 'static,
    ) -> Result<Self> {
        let program = std::env::current_exe().context("finding the receiver")?.with_file_name(RENDERER);
        let args = [format!("--layout={}", layout_name(layout)), rotation_arg(&registrar)];
        RendererProcess::start(RENDERER, &program.to_string_lossy(), &args, registrar, Shows::Background(mailbox), stopped).map(Self)
    }

    pub fn stop(self) {
        self.0.stop();
    }
}

/// A canvas background (a background `.board` with canvas content), drawn by glassdeck-gpu from its shader and script.
pub struct CanvasBackground(RendererProcess);

impl CanvasBackground {
    pub fn start(
        background: &Path,
        registrar: Registrar,
        mailbox: Arc<Mailbox>,
        layout: Variant,
        stopped: impl FnOnce(anyhow::Error) + Send + 'static,
    ) -> Result<Self> {
        println!("Local background {}: canvas", background.display());
        let program = std::env::current_exe().context("finding the receiver")?.with_file_name(RENDERER);
        let args = [format!("--canvas={}", background.display()), format!("--layout={}", layout_name(layout)), rotation_arg(&registrar)];
        RendererProcess::start(RENDERER, &program.to_string_lossy(), &args, registrar, Shows::Background(mailbox), stopped).map(Self)
    }

    /// Where keys go for the canvas's script, while it runs.
    pub fn key_sink(&self) -> KeySink {
        self.0.key_sink()
    }

    /// What the canvas's host half sent, for its script.
    pub fn deliver(&self, payload: &[u8]) -> Result<()> {
        self.0.deliver(payload)
    }

    /// A message from the canvas's host half, for its script.
    pub fn deliver_message(&self, message: u16, payload: &[u8]) -> Result<()> {
        self.0.deliver_message(message, payload)
    }

    pub fn stop(self) {
        self.0.stop();
    }
}

/// An image background, drawn once by glassdeck-gpu and left on screen.
pub struct ImageBackground(RendererProcess);

impl ImageBackground {
    pub fn start(
        background: &Path,
        registrar: Registrar,
        mailbox: Arc<Mailbox>,
        stopped: impl FnOnce(anyhow::Error) + Send + 'static,
    ) -> Result<Self> {
        println!("Local background {}: image", background.display());
        let program = std::env::current_exe().context("finding the receiver")?.with_file_name(RENDERER);
        let args = [format!("--image={}", background.display()), rotation_arg(&registrar)];
        RendererProcess::start(RENDERER, &program.to_string_lossy(), &args, registrar, Shows::Background(mailbox), stopped).map(Self)
    }

    pub fn stop(self) {
        self.0.stop();
    }
}
