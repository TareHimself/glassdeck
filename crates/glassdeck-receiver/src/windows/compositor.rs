use std::sync::Arc;
use std::time::Duration;

use anyhow::Result;
use glassdeck_proto::unix_micros;
use glassdeck_layout::{PANEL_HEIGHT, PANEL_WIDTH};
use minifb::{Key, ScaleMode, Window, WindowOptions};

use super::Doorbell;
use super::decode::Picture;
use crate::overlay::Overlay;
use crate::presentation::Outcome;
use crate::widgets::Change;
use crate::widgets::flat::{Flat, Look, over};
use glassdeck_gpu::widgets::rect::Rect;
use glassdeck_widget::caps::Labels;
use glassdeck_widget::{Drawing, Drawn};

const UNTHROTTLED: usize = 0;
/// How often the idle preview window handles its events.
const WINDOW_FRAME: Duration = Duration::from_millis(16);
const PANEL: (usize, usize) = (PANEL_WIDTH as usize, PANEL_HEIGHT as usize);

/// A desktop window standing in for the keyboard panel, open from the start so widgets show with
/// no stream. Labels and widgets are blended on the CPU over the latest picture, or black.
pub struct Compositor {
    labels: Option<Labels>,
    window: Window,
    overlay: Option<Overlay>,
    background: Option<Picture>,
    outcomes: Vec<Outcome>,
    /// Keys' new labels
    keys: Vec<Look>,
    widgets: Flat,
    doorbell: Arc<Doorbell>,
}

impl Compositor {
    pub fn open(labels: Option<Labels>, rotation: glassdeck_gpu::job::PanelRotation) -> Result<Self> {
        if rotation != glassdeck_gpu::job::PanelRotation::Upright {
            anyhow::bail!("the desktop window only shows the panel upright");
        }
        let options = WindowOptions { resize: true, scale_mode: ScaleMode::AspectRatioStretch, ..WindowOptions::default() };
        let mut window = Window::new("glassdeck-receiver", PANEL.0, PANEL.1, options)?;
        window.set_target_fps(UNTHROTTLED);
        let mut compositor = Self {
            labels,
            window,
            overlay: None,
            background: None,
            outcomes: Vec::new(),
            keys: Vec::new(),
            widgets: Flat::default(),
            doorbell: Arc::new(Doorbell::new()?),
        };
        compositor.present()?;
        Ok(compositor)
    }

    /// Shows the picture at once: minifb has no page-flip events to wait for.
    pub fn submit(&mut self, picture: Picture, token: u64) -> Result<()> {
        self.background = Some(picture);
        self.present()?;
        self.outcomes.push(Outcome::Presented { token, at_us: unix_micros() });
        Ok(())
    }

    /// The preview has no key effect layer: nothing there starts key effects.
    pub fn submit_effect(&mut self, _picture: Picture, _token: u64) -> Result<()> {
        anyhow::bail!("the preview has no key effect layer")
    }

    /// Nothing to turn off, as no key effect ever starts here. The receiver turns effects off at start too.
    pub fn effects_off(&mut self) -> Result<()> {
        Ok(())
    }

    pub fn effects_registrar(&self) -> super::Registrar {
        super::Registrar
    }

    /// Blends everything over every picture, like the keyboard's key layer.
    pub fn show_changes(&mut self, changes: Vec<Change>) -> Result<()> {
        for change in changes {
            match change {
                Change::Label { at, pixels } => {
                    self.keys.retain(|key| key.at != at);
                    self.keys.push(Look { at, pixels });
                }
                Change::Put { layer, at, look } => {
                    let Drawn::Pixels(pixels) = look else { anyhow::bail!("this compositor draws widgets as pixels, not scenes") };
                    self.widgets.put(layer, at, pixels)?;
                }
                Change::Remove { layer } => {
                    self.widgets.remove(layer);
                }
            }
        }
        self.present()
    }

    fn present(&mut self) -> Result<()> {
        let (mut frame, width, height) = match &self.background {
            Some(picture) => (picture.pixels.clone(), picture.width, picture.height),
            None => (vec![0; PANEL.0 * PANEL.1], PANEL.0, PANEL.1),
        };
        for widget in self.widgets.looks() {
            blend_onto(widget, &mut frame, width, height);
        }
        if let Some(labels) = &self.labels {
            if !self.overlay.as_ref().is_some_and(|o| o.fits(width, height)) {
                self.overlay = Some(Overlay::build(labels, width, height));
            }
            self.overlay.as_ref().expect("overlay built").composite_onto(&mut frame);
        }
        for key in &self.keys {
            blend_onto(key, &mut frame, width, height);
        }
        self.window.update_with_buffer(&frame, width, height)?;
        Ok(())
    }

    pub fn poll(&mut self) -> Result<Vec<Outcome>> {
        Ok(std::mem::take(&mut self.outcomes))
    }

    /// Pictures show as they come: minifb has no vblanks to commit before.
    pub fn commit_when_due(&mut self) -> Result<()> {
        Ok(())
    }

    /// Nothing waits for a deadline here, so there's nothing to report.
    pub fn take_commit_summary(&mut self) -> Option<String> {
        None
    }

    pub fn doorbell(&self) -> Arc<Doorbell> {
        Arc::clone(&self.doorbell)
    }

    /// Sleeps until the doorbell rings or `timeout` passes, at most a frame so the window stays responsive.
    pub fn wait(&mut self, timeout: Duration) -> Result<()> {
        self.doorbell.wait(timeout.min(WINDOW_FRAME));
        self.window.update();
        Ok(())
    }

    pub fn registrar(&self) -> super::Registrar {
        super::Registrar
    }

    /// Widgets come as pixels: this window has no GPU drawing.
    pub fn widget_drawing(&self) -> Drawing {
        Drawing::Cpu
    }

    /// Only the keyboard's compositor is asked for them.
    pub fn answer_screenshot(&mut self) {}

    pub fn is_open(&self) -> bool {
        self.window.is_open() && !self.window.is_key_down(Key::Escape)
    }

    pub fn set_status(&mut self, status: &str) {
        self.window.set_title(&format!("glassdeck-receiver | {status}"));
    }
}

/// Blends a look over a frame. What's past the frame's edge is cut off.
fn blend_onto(Look { at: Rect { x, y, w, .. }, pixels }: &Look, frame: &mut [u32], width: usize, height: usize) {
    let (left, top) = (*x as usize, *y as usize);
    for (row, pixels) in (top..height).zip(pixels.chunks_exact(*w as usize)) {
        for (column, &pixel) in (left..width).zip(pixels) {
            let below = &mut frame[row * width + column];
            *below = over(pixel, *below);
        }
    }
}
