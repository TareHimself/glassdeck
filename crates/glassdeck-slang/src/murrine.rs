//! A canvas as SPIR-V for Murrine, which `native/glassdeck-shaderc` turns into GPU code.
//! Each function gets a glue module with its entry points and a push constant block, the root. Nothing
//! depends on how Slang lays out memory: the root is a pointer then single words, and the inputs are
//! words in order with no gaps, as `InputKind::words` counts them.

use std::fmt::Write;

use anyhow::{Context, Result, ensure};
use glassdeck_package::InputKind;

use crate::canvas::{CanvasShape, InputSlot, Inputs};
use crate::effect::EffectShape;
use crate::{Slang, Source, Target};

pub const VERTEX_ENTRY: &str = "gd_vertex";
pub const FRAGMENT_ENTRY: &str = "gd_murrine_fragment";
const SPIRV_PROFILE: &str = "spirv_1_5";

const FRAME_UNIFORM: &str = "public uniform Frame frame;";
/// Each glue fills it in from the root. The initializer stops Slang warning that it's never set.
const FRAME_STATIC: &str = "public static Frame frame = {};";

/// The words every root starts with: the inputs, the clock, the size, and whether to turn the picture.
const ROOT_FIELDS: &str = "    GdInputs* inputs;
    float time;
    float delta;
    uint index;
    float width;
    float height;
    float panelWidth;
    float panelHeight;
    // 1 to draw the picture a half turn round, as a panel mounted upside down needs
    uint turned;
";

/// An effect's root goes on with the press it draws.
const PRESS_WORDS: &str = "    uint keyIndex;
    float keyX;
    float keyY;
    float keyWidth;
    float keyHeight;
    float age;
    float released;
";

const FRAME_FROM_ROOT: &str = "    frame.time = gd_root.time;
    frame.delta = gd_root.delta;
    frame.index = gd_root.index;
    frame.resolution = float2(gd_root.width, gd_root.height);
    frame.panel = float2(gd_root.panelWidth, gd_root.panelHeight);
";

fn root(more: &str) -> String {
    format!("struct GdRoot {{\n{ROOT_FIELDS}{more}}};\n\n[[vk::push_constant]] ConstantBuffer<GdRoot> gd_root;\n")
}

const VERTEX: &str = "[shader(\"vertex\")]
float4 gd_vertex(uint id : SV_VertexID) : SV_Position {
    return float4(id == 1 ? 3.0 : -1.0, id == 2 ? 3.0 : -1.0, 0.0, 1.0);
}
";

/// One of a canvas's functions.
pub struct Function {
    pub name: String,
    pub vertex: Vec<u8>,
    pub fragment: Vec<u8>,
}

/// Compiles every function of the canvas `shader`, the passes first in drawing order.
pub fn compile(slang: &Slang, api: &str, shader: Source, scripted: bool) -> Result<Vec<Function>> {
    let api = api_module(api)?;
    let api = Source { name: "glassdeck", path: "glassdeck.slang", text: &api };
    let shape = CanvasShape::read(&slang.reflect(&[api, shader])?)?;
    if !scripted {
        shape.check_without_script()?;
    }
    shape
        .functions()
        .map(|name| {
            let glue = glue(&shape, name, shader.name, scripted);
            let modules = [api, shader, Source { name: "gd_glue", path: "glue.slang", text: &glue }];
            let spirv = |entry| slang.compile(&modules, entry, Target::Spirv, SPIRV_PROFILE).with_context(|| format!("compiling {name}"));
            Ok(Function { name: name.into(), vertex: spirv(VERTEX_ENTRY)?, fragment: spirv(FRAGMENT_ENTRY)? })
        })
        .collect()
}

/// A shader effect's one function as SPIR-V.
pub fn compile_effect(slang: &Slang, api: &str, shader: Source, scripted: bool) -> Result<Function> {
    let api = api_module(api)?;
    let api = Source { name: "glassdeck", path: "glassdeck.slang", text: &api };
    let shape = EffectShape::read(&slang.reflect(&[api, shader])?)?;
    if !scripted {
        shape.check_without_script()?;
    }
    let glue = effect_glue(&shape, shader.name, scripted);
    let modules = [api, shader, Source { name: "gd_glue", path: "glue.slang", text: &glue }];
    let name = &shape.function;
    let spirv = |entry| slang.compile(&modules, entry, Target::Spirv, SPIRV_PROFILE).with_context(|| format!("compiling {name}"));
    Ok(Function { name: name.clone(), vertex: spirv(VERTEX_ENTRY)?, fragment: spirv(FRAGMENT_ENTRY)? })
}

/// The API with `frame` as a variable: it can't be a uniform, as Murrine has no uniform buffers.
fn api_module(api: &str) -> Result<String> {
    ensure!(api.matches(FRAME_UNIFORM).count() == 1, "the API doesn't declare `{FRAME_UNIFORM}` once");
    Ok(api.replace(FRAME_UNIFORM, FRAME_STATIC))
}

/// The glue's start: the imports, the inputs' words, the root, and `gd_load`, with what passes its result.
fn start(inputs: Option<&Inputs>, module: &str, scripted: bool, root: &str) -> (String, &'static str) {
    let stored: String = match inputs {
        Some(inputs) => inputs.fields.iter().map(|slot| format!("    {};\n", stored(slot))).collect(),
        // Mesa can't read a pointer to nothing.
        None => "    uint unused;\n".into(),
    };
    let mut out = format!("import glassdeck;\nimport {module};\n\nstruct GdInputs {{\n{stored}}};\n\n{root}\n");
    let Some(inputs) = inputs else { return (out, "") };
    let load = if scripted { load(&inputs.fields) } else { String::new() };
    let initial = if scripted { "" } else { " = {}" };
    let _ = write!(out, "{0} gd_load() {{\n    {0} i{initial};\n{load}    return i;\n}}\n\n", inputs.name);
    (out, ", gd_load()")
}

fn glue(shape: &CanvasShape, function: &str, module: &str, scripted: bool) -> String {
    let (mut out, passed) = start(shape.inputs.as_ref(), module, scripted, &root(""));
    let _ = write!(
        out,
        "{VERTEX}
[shader(\"fragment\")]
float4 {FRAGMENT_ENTRY}(float4 at : SV_Position) : SV_Target {{
{FRAME_FROM_ROOT}    Pixel p;
    float2 place = gd_root.turned == 0 ? at.xy : frame.resolution - at.xy;
    p.uv = place / frame.resolution;
    p.position = p.uv * frame.panel;
    return float4({function}(p{passed}));
}}
"
    );
    out
}

/// `local` is in panel pixels from the key's centre, whatever the layer's scale or turn.
fn effect_glue(shape: &EffectShape, module: &str, scripted: bool) -> String {
    let (mut out, passed) = start(shape.inputs.as_ref(), module, scripted, &root(PRESS_WORDS));
    let _ = write!(
        out,
        "{VERTEX}
[shader(\"fragment\")]
float4 {FRAGMENT_ENTRY}(float4 at : SV_Position) : SV_Target {{
{FRAME_FROM_ROOT}    float2 place = gd_root.turned == 0 ? at.xy : frame.resolution - at.xy;
    Press press;
    press.key.index = gd_root.keyIndex;
    press.key.center = float2(gd_root.keyX, gd_root.keyY);
    press.key.size = float2(gd_root.keyWidth, gd_root.keyHeight);
    press.age = gd_root.age;
    press.released = gd_root.released;
    float2 position = place / frame.resolution * frame.panel;
    return float4({}(press, position - press.key.center{passed}));
}}
",
        shape.function
    );
    out
}

/// One field's words. Only single words and arrays of them, which every layout packs with no gaps.
fn stored(InputSlot { field, .. }: &InputSlot) -> String {
    let name = &field.name;
    match field.kind {
        InputKind::Float { components: 1 } => format!("float {name}"),
        InputKind::Float { components } => format!("float {name}[{components}]"),
        InputKind::Uint => format!("uint {name}"),
        InputKind::FloatArray { len } => format!("float {name}[{len}]"),
    }
}

/// Converts each field to its own type. `float` arrays aren't converted, so `glassdeck-shaderc` can
/// read them in place. It can't for `half` ones, which are copied onto the stack.
fn load(fields: &[InputSlot]) -> String {
    let mut out = String::new();
    for InputSlot { field, slang_type, .. } in fields {
        let name = &field.name;
        let from = format!("gd_root.inputs.{name}");
        let line = match field.kind {
            InputKind::Float { components: 1 } => format!("i.{name} = {slang_type}({from});"),
            InputKind::Float { components } => {
                let words: Vec<String> = (0..components).map(|word| format!("{from}[{word}]")).collect();
                format!("i.{name} = {slang_type}(float{components}({}));", words.join(", "))
            }
            InputKind::Uint => format!("i.{name} = {from};"),
            InputKind::FloatArray { len } => match slang_type.split('[').next().expect("split always yields one part") {
                "float" => format!("i.{name} = {from};"),
                element => format!("for (int k = 0; k < {len}; k++) i.{name}[k] = {element}({from}[k]);"),
            },
        };
        let _ = writeln!(out, "    {line}");
    }
    out
}

#[cfg(test)]
mod tests {
    use glassdeck_package::InputField;

    use super::*;
    use crate::canvas::Inputs;

    fn slot(name: &str, slang_type: &str, kind: InputKind) -> InputSlot {
        InputSlot { field: InputField { name: name.into(), kind }, slang_type: slang_type.into(), has_initializer: true }
    }

    fn shape(inputs: Option<Inputs>) -> CanvasShape {
        CanvasShape { function: "show".into(), scale: 0.5, frame_rate: 30, inputs, targets: vec![], passes: vec![] }
    }

    fn inputs() -> Option<Inputs> {
        let fields = vec![
            slot("level", "float", InputKind::Float { components: 1 }),
            slot("tint", "half3", InputKind::Float { components: 3 }),
            slot("bands", "half[8]", InputKind::FloatArray { len: 8 }),
            slot("count", "uint", InputKind::Uint),
            slot("levels", "float[24]", InputKind::FloatArray { len: 24 }),
        ];
        Some(Inputs { name: "Inputs".into(), fields })
    }

    #[test]
    fn inputs_are_words_in_order_converted_to_the_users_types() {
        let glue = glue(&shape(inputs()), "show", "canvas", true);
        for line in [
            "struct GdInputs {\n    float level;\n    float tint[3];\n    float bands[8];\n    uint count;\n    float levels[24];\n};\n",
            "    Inputs i;\n    i.level = float(gd_root.inputs.level);\n",
            "    i.tint = half3(float3(gd_root.inputs.tint[0], gd_root.inputs.tint[1], gd_root.inputs.tint[2]));\n",
            "    for (int k = 0; k < 8; k++) i.bands[k] = half(gd_root.inputs.bands[k]);\n",
            "    i.count = gd_root.inputs.count;\n    i.levels = gd_root.inputs.levels;\n    return i;\n",
            "return float4(show(p, gd_load()));",
        ] {
            assert!(glue.contains(line), "no {line:?} in {glue}");
        }
    }

    #[test]
    fn without_a_script_the_initializers_are_used() {
        let glue = glue(&shape(inputs()), "show", "canvas", false);
        assert!(glue.contains("    Inputs i = {};\n    return i;\n") && !glue.contains("gd_root.inputs"), "{glue}");
    }

    #[test]
    fn a_canvas_without_inputs_has_the_same_root() {
        let glue = glue(&shape(None), "show", "canvas", true);
        assert!(glue.contains("struct GdInputs {\n    uint unused;\n};\n"), "{glue}");
        assert!(glue.contains(&root("")) && glue.contains("return float4(show(p));") && !glue.contains("gd_load"), "{glue}");
    }

    #[test]
    fn only_the_apis_frame_changes() {
        let api = include_str!("../slang/glassdeck.slang");
        let changed = api_module(api).unwrap();
        let lines: Vec<_> = api.lines().zip(changed.lines()).filter(|(before, after)| before != after).collect();
        assert_eq!(lines, [(FRAME_UNIFORM, FRAME_STATIC)]);
        assert!(api_module("").is_err());
    }
}
