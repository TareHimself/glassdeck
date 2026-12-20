//! `glassdeck pack` for a canvas folder (`manifest.json`, `canvas.slang` and its optional scripts) or a
//! shader effect's (`effect.slang` in place of `canvas.slang`), checked and packed as they are.

use std::fs;
use std::path::Path;

use anyhow::{Context, Result, bail};
use glassdeck_luau::options::{KeySetConfig, KeySetScript, OptionsScript, Panel};
use glassdeck_luau_check::{LuauChecker, LuauFile};
use glassdeck_package::{
    ArmCode, BRIDGE_SCRIPT, Canvas, EFFECT_SOURCE, EffectArmCode, EffectDetails, EffectProgram, EffectSource, CanvasSource, Content, Deck, DeckManifest, Kind, ApiVersion, PackageType, Pass, ScriptFile, check_api, pack_folder,
    unpromised,
};

use crate::canvas::{CanvasShape, FRAGMENT_ENTRY};
use crate::effect::EffectShape;
use crate::compile::Compilers;
use crate::types::{HalfTypes, ScriptTypes};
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

pub fn is_shader_effect_folder(folder: &Path) -> bool {
    folder.join(EFFECT_SOURCE).is_file()
}

/// A canvas's or shader effect's sources as text; a blank script is `None`. `path` is what Slang's
/// messages call the shader.
pub struct CanvasSources<'a> {
    pub shader: &'a str,
    pub path: &'a str,
    pub keyboard: Option<&'a str>,
    pub options: Option<&'a str>,
    pub host: Option<&'a str>,
    pub messages: Option<&'a str>,
}

impl CanvasSources<'_> {
    pub fn source(&self) -> CanvasSource {
        CanvasSource { shader: self.shader.to_owned(), scripted: self.keyboard.is_some() }
    }
}

/// A package folder's scripts as text; a blank or missing one is `None`.
pub struct ScriptSources {
    pub keyboard: Option<String>,
    pub options: Option<String>,
    pub host: Option<String>,
    pub bridge: Option<String>,
}

impl ScriptSources {
    pub fn read(folder: &Path) -> Result<Self> {
        let read = |script: ScriptFile| glassdeck_package::read_script(folder, script.name());
        Ok(Self { keyboard: read(ScriptFile::Keyboard)?, options: read(ScriptFile::Options)?, host: read(ScriptFile::Host)?, bridge: read(ScriptFile::Bridge)? })
    }

    /// With a canvas's or shader effect's `shader`, which Slang's messages call `path`.
    fn with_shader<'a>(&'a self, shader: &'a str, path: &'a str) -> CanvasSources<'a> {
        CanvasSources {
            shader,
            path,
            keyboard: self.keyboard.as_deref(),
            options: self.options.as_deref(),
            host: self.host.as_deref(),
            messages: self.bridge.as_deref(),
        }
    }

    pub(crate) fn halves(&self) -> HalfTypes {
        HalfTypes::of(self.bridge.as_deref(), self.options.as_deref())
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

fn read_shape(slang: &Slang, shader: Source, scripted: bool) -> Result<CanvasShape> {
    let shape = CanvasShape::read(&slang.reflect(&[api(), shader])?)?;
    if !scripted {
        shape.check_without_script()?;
    }
    Ok(shape)
}

fn canvas_types(slang: &Slang, sources: &CanvasSources) -> Result<ScriptTypes> {
    let shape = read_shape(slang, Source { name: "canvas", path: sources.path, text: sources.shader }, sources.keyboard.is_some())?;
    let (options, halves) = shader_script_halves(sources)?;
    Ok(ScriptTypes::canvas(shape.inputs_definitions(), options, halves))
}

/// A shader effect's `keyboard.luau` writes its inputs as a canvas's does, with the same API but no timers.
pub fn shader_effect_types(slang: &Slang, sources: &CanvasSources) -> Result<ScriptTypes> {
    let shape = EffectShape::read(&slang.reflect(&[api(), Source { name: "effect", path: sources.path, text: sources.shader }])?)?;
    if sources.keyboard.is_none() {
        shape.check_without_script()?;
    }
    let (options, halves) = shader_script_halves(sources)?;
    Ok(ScriptTypes::shader_effect(shape.inputs_definitions(), options, halves))
}

fn shader_script_halves(sources: &CanvasSources) -> Result<(String, HalfTypes)> {
    let panel = match sources.options {
        Some(options) => OptionsScript::new(options).first_pass()?,
        None => Panel { items: Vec::new() },
    };
    panel.check_secrets_have_a_host(sources.host.is_some())?;
    Ok((panel.definitions(), HalfTypes::of(sources.messages, sources.options)))
}

/// `path` is what Slang's messages call the shader.
pub fn compile_arm(slang: &Slang, source: &CanvasSource, path: &str) -> Result<ArmCode> {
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
        scale: shape.scale,
        frame_rate: shape.frame_rate,
        inputs: shape.written_inputs(source.scripted),
        targets: shape.targets.clone(),
        passes: shape.passes.iter().map(|p| Pass { writes: p.writes.clone() }).collect(),
    };
    canvas.validate()?;
    Ok(ArmCode { canvas, fragment, passes })
}

/// Compiles a shader effect for GL: the app's preview draws with it. `path` is what Slang's messages call the shader.
pub(crate) fn compile_effect_arm(slang: &Slang, source: &EffectSource, path: &str) -> Result<EffectArmCode> {
    let shader = Source { name: "effect", path, text: &source.shader };
    let shape = EffectShape::read(&slang.reflect(&[api(), shader])?)?;
    if !source.scripted {
        shape.check_without_script()?;
    }
    let glue = shape.glue("effect", source.scripted);
    let glue_module = Source { name: "gd_glue", path: "glue.slang", text: &glue };
    let glsl = slang.compile(&[api(), shader, glue_module], FRAGMENT_ENTRY, Target::Glsl, GLSL_PROFILE)?;
    let fragment = essl::fragment_to_essl(&String::from_utf8(glsl).context("Slang's GLSL isn't UTF-8")?).with_context(|| format!("compiling {}", shape.function))?;
    Ok(EffectArmCode { inputs: shape.written_inputs(source.scripted), fragment })
}

/// A compiled shader effect: its GL code, and the types its scripts are checked against.
pub struct CompiledEffect {
    pub code: EffectArmCode,
    pub types: ScriptTypes,
}

/// Compiles `effect.slang` for GL, for editors. The scripts aren't type-checked here; see `canvas_problems`.
pub fn compile_shader_effect(slang: &Slang, sources: &CanvasSources) -> Result<CompiledEffect> {
    let types = shader_effect_types(slang, sources)?;
    let source = EffectSource { shader: sources.shader.to_owned(), scripted: sources.keyboard.is_some() };
    Ok(CompiledEffect { code: compile_effect_arm(slang, &source, sources.path)?, types })
}

/// The shader effect `shader` as SPIR-V for Murrine.
pub fn compile_effect_murrine(slang: &Slang, shader: Source, scripted: bool) -> Result<murrine::Function> {
    murrine::compile_effect(slang, API_MODULE, shader, scripted)
}

/// The canvas `shader` as SPIR-V for Murrine.
pub fn compile_murrine(slang: &Slang, shader: Source, scripted: bool) -> Result<Vec<murrine::Function>> {
    murrine::compile(slang, API_MODULE, shader, scripted)
}

/// Its shader has to compile for ARM's driver. Whether it compiles for Murrine only matters in a `.board`.
pub fn pack_canvas(compilers: &Compilers, luau: &LuauChecker, folder: &Path, out: &Path) -> Result<Deck> {
    let manifest = DeckManifest::read(folder)?.0;
    check_api(manifest.api)?;
    if !matches!(manifest.manifest()?.kind, Kind::Background(Content::Canvas(_))) {
        bail!("a canvas's manifest.json says \"type\": \"background\" and \"details\": {{ \"content\": \"canvas\" }}");
    }
    let source_path = folder.join(CANVAS_SOURCE);
    let shader = fs::read_to_string(&source_path).with_context(|| format!("reading {}", source_path.display()))?;
    let scripts = ScriptSources::read(folder)?;
    let path = source_path.to_string_lossy();
    let sources = scripts.with_shader(&shader, &path);

    let types = canvas_types(&compilers.slang, &sources)?;
    compilers.arm(&sources.source())?;
    let ScriptCheck { problems, .. } = canvas_problems(luau, &types, &sources)?;
    refuse_problems("canvas", manifest.api, &problems)?;

    pack_folder(folder, out)
}

/// Its shader has to compile for GL, and its scripts type-check, as for a canvas.
pub fn pack_shader_effect(compilers: &Compilers, luau: &LuauChecker, folder: &Path, out: &Path) -> Result<Deck> {
    let manifest = DeckManifest::read(folder)?.0;
    check_api(manifest.api)?;
    if !matches!(manifest.manifest()?.kind, Kind::Effect(EffectDetails { program: EffectProgram::Shader, .. })) {
        bail!("a shader effect's manifest.json says \"type\": \"effect\" and \"details\": {{ \"program\": \"shader\" }}");
    }
    let source_path = folder.join(EFFECT_SOURCE);
    let shader = fs::read_to_string(&source_path).with_context(|| format!("reading {}", source_path.display()))?;
    let scripts = ScriptSources::read(folder)?;
    let path = source_path.to_string_lossy();
    let sources = scripts.with_shader(&shader, &path);
    let types = shader_effect_types(&compilers.slang, &sources)?;
    compilers.effect_arm(&EffectSource { shader: shader.clone(), scripted: sources.keyboard.is_some() })?;
    let ScriptCheck { problems, .. } = canvas_problems(luau, &types, &sources)?;
    refuse_problems("effect", manifest.api, &problems)?;
    pack_folder(folder, out)
}

/// Luau's strict type check of each of a canvas's scripts, against its own API.
pub fn canvas_problems(luau: &LuauChecker, types: &ScriptTypes, sources: &CanvasSources) -> Result<ScriptCheck> {
    check_scripts(
        luau,
        types,
        sources.messages,
        &[(ScriptFile::Keyboard, sources.keyboard), (ScriptFile::Options, sources.options), (ScriptFile::Host, sources.host)],
    )
}

/// The drawing options with every field marked `read`. Without it Luau refuses a table made before the call,
/// as `ui:row(card, ...)`, because the call could put another kind of value in it. The type files stay
/// without it, as luau-lsp can't read it.
fn read_only_options(file: &LuauFile) -> String {
    if file.name != "drawing.d.luau" {
        return file.text.to_owned();
    }
    let mut in_type = false;
    let mut text = String::with_capacity(file.text.len() + 1024);
    for line in file.text.lines() {
        in_type = if line.starts_with(' ') || line.starts_with('}') { in_type } else { line.starts_with("export type ") };
        if in_type && !line.trim_start().starts_with("--") { text.push_str(&mark_fields(line)) } else { text.push_str(line) }
        text.push('\n');
    }
    text
}

fn mark_fields(line: &str) -> String {
    let mut pieces = line.split(": ").peekable();
    let mut marked = String::new();
    while let Some(piece) = pieces.next() {
        if pieces.peek().is_none() {
            marked.push_str(piece);
            break;
        }
        let name = piece.rfind(|c: char| !c.is_ascii_alphanumeric() && c != '_').map_or(0, |at| at + 1);
        marked.push_str(&format!("{}read {}: ", &piece[..name], &piece[name..]));
    }
    marked
}

fn check_scripts(luau: &LuauChecker, types: &ScriptTypes, bridge: Option<&str>, scripts: &[(ScriptFile, Option<&str>)]) -> Result<ScriptCheck> {
    let mut problems: Vec<String> = types.bridge_problems().iter().map(ToString::to_string).collect();
    let mut checked: Vec<&'static str> = bridge.iter().map(|_| BRIDGE_SCRIPT).collect();
    for &(script, text) in scripts {
        if let Some(text) = text {
            let definitions: Vec<(&str, String)> = types.definitions(script).iter().map(|file| (file.name, read_only_options(file))).collect();
            let definitions: Vec<LuauFile> = definitions.iter().map(|(name, text)| LuauFile { name, text }).collect();
            problems.extend(luau.check(&definitions, LuauFile { name: script.name(), text })?);
            checked.push(script.name());
        }
    }
    Ok(ScriptCheck { problems, checked })
}

/// The types are this API's, so something made for an older one can have problems and still work.
fn refuse_problems(what: &str, api: Option<ApiVersion>, problems: &[String]) -> Result<()> {
    if problems.is_empty() {
        return Ok(());
    }
    let found = format!("the {what}'s scripts don't type-check:\n  {}", problems.join("\n  "));
    let Some(made_for) = unpromised(api) else { bail!(found) };
    eprintln!("It's made for API {made_for}, so it's packed anyway: {found}");
    Ok(())
}

/// Fails with every problem a widget's or key effect's scripts have, unless it's made for an older API.
pub fn check_package_scripts(luau: &LuauChecker, folder: &Path) -> Result<()> {
    let (deck, _) = DeckManifest::read(folder)?;
    let checked = match deck.kind {
        PackageType::Effect => effect_problems(luau, folder)?,
        PackageType::KeySet => key_set_problems(luau, folder)?,
        PackageType::Controller => controller_problems(luau, folder)?,
        PackageType::Widget | PackageType::Background => widget_problems(luau, folder)?,
    };
    refuse_problems(deck.kind.as_str(), deck.api, &checked.check.problems)
}

/// What type-checking scripts found, as "name:line:column: message", and the scripts it checked.
pub struct ScriptCheck {
    pub problems: Vec<String>,
    pub checked: Vec<&'static str>,
}

/// What checking a widget's or key effect's scripts found, and the types it checked them with.
pub struct CheckedScripts {
    pub check: ScriptCheck,
    pub types: ScriptTypes,
}

/// Type-checks each of a widget's scripts, unless blank.
pub fn widget_problems(luau: &LuauChecker, folder: &Path) -> Result<CheckedScripts> {
    scripted_problems(luau, folder, ScriptTypes::widget)
}

/// As `widget_problems`, for a key effect, whose `keyboard.luau` is typed as an effect's.
pub fn effect_problems(luau: &LuauChecker, folder: &Path) -> Result<CheckedScripts> {
    scripted_problems(luau, folder, ScriptTypes::effect)
}

/// As `widget_problems`, for a key set, whose `config.luau` declares its keys and their options.
pub fn key_set_problems(luau: &LuauChecker, folder: &Path) -> Result<CheckedScripts> {
    let scripts = ScriptSources::read(folder)?;
    let config = match &scripts.options {
        Some(options) => KeySetScript::new(options).first_pass()?,
        None => KeySetConfig { panel: Panel { items: Vec::new() }, keys: Vec::new() },
    };
    let types = ScriptTypes::key_set(config.panel.definitions(), config.key_definitions(), scripts.halves(), folder);
    let mut check = check_scripts(
        luau,
        &types,
        scripts.bridge.as_deref(),
        &[(ScriptFile::Keyboard, scripts.keyboard.as_deref()), (ScriptFile::Options, scripts.options.as_deref())],
    )?;
    check.problems.extend(types.resource_problems().iter().cloned());
    Ok(CheckedScripts { check, types })
}

/// As `widget_problems`, for a controller, whose `keyboard.luau` switches layers.
pub fn controller_problems(luau: &LuauChecker, folder: &Path) -> Result<CheckedScripts> {
    scripted_problems(luau, folder, ScriptTypes::controller)
}

fn scripted_problems(luau: &LuauChecker, folder: &Path, types_of: fn(String, HalfTypes, &Path) -> ScriptTypes) -> Result<CheckedScripts> {
    let scripts = ScriptSources::read(folder)?;
    let panel = match &scripts.options {
        Some(options) => OptionsScript::new(options).first_pass()?,
        None => Panel { items: Vec::new() },
    };
    panel.check_secrets_have_a_host(scripts.host.is_some())?;
    let types = types_of(panel.definitions(), scripts.halves(), folder);
    let mut check = check_scripts(
        luau,
        &types,
        scripts.bridge.as_deref(),
        &[(ScriptFile::Keyboard, scripts.keyboard.as_deref()), (ScriptFile::Options, scripts.options.as_deref()), (ScriptFile::Host, scripts.host.as_deref())],
    )?;
    check.problems.extend(types.resource_problems().iter().cloned());
    Ok(CheckedScripts { check, types })
}

#[cfg(test)]
mod tests {
    use super::*;
    use glassdeck_package::{HOST_SCRIPT, CONFIG_SCRIPT};

    #[test]
    fn type_problems_only_stop_a_package_thats_promised_to_work() {
        let problems = ["keyboard.luau:1:1: no".to_owned()];
        let older = ApiVersion::parse("0.1.0").unwrap();
        assert!(refuse_problems("canvas", Some(glassdeck_package::API), &problems).is_err());
        assert!(refuse_problems("canvas", Some(older), &problems).is_ok());
        assert!(refuse_problems("canvas", Some(glassdeck_package::API), &[]).is_ok());
    }

    #[test]
    #[ignore = "needs the native libraries in GLASSDECK_NATIVE or target/native"]
    fn secrets_are_typed_for_the_host_and_refused_without_one() {
        let luau = LuauChecker::load(&crate::test_native()).unwrap();
        let folder = std::env::temp_dir().join(format!("glassdeck-secret-types-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let write = |name: &str, text: &str| std::fs::write(folder.join(name), text).unwrap();
        let script_problems = || {
            let checked = widget_problems(&luau, &folder).unwrap();
            checked.check.problems.into_iter().filter(|p| p.starts_with("host.luau") || p.starts_with("config.luau")).collect::<Vec<_>>()
        };

        write(CONFIG_SCRIPT, "option('city', field.text('London'))\nsecret('token', 'API token')\nlocal function never() return current.token end\n");
        let refused = widget_problems(&luau, &folder).err().expect("refused without host.luau").to_string();
        assert!(refused.contains("only host.luau can read secrets"), "{refused}");

        write(HOST_SCRIPT, "script.on_options(function(options)\n  local token: string? = options.token\n  local city: string = options.city\nend)\n");
        let problems = script_problems();
        assert!(problems.len() == 1 && problems[0].starts_with("config.luau:3:"), "only current.token is wrong: {problems:?}");

        write(CONFIG_SCRIPT, "option('city', field.text('London'))\nsecret('token', 'API token')\n");
        assert_eq!(script_problems(), Vec::<String>::new());
        write(HOST_SCRIPT, "script.on_options(function(options) local token: string = options.token end)\n");
        assert_eq!(script_problems().len(), 1, "a secret is nil until it's set");
        std::fs::remove_dir_all(&folder).unwrap();
    }

    #[test]
    #[ignore = "needs the native libraries in GLASSDECK_NATIVE or target/native"]
    fn a_key_sets_keys_are_typed_from_its_config() {
        let luau = LuauChecker::load(&crate::test_native()).unwrap();
        let folder = std::env::temp_dir().join(format!("glassdeck-key-set-types-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let write = |name: &str, text: &str| std::fs::write(folder.join(name), text).unwrap();
        write(
            glassdeck_package::MANIFEST,
            r#"{ "format": 1, "api": "0.3.0", "id": "local.user.obs", "title": "OBS", "version": "1.0.0", "type": "key_set", "details": { "format": 1 } }"#,
        );
        write(
            CONFIG_SCRIPT,
            "option('accent', field.color(color.hex('#6aa8ff')))\nkey('record', 'Record', { prevents_default = true })\nkey('scene', 'Scene', nil, function()\n  option('number', field.number(1):min(1):max(12))\n  local n: number = current.number\nend)\n",
        );
        let keyboard = |text: &str| {
            let checked = key_set_problems(&luau, &folder).unwrap();
            assert_eq!(checked.check.problems, Vec::<String>::new(), "config.luau");
            luau.check(&checked.types.definitions(ScriptFile::Keyboard), LuauFile { name: "keyboard.luau", text }).unwrap()
        };
        let good = "script.on_options(function(options: Current) local accent: Color = options.accent end)\n\
            script.keys.scene.on_pressed(function(key: SceneKey) local n: number = key.options.number; script.send('KC_F13') end)\n\
            script.keys.scene.on_draw(function(key: SceneKey, ui: Ui) key.redraw() end)\n\
            script.keys.record.on_released(function(key: RecordKey) script.redraw() end)\n";
        assert_eq!(keyboard(good), Vec::<String>::new());
        let problems = keyboard("script.keys.rewind.on_pressed(function() end)\nscript.keys.scene.on_pressed(function(key: SceneKey) local s: string = key.options.number end)\n");
        assert_eq!(problems.len(), 2, "{problems:?}");
        std::fs::remove_dir_all(&folder).unwrap();
    }

    #[test]
    #[ignore = "needs the native libraries in GLASSDECK_NATIVE or target/native"]
    fn the_sample_key_sets_type_check_cleanly() {
        let luau = LuauChecker::load(&crate::test_native()).unwrap();
        let samples = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../content/key-sets");
        for name in ["media", "shortcuts"] {
            let folder = samples.join(name);
            let checked = key_set_problems(&luau, &folder).unwrap();
            assert_eq!(checked.check.problems, Vec::<String>::new(), "{name}");
            assert!(checked.check.checked.contains(&"keyboard.luau"), "{name}");
        }
    }

    #[test]
    #[ignore = "needs the native libraries in GLASSDECK_NATIVE or target/native"]
    fn every_sample_widget_and_effect_type_checks_cleanly() {
        let luau = LuauChecker::load(&crate::test_native()).unwrap();
        let content = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../content");
        for kind in ["widgets", "effects"] {
            for folder in std::fs::read_dir(content.join(kind)).unwrap().map(|entry| entry.unwrap().path()).filter(|path| path.is_dir()) {
                check_package_scripts(&luau, &folder).unwrap_or_else(|e| panic!("{}: {e:#}", folder.display()));
            }
        }
    }

    #[test]
    fn only_the_fields_of_drawing_types_are_marked_read() {
        let text = "-- a: note\nexport type Pad = {\n    -- top: it\n    top: number?,\n    sides: { left: number? },\n}\n\nexport type Dot = { x: number, y: number }\ndeclare path: {\n    new: () -> Path,\n}\n";
        let marked = "-- a: note\nexport type Pad = {\n    -- top: it\n    read top: number?,\n    read sides: { read left: number? },\n}\n\nexport type Dot = { read x: number, read y: number }\ndeclare path: {\n    new: () -> Path,\n}\n";
        assert_eq!(read_only_options(&LuauFile { name: "drawing.d.luau", text }), marked);
        assert_eq!(read_only_options(&LuauFile { name: "keyboard.d.luau", text }), text);
    }

    #[test]
    #[ignore = "needs the native libraries in GLASSDECK_NATIVE or target/native"]
    fn options_built_as_a_variable_are_accepted() {
        let luau = LuauChecker::load(&crate::test_native()).unwrap();
        let folder = std::env::temp_dir().join(format!("glassdeck-option-types-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let text = "script.on_draw(function(ui: Ui)\n  local padding = { top = 1, bottom = 1, left = 2, right = 2 }\n  local card = { padding = padding, fill = color.hex('#ffffff'), radius = 4 }\n  ui:row(card, function() end)\nend)\n";
        std::fs::write(folder.join("keyboard.luau"), text).unwrap();
        assert_eq!(widget_problems(&luau, &folder).unwrap().check.problems, Vec::<String>::new());
        std::fs::write(folder.join("keyboard.luau"), text.replace("top = 1", "top = 'one'")).unwrap();
        assert!(!widget_problems(&luau, &folder).unwrap().check.problems.is_empty());
        std::fs::remove_dir_all(&folder).unwrap();
    }

    #[test]
    #[ignore = "needs the native libraries in GLASSDECK_NATIVE or target/native"]
    fn a_keyboard_script_with_calls_that_are_gone_is_refused_in_every_kind_of_package() {
        let luau = LuauChecker::load(&crate::test_native()).unwrap();
        let folder = std::env::temp_dir().join(format!("glassdeck-keyboard-types-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        for check in [widget_problems, effect_problems, key_set_problems, controller_problems] {
            std::fs::write(folder.join("keyboard.luau"), "local started: number = os.time()\n").unwrap();
            assert_eq!(check(&luau, &folder).unwrap().check.problems, Vec::<String>::new());
            std::fs::write(folder.join("keyboard.luau"), "bridge.on.options(function(options) end)\n").unwrap();
            let problems = check(&luau, &folder).unwrap().check.problems;
            assert!(problems.iter().any(|p| p.starts_with("keyboard.luau:1:")), "{problems:?}");
        }
        std::fs::remove_dir_all(&folder).unwrap();
    }

    #[test]
    fn the_slang_api_comes_with_its_licence() {
        let [_, (_, licence)] = API_FILES;
        assert!(licence.contains("Copyright 2020 Mark Jarzynski & Marc Olano") && licence.contains("Permission is hereby granted"));
        assert!(API_MODULE.contains("LICENSE.pcg3d"));
    }
}
