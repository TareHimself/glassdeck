//! `glassdeck pack` for a canvas folder: `deck.json`, `canvas.slang`, and its optional scripts, checked
//! and packed as they are into a background `.deck`.

use std::fs;
use std::path::Path;

use anyhow::{Context, Result, bail};
use glassdeck_luau::options::{OptionsScript, Panel};
use glassdeck_luau_check::{LuauChecker, LuauFile};
use glassdeck_package::{
    ArmCode, BRIDGE_SCRIPT, CANVAS_API, Canvas, CanvasScripts, CanvasSource, Content, Deck, DeckSource, HOST_SCRIPT, KEYBOARD_SCRIPT, Kind, OPTIONS_SCRIPT, Origin,
    PackageType, PackageWriter, Pass, SourceCanvas, canvas_sources,
};

use crate::canvas::{CanvasShape, FRAGMENT_ENTRY};
use crate::compile::Compilers;
use crate::types::{MessageTypes, Script, ScriptTypes, message_problems, resource_problems};
use crate::{Slang, Source, Target, essl, murrine};

pub use glassdeck_package::CANVAS_SOURCE;
const API_MODULE: &str = include_str!("../slang/glassdeck.slang");
const API_FILE: &str = "glassdeck.slang";
/// The Slang API for slangd, which only finds modules on disk, with the licence its `pcg3d` must come with
pub const API_FILES: [(&str, &str); 2] = [(API_FILE, API_MODULE), ("LICENSE.pcg3d", include_str!("../slang/LICENSE.pcg3d"))];
/// Slang's GLSL target closest to what `essl` rewrites from.
const GLSL_PROFILE: &str = "glsl_450";

pub fn is_canvas_folder(folder: &Path) -> bool {
    folder.join(CANVAS_SOURCE).is_file()
}

/// A canvas's sources as text; a blank script is `None`. `path` is what Slang's messages call the shader.
pub struct CanvasSources<'a> {
    pub shader: &'a str,
    pub path: &'a str,
    pub keyboard: Option<&'a str>,
    pub options: Option<&'a str>,
    pub host: Option<&'a str>,
    pub messages: Option<&'a str>,
}

impl CanvasSources<'_> {
    fn source(&self) -> CanvasSource {
        CanvasSource { shader: self.shader.to_owned(), scripted: self.keyboard.is_some() }
    }

    fn scripts(&self) -> CanvasScripts<'_> {
        CanvasScripts { keyboard: self.keyboard, options: self.options, host: self.host, messages: self.messages }
    }
}

/// A compiled canvas: its code for ARM's driver, and the types its scripts are checked against.
pub struct CompiledCanvas {
    pub code: ArmCode,
    pub types: ScriptTypes,
}

/// Compiles `canvas.slang` for ARM's driver, for editors. The scripts aren't type-checked here; see `canvas_problems`.
pub fn compile_canvas(slang: &Slang, sources: &CanvasSources) -> Result<CompiledCanvas> {
    Ok(CompiledCanvas { types: canvas_types(slang, sources)?, code: compile_arm(slang, &sources.source(), sources.path)? })
}

fn api() -> Source<'static> {
    Source { name: "glassdeck", path: API_FILE, text: API_MODULE }
}

/// `path` is what Slang's messages call the shader.
fn read_shape(slang: &Slang, shader: Source, scripted: bool) -> Result<CanvasShape> {
    let shape = CanvasShape::read(&slang.reflect(&[api(), shader])?)?;
    if !scripted {
        shape.check_without_script()?;
    }
    Ok(shape)
}

fn canvas_types(slang: &Slang, sources: &CanvasSources) -> Result<ScriptTypes> {
    let shape = read_shape(slang, Source { name: "canvas", path: sources.path, text: sources.shader }, sources.keyboard.is_some())?;
    let panel = match sources.options {
        Some(options) => OptionsScript::new(options).first_pass()?,
        None => Panel { items: Vec::new() },
    };
    let messages = MessageTypes::of(sources.messages, sources.host.is_none());
    Ok(ScriptTypes::canvas(shape.inputs_definitions(), panel.definitions(), messages))
}

/// `path` is what Slang's messages call the shader.
pub(crate) fn compile_arm(slang: &Slang, source: &CanvasSource, path: &str) -> Result<ArmCode> {
    let shader = Source { name: "canvas", path, text: &source.shader };
    let shape = read_shape(slang, shader, source.scripted)?;
    let mut passes = shape
        .functions()
        .map(|function| {
            let glue = shape.glue(function, "canvas", source.scripted);
            let glue_module = Source { name: "gd_glue", path: "glue.slang", text: &glue };
            let glsl = slang.compile(&[api(), shader, glue_module], FRAGMENT_ENTRY, Target::Glsl, GLSL_PROFILE)?;
            essl::fragment_to_essl(&String::from_utf8(glsl).context("Slang's GLSL isn't UTF-8")?).with_context(|| format!("compiling {function}"))
        })
        .collect::<Result<Vec<_>>>()?;
    let fragment = passes.pop().expect("the canvas function comes last");
    let canvas = Canvas {
        api: CANVAS_API,
        scale: shape.scale,
        frame_rate: shape.frame_rate,
        inputs: shape.written_inputs(source.scripted),
        targets: shape.targets.clone(),
        passes: shape.passes.iter().map(|p| Pass { writes: p.writes.clone() }).collect(),
    };
    canvas.validate()?;
    Ok(ArmCode { canvas, fragment, passes })
}

/// The canvas `shader` as SPIR-V for Murrine.
pub fn compile_murrine(slang: &Slang, shader: Source, scripted: bool) -> Result<Vec<murrine::Function>> {
    murrine::compile(slang, API_MODULE, shader, scripted)
}

/// Its shader has to compile for ARM's driver. Whether it compiles for Murrine only matters in a `.board`.
pub fn pack_canvas(compilers: &Compilers, luau: &LuauChecker, folder: &Path, out: &Path) -> Result<Deck> {
    let (deck, deck_text) = DeckSource::read(folder)?;
    if deck.kind != PackageType::Background || deck.details.is_some() {
        bail!("a canvas's deck.json says \"type\": \"background\" and no details; they come from {CANVAS_SOURCE}");
    }
    let source_path = folder.join(CANVAS_SOURCE);
    let shader = fs::read_to_string(&source_path).with_context(|| format!("reading {}", source_path.display()))?;
    let keyboard = read_optional(folder, KEYBOARD_SCRIPT)?;
    let options = read_optional(folder, OPTIONS_SCRIPT)?;
    let host = read_optional(folder, HOST_SCRIPT)?;
    let messages = read_optional(folder, BRIDGE_SCRIPT)?;
    let path = source_path.to_string_lossy();
    let sources = CanvasSources {
        shader: &shader,
        path: &path,
        keyboard: keyboard.as_deref(),
        options: options.as_deref(),
        host: host.as_deref(),
        messages: messages.as_deref(),
    };

    let types = canvas_types(&compilers.slang, &sources)?;
    compilers.arm(&sources.source())?;
    let ScriptCheck { problems, .. } = canvas_problems(luau, &types, &sources)?;
    if !problems.is_empty() {
        bail!("the canvas's scripts don't type-check:\n  {}", problems.join("\n  "));
    }

    let from = folder.file_name().and_then(|n| n.to_str()).unwrap_or("canvas").to_owned();
    let origin = Origin::Packed { from, sources: canvas_sources(&deck_text, API_MODULE, &shader, sources.scripts()) };
    let mut writer = PackageWriter::create(out, deck.manifest(origin, Kind::Background(Content::Canvas(SourceCanvas {}))))?;
    writer.add_bytes(CANVAS_SOURCE, shader.as_bytes())?;
    for (entry, text) in [(KEYBOARD_SCRIPT, &keyboard), (OPTIONS_SCRIPT, &options), (HOST_SCRIPT, &host), (BRIDGE_SCRIPT, &messages)] {
        if let Some(text) = text {
            writer.add_bytes(entry, text.as_bytes())?;
        }
    }
    writer.finish()
}

fn read_optional(folder: &Path, name: &str) -> Result<Option<String>> {
    glassdeck_package::read_script(folder, name)
}

/// Luau's strict type check of each of a canvas's scripts, against its own API.
pub fn canvas_problems(luau: &LuauChecker, types: &ScriptTypes, sources: &CanvasSources) -> Result<ScriptCheck> {
    check_scripts(
        luau,
        types,
        sources.messages,
        &[
            (Script::Keyboard, KEYBOARD_SCRIPT, sources.keyboard),
            (Script::Options, OPTIONS_SCRIPT, sources.options),
            (Script::Host, HOST_SCRIPT, sources.host),
        ],
    )
}

fn check_scripts(luau: &LuauChecker, types: &ScriptTypes, bridge: Option<&str>, scripts: &[(Script, &'static str, Option<&str>)]) -> Result<ScriptCheck> {
    let mut problems: Vec<String> = message_problems(bridge).iter().map(ToString::to_string).collect();
    let mut checked: Vec<&'static str> = bridge.iter().map(|_| BRIDGE_SCRIPT).collect();
    for &(script, name, text) in scripts {
        if let Some(text) = text {
            problems.extend(luau.check(&types.definitions(script), LuauFile { name, text })?);
            checked.push(name);
        }
    }
    Ok(ScriptCheck { problems, checked })
}

/// Fails with every problem `widget_problems` finds.
pub fn check_widget(luau: &LuauChecker, folder: &Path) -> Result<()> {
    let CheckedWidget { check: ScriptCheck { problems, .. }, .. } = widget_problems(luau, folder)?;
    if !problems.is_empty() {
        bail!("the widget's scripts don't type-check:\n  {}", problems.join("\n  "));
    }
    Ok(())
}

/// What type-checking scripts found, as "name:line:column: message", and the scripts it checked.
pub struct ScriptCheck {
    pub problems: Vec<String>,
    pub checked: Vec<&'static str>,
}

pub struct CheckedWidget {
    pub check: ScriptCheck,
    pub types: ScriptTypes,
}

/// Type-checks a widget's `options.luau` and `host.luau`, unless blank. `keyboard.luau` keeps the widget
/// API's own rules.
pub fn widget_problems(luau: &LuauChecker, folder: &Path) -> Result<CheckedWidget> {
    let options = read_optional(folder, OPTIONS_SCRIPT)?;
    let host = read_optional(folder, HOST_SCRIPT)?;
    let bridge = read_optional(folder, BRIDGE_SCRIPT)?;
    let panel = match &options {
        Some(options) => OptionsScript::new(options).first_pass()?,
        None => Panel { items: Vec::new() },
    };
    let types = ScriptTypes::widget(panel.definitions(), MessageTypes::of(bridge.as_deref(), host.is_none()), folder);
    let mut check = check_scripts(
        luau,
        &types,
        bridge.as_deref(),
        &[(Script::Options, OPTIONS_SCRIPT, options.as_deref()), (Script::Host, HOST_SCRIPT, host.as_deref())],
    )?;
    check.problems.extend(resource_problems(folder));
    Ok(CheckedWidget { check, types })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_slang_api_comes_with_its_licence() {
        let [_, (_, licence)] = API_FILES;
        assert!(licence.contains("Copyright 2020 Mark Jarzynski & Marc Olano") && licence.contains("Permission is hereby granted"));
        assert!(API_MODULE.contains("LICENSE.pcg3d"));
    }
}
