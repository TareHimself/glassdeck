//! What a canvas or key effect draws, whichever GPU draws it: each frame's clock and inputs, the panel
//! and render sizes, and inputs as Murrine's words. `gl` draws them with GL through glow; glassdeck-gpu's
//! Murrine backend reads the same values.

use std::collections::BTreeMap;

use anyhow::{Context, Result, ensure};
use glassdeck_package::{Canvas, InputField};

pub mod gl;

/// A value the script wrote to one input, ready to upload.
#[derive(Clone, Debug, PartialEq)]
pub enum InputValue {
    Float(Vec<f32>),
    Uint(u32),
    Array(Vec<f32>),
}

pub type Values = BTreeMap<String, InputValue>;

/// What every stage of one frame is told about time.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Clock {
    pub seconds: f32,
    pub delta: f32,
    pub index: u32,
}

/// A frame to draw, with the inputs its script changed.
#[derive(Clone, Debug, PartialEq)]
pub struct Step {
    pub clock: Clock,
    pub changes: Values,
}

pub const PANEL: (f32, f32) = (1920.0, 1080.0);

/// The render target's size for a canvas's scale: even sides, which every scaler handles.
pub fn render_size(scale: f32) -> (u32, u32) {
    let side = |panel: f32| (((panel * scale) / 2.0).round() as u32 * 2).max(2);
    (side(PANEL.0), side(PANEL.1))
}

/// The most words of inputs Murrine takes.
const MAX_INPUT_WORDS: u32 = 16 * 1024;

/// How many words `input_words` gives for a canvas. An error means Murrine can't draw it.
/// Must come before anything touches the GPU, as a failed draw counts as a driver failure.
pub fn input_word_count(canvas: &Canvas, scripted: bool) -> Result<u32> {
    ensure!(scripted || canvas.inputs.is_empty(), "it has inputs, but no keyboard.luau to write them");
    canvas
        .inputs
        .iter()
        .try_fold(0u32, |words, field| words.checked_add(field.kind.words()))
        .filter(|&words| words <= MAX_INPUT_WORDS)
        .with_context(|| format!("its inputs take more than {MAX_INPUT_WORDS} words"))
}

/// `values` as Murrine takes them: 32-bit words in the canvas's order, with no gaps.
pub fn input_words(canvas: &Canvas, values: &Values) -> Result<Vec<u32>> {
    words_of(&canvas.inputs, values)
}

/// `values` as Murrine takes them: 32-bit words in `fields`' order, with no gaps.
pub fn words_of(fields: &[InputField], values: &Values) -> Result<Vec<u32>> {
    let mut words = Vec::new();
    for field in fields {
        let start = words.len();
        match values.get(&field.name).with_context(|| format!("no value for {}", field.name))? {
            InputValue::Float(values) | InputValue::Array(values) => words.extend(values.iter().map(|value| value.to_bits())),
            InputValue::Uint(value) => words.push(*value),
        }
        let count = words.len() - start;
        ensure!(count == field.kind.words() as usize, "{} is {count} words, not {}", field.name, field.kind.words());
    }
    Ok(words)
}
