//! The app's canvas preview as WebAssembly: glassdeck-draw's `GlCanvas` drawing into a `<canvas>` with
//! WebGL2. The app's Rust side runs `keyboard.luau` and sends each frame's clock and inputs, as it does
//! for `canvasRenderer.ts`, whose events this takes as they are.
#![cfg(target_arch = "wasm32")]

use anyhow::{Context, Result, ensure};
use glassdeck_draw::gl::GlCanvas;
use glow::HasContext;
use glassdeck_draw::{Clock, InputValue, PANEL, Step, Values, render_size};
use glassdeck_key_layers::StackEntry;
use glassdeck_layout::Variant;
use glassdeck_layout::keymap::Keymap;
use glassdeck_package::{Canvas, CanvasFiles, Pass, RenderTarget, TargetFormat};
use serde::Deserialize;
use wasm_bindgen::JsCast;
use wasm_bindgen::prelude::*;
use web_sys::{HtmlCanvasElement, WebGl2RenderingContext};

/// The canvas preview's `program` event.
#[derive(Deserialize)]
struct Program {
    fragment: String,
    width: u32,
    height: u32,
    passes: Vec<ProgramPass>,
    targets: Vec<ProgramTarget>,
}

#[derive(Deserialize)]
struct ProgramPass {
    fragment: String,
    writes: String,
}

#[derive(Deserialize)]
struct ProgramTarget {
    name: String,
    width: u32,
    height: u32,
    format: TargetFormat,
    feedback: bool,
}

/// One input the script wrote, as the `frame` event carries it. A float written as NaN arrives as null.
#[derive(Deserialize)]
struct Update {
    name: String,
    value: Payload,
}

#[derive(Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
enum Payload {
    Float { values: Vec<Option<f32>> },
    Uint { value: u32 },
    Array { values: Vec<Option<f32>> },
}

impl Payload {
    fn into_value(self) -> InputValue {
        let floats = |values: Vec<Option<f32>>| values.into_iter().map(|v| v.unwrap_or(f32::NAN)).collect();
        match self {
            Payload::Float { values } => InputValue::Float(floats(values)),
            Payload::Uint { value } => InputValue::Uint(value),
            Payload::Array { values } => InputValue::Array(floats(values)),
        }
    }
}

/// The event names each size, and `GlCanvas` works sizes out from scales, so the scale is the width's
/// share of the panel. Refused if that doesn't give back exactly the sizes the event named.
fn scale_of(width: u32, height: u32) -> Result<f32> {
    let scale = width as f32 / PANEL.0;
    ensure!(render_size(scale) == (width, height), "{width}x{height} isn't a size render_size gives");
    Ok(scale)
}

fn files_of(program: Program) -> Result<CanvasFiles> {
    let targets = program
        .targets
        .into_iter()
        .map(|t| Ok(RenderTarget { scale: scale_of(t.width, t.height).with_context(|| format!("target {}", t.name))?, name: t.name, format: t.format, feedback: t.feedback }))
        .collect::<Result<Vec<_>>>()?;
    let canvas = Canvas {
        scale: scale_of(program.width, program.height).context("the canvas")?,
        frame_rate: 60,
        inputs: Vec::new(),
        targets,
        passes: program.passes.iter().map(|p| Pass { writes: p.writes.clone() }).collect(),
    };
    Ok(CanvasFiles { canvas, fragment: program.fragment, passes: program.passes.into_iter().map(|p| p.fragment).collect(), script: None, messages: None })
}

fn js(error: anyhow::Error) -> JsError {
    JsError::new(&format!("{error:#}"))
}

/// Which layer's key shows on each of the panel's keys, as JSON: `stack` is a theme's, and `library` has
/// each layer's slot names by its id.
#[wasm_bindgen(js_name = placedKeys)]
pub fn placed_keys(stack: &str, library: &str) -> Result<String, JsError> {
    let keymap = Keymap::default_for(Variant::Ansi);
    let stack: Vec<StackEntry> = serde_json::from_str(stack)?;
    let placed = glassdeck_key_layers::preview::placed(&stack, &serde_json::from_str(library)?, &keymap);
    Ok(serde_json::to_string(&placed)?)
}

#[wasm_bindgen]
pub struct CanvasPreview {
    gl: glow::Context,
    canvas: Option<GlCanvas>,
    size: (u32, u32),
    values: Values,
}

#[wasm_bindgen]
impl CanvasPreview {
    #[wasm_bindgen(constructor)]
    pub fn new(element: HtmlCanvasElement) -> Result<CanvasPreview, JsError> {
        let options = js_sys::Object::new();
        for (key, value) in [("antialias", false), ("premultipliedAlpha", false), ("preserveDrawingBuffer", true)] {
            js_sys::Reflect::set(&options, &key.into(), &value.into()).map_err(|_| JsError::new("setting the context's options"))?;
        }
        let context = element
            .get_context_with_context_options("webgl2", &options)
            .map_err(|_| JsError::new("asking for WebGL2"))?
            .ok_or_else(|| JsError::new("this webview has no WebGL2"))?
            .dyn_into::<WebGl2RenderingContext>()
            .map_err(|_| JsError::new("the webgl2 context isn't WebGL2"))?;
        // rgba16f targets can only be drawn into with this
        context.get_extension("EXT_color_buffer_float").map_err(|_| JsError::new("asking for EXT_color_buffer_float"))?;
        Ok(Self { gl: glow::Context::from_webgl2_context(context), canvas: None, size: (0, 0), values: Values::new() })
    }

    /// A new canvas for a new run, from the `program` event as JSON; inputs start unset until a frame writes them.
    #[wasm_bindgen(js_name = useProgram)]
    pub fn use_program(&mut self, program: &str) -> Result<(), JsError> {
        let program: Program = serde_json::from_str(program).map_err(|e| JsError::new(&format!("reading the program: {e}")))?;
        let size = (program.width, program.height);
        let files = files_of(program).map_err(js)?;
        if let Some(old) = self.canvas.take() {
            old.delete(&self.gl);
        }
        self.canvas = Some(GlCanvas::new(&self.gl, &files).map_err(js)?);
        self.size = size;
        self.values.clear();
        Ok(())
    }

    /// Draws one frame: the latest clock, and every input written since the last draw, as JSON.
    pub fn draw(&mut self, time: f32, delta: f32, index: u32, inputs: &str) -> Result<(), JsError> {
        let canvas = self.canvas.as_mut().ok_or_else(|| JsError::new("no program yet"))?;
        let updates: Vec<Update> = serde_json::from_str(inputs).map_err(|e| JsError::new(&format!("reading the inputs: {e}")))?;
        let changes: Values = updates.into_iter().map(|u| (u.name, u.value.into_value())).collect();
        self.values.extend(changes.clone());
        let step = Step { clock: Clock { seconds: time, delta, index }, changes };
        canvas.draw(&self.gl, None, self.size, &step, &self.values).map_err(js)
    }

    /// Blanks the screen until the next program draws, without dropping the current one.
    pub fn clear(&self) {
        // SAFETY: the context is this preview's own and current.
        unsafe {
            self.gl.bind_framebuffer(glow::FRAMEBUFFER, None);
            self.gl.clear_color(0.0, 0.0, 0.0, 0.0);
            self.gl.clear(glow::COLOR_BUFFER_BIT);
        }
    }

    pub fn dispose(&mut self) {
        if let Some(canvas) = self.canvas.take() {
            canvas.delete(&self.gl);
        }
    }
}
