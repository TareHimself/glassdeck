//! Reads a key effect's shape from Slang's reflection, and writes the GL glue around it. An effect is
//! one `[Effect]` function, drawn for every live press in that press's drawing area, given the press
//! and where the pixel is from its key's centre.

use std::fmt::Write;

use anyhow::{Result, bail, ensure};
use glassdeck_package::InputField;

use crate::canvas::{FRAGMENT_ENTRY, Inputs, check_without_script, gl_inputs, has, inputs_definitions, read_inputs, types, written_inputs};
use crate::{Declaration, Field};

/// The uniform a GL draw sets for each press: `gd_press.<field>`.
pub const PRESS_UNIFORM: &str = "gd_press";

/// A press as the keyboard sends it to the shader: single words, as Murrine's root needs them.
const PRESS_FIELDS: &str = "    uint keyIndex;
    float2 keyCenter;
    float2 keySize;
    float age;
    float released;
";

/// How reflection may name `float2`
const FLOAT2: [&str; 2] = ["float2", "vector<float,2>"];

/// What a canvas's marks are, which an effect's file can't have.
const CANVAS_MARKS: [&str; 3] = ["Canvas", "Pass", "Target"];

/// The one `[Effect]` function and the `[Inputs]` it reads.
#[derive(Clone, Debug, PartialEq)]
pub struct EffectShape {
    pub function: String,
    pub inputs: Option<Inputs>,
}

impl EffectShape {
    pub fn read(declarations: &[Declaration]) -> Result<Self> {
        let mut marked = Vec::new();
        for declaration in declarations {
            let (name, attributes) = match declaration {
                Declaration::Function { name, attributes, .. } | Declaration::Variable { name, attributes, .. } => (name, attributes),
                Declaration::Struct { .. } => continue,
            };
            if let Some(mark) = CANVAS_MARKS.iter().find(|mark| has(attributes, mark)) {
                bail!("{name} is marked [{mark}], which is for canvases; an effect has one [Effect] function");
            }
            if let Declaration::Function { name, returns, params, attributes } = declaration
                && has(attributes, "Effect")
            {
                if let Some(other) = attributes.iter().find(|a| a.name != "Effect") {
                    bail!("[{}] doesn't go on an [Effect] function ({name})", other.name);
                }
                marked.push((name, returns, params));
            }
        }
        let (name, returns, params) = match marked.as_slice() {
            [one] => *one,
            [] => bail!("no function is marked [Effect]"),
            many => bail!("several functions are marked [Effect]: {}", many.iter().map(|m| m.0.as_str()).collect::<Vec<_>>().join(", ")),
        };
        let inputs = read_inputs(declarations)?;
        check_entry(name, returns, params, inputs.as_ref())?;
        Ok(Self { function: name.clone(), inputs })
    }

    /// Without a script nothing writes the inputs, so every field needs an initializer.
    pub fn check_without_script(&self) -> Result<()> {
        check_without_script(self.inputs.as_ref())
    }

    /// The inputs the keyboard fills in. Without a script there are none: the shader uses its own defaults.
    pub fn written_inputs(&self, scripted: bool) -> Vec<InputField> {
        written_inputs(self.inputs.as_ref(), scripted)
    }

    /// `inputs.d.luau`: the script's `inputs`, typed from `[Inputs]`.
    pub fn inputs_definitions(&self) -> String {
        inputs_definitions(self.inputs.as_ref())
    }

    /// The GL glue around the effect, importing `module`. `local` is in panel pixels, from the key's centre.
    pub fn glue(&self, module: &str, scripted: bool) -> String {
        let (loader, passed) = gl_inputs(self.inputs.as_ref(), scripted);
        let mut out = format!("import glassdeck;\nimport {module};\n\n{loader}struct GdPress {{\n{PRESS_FIELDS}}};\n\nuniform GdPress {PRESS_UNIFORM};\n\n");
        let _ = write!(
            out,
            "[shader(\"fragment\")]
float4 {FRAGMENT_ENTRY}(float4 at : SV_Position) : SV_Target {{
    Press press = gd_press_of({PRESS_UNIFORM});
    float2 position = at.xy / frame.resolution * frame.panel;
    return float4({}(press, position - press.key.center{passed}));
}}
",
            self.function
        );
        out.push_str(PRESS_OF);
        out
    }
}

/// Builds the API's `Press` from the words the keyboard sets. Murrine's glue fills the same struct.
pub(crate) const PRESS_OF: &str = "
Press gd_press_of(GdPress from) {
    Press press;
    press.key.index = from.keyIndex;
    press.key.center = from.keyCenter;
    press.key.size = from.keySize;
    press.age = from.age;
    press.released = from.released;
    return press;
}
";

/// `(Press, float2)`, or `(Press, float2, Inputs)` when the shader has inputs; returns a colour.
fn check_entry(name: &str, returns: &str, params: &[Field], inputs: Option<&Inputs>) -> Result<()> {
    ensure!(matches!(returns, "half4" | "float4"), "[Effect] function {name} returns {returns}; it must return half4 or float4, premultiplied");
    let press = |p: &[Field]| matches!(p, [press, local, ..] if press.r#type == "Press" && FLOAT2.contains(&local.r#type.as_str()));
    match (params, inputs) {
        ([_, _], _) if press(params) => ensure!(inputs.is_none(), "the shader declares [Inputs] but {name} doesn't take them"),
        ([_, _, i], Some(inputs)) if press(params) && i.r#type == inputs.name => {}
        _ => bail!(
            "[Effect] function {name} must take (Press, float2) or (Press, float2, {}), not ({})",
            inputs.map_or("Inputs", |i| &i.name),
            types(params)
        ),
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Attribute;

    fn attribute(name: &str) -> Attribute {
        Attribute { name: name.into(), args: vec![] }
    }

    fn field(name: &str, r#type: &str) -> Field {
        Field { name: name.into(), r#type: r#type.into(), default: true }
    }

    fn effect(params: Vec<Field>, attributes: Vec<Attribute>) -> Declaration {
        Declaration::Function { name: "ring".into(), returns: "half4".into(), params, attributes }
    }

    fn press_and_local() -> Vec<Field> {
        vec![field("press", "Press"), field("local", "vector<float,2>")]
    }

    #[test]
    fn the_effect_function_and_its_inputs_are_read() {
        let inputs = Declaration::Struct { name: "Inputs".into(), fields: vec![field("colour", "half3")], attributes: vec![attribute("Inputs")] };
        let mut params = press_and_local();
        params.push(field("i", "Inputs"));
        let shape = EffectShape::read(&[inputs, effect(params, vec![attribute("Effect")])]).unwrap();
        assert_eq!(shape.function, "ring");
        assert_eq!(shape.written_inputs(true).len(), 1);
        assert!(shape.written_inputs(false).is_empty(), "without a script the initializers are used");
    }

    #[test]
    fn an_effect_file_has_one_effect_and_nothing_a_canvas_has() {
        let refused = |declarations: &[Declaration]| format!("{:#}", EffectShape::read(declarations).unwrap_err());
        assert!(refused(&[]).contains("no function is marked [Effect]"));
        assert!(refused(&[effect(press_and_local(), vec![attribute("Effect"), attribute("Canvas")])]).contains("which is for canvases"));
        assert!(refused(&[effect(press_and_local(), vec![attribute("Effect"), attribute("Scale")])]).contains("[Scale] doesn't go on an [Effect]"));
        assert!(refused(&[effect(vec![field("p", "Pixel")], vec![attribute("Effect")])]).contains("must take (Press, float2)"));
        let two = [effect(press_and_local(), vec![attribute("Effect")]), effect(press_and_local(), vec![attribute("Effect")])];
        assert!(refused(&two).contains("several functions are marked [Effect]"));
    }

    #[test]
    fn the_gl_glue_sets_the_press_and_passes_local_in_panel_pixels() {
        let shape = EffectShape::read(&[effect(press_and_local(), vec![attribute("Effect")])]).unwrap();
        let glue = shape.glue("effect", false);
        assert!(glue.contains("uniform GdPress gd_press;"), "{glue}");
        assert!(glue.contains("float2 position = at.xy / frame.resolution * frame.panel;"));
        assert!(glue.contains("return float4(ring(press, position - press.key.center));"));
    }
}
