//! glassdeck-gpu: the built-in canvas, drawn whenever nothing else owns the screen, and canvas backgrounds.

use std::path::Path;
use std::sync::Arc;

use anyhow::{Context, Result};
use glassdeck_gpu::job::Job;
use glassdeck_layout::Variant;

use super::compositor::Registrar;
use super::renderer::{KeySink, RENDERER_SOCKET_FD, RendererProcess, Shows, display};
use crate::mailbox::Mailbox;
use crate::script_log::PackageLog;
use crate::upstream::Upstream;

const RENDERER: &str = "glassdeck-gpu";

pub struct BuiltInCanvas(RendererProcess);

impl BuiltInCanvas {
    pub fn start(
        registrar: Registrar,
        mailbox: Arc<Mailbox>,
        layout: Variant,
        log: PackageLog,
        stopped: impl FnOnce(anyhow::Error) + Send + 'static,
    ) -> Result<Self> {
        let program = std::env::current_exe().context("finding the receiver")?.with_file_name(RENDERER);
        let job = Job::Canvas { board: None, layout: layout.into(), display: display(&registrar) };
        RendererProcess::start(RENDERER, &program.to_string_lossy(), &job, registrar, Shows::Background(mailbox), log, stopped).map(Self)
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
        log: PackageLog,
        stopped: impl FnOnce(anyhow::Error) + Send + 'static,
    ) -> Result<Self> {
        println!("Local background {}: canvas", background.display());
        let program = std::env::current_exe().context("finding the receiver")?.with_file_name(RENDERER);
        let job = Job::Canvas { board: Some(background.to_owned()), layout: layout.into(), display: display(&registrar) };
        RendererProcess::start(RENDERER, &program.to_string_lossy(), &job, registrar, Shows::Background(mailbox), log, stopped).map(Self)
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

/// The script of a canvas the host draws: glassdeck-gpu runs it here, and its frames go to the host.
pub struct HostCanvasScript(RendererProcess);

impl HostCanvasScript {
    pub fn start(
        background: &Path,
        registrar: Registrar,
        upstream: Arc<Upstream>,
        layout: Variant,
        log: PackageLog,
        stopped: impl FnOnce(anyhow::Error) + Send + 'static,
    ) -> Result<Self> {
        println!("Background {}: canvas, drawn on the host", background.display());
        let program = std::env::current_exe().context("finding the receiver")?.with_file_name(RENDERER);
        let job = Job::ScriptForHost { board: background.to_owned(), layout: layout.into(), compositor_fd: RENDERER_SOCKET_FD };
        RendererProcess::start(RENDERER, &program.to_string_lossy(), &job, registrar, Shows::ToHost(upstream), log, stopped).map(Self)
    }

    pub fn key_sink(&self) -> KeySink {
        self.0.key_sink()
    }

    pub fn deliver(&self, payload: &[u8]) -> Result<()> {
        self.0.deliver(payload)
    }

    pub fn deliver_message(&self, message: u16, payload: &[u8]) -> Result<()> {
        self.0.deliver_message(message, payload)
    }

    /// The host started drawing from nothing, so the next frame carries every input.
    pub fn send_everything(&self) -> Result<()> {
        self.0.send_everything()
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
        log: PackageLog,
        stopped: impl FnOnce(anyhow::Error) + Send + 'static,
    ) -> Result<Self> {
        println!("Local background {}: image", background.display());
        let program = std::env::current_exe().context("finding the receiver")?.with_file_name(RENDERER);
        let job = Job::Image { board: background.to_owned(), display: display(&registrar) };
        RendererProcess::start(RENDERER, &program.to_string_lossy(), &job, registrar, Shows::Background(mailbox), log, stopped).map(Self)
    }

    pub fn stop(self) {
        self.0.stop();
    }
}
