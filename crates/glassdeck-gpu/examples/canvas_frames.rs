//! Draws a canvas with GL on the PC, and writes what another driver needs to draw the same frames:
//! `canvas_frames DECK OUT` writes `OUT.canvas.json`, every frame in order as `OUT.rgb`, each top row
//! first, and `OUT.replay.luau`, a script that writes the same inputs.
//! glassdeck-mali-test's `canvases` reads them.

#[cfg(windows)]
fn main() -> anyhow::Result<()> {
    windows::main()
}

#[cfg(not(windows))]
fn main() -> anyhow::Result<()> {
    anyhow::bail!("canvas_frames only runs on Windows")
}

#[cfg(windows)]
mod windows {
    use std::collections::{BTreeMap, BTreeSet};
    use std::fmt::Write;
    use std::path::Path;

    use anyhow::{Context, Result, bail, ensure};
    use glassdeck_gpu::offscreen::Offscreen;
    use glassdeck_gpu::program::{CanvasProgram, input_words, render_size};
    use glassdeck_gpu::script::InputValue;
    use glassdeck_package::{Canvas, CanvasFiles, Package};
    use serde_json::{Value, json};

    const START: f32 = 10.0;
    const FEEDBACK_FRAMES: u32 = 10;

    type Values = BTreeMap<String, InputValue>;

    struct Drawn {
        frames: Vec<Value>,
        /// Each frame's
        replayed: Vec<Values>,
        /// The last frame's
        values: Values,
        rgb: Vec<u8>,
    }

    pub fn main() -> Result<()> {
        let args: Vec<String> = std::env::args().skip(1).collect();
        let [deck, out] = args.as_slice() else { bail!("usage: canvas_frames DECK OUT") };
        let read = || CanvasFiles::read(&Package::open(Path::new(deck))?);
        let files = read()?;
        let canvas = files.canvas.clone();
        let mut drawn = draw(&canvas, files)?;
        // Nothing sends the script anything, and inputs that stay 0 would hide mistakes in reading them.
        let unset: Vec<String> = drawn.values.iter().filter(|(_, value)| is_zero(value)).map(|(name, _)| name.clone()).collect();
        if !unset.is_empty() {
            let script = test_script(&drawn.values)?;
            drawn = draw(&canvas, CanvasFiles { script: Some(script), messages: None, ..read()? })?;
            ensure!(!drawn.values.values().any(is_zero), "the test script left an input at 0");
        }

        let script = replay(&drawn.replayed)?;
        let replayed = draw(&canvas, CanvasFiles { script: Some(script.clone()), messages: None, ..read()? })?;
        ensure!(replayed.frames == drawn.frames, "the replay script's inputs aren't the same");
        ensure!(replayed.rgb == drawn.rgb, "the replay script's picture isn't the same");
        std::fs::write(format!("{out}.replay.luau"), script)?;

        let targets: Vec<_> = canvas
            .targets
            .iter()
            .map(|target| json!({ "size": render_size(target.scale), "format": target.format, "feedback": target.feedback }))
            .collect();
        let passes = canvas
            .passes
            .iter()
            .map(|pass| canvas.targets.iter().position(|target| target.name == pass.writes).with_context(|| format!("no target {}", pass.writes)))
            .collect::<Result<Vec<_>>>()?;
        let description = json!({ "screen": render_size(canvas.scale), "targets": targets, "passes": passes, "frames": drawn.frames });
        std::fs::write(format!("{out}.canvas.json"), serde_json::to_vec(&description)?)?;
        std::fs::write(format!("{out}.rgb"), drawn.rgb)?;
        println!("{out}: {} frames; test values for [{}]", drawn.frames.len(), unset.join(", "));
        Ok(())
    }

    fn draw(canvas: &Canvas, files: CanvasFiles) -> Result<Drawn> {
        let screen = render_size(canvas.scale);
        let offscreen = Offscreen::new(screen)?;
        let mut program = CanvasProgram::new(&offscreen.gl, files, None)?;
        let feedback = canvas.targets.iter().any(|target| target.feedback);
        let count = if feedback { FEEDBACK_FRAMES } else { 1 };
        let (mut frames, mut replayed, mut rgb, mut last) = (Vec::new(), Vec::new(), Vec::new(), None);
        for index in 0..count {
            let time = START + index as f32 / canvas.frame_rate as f32;
            let delta = last.map_or(0.0, |last| time - last);
            last = Some(time);
            let took = program.draw(&offscreen.gl, offscreen.framebuffer(), screen, time)?;
            ensure!(took.is_some(), "frame {index} wasn't drawn");
            let inputs = input_words(canvas, program.inputs())?;
            frames.push(json!({ "time": time.to_bits(), "delta": delta.to_bits(), "index": index, "inputs": inputs }));
            replayed.push(program.inputs().clone());
            rgb.extend(offscreen.read_rgb().iter().flat_map(|pixel| [(pixel >> 16) as u8, (pixel >> 8) as u8, *pixel as u8]));
        }
        Ok(Drawn { frames, replayed, values: program.inputs().clone(), rgb })
    }

    fn is_zero(value: &InputValue) -> bool {
        match value {
            InputValue::Float(values) | InputValue::Array(values) => values.iter().all(|value| *value == 0.0),
            InputValue::Uint(value) => *value == 0,
        }
    }

    /// Keeps `values`, but gives each part of every input that's all 0 its own value between 0 and 1, so
    /// reading the wrong one shows.
    fn test_script(values: &Values) -> Result<String> {
        let parts = |value: &InputValue| match value {
            InputValue::Float(values) | InputValue::Array(values) => values.len(),
            InputValue::Uint(_) => 0,
        };
        let count: usize = values.values().filter(|value| is_zero(value)).map(parts).sum();
        let mut tests = (1..=count).map(|n| n as f32 / (count + 1) as f32);
        let mut script = String::new();
        for (name, value) in values {
            let zero = is_zero(value);
            let mut floats = |values: &[f32]| -> Vec<f32> {
                let mut part = |given: &f32| if zero { tests.next().expect("one for each part") } else { *given };
                values.iter().map(&mut part).collect()
            };
            let value = match value {
                InputValue::Float(values) => InputValue::Float(floats(values)),
                InputValue::Array(values) => InputValue::Array(floats(values)),
                InputValue::Uint(value) => InputValue::Uint((*value).max(1)),
            };
            writeln!(script, "inputs.{name} = {}", luau(&value))?;
        }
        Ok(script)
    }

    /// A script that writes exactly `frames`' inputs.
    fn replay(frames: &[Values]) -> Result<String> {
        let mut script = String::from("local frames = {\n");
        for values in frames {
            let fields: Vec<String> = values.iter().map(|(name, value)| format!("{name} = {}", luau(value))).collect();
            writeln!(script, "    {{ {} }},", fields.join(", "))?;
        }
        script.push_str("}\nscript.on_frame(function(frame)\n    local now = frames[frame.index + 1]\n");
        for name in frames.iter().flat_map(Values::keys).collect::<BTreeSet<_>>() {
            writeln!(script, "    inputs.{name} = now.{name}")?;
        }
        script.push_str("end)\n");
        Ok(script)
    }

    /// Every digit of each float, so Luau reads back the same bits.
    fn luau(value: &InputValue) -> String {
        let list = |values: &[f32]| values.iter().map(|value| f64::from(*value).to_string()).collect::<Vec<_>>().join(", ");
        match value {
            InputValue::Float(values) if values.len() == 1 => list(values),
            InputValue::Float(values) => format!("vector.create({})", list(values)),
            InputValue::Array(values) => format!("{{ {} }}", list(values)),
            InputValue::Uint(value) => value.to_string(),
        }
    }
}
