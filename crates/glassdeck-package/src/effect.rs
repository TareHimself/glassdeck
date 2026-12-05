//! A shader effect: `effect.slang` in a `.deck`, and in a `.board` the code it's compiled to, as for a
//! canvas: GLSL ES for GL, one function for Murrine, and the inputs the keyboard fills in.

use anyhow::{Context, Result, bail, ensure};
use serde::{Deserialize, Serialize};

use crate::format::BoardFormat;
use crate::{Board, EffectDetails, EffectProgram, InputField, InputKind, Kind, KEYBOARD_SCRIPT, MurrineFunction, PackageWriter, SHADER, murrine};

/// A shader effect's shader, in a `.deck` and in its source folder
pub const EFFECT_SOURCE: &str = "effect.slang";
/// In a `.board`: the inputs the keyboard fills in
pub(crate) const EFFECT_INFO: &str = "effect.json";
/// The words in a Murrine canvas draw's root: the inputs' address, the clock, the sizes and the turn
pub const CANVAS_ROOT_WORDS: usize = 10;
/// The words in a Murrine effect draw's root: the canvas root's, the press's seven, and one more, as
/// the root holds a pointer and so takes a whole number of 8-byte steps
pub const EFFECT_ROOT_WORDS: usize = CANVAS_ROOT_WORDS + 8;

/// What decides a shader effect's compiled code, along with the compiler.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EffectSource {
    pub shader: String,
    /// It has a `keyboard.luau`, which writes its inputs.
    pub scripted: bool,
}

/// What GL draws a shader effect with: its fragment shader, and the inputs the keyboard fills in (none
/// without a script).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EffectArmCode {
    pub inputs: Vec<InputField>,
    pub fragment: String,
}

/// Everything a shader effect is compiled to for its `.board`.
#[derive(Clone, Debug, PartialEq)]
pub struct EffectCode {
    pub arm: EffectArmCode,
    pub murrine: MurrineFunction,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct EffectInfo {
    inputs: Vec<InputField>,
}

impl EffectCode {
    pub(crate) fn write(&self, writer: &mut PackageWriter<BoardFormat>) -> Result<()> {
        check_inputs(&self.arm.inputs)?;
        writer.add_bytes(SHADER, self.arm.fragment.as_bytes())?;
        writer.add_bytes(EFFECT_INFO, &serde_json::to_vec(&EffectInfo { inputs: self.arm.inputs.clone() })?)?;
        murrine::write_effect(&self.murrine, writer)
    }
}

fn check_inputs(inputs: &[InputField]) -> Result<()> {
    for (i, field) in inputs.iter().enumerate() {
        ensure!(!inputs[..i].iter().any(|f| f.name == field.name), "input {} is listed twice", field.name);
        if let InputKind::Float { components } = field.kind
            && !(1..=4).contains(&components)
        {
            bail!("input {} has {components} components", field.name);
        }
    }
    Ok(())
}

/// What the keyboard needs to run a shader effect, and the app to preview it.
#[derive(Clone)]
pub struct EffectShaderFiles {
    pub details: EffectDetails,
    pub inputs: Vec<InputField>,
    pub fragment: String,
    pub murrine: MurrineFunction,
    /// `keyboard.luau`, which writes the inputs
    pub script: Option<String>,
    /// `bridge.luau`, when the effect has one
    pub messages: Option<String>,
}

impl EffectShaderFiles {
    pub fn read(package: &Board) -> Result<Self> {
        let manifest = package.manifest();
        let details = match &manifest.kind {
            Kind::Effect(details @ EffectDetails { program: EffectProgram::Shader, .. }) => *details,
            _ => bail!("{} isn't a shader effect", manifest.id),
        };
        let info = package.text(EFFECT_INFO)?.with_context(|| format!("{} has no {EFFECT_INFO}", manifest.id))?;
        let EffectInfo { inputs } = serde_json::from_str(&info).with_context(|| format!("reading {EFFECT_INFO}"))?;
        check_inputs(&inputs)?;
        Ok(Self {
            details,
            inputs,
            fragment: package.text(SHADER)?.with_context(|| format!("{} has no {SHADER}", manifest.id))?,
            murrine: murrine::read_effect(package)?,
            script: package.text(KEYBOARD_SCRIPT)?,
            messages: package.bridge_script()?,
        })
    }
}
