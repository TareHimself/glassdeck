//! A canvas that runs on the host: its script runs on the keyboard, which sends each frame's clock and
//! changed inputs, and the host draws them. Inputs travel as Murrine's words, by their place in the canvas.

use anyhow::{Context, Result, ensure};
use glassdeck_draw::{Clock, InputValue, Step, Values};
use glassdeck_package::{InputField, InputKind};
use glassdeck_proto::{CanvasFrame, InputWords};

/// `step` for the host to draw: its clock, and its changes by each input's place in `fields`.
pub fn frame_of(fields: &[InputField], step: &Step) -> CanvasFrame {
    let inputs = fields
        .iter()
        .enumerate()
        .filter_map(|(at, field)| step.changes.get(&field.name).map(|value| InputWords { input: at as u16, words: words(value) }))
        .collect();
    let Clock { seconds, delta, index } = step.clock;
    CanvasFrame { seconds, delta, index, inputs }
}

fn words(value: &InputValue) -> Vec<u32> {
    match value {
        InputValue::Float(values) | InputValue::Array(values) => values.iter().map(|value| value.to_bits()).collect(),
        InputValue::Uint(value) => vec![*value],
    }
}

/// A frame from the keyboard as a step to draw, each input checked against `fields`.
pub fn step_of(fields: &[InputField], frame: &CanvasFrame) -> Result<Step> {
    let mut changes = Values::new();
    for InputWords { input, words } in &frame.inputs {
        let field = fields.get(usize::from(*input)).with_context(|| format!("the keyboard sent input {input} of a canvas with {}", fields.len()))?;
        ensure!(words.len() == field.kind.words() as usize, "the keyboard sent {} words for {}, which takes {}", words.len(), field.name, field.kind.words());
        let floats = || words.iter().map(|word| f32::from_bits(*word)).collect();
        let value = match field.kind {
            InputKind::Float { .. } => InputValue::Float(floats()),
            InputKind::Uint => InputValue::Uint(words[0]),
            InputKind::FloatArray { .. } => InputValue::Array(floats()),
        };
        changes.insert(field.name.clone(), value);
    }
    Ok(Step { clock: Clock { seconds: frame.seconds, delta: frame.delta, index: frame.index }, changes })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fields() -> Vec<InputField> {
        vec![
            InputField { name: "tint".into(), kind: InputKind::Float { components: 3 } },
            InputField { name: "count".into(), kind: InputKind::Uint },
            InputField { name: "levels".into(), kind: InputKind::FloatArray { len: 4 } },
        ]
    }

    #[test]
    fn a_step_reaches_the_host_as_it_left() {
        let changes = Values::from([
            ("tint".to_owned(), InputValue::Float(vec![0.25, -1.5, 3.0])),
            ("levels".to_owned(), InputValue::Array(vec![0.0, 0.5, 1.0, f32::MAX])),
        ]);
        let step = Step { clock: Clock { seconds: 12.5, delta: 0.016, index: 750 }, changes };
        let frame = frame_of(&fields(), &step);
        assert_eq!(frame.inputs.iter().map(|input| input.input).collect::<Vec<_>>(), [0, 2], "by their place in the canvas");
        assert_eq!(step_of(&fields(), &frame).unwrap(), step);
        let count = Step { clock: step.clock, changes: Values::from([("count".to_owned(), InputValue::Uint(7))]) };
        assert_eq!(step_of(&fields(), &frame_of(&fields(), &count)).unwrap(), count);
    }

    #[test]
    fn inputs_the_canvas_doesnt_have_are_refused() {
        let frame = |input, words: Vec<u32>| CanvasFrame { seconds: 0.0, delta: 0.0, index: 0, inputs: vec![InputWords { input, words }] };
        assert!(step_of(&fields(), &frame(3, vec![1])).unwrap_err().to_string().contains("input 3 of a canvas with 3"));
        assert!(step_of(&fields(), &frame(0, vec![1, 2])).unwrap_err().to_string().contains("2 words for tint, which takes 3"));
        assert!(step_of(&fields(), &frame(1, vec![])).is_err());
    }
}
