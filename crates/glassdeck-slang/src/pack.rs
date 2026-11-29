//! `glassdeck pack` for a canvas folder: `deck.json`, `canvas.slang`, and optional `keyboard.luau`,
//! `options.luau` and `host.luau`, into a background `.deck`.

use std::fs;
use std::path::Path;

use anyhow::{Context, Result, bail};
use glassdeck_luau::options::{OptionsScript, Panel};
use glassdeck_luau_check::{LuauChecker, LuauFile, definitions};
use glassdeck_package::{
    MaliCode, CANVAS_API, Canvas, CanvasScripts, Content, DeckSource, HOST_SCRIPT, KEYBOARD_SCRIPT, Kind, BRIDGE_SCRIPT, OPTIONS_SCRIPT, Origin, Package, PackageWriter,
    SHADER, PackageType, Pass, ResourceKind, ResourceTree, canvas_sources, folder_resources, pass_shader, resource_definitions,
};

use crate::canvas::{CanvasShape, FRAGMENT_ENTRY};
use crate::shaderc::Shaderc;
use crate::{Slang, Source, Target, essl, mali};

pub const CANVAS_SOURCE: &str = "canvas.slang";
const API_MODULE: &str = include_str!("../slang/glassdeck.slang");
const API_FILE: &str = "glassdeck.slang";
/// What's written with the API: it, and the licence its `pcg3d` must come with
const API_FILES: [(&str, &str); 2] = [(API_FILE, API_MODULE), ("LICENSE.pcg3d", include_str!("../slang/LICENSE.pcg3d"))];
/// Where packing writes a canvas's Luau type definitions, inside its folder
pub const TYPES_FOLDER: &str = ".glassdeck";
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
    fn scripts(&self) -> CanvasScripts<'_> {
        CanvasScripts { keyboard: self.keyboard, options: self.options, host: self.host, messages: self.messages }
    }
}

/// A compiled canvas: its manifest details, its GLSL ES fragment shaders, and the types its scripts are checked against.
pub struct CompiledCanvas {
    pub canvas: Canvas,
    pub fragment: String,
    /// Each pass's fragment shader, in drawing order
    pub passes: Vec<String>,
    types: Types,
}

/// Reflects and compiles `canvas.slang` for the keyboard. The scripts aren't type-checked here; see `canvas_problems`.
pub fn compile_canvas(slang: &Slang, sources: &CanvasSources) -> Result<CompiledCanvas> {
    let api = Source { name: "glassdeck", path: "glassdeck.slang", text: API_MODULE };
    let shader = Source { name: "canvas", path: sources.path, text: sources.shader };
    let shape = CanvasShape::read(&slang.reflect(&[api, shader])?)?;
    let panel = match sources.options {
        Some(options) => OptionsScript::new(options).first_pass()?,
        None => Panel { items: Vec::new() },
    };
    if sources.keyboard.is_none() {
        shape.check_without_script()?;
    }
    let mut fragments = shape
        .functions()
        .map(|function| {
            let glue = shape.glue(function, "canvas", sources.keyboard.is_some());
            let glue_module = Source { name: "gd_glue", path: "glue.slang", text: &glue };
            let glsl = slang.compile(&[api, shader, glue_module], FRAGMENT_ENTRY, Target::Glsl, GLSL_PROFILE)?;
            essl::fragment_to_essl(&String::from_utf8(glsl).context("Slang's GLSL isn't UTF-8")?).with_context(|| format!("compiling {function}"))
        })
        .collect::<Result<Vec<_>>>()?;
    let fragment = fragments.pop().expect("the canvas function comes last");
    let canvas = Canvas {
        api: CANVAS_API,
        scale: shape.scale,
        frame_rate: shape.frame_rate,
        inputs: shape.written_inputs(sources.keyboard.is_some()),
        targets: shape.targets.clone(),
        passes: shape.passes.iter().map(|p| Pass { writes: p.writes.clone() }).collect(),
    };
    canvas.validate()?;
    let messages = message_types(sources.messages, sources.host.is_none());
    let types = Types { inputs: shape.inputs_definitions(), options: panel.definitions(), messages };
    Ok(CompiledCanvas { canvas, fragment, passes: fragments, types })
}

/// The canvas `shader` as SPIR-V for our own Mali driver.
pub fn compile_mali(slang: &Slang, shader: Source, scripted: bool) -> Result<Vec<mali::Function>> {
    mali::compile(slang, API_MODULE, shader, scripted)
}

/// Writes `.glassdeck/` into `folder` and type-checks each script there is against its own API.
pub fn canvas_problems(luau: &LuauChecker, folder: &Path, compiled: &CompiledCanvas, sources: &CanvasSources) -> Result<ScriptCheck> {
    write_types(folder, &compiled.types)?;
    check_scripts(luau, &compiled.types, sources)
}

/// Who a packed canvas is for.
#[derive(Clone, Copy)]
pub enum Destination<'a> {
    /// Anyone, so it only has what any keyboard can use
    Sharing,
    /// This keyboard, so it also has code for our own Mali driver
    Keyboard(&'a Shaderc),
}

/// Whether a packed canvas has code for our own Mali driver. Every canvas has its GL shaders.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum GpuCode {
    /// It's for sharing
    Unwanted,
    Packed,
    /// It couldn't be made, so the keyboard draws the canvas with GL; this says why
    Failed(String),
}

pub struct PackedCanvas {
    pub package: Package,
    pub gpu_code: GpuCode,
}

/// Only the GL shaders and scripts must be right: without GPU code, the canvas still packs.
pub fn pack_canvas(slang: &Slang, luau: &LuauChecker, folder: &Path, out: &Path, destination: Destination) -> Result<PackedCanvas> {
    let (deck, deck_text) = DeckSource::read(folder)?;
    if deck.kind != PackageType::Background || deck.details.is_some() {
        bail!("a canvas's deck.json says \"type\": \"background\" and no details; packing works them out from {CANVAS_SOURCE}");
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

    let compiled = compile_canvas(slang, &sources)?;
    let ScriptCheck { problems, .. } = canvas_problems(luau, folder, &compiled, &sources)?;
    if !problems.is_empty() {
        bail!("the canvas's scripts don't type-check:\n  {}", problems.join("\n  "));
    }

    let (code, gpu_code) = match destination {
        Destination::Sharing => (None, GpuCode::Unwanted),
        Destination::Keyboard(shaderc) => match mali_code(slang, shaderc, &sources, &compiled.canvas) {
            Ok(code) => (Some(code), GpuCode::Packed),
            Err(e) => (None, GpuCode::Failed(format!("{e:#}"))),
        },
    };

    let from = folder.file_name().and_then(|n| n.to_str()).unwrap_or("canvas").to_owned();
    let origin = Origin::Packed { from, sources: canvas_sources(&deck_text, API_MODULE, &shader, sources.scripts()) };
    let mut writer = PackageWriter::create(out, deck.manifest(origin, Kind::Background(Content::Canvas(compiled.canvas))))?;
    writer.add_bytes(SHADER, compiled.fragment.as_bytes())?;
    for (n, pass) in compiled.passes.iter().enumerate() {
        writer.add_bytes(&pass_shader(n), pass.as_bytes())?;
    }
    for (entry, text) in [(KEYBOARD_SCRIPT, &keyboard), (OPTIONS_SCRIPT, &options), (HOST_SCRIPT, &host), (BRIDGE_SCRIPT, &messages)] {
        if let Some(text) = text {
            writer.add_bytes(entry, text.as_bytes())?;
        }
    }
    if let Some(code) = code {
        code.write(&mut writer)?;
    }
    Ok(PackedCanvas { package: writer.finish()?, gpu_code })
}

fn mali_code(slang: &Slang, shaderc: &Shaderc, sources: &CanvasSources, canvas: &Canvas) -> Result<MaliCode> {
    let shader = Source { name: "canvas", path: sources.path, text: sources.shader };
    let functions = compile_mali(slang, shader, sources.keyboard.is_some())?
        .iter()
        .map(|function| shaderc.compile(function).with_context(|| format!("compiling {} for the keyboard's GPU", function.name)))
        .collect::<Result<_>>()?;
    MaliCode::new(canvas, functions)
}

fn read_optional(folder: &Path, name: &str) -> Result<Option<String>> {
    glassdeck_package::read_script(folder, name)
}

/// The generated definitions a canvas's scripts are checked against.
struct Types {
    inputs: String,
    options: String,
    messages: MessageTypes,
}

pub const RESOURCE_TYPES: &str = "resources.d.luau";

/// A background's: it has no files of its own.
const NO_RESOURCES: &str = "export type KeyboardResources = {}\nexport type HostResources = {}\n";

/// `resources.d.luau` for the folder's `assets/` as they are now, and the problems that kept a half's
/// tree empty, such as two files with one key.
fn resource_types(folder: &Path) -> (String, Vec<String>) {
    let mut problems = Vec::new();
    let resources = folder_resources(folder).unwrap_or_else(|e| {
        problems.push(format!("assets: {e:#}"));
        Vec::new()
    });
    let mut tree = |kind: ResourceKind| {
        ResourceTree::of(resources.iter().filter(|r| r.kind == kind).map(|r| &r.name)).unwrap_or_else(|e| {
            problems.push(format!("assets/{}: {e:#}", kind.folder()));
            ResourceTree::default()
        })
    };
    let (keyboard, host) = (tree(ResourceKind::Keyboard), tree(ResourceKind::Host));
    (resource_definitions(&keyboard, &host), problems)
}

/// Writes `resources.d.luau` into the folder's `.glassdeck/` after its files change; the problems in them.
pub fn write_resource_types(folder: &Path) -> Result<Vec<String>> {
    let (text, problems) = resource_types(folder);
    let dir = folder.join(TYPES_FOLDER);
    fs::create_dir_all(&dir).with_context(|| format!("creating {}", dir.display()))?;
    let path = dir.join(RESOURCE_TYPES);
    fs::write(&path, text).with_context(|| format!("writing {}", path.display()))?;
    Ok(problems)
}

/// What `bridge.luau` gives each half's script, and its problems.
struct MessageTypes {
    keyboard: String,
    host: String,
    problems: Vec<glassdeck_messages::Problem>,
}

impl MessageTypes {
    /// Its problems, as the checks report the scripts'.
    fn problem_lines(&self) -> Vec<String> {
        self.problems.iter().map(ToString::to_string).collect()
    }
}

/// Writes each half's message types into `folder`'s `.glassdeck/` from `messages` as it is now (an
/// editor's unsaved text), for the language servers; `bridge.luau`'s problems, each at its place.
pub fn write_message_types(folder: &Path, messages: Option<&str>, implicit_options: bool) -> Result<Vec<glassdeck_messages::Problem>> {
    let types = message_types(messages, implicit_options);
    let dir = folder.join(TYPES_FOLDER);
    fs::create_dir_all(&dir).with_context(|| format!("creating {}", dir.display()))?;
    for (name, text) in message_files(&types) {
        let path = dir.join(name);
        fs::write(&path, text).with_context(|| format!("writing {}", path.display()))?;
    }
    Ok(types.problems)
}

/// Each half's message types from `bridge.luau` (none without one). `implicit_options`: `host.luau` is
/// blank, so the keyboard half hears the built-in `options`. A `bridge.luau` with problems gives no
/// messages, and its problems.
fn message_types(messages: Option<&str>, implicit_options: bool) -> MessageTypes {
    let (parsed, problems) = match messages.map(glassdeck_messages::parse) {
        None => (glassdeck_messages::Messages::default(), Vec::new()),
        Some(Ok(parsed)) => (parsed, Vec::new()),
        Some(Err(problems)) => (glassdeck_messages::Messages::default(), problems),
    };
    MessageTypes {
        keyboard: glassdeck_messages::definitions(&parsed, glassdeck_messages::Half::Keyboard, implicit_options),
        host: glassdeck_messages::definitions(&parsed, glassdeck_messages::Half::Host, implicit_options),
        problems,
    }
}

/// The generated message files every package's `.glassdeck/` holds.
fn message_files(types: &MessageTypes) -> [(&'static str, &str); 3] {
    [
        ("keyboard-bridge.d.luau", types.keyboard.as_str()),
        ("host-bridge.d.luau", types.host.as_str()),
        ("bridge-api.d.luau", glassdeck_messages::wrapper_definitions()),
    ]
}

/// `.glassdeck/`: the Luau API and the generated `inputs.d.luau` and `options.d.luau`, for editors and the checks.
fn write_types(folder: &Path, types: &Types) -> Result<()> {
    let folder = folder.join(TYPES_FOLDER);
    fs::create_dir_all(&folder).with_context(|| format!("creating {}", folder.display()))?;
    let generated = message_files(&types.messages);
    let files = generated.into_iter().chain([
        ("canvas.d.luau", definitions::CANVAS),
        ("inputs.d.luau", types.inputs.as_str()),
        ("options-api.d.luau", definitions::OPTIONS_API),
        ("options.d.luau", types.options.as_str()),
        ("current.d.luau", definitions::CURRENT),
        ("common.d.luau", definitions::COMMON),
        (RESOURCE_TYPES, NO_RESOURCES),
        ("host.d.luau", definitions::HOST),
    ]);
    for (name, text) in files {
        let path = folder.join(name);
        fs::write(&path, text).with_context(|| format!("writing {}", path.display()))?;
    }
    Ok(())
}

/// Brings `folder`'s copy of the Slang API up to date, for slangd to find `import glassdeck;` in. Every
/// package shares it: compiling uses the one built in, and never reads this.
pub fn write_slang_api(folder: &Path) -> Result<()> {
    fs::create_dir_all(folder).with_context(|| format!("creating {}", folder.display()))?;
    for (name, text) in API_FILES {
        let path = folder.join(name);
        if !fs::read(&path).is_ok_and(|current| current == text.as_bytes()) {
            fs::write(&path, text).with_context(|| format!("writing {}", path.display()))?;
        }
    }
    Ok(())
}

/// Luau's strict type check of each script there is, against its own API.
fn check_scripts(luau: &LuauChecker, types: &Types, sources: &CanvasSources) -> Result<ScriptCheck> {
    let mut problems = Vec::new();
    let mut checked = Vec::new();
    problems.extend(types.messages.problem_lines());
    if sources.messages.is_some() {
        checked.push(BRIDGE_SCRIPT);
    }
    if let Some(keyboard) = sources.keyboard {
        let definitions = [
            LuauFile { name: "options.d.luau", text: &types.options },
            LuauFile { name: "keyboard-bridge.d.luau", text: &types.messages.keyboard },
            LuauFile { name: "canvas.d.luau", text: definitions::CANVAS },
            LuauFile { name: "inputs.d.luau", text: &types.inputs },
        ];
        problems.extend(luau.check(&definitions, LuauFile { name: KEYBOARD_SCRIPT, text: keyboard })?);
        checked.push(KEYBOARD_SCRIPT);
    }
    if let Some(options) = sources.options {
        problems.extend(luau.check_options(options, &types.options)?);
        checked.push(OPTIONS_SCRIPT);
    }
    if let Some(host) = sources.host {
        problems.extend(luau.check_host(host, &types.options, &types.messages.host, NO_RESOURCES)?);
        checked.push(HOST_SCRIPT);
    }
    Ok(ScriptCheck { problems, checked })
}

/// Fails with every problem `widget_problems` finds.
pub fn check_widget(luau: &LuauChecker, folder: &Path) -> Result<()> {
    let ScriptCheck { problems, .. } = widget_problems(luau, folder)?;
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

/// A widget's `options.luau` and `host.luau`, unless blank: run the first pass, write their types into
/// `.glassdeck/`, and type-check both. `keyboard.luau` keeps the widget API's own rules.
pub fn widget_problems(luau: &LuauChecker, folder: &Path) -> Result<ScriptCheck> {
    let options = read_optional(folder, OPTIONS_SCRIPT)?;
    let host = read_optional(folder, HOST_SCRIPT)?;
    let messages_source = read_optional(folder, BRIDGE_SCRIPT)?;
    let messages = message_types(messages_source.as_deref(), host.is_none());
    let panel = match &options {
        Some(options) => OptionsScript::new(options).first_pass()?,
        None => Panel { items: Vec::new() },
    };
    let generated = panel.definitions();
    let (resources, resource_problems) = resource_types(folder);
    let types = folder.join(TYPES_FOLDER);
    fs::create_dir_all(&types).with_context(|| format!("creating {}", types.display()))?;
    for (name, text) in message_files(&messages).into_iter().chain([
        ("options-api.d.luau", definitions::OPTIONS_API),
        ("options.d.luau", generated.as_str()),
        ("current.d.luau", definitions::CURRENT),
        ("common.d.luau", definitions::COMMON),
        (RESOURCE_TYPES, resources.as_str()),
        ("host.d.luau", definitions::HOST),
        ("keyboard.d.luau", definitions::KEYBOARD),
    ]) {
        let path = types.join(name);
        fs::write(&path, text).with_context(|| format!("writing {}", path.display()))?;
    }
    let mut problems = messages.problem_lines();
    problems.extend(resource_problems);
    let mut checked = Vec::new();
    if messages_source.is_some() {
        checked.push(BRIDGE_SCRIPT);
    }
    if let Some(options) = &options {
        problems.extend(luau.check_options(options, &generated)?);
        checked.push(OPTIONS_SCRIPT);
    }
    if let Some(host) = &host {
        problems.extend(luau.check_host(host, &generated, &messages.host, &resources)?);
        checked.push(HOST_SCRIPT);
    }
    Ok(ScriptCheck { problems, checked })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_out_of_date_slang_api_is_replaced() {
        let folder = std::env::temp_dir().join(format!("glassdeck-slang-api-{}", std::process::id()));
        let file = folder.join(API_FILE);
        write_slang_api(&folder).unwrap();
        assert_eq!(fs::read_to_string(&file).unwrap(), API_MODULE);
        fs::write(&file, "public struct FormatAttribute { string format; };").unwrap();
        write_slang_api(&folder).unwrap();
        assert_eq!(fs::read_to_string(&file).unwrap(), API_MODULE);

        let written = fs::metadata(&file).unwrap().modified().unwrap();
        write_slang_api(&folder).unwrap();
        assert_eq!(fs::metadata(&file).unwrap().modified().unwrap(), written, "it's only written when it changes");
        fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn the_slang_api_comes_with_its_licence() {
        let folder = std::env::temp_dir().join(format!("glassdeck-slang-licence-{}", std::process::id()));
        write_slang_api(&folder).unwrap();
        let licence = fs::read_to_string(folder.join("LICENSE.pcg3d")).unwrap();
        assert!(licence.contains("Copyright 2020 Mark Jarzynski & Marc Olano") && licence.contains("Permission is hereby granted"));
        assert!(API_MODULE.contains("LICENSE.pcg3d"));
        fs::remove_dir_all(folder).unwrap();
    }
}
