//! A canvas: its source in a `.deck`, and what that compiles to in a `.board`, for the keyboard's
//! renderer to run it without Slang.

use std::fmt;

use serde::{Deserialize, Serialize};

use crate::{Board, Content, KEYBOARD_SCRIPT, Kind, MurrineCode, PackageWriter, SHADER, pass_shader};
use crate::error::{PackageProblem, Result, missing};
use crate::format::BoardFormat;

pub const MAX_PASSES: usize = 4;
pub const MAX_TARGETS: usize = 4;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Canvas {
    /// Render size as a fraction of the panel
    pub scale: f32,
    pub frame_rate: u32,
    pub inputs: Vec<InputField>,
    /// Offscreen textures the passes draw into, by name
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub targets: Vec<RenderTarget>,
    /// Drawn in order before the canvas itself; pass n's shader is `pass_shader(n)`
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub passes: Vec<Pass>,
}

/// An offscreen texture: one pass draws into it, and later passes and the canvas read it. With
/// `feedback` it has two, swapped each frame, so its own pass reads what it drew last frame.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RenderTarget {
    pub name: String,
    /// Size as a fraction of the panel
    pub scale: f32,
    pub format: TargetFormat,
    pub feedback: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TargetFormat {
    /// 8 bits a channel, 0 to 1
    Rgba8,
    /// 16-bit floats, for slow fades and values past 1
    Rgba16f,
}

/// A full-screen draw into a target, before the canvas.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Pass {
    /// The target it draws into
    pub writes: String,
}
/// One field of the shader's `[Inputs]`, as the uniform the keyboard sets.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct InputField {
    pub name: String,
    pub kind: InputKind,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum InputKind {
    /// `float` to `float4` (or `half`), stored as 32-bit floats
    Float {
        components: u8,
    },
    Uint,
    /// `float x[n]` (or `half`)
    FloatArray {
        len: u32,
    },
}

impl InputKind {
    /// How many 32-bit words it takes, for Murrine, which packs the inputs in order.
    pub fn words(self) -> u32 {
        match self {
            Self::Float { components } => components.into(),
            Self::Uint => 1,
            Self::FloatArray { len } => len,
        }
    }
}

impl Canvas {
    pub fn validate(&self) -> Result<(), CanvasProblem> {
        check_scale(self.scale)?;
        refuse_if(!(1..=60).contains(&self.frame_rate), || CanvasProblem::FrameRate { frame_rate: self.frame_rate })?;
        refuse_if(self.targets.len() > MAX_TARGETS, || CanvasProblem::TooManyTargets { targets: self.targets.len() })?;
        refuse_if(self.passes.len() > MAX_PASSES, || CanvasProblem::TooManyPasses { passes: self.passes.len() })?;
        for pass in &self.passes {
            refuse_if(!self.targets.iter().any(|t| t.name == pass.writes), || CanvasProblem::NoSuchTarget { name: pass.writes.clone() })?;
        }
        for (i, target) in self.targets.iter().enumerate() {
            refuse_if(self.targets[..i].iter().any(|t| t.name == target.name), || CanvasProblem::SameTargetTwice { name: target.name.clone() })?;
            check_scale(target.scale)?;
            let writers = self.passes.iter().filter(|p| p.writes == target.name).count();
            refuse_if(writers != 1, || CanvasProblem::Writers { target: target.name.clone(), writers })?;
        }
        check_inputs(&self.inputs)
    }
}

fn refuse_if(wrong: bool, problem: impl FnOnce() -> CanvasProblem) -> Result<(), CanvasProblem> {
    if wrong { Err(problem()) } else { Ok(()) }
}

fn check_scale(scale: f32) -> Result<(), CanvasProblem> {
    refuse_if(!(scale > 0.0 && scale <= 1.0), || CanvasProblem::Scale { scale })
}

pub(crate) fn check_inputs(inputs: &[InputField]) -> Result<(), CanvasProblem> {
    for (i, field) in inputs.iter().enumerate() {
        refuse_if(inputs[..i].iter().any(|f| f.name == field.name), || CanvasProblem::SameInputTwice { name: field.name.clone() })?;
        if let InputKind::Float { components } = field.kind {
            refuse_if(!(1..=4).contains(&components), || CanvasProblem::InputSize { name: field.name.clone(), components })?;
        }
    }
    Ok(())
}

/// What is wrong with what a compiled canvas or shader effect says about itself.
#[derive(Clone, Debug, PartialEq)]
pub enum CanvasProblem {
    Scale { scale: f32 },
    FrameRate { frame_rate: u32 },
    TooManyTargets { targets: usize },
    TooManyPasses { passes: usize },
    NoSuchTarget { name: String },
    SameTargetTwice { name: String },
    /// A target is written by exactly one pass
    Writers { target: String, writers: usize },
    SameInputTwice { name: String },
    InputSize { name: String, components: u8 },
}

impl fmt::Display for CanvasProblem {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Scale { scale } => write!(f, "the scale is {scale}, but it must be above 0 and at most 1"),
            Self::FrameRate { frame_rate } => write!(f, "the frame rate is {frame_rate}, but it must be 1 to 60"),
            Self::TooManyTargets { targets } => write!(f, "the canvas has {targets} targets, but at most {MAX_TARGETS} are allowed"),
            Self::TooManyPasses { passes } => write!(f, "the canvas has {passes} passes, but at most {MAX_PASSES} are allowed"),
            Self::NoSuchTarget { name } => write!(f, "a pass writes {name}, which isn't a target"),
            Self::SameTargetTwice { name } => write!(f, "there are two targets called {name}"),
            Self::Writers { target, writers } => write!(f, "{writers} passes write the target {target}, but it must be exactly one"),
            Self::SameInputTwice { name } => write!(f, "there are two inputs called {name}"),
            Self::InputSize { name, components } => write!(f, "the input {name} has {components} components, but it must have 1 to 4"),
        }
    }
}

impl std::error::Error for CanvasProblem {}

/// What decides a canvas's compiled code, along with the compiler.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CanvasSource {
    pub shader: String,
    /// It has a `keyboard.luau`, which writes its inputs.
    pub scripted: bool,
}

/// What ARM's driver draws a canvas with, and what any driver needs to know about it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ArmCode {
    pub canvas: Canvas,
    pub fragment: String,
    /// Each pass's fragment shader, in `canvas.passes` order
    pub passes: Vec<String>,
}

/// Everything a canvas is compiled to for its `.board`.
#[derive(Clone, Debug, PartialEq)]
pub struct CanvasCode {
    pub arm: ArmCode,
    /// None when Murrine can't compile it and only the host draws it
    pub murrine: Option<MurrineCode>,
}

impl CanvasCode {
    pub(crate) fn write(&self, writer: &mut PackageWriter<BoardFormat>) -> Result<()> {
        writer.add_bytes(SHADER, self.arm.fragment.as_bytes())?;
        for (n, pass) in self.arm.passes.iter().enumerate() {
            writer.add_bytes(&pass_shader(n), pass.as_bytes())?;
        }
        match &self.murrine {
            Some(murrine) => murrine.write(&self.arm.canvas, writer),
            None => Ok(()),
        }
    }
}

/// What the keyboard needs to run a canvas.
#[derive(Clone)]
pub struct CanvasFiles {
    pub canvas: Canvas,
    pub fragment: String,
    /// Each pass's fragment shader, in `canvas.passes` order
    pub passes: Vec<String>,
    pub script: Option<String>,
    /// `bridge.luau`, when the canvas has one
    pub messages: Option<String>,
}

impl CanvasFiles {
    pub fn read(package: &Board) -> Result<Self> {
        let manifest = package.manifest();
        let Kind::Background(Content::Canvas(canvas)) = &manifest.kind else {
            return Err(PackageProblem::WrongKind { id: manifest.id.clone(), needed: "canvas" }.into());
        };
        let fragment = package.text(SHADER)?.ok_or_else(|| missing(&manifest.id, SHADER))?;
        let passes = (0..canvas.passes.len())
            .map(|n| Ok(package.text(&pass_shader(n))?.ok_or_else(|| missing(&manifest.id, pass_shader(n)))?))
            .collect::<Result<_>>()?;
        Ok(Self {
            canvas: canvas.clone(),
            fragment,
            passes,
            script: package.text(KEYBOARD_SCRIPT)?,
            messages: package.bridge_script()?,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn canvas() -> Canvas {
        Canvas {
            scale: 0.5,
            frame_rate: 30,
            inputs: vec![
                InputField { name: "night".into(), kind: InputKind::Float { components: 3 } },
                InputField { name: "spectrum".into(), kind: InputKind::FloatArray { len: 64 } },
            ],
            targets: vec![RenderTarget { name: "trail".into(), scale: 0.5, format: TargetFormat::Rgba16f, feedback: true }],
            passes: vec![Pass { writes: "trail".into() }],
        }
    }

    #[test]
    fn canvas_details_survive_json() {
        let json = serde_json::to_string(&canvas()).unwrap();
        assert!(json.contains(r#""kind":{"type":"float","components":3}"#), "{json}");
        assert_eq!(serde_json::from_str::<Canvas>(&json).unwrap(), canvas());
        canvas().validate().unwrap();
    }

    #[test]
    fn bad_canvases_are_refused() {
        let mut twice = canvas();
        twice.inputs.push(twice.inputs[0].clone());
        assert!(twice.validate().is_err());
        assert!(Canvas { scale: 1.5, ..canvas() }.validate().is_err());
        assert!(Canvas { passes: Vec::new(), ..canvas() }.validate().is_err(), "a target nothing writes");
        assert!(Canvas { passes: vec![Pass { writes: "smoke".into() }], ..canvas() }.validate().is_err());
        let json = serde_json::to_string(&Canvas { targets: Vec::new(), passes: Vec::new(), ..canvas() }).unwrap();
        assert!(!json.contains("targets") && !json.contains("passes"), "a one-pass canvas's manifest is as before: {json}");
    }
}
