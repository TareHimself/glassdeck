//! A canvas's script, clock and inputs, whichever driver draws it.

use std::collections::BTreeMap;
use std::time::Instant;

use anyhow::{Result, anyhow, bail};
use glassdeck_draw::{Clock, Step, Values};
use glassdeck_layout::Variant;
use glassdeck_luau::Print;
use glassdeck_package::{Canvas, CanvasFiles, EffectShaderFiles};

use crate::script::CanvasScript;

pub struct CanvasState {
    pub canvas: Canvas,
    /// Some shader reads the clock, or a target keeps a history, so every frame looks different.
    animated: bool,
    script: Option<CanvasScript>,
    /// Every input's latest value, as the script last wrote it
    values: Values,
    last: Option<f32>,
    index: u32,
    /// There's been a frame to draw.
    begun: bool,
}

/// What a script needs from whoever runs it.
pub struct ScriptSetup {
    /// Places `script.keys`
    pub layout: Variant,
    /// Where `print` goes, instead of the process's own output
    pub print: Option<Print>,
}

/// Which inputs a frame carries.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Changes {
    Only,
    Everything,
}

/// A canvas's script is broken, rather than the GPU, the display or a call that took too long.
#[derive(Debug)]
pub struct ScriptCrashed(pub String);

impl std::fmt::Display for ScriptCrashed {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for ScriptCrashed {}

/// Marks an error from a canvas's script.
fn in_script(error: anyhow::Error) -> anyhow::Error {
    if glassdeck_luau::is_crash(&error) { ScriptCrashed(format!("{error:#}")).into() } else { error }
}

impl CanvasState {
    /// `print`: where `keyboard.luau`'s `print` goes, instead of the process's own output. `layout`
    /// places `script.keys`.
    pub fn new(files: &CanvasFiles, print: Option<Print>, layout: Variant) -> Result<Self> {
        let feedback = files.canvas.targets.iter().any(|target| target.feedback);
        let animated = feedback || files.passes.iter().chain([&files.fragment]).any(|essl| may_read_clock(essl));
        Self::with(files.canvas.clone(), animated, files.script.as_deref(), files.messages.as_deref(), print, layout)
    }

    /// A shader effect's script and inputs, which it writes as a canvas's script does. It draws a
    /// frame whenever a press is live, so it always counts as animated.
    pub fn for_effect(files: &EffectShaderFiles, print: Option<Print>, layout: Variant) -> Result<Self> {
        let canvas = Canvas { scale: crate::key_effects::EFFECT_SCALE, frame_rate: 60, inputs: files.inputs.clone(), targets: Vec::new(), passes: Vec::new() };
        Self::with(canvas, true, files.script.as_deref(), files.messages.as_deref(), print, layout)
    }

    fn with(canvas: Canvas, animated: bool, script: Option<&str>, messages: Option<&str>, print: Option<Print>, layout: Variant) -> Result<Self> {
        let script = match script {
            Some(source) => Some(CanvasScript::load(source, messages, &canvas.inputs, print, layout).map_err(in_script)?),
            None => None,
        };
        Ok(Self { canvas, animated, script, values: BTreeMap::new(), last: None, index: 0, begun: false })
    }

    /// Runs the script for the frame at `seconds`. `None` if it would look the same as the last one, so
    /// it needn't be drawn.
    pub fn step(&mut self, seconds: f32) -> Result<Option<Step>> {
        self.advance(seconds, Changes::Only)
    }

    /// Runs the script for the frame at `seconds`, as `step` does, but always gives a frame, with every
    /// input's latest value in it as if each had changed: for a host that's drawing from nothing.
    pub fn step_with_everything(&mut self, seconds: f32) -> Result<Step> {
        Ok(self.advance(seconds, Changes::Everything)?.expect("a frame with everything in it is never skipped"))
    }

    fn advance(&mut self, seconds: f32, give: Changes) -> Result<Option<Step>> {
        let delta = self.last.map_or(0.0, |last| seconds - last);
        self.last = Some(seconds);
        let changes = match &self.script {
            Some(script) => {
                script.frame(seconds, delta, self.index, Instant::now()).map_err(in_script)?;
                let unwritten = if self.begun { Vec::new() } else { script.unwritten() };
                if !unwritten.is_empty() {
                    return Err(in_script(anyhow!("keyboard.luau never wrote these inputs: {}", unwritten.join(", "))));
                }
                script.take_changes()
            }
            None => BTreeMap::new(),
        };
        if self.begun && changes.is_empty() && !self.animated && give == Changes::Only {
            return Ok(None);
        }
        let clock = Clock { seconds, delta, index: self.index };
        self.values.extend(changes.clone());
        let changes = match give {
            Changes::Only => changes,
            Changes::Everything => self.values.clone(),
        };
        self.index = self.index.wrapping_add(1);
        self.begun = true;
        Ok(Some(Step { clock, changes }))
    }

    /// Every input's latest value, as the script last wrote it.
    pub fn inputs(&self) -> &Values {
        &self.values
    }

    /// The options from the host side; a canvas without a script has nothing to give them to.
    pub fn deliver_options(&self, payload: &[u8]) -> Result<()> {
        match &self.script {
            Some(script) => script.deliver_options(payload).map_err(in_script),
            None => Ok(()),
        }
    }

    /// Key `key`, from 0 in the layout's order, went down or came up; a canvas without a script doesn't hear it.
    pub fn deliver_key(&self, key: u16, down: bool) -> Result<()> {
        match &self.script {
            Some(script) => script.deliver_key(key, down).map_err(in_script),
            None => Ok(()),
        }
    }

    /// Runs the script's timers that are due, between frames.
    pub fn run_due_timers(&self, now: Instant) -> Result<()> {
        match &self.script {
            Some(script) => script.run_due_timers(now).map_err(in_script),
            None => Ok(()),
        }
    }

    pub fn next_timer(&self) -> Option<Instant> {
        self.script.as_ref().and_then(CanvasScript::next_timer)
    }

    /// Whether it changes only when its script hears something: a timer, a key, a message or options.
    fn still(&self) -> bool {
        !self.animated && self.script.as_ref().is_none_or(|script| !script.hears_frames())
    }

    /// When it should next draw, with its frame rate allowing one at `due`. `stirred`: its script has
    /// heard something since it last drew. None: nothing but the receiver can change it.
    pub fn next_draw(&self, due: Instant, stirred: bool) -> Option<Instant> {
        if stirred || !self.still() { Some(due) } else { self.next_timer().map(|timer| timer.max(due)) }
    }

    /// A message from the host half; a canvas without a script has no `bridge.luau` to send it one.
    pub fn deliver_message(&self, message: u16, payload: &[u8]) -> Result<()> {
        match &self.script {
            Some(script) => script.deliver_message(message, payload).map_err(in_script),
            None => bail!("message {message} for a canvas with no keyboard.luau"),
        }
    }
}

/// Whether `essl` could read the clock. It's only sure that it doesn't when each use of `frame` is its
/// declaration or a field that isn't the clock's, so anything unfamiliar counts as reading it.
fn may_read_clock(essl: &str) -> bool {
    const FRAME: &str = "frame_0";
    /// What's before it where it's declared, as a uniform or in the struct of them all
    const DECLARATION: &str = "Frame_std140_0 ";
    const NOT_THE_CLOCK: [&str; 2] = [".resolution_0", ".panel_0"];
    let in_a_name = |c: char| c.is_ascii_alphanumeric() || c == '_';
    essl.match_indices(FRAME).any(|(at, _)| {
        let (before, after) = (&essl[..at], &essl[at + FRAME.len()..]);
        if before.ends_with(in_a_name) || after.starts_with(in_a_name) {
            return false;
        }
        let declared = before.ends_with(DECLARATION) && after.starts_with(';');
        let another_field = NOT_THE_CLOCK.iter().any(|field| after.strip_prefix(field).is_some_and(|rest| !rest.starts_with(in_a_name)));
        !declared && !another_field
    })
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use glassdeck_draw::InputValue;
    use glassdeck_package::{InputField, InputKind};

    use super::*;

    const DECLARED: &str = "struct Frame_std140_0\n{\n    float time_0;\n};\nstruct GlobalParams_std140_0\n{\n    Frame_std140_0 frame_0;\n};\nuniform Frame_std140_0 frame_0;\n";

    fn files(fragment: &str, script: Option<&str>) -> CanvasFiles {
        let inputs = script.map(|_| InputField { name: "level".into(), kind: InputKind::Float { components: 1 } }).into_iter().collect();
        CanvasFiles {
            canvas: Canvas { scale: 0.5, frame_rate: 30, inputs, targets: vec![], passes: vec![] },
            fragment: format!("{DECLARED}{fragment}"),
            passes: vec![],
            script: script.map(str::to_owned),
            messages: None,
        }
    }

    #[test]
    fn only_known_other_fields_are_sure_not_to_be_the_clock() {
        for still in ["", "x = frame_0.resolution_0.x;", "y = p / frame_0.panel_0;", "float frame_01 = my_frame_0;"] {
            assert!(!may_read_clock(&format!("{DECLARED}{still}")), "{still}");
        }
        for moving in ["t = frame_0.time_0;", "t = frame_0.index_0;", "Frame_std140_0 f = frame_0;", "f(frame_0)", "frame_0 .time_0", "frame_0.resolution_01"] {
            assert!(may_read_clock(&format!("{DECLARED}{moving}")), "{moving}");
        }
        assert!(may_read_clock("uniform Frame_1 frame_0;"));
    }

    #[test]
    fn the_built_in_gradient_doesnt_read_the_clock() {
        assert!(!may_read_clock(&crate::built_in().unwrap().fragment));
    }

    #[test]
    fn a_still_canvas_is_only_drawn_once() {
        let mut state = CanvasState::new(&files("", None), None, Variant::Ansi).unwrap();
        let first = state.step(5.0).unwrap().unwrap();
        assert_eq!(first, Step { clock: Clock { seconds: 5.0, delta: 0.0, index: 0 }, changes: BTreeMap::new() });
        assert_eq!(state.step(6.0).unwrap(), None);
    }

    #[test]
    fn a_still_canvas_waits_for_its_script_to_hear_something() {
        let due = Instant::now();
        let state = CanvasState::new(&files("", None), None, Variant::Ansi).unwrap();
        assert_eq!((state.next_draw(due, false), state.next_draw(due, true)), (None, Some(due)));

        let state = CanvasState::new(&files("", Some("inputs.level = 0\nscript.every(60, function() inputs.level = 1 end)")), None, Variant::Ansi).unwrap();
        let timer = state.next_timer().unwrap();
        assert!(timer > due);
        assert_eq!(state.next_draw(due, false), Some(timer));
        assert_eq!(state.next_draw(timer + Duration::from_secs(1), false), Some(timer + Duration::from_secs(1)), "the frame rate still holds it back");
    }

    #[test]
    fn a_canvas_that_moves_draws_at_its_frame_rate() {
        let due = Instant::now();
        let clock = CanvasState::new(&files("frame_0.time_0", None), None, Variant::Ansi).unwrap();
        let frames = CanvasState::new(&files("", Some("inputs.level = 0\nscript.on_frame(function() end)")), None, Variant::Ansi).unwrap();
        let later = CanvasState::new(&files("", Some("inputs.level = 0\nscript.every(60, function() script.on_frame(function() end) end)")), None, Variant::Ansi).unwrap();
        assert_eq!((clock.next_draw(due, false), frames.next_draw(due, false)), (Some(due), Some(due)));
        assert_ne!(later.next_draw(due, false), Some(due));
        later.run_due_timers(later.next_timer().unwrap()).unwrap();
        assert_eq!(later.next_draw(due, false), Some(due), "on_frame set from a timer counts from then on");
    }

    #[test]
    fn a_canvas_that_reads_the_clock_is_always_drawn() {
        let mut state = CanvasState::new(&files("frame_0.time_0", None), None, Variant::Ansi).unwrap();
        state.step(5.0).unwrap().unwrap();
        assert_eq!(state.step(5.5).unwrap().unwrap().clock, Clock { seconds: 5.5, delta: 0.5, index: 1 });
    }

    #[test]
    fn inputs_are_kept_after_the_frame_that_changed_them() {
        let script = "inputs.level = 0.5\nscript.on_frame(function(frame) if frame.index == 1 then inputs.level = 0.75 end end)";
        let mut state = CanvasState::new(&files("", Some(script)), None, Variant::Ansi).unwrap();
        let level = |value| Values::from([("level".to_owned(), InputValue::Float(vec![value]))]);
        assert_eq!(state.step(0.0).unwrap().unwrap().changes, level(0.5));
        assert_eq!(state.step(1.0).unwrap().unwrap().changes, level(0.75));
        assert_eq!(state.step(2.0).unwrap(), None);
        assert_eq!(state.inputs(), &level(0.75));
    }

    #[test]
    fn a_frame_with_everything_carries_inputs_that_didnt_change() {
        let script = "inputs.level = 0.5\nscript.on_frame(function() end)";
        let mut state = CanvasState::new(&files("", Some(script)), None, Variant::Ansi).unwrap();
        state.step(0.0).unwrap().unwrap();
        assert_eq!(state.step(1.0).unwrap(), None);
        let everything = state.step_with_everything(2.0).unwrap();
        assert_eq!(everything.clock, Clock { seconds: 2.0, delta: 1.0, index: 1 });
        assert_eq!(everything.changes, Values::from([("level".to_owned(), InputValue::Float(vec![0.5]))]));
        assert_eq!(state.step(3.0).unwrap(), None);
    }

    #[test]
    fn inputs_our_driver_cant_take_are_refused_before_drawing() {
        use glassdeck_draw::input_word_count;
        use glassdeck_package::{InputField, InputKind};
        let mut canvas = files("", None).canvas;
        let mut with = |lens: &[u32], scripted| {
            canvas.inputs = lens.iter().map(|&len| InputField { name: format!("a{len}"), kind: InputKind::FloatArray { len } }).collect();
            input_word_count(&canvas, scripted).ok()
        };
        assert_eq!(with(&[], false), Some(0));
        assert_eq!(with(&[2048], false), None, "no script writes them");
        assert_eq!(with(&[2048, 3], true), Some(2051));
        assert_eq!(with(&[16 * 1024], true), Some(16 * 1024));
        assert_eq!(with(&[16 * 1024, 1], true), None);
        assert_eq!(with(&[u32::MAX, 1], true), None);
    }

    #[test]
    fn every_input_must_be_written_by_the_first_frame() {
        let mut state = CanvasState::new(&files("", Some("script.on_frame(function() end)")), None, Variant::Ansi).unwrap();
        assert!(state.step(0.0).unwrap_err().to_string().contains("never wrote these inputs: level"));
    }
}
