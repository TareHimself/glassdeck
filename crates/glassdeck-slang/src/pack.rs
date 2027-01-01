//! `glassdeck pack` for a canvas folder (`manifest.json`, `canvas.slang` and its optional scripts) or a
//! shader effect's (`effect.slang` in place of `canvas.slang`), checked and packed as they are.

use std::fs;
use std::path::Path;

use anyhow::{Context, Result, bail};
use glassdeck_luau::options::{KeySetConfig, KeySetScript, OptionsScript, Panel};
use glassdeck_luau_check::{LuauChecker, LuauFile, TypeProblem};
use glassdeck_package::{
    ArmCode, BRIDGE_SCRIPT, CONFIG_SCRIPT, Canvas, EFFECT_SOURCE, EffectArmCode, EffectDetails, EffectProgram, EffectSource, CanvasSource, Content, Deck, DeckManifest, Kind, ApiVersion, PackageType, Pass, ScriptFile, check_api, pack_folder,
    unpromised,
};

use crate::canvas::{CanvasShape, FRAGMENT_ENTRY};
use crate::effect::EffectShape;
use crate::compile::Compilers;
use crate::warning::Warning;
use crate::types::{HalfTypes, ResourceProblem, ScriptTypes, sub_layers_of};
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
pub fn pack_canvas(compilers: &Compilers, luau: &LuauChecker, folder: &Path, out: &Path, warnings: &mut Vec<Warning>) -> Result<Deck> {
    let manifest = DeckManifest::read(folder)?.0;
    check_api(manifest.api)?;
    if !matches!(manifest.manifest()?.kind, Kind::Background(Content::Canvas(_))) {
        bail!("a canvas's manifest.json must have \"type\": \"background\" and \"details\": {{ \"content\": \"canvas\" }}");
    }
    let source_path = folder.join(CANVAS_SOURCE);
    let shader = fs::read_to_string(&source_path).with_context(|| format!("reading {}", source_path.display()))?;
    let scripts = ScriptSources::read(folder)?;
    let path = source_path.to_string_lossy();
    let sources = scripts.with_shader(&shader, &path);

    let types = canvas_types(&compilers.slang, &sources)?;
    compilers.arm(&sources.source(), warnings)?;
    warnings.extend(refuse_problems("canvas", manifest.api, &canvas_problems(luau, &types, &sources)?)?);

    Ok(pack_folder(folder, out)?)
}

/// Its shader has to compile for GL, and its scripts type-check, as for a canvas.
pub fn pack_shader_effect(compilers: &Compilers, luau: &LuauChecker, folder: &Path, out: &Path, warnings: &mut Vec<Warning>) -> Result<Deck> {
    let manifest = DeckManifest::read(folder)?.0;
    check_api(manifest.api)?;
    if !matches!(manifest.manifest()?.kind, Kind::Effect(EffectDetails { program: EffectProgram::Shader, .. })) {
        bail!("a shader effect's manifest.json must have \"type\": \"effect\" and \"details\": {{ \"program\": \"shader\" }}");
    }
    let source_path = folder.join(EFFECT_SOURCE);
    let shader = fs::read_to_string(&source_path).with_context(|| format!("reading {}", source_path.display()))?;
    let scripts = ScriptSources::read(folder)?;
    let path = source_path.to_string_lossy();
    let sources = scripts.with_shader(&shader, &path);
    let types = shader_effect_types(&compilers.slang, &sources)?;
    compilers.effect_arm(&EffectSource { shader: shader.clone(), scripted: sources.keyboard.is_some() }, warnings)?;
    warnings.extend(refuse_problems("effect", manifest.api, &canvas_problems(luau, &types, &sources)?)?);
    Ok(pack_folder(folder, out)?)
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

fn check_scripts(luau: &LuauChecker, types: &ScriptTypes, bridge: Option<&str>, scripts: &[(ScriptFile, Option<&str>)]) -> Result<ScriptCheck> {
    let in_bridge = |p: &glassdeck_messages::Problem| TypeProblem { file: BRIDGE_SCRIPT.to_owned(), line: p.line, column: p.column, message: p.message.clone() };
    let mut problems: Vec<TypeProblem> = types.bridge_problems().iter().map(in_bridge).collect();
    let mut checked: Vec<&'static str> = bridge.iter().map(|_| BRIDGE_SCRIPT).collect();
    for &(script, text) in scripts {
        if let Some(text) = text {
            problems.extend(luau.check(&types.definitions(script), LuauFile { name: script.name(), text })?);
            checked.push(script.name());
        }
    }
    Ok(ScriptCheck { problems, resources: Vec::new(), checked })
}

/// The types are this API's, so something made for an older one can have problems and still work.
fn refuse_problems(what: &str, api: Option<ApiVersion>, check: &ScriptCheck) -> Result<Option<Warning>> {
    if check.is_clean() {
        return Ok(None);
    }
    let problems = format!("the {what}'s scripts have type errors:\n  {}", check.lines().join("\n  "));
    let Some(made_for) = unpromised(api) else { bail!(problems) };
    Ok(Some(Warning::OlderApi { made_for, problems }))
}

/// Fails with every problem a package's scripts have, unless it's made for an older API. Then they're a warning.
pub fn check_package_scripts(luau: &LuauChecker, folder: &Path) -> Result<Option<Warning>> {
    let (deck, _) = DeckManifest::read(folder)?;
    let checked = match deck.kind {
        PackageType::Effect => effect_problems(luau, folder)?,
        PackageType::KeySet => key_set_problems(luau, folder)?,
        PackageType::Controller => controller_problems(luau, folder)?,
        PackageType::Layer => layer_problems(luau, folder)?,
        PackageType::Widget | PackageType::Background => widget_problems(luau, folder)?,
    };
    refuse_problems(deck.kind.as_str(), deck.api, &checked.check)
}

/// What type-checking scripts found, and the scripts it checked.
pub struct ScriptCheck {
    pub problems: Vec<TypeProblem>,
    pub resources: Vec<ResourceProblem>,
    pub checked: Vec<&'static str>,
}

impl ScriptCheck {
    pub fn is_clean(&self) -> bool {
        self.problems.is_empty() && self.resources.is_empty()
    }

    /// Each problem as text, for an editor or a terminal.
    pub fn lines(&self) -> Vec<String> {
        self.problems.iter().map(ToString::to_string).chain(self.resources.iter().map(ToString::to_string)).collect()
    }
}

/// What checking a widget's or key effect's scripts found, and the types it checked them with.
pub struct CheckedScripts {
    pub check: ScriptCheck,
    pub types: ScriptTypes,
}

/// Compiles a canvas folder's shader, then type-checks its scripts. A shader that doesn't compile is an error.
pub fn canvas_folder_problems(slang: &Slang, luau: &LuauChecker, folder: &Path) -> Result<CheckedScripts> {
    shader_folder_problems(luau, folder, CANVAS_SOURCE, |sources| Ok(compile_canvas(slang, sources)?.types))
}

/// As `canvas_folder_problems`, for a shader effect.
pub fn shader_effect_folder_problems(slang: &Slang, luau: &LuauChecker, folder: &Path) -> Result<CheckedScripts> {
    shader_folder_problems(luau, folder, EFFECT_SOURCE, |sources| Ok(compile_shader_effect(slang, sources)?.types))
}

fn shader_folder_problems(luau: &LuauChecker, folder: &Path, source: &str, compile: impl FnOnce(&CanvasSources) -> Result<ScriptTypes>) -> Result<CheckedScripts> {
    let path = folder.join(source);
    let shader = fs::read_to_string(&path).with_context(|| format!("reading {}", path.display()))?;
    let scripts = ScriptSources::read(folder)?;
    let sources = scripts.with_shader(&shader, source);
    let types = compile(&sources)?;
    Ok(CheckedScripts { check: canvas_problems(luau, &types, &sources)?, types })
}

/// Type-checks each of a widget's scripts, unless blank.
pub fn widget_problems(luau: &LuauChecker, folder: &Path) -> Result<CheckedScripts> {
    scripted_problems(luau, folder, ScriptTypes::widget)
}

/// As `widget_problems`, for a key effect, whose `keyboard.luau` is typed as an effect's.
pub fn effect_problems(luau: &LuauChecker, folder: &Path) -> Result<CheckedScripts> {
    scripted_problems(luau, folder, ScriptTypes::effect)
}

/// As `widget_problems`, for a key set, whose `config.luau` declares its actions and their options.
pub fn key_set_problems(luau: &LuauChecker, folder: &Path) -> Result<CheckedScripts> {
    let scripts = ScriptSources::read(folder)?;
    let config = actions_config(&scripts)?;
    let types = ScriptTypes::key_set(config.panel.definitions(), config.action_definitions("OldKeySet"), scripts.halves(), folder);
    let mut check = check_scripts(
        luau,
        &types,
        scripts.bridge.as_deref(),
        &[(ScriptFile::Keyboard, scripts.keyboard.as_deref()), (ScriptFile::Options, scripts.options.as_deref())],
    )?;
    check.resources.extend_from_slice(types.resource_problems());
    Ok(CheckedScripts { check, types })
}

/// As `widget_problems`, for a layer, whose `config.luau` declares its own actions and `keyboard.luau`
/// switches its sub-layers.
pub fn layer_problems(luau: &LuauChecker, folder: &Path) -> Result<CheckedScripts> {
    let scripts = ScriptSources::read(folder)?;
    let config = actions_config(&scripts)?;
    config.check_for_layer().context(CONFIG_SCRIPT)?;
    let types = ScriptTypes::layer(config.action_definitions("Layer"), &sub_layers_of(folder)?, scripts.halves(), folder);
    every_script_checked(luau, types, &scripts)
}

/// What a key set's or layer's `config.luau` declares.
fn actions_config(scripts: &ScriptSources) -> Result<KeySetConfig> {
    match &scripts.options {
        Some(options) => KeySetScript::new(options).first_pass(),
        None => Ok(KeySetConfig { panel: Panel { items: Vec::new() }, actions: Vec::new() }),
    }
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
    every_script_checked(luau, types_of(panel.definitions(), scripts.halves(), folder), &scripts)
}

fn every_script_checked(luau: &LuauChecker, types: ScriptTypes, scripts: &ScriptSources) -> Result<CheckedScripts> {
    let mut check = check_scripts(
        luau,
        &types,
        scripts.bridge.as_deref(),
        &[(ScriptFile::Keyboard, scripts.keyboard.as_deref()), (ScriptFile::Options, scripts.options.as_deref()), (ScriptFile::Host, scripts.host.as_deref())],
    )?;
    check.resources.extend_from_slice(types.resource_problems());
    Ok(CheckedScripts { check, types })
}

#[cfg(test)]
mod tests {
    use super::*;
    use glassdeck_package::HOST_SCRIPT;

    #[test]
    fn type_problems_only_stop_a_package_thats_promised_to_work() {
        let check = |problems| ScriptCheck { problems, resources: Vec::new(), checked: Vec::new() };
        let wrong = check(vec![TypeProblem { file: "keyboard.luau".into(), line: 1, column: 1, message: "no".into() }]);
        let older = ApiVersion::parse("0.1.0").unwrap();
        assert!(refuse_problems("canvas", Some(glassdeck_package::API), &wrong).is_err());
        assert!(refuse_problems("canvas", Some(older), &wrong).unwrap().is_some());
        assert!(refuse_problems("canvas", Some(glassdeck_package::API), &check(Vec::new())).unwrap().is_none());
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
            checked.check.problems.into_iter().filter(|p| matches!(p.file.as_str(), "host.luau" | "config.luau")).collect::<Vec<_>>()
        };

        write(CONFIG_SCRIPT, "option('city', field.text('London'))\nsecret('token', 'API token')\nlocal function never() return current.token end\n");
        let refused = widget_problems(&luau, &folder).err().expect("refused without host.luau").to_string();
        assert!(refused.contains("only host.luau can read secrets"), "{refused}");

        write(HOST_SCRIPT, "script.on_options(function(options)\n  local token: string? = options.token\n  local city: string = options.city\nend)\n");
        let problems = script_problems();
        assert!(problems.len() == 1 && (problems[0].file.as_str(), problems[0].line) == ("config.luau", 3), "only current.token is wrong: {problems:?}");

        write(CONFIG_SCRIPT, "option('city', field.text('London'))\nsecret('token', 'API token')\n");
        assert_eq!(script_problems(), []);
        write(HOST_SCRIPT, "script.on_options(function(options) local token: string = options.token end)\n");
        assert_eq!(script_problems().len(), 1, "a secret is nil until it's set");
        std::fs::remove_dir_all(&folder).unwrap();
    }

    #[test]
    #[ignore = "needs the native libraries in GLASSDECK_NATIVE or target/native"]
    fn a_key_sets_actions_are_typed_from_its_config() {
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
            "option('accent', field.color(color.hex('#6aa8ff')))\naction('record', 'Record', { prevents_default = true })\naction('scene', 'Scene', nil, function()\n  option('number', field.number(1):min(1):max(12))\n  local n: number = current.number\nend)\n",
        );
        let keyboard = |text: &str| {
            let checked = key_set_problems(&luau, &folder).unwrap();
            assert_eq!(checked.check.problems, [], "config.luau");
            luau.check(&checked.types.definitions(ScriptFile::Keyboard), LuauFile { name: "keyboard.luau", text }).unwrap()
        };
        let good = "script.on_options(function(options: Current) local accent: Color = options.accent end)\n\
            script.actions.scene.on_pressed(function(key: SceneKey) local n: number = key.options.number; keyboard.send(keyboard.keys.F13); keyboard.send(key.id) end)\n\
            script.actions.scene.on_draw(function(key: SceneKey, ui: Ui) key.redraw() end)\n\
            script.actions.record.on_released(function(key: RecordKey) script.redraw() end)\n";
        assert_eq!(keyboard(good), []);
        let problems = keyboard("script.actions.rewind.on_pressed(function() end)\nscript.actions.scene.on_pressed(function(key: SceneKey) local s: string = key.options.number end)\n");
        assert_eq!(problems.len(), 2, "{problems:?}");
        let wrong = [
            ("keyboard.send(keyboard.keys.PlayPuase)", "PlayPuase"),
            ("keyboard.send('KC_F13')", "KC_F13"),
            ("keyboard.send(keyboard.keys.LeftFn)", "LeftFn"),
            ("script.send('KC_F13')", "script.send is now keyboard.send"),
            ("script.keys.scene.on_pressed(function() end)", "ScriptKeysIsNowScriptActions"),
        ];
        for (line, says) in wrong {
            let problems = keyboard(line);
            assert!(problems.len() == 1 && problems[0].message.contains(says) && problems[0].message.len() < 400, "{line}: {problems:?}");
        }
        write(CONFIG_SCRIPT, "key('record', 'Record')\n");
        let old = format!("{:#}", key_set_problems(&luau, &folder).err().unwrap());
        assert!(old.contains("key(...) is now action(...)"), "{old}");
        std::fs::remove_dir_all(&folder).unwrap();
    }

    const LAYER_MANIFEST: &str = r#"{ "format": 1, "api": "0.3.0", "id": "local.user.game", "title": "Game", "version": "1.0.0", "type": "layer", "details": { "format": 1, "sub_layers": [
        { "name": "binds", "type": "dynamic", "on_by_default": true }, { "name": "combat", "type": "fixed", "on_by_default": false, "slots": {} } ] } }"#;

    #[test]
    #[ignore = "needs the native libraries in GLASSDECK_NATIVE or target/native"]
    fn a_layers_sub_layers_and_actions_are_typed_by_name() {
        let luau = LuauChecker::load(&crate::test_native()).unwrap();
        let folder = std::env::temp_dir().join(format!("glassdeck-layer-types-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let write = |name: &str, text: &str| std::fs::write(folder.join(name), text).unwrap();
        write(glassdeck_package::MANIFEST, LAYER_MANIFEST);
        write(CONFIG_SCRIPT, "action('label', 'Label', { prevents_default = true }, function() option('text', field.text('')) end)\n");
        write(glassdeck_package::BRIDGE_SCRIPT, "export type state = KeyboardState<{ mode: string }>\nexport type binds = KeyboardState<{ { key: string, label: string } }>\n");
        let problems = |text: &str| {
            write(glassdeck_package::KEYBOARD_SCRIPT, text);
            layer_problems(&luau, &folder).unwrap().check.problems
        };
        let good = r#"
            bridge.on_state(function(s) sublayers.combat:set_active(s.mode == "combat") end)
            bridge.on_binds(function(binds)
                local keys = {}
                for _, bind in binds do
                    keys[bind.key] = { id = "label", options = { text = bind.label } }
                end
                sublayers.binds:set_keys(keys)
            end)
            sublayers.binds:set_keys({ F7 = { id = "label" }, N = { id = "label", options = { text = "Gear" } } })
            sublayers.binds:set_keys({})
            script.actions.label.on_pressed(function(key: LabelKey) print(key.options.text, sublayers.combat.active) end)
            script.on_unload(function() keyboard.send(keyboard.keys.F13) end)
        "#;
        assert_eq!(problems(good), []);
        for (wrong, says) in [
            ("sublayers.combt:set_active(true)", "combt"),
            ("sublayers.combat:set_keys({})", "set_keys"),
            ("sublayers.combat:set_active('yes')", "boolean"),
            ("sublayers.binds:set_keys(3)", "LayerKey"),
            ("script.actions.lable.on_pressed(function() end)", "lable"),
        ] {
            let problems = problems(wrong);
            assert!(problems.len() == 1 && (problems[0].file.as_str(), problems[0].line) == ("keyboard.luau", 1) && problems[0].message.contains(says), "{wrong}: {problems:?}");
        }
        write(CONFIG_SCRIPT, "option('speed', field.number(1))\n");
        let refused = format!("{:#}", layer_problems(&luau, &folder).err().unwrap());
        assert!(refused.contains("the option speed is outside an action"), "{refused}");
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
            assert_eq!(checked.check.problems, [], "{name}");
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
    #[ignore = "needs the native libraries in GLASSDECK_NATIVE or target/native"]
    fn options_built_as_a_variable_are_accepted() {
        let luau = LuauChecker::load(&crate::test_native()).unwrap();
        let folder = std::env::temp_dir().join(format!("glassdeck-option-types-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let text = "script.on_draw(function(ui: Ui)\n  local padding = { top = 1, bottom = 1, left = 2, right = 2 }\n  local card = { padding = padding, fill = color.hex('#ffffff'), radius = 4 }\n  ui:row(card, function() end)\nend)\n";
        std::fs::write(folder.join("keyboard.luau"), text).unwrap();
        assert_eq!(widget_problems(&luau, &folder).unwrap().check.problems, []);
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
        std::fs::write(folder.join(glassdeck_package::MANIFEST), LAYER_MANIFEST).unwrap();
        for check in [widget_problems, effect_problems, key_set_problems, layer_problems, controller_problems] {
            std::fs::write(folder.join("keyboard.luau"), "local started: number = os.time()\n").unwrap();
            assert_eq!(check(&luau, &folder).unwrap().check.problems, []);
            std::fs::write(folder.join("keyboard.luau"), "bridge.on.options(function(options) end)\n").unwrap();
            let problems = check(&luau, &folder).unwrap().check.problems;
            assert!(problems.iter().any(|p| (p.file.as_str(), p.line) == ("keyboard.luau", 1)), "{problems:?}");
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
