//! What each of a package's scripts is typed by. The checks and the app's language servers share it.

use std::collections::HashMap;
use std::fmt;
use std::path::Path;
use std::sync::LazyLock;

use anyhow::{Result, bail};
use glassdeck_luau::keyboard::key_id_definitions;
use glassdeck_luau::options::Panel;
use glassdeck_luau::standard::Standard;
use glassdeck_luau_check::LuauFile;
use glassdeck_luau_check::definitions::{self, Made, ScriptApi, TypeSource};
use glassdeck_messages::{Half, Problem};
use glassdeck_key_layers::details::{SubLayer, SubLayerKeys};
use glassdeck_package::{DeckManifest, EFFECT_SOURCE, Kind, PackageError, PackageProblem, PackageType, ResourceKind, ResourceProblem as NameMistake, ResourceTree, ScriptFile, SpriteFile, SpriteProblem, folder_resources, resource_definitions, sprite_note};

use crate::pack::ScriptSources;

static STANDARD: LazyLock<String> = LazyLock::new(|| Standard::All.definitions());
static REPEATABLE: LazyLock<String> = LazyLock::new(|| Standard::Repeatable.definitions());
static KEY_IDS: LazyLock<String> = LazyLock::new(key_id_definitions);

/// A background's: it has no files of its own.
const NO_RESOURCES: &str = "export type KeyboardResources = {}\nexport type HostResources = {}\n";
const NO_KEYBOARD_OPTIONS: &str = "declare extern type OptionsEvent with\nend\n";
const ANY_INPUTS: &str = "declare inputs: any\n";
const ANY_OPTIONS: &str = "export type Options = any\n\nexport type Changed = any\n\nexport type Current = any\n\nexport type CurrentChanged = any\n";
const ANY_ACTIONS: &str = "declare extern type KeySetScript extends OldKeySet with\n    actions: any\nend\n\ndeclare script: KeySetScript\n";
const ANY_LAYER_ACTIONS: &str = "declare extern type KeySetScript extends Layer with\n    actions: any\nend\n\ndeclare script: KeySetScript\n";

/// Which API a package's `keyboard.luau` gets, with a canvas's or shader effect's inputs.
#[derive(Clone, Debug, PartialEq, Eq)]
enum KeyboardApi {
    Widget,
    KeySet { actions: String },
    Layer { actions: String, sub_layers: String },
    Controller,
    ScriptEffect,
    Canvas { inputs: String },
    ShaderEffect { inputs: String },
}

impl KeyboardApi {
    fn api(&self) -> ScriptApi {
        match self {
            KeyboardApi::Widget => ScriptApi::Widget,
            KeyboardApi::KeySet { .. } => ScriptApi::KeySet,
            KeyboardApi::Layer { .. } => ScriptApi::Layer,
            KeyboardApi::Controller => ScriptApi::Controller,
            KeyboardApi::ScriptEffect => ScriptApi::ScriptEffect,
            KeyboardApi::Canvas { .. } => ScriptApi::Canvas,
            KeyboardApi::ShaderEffect { .. } => ScriptApi::ShaderEffect,
        }
    }

    fn inputs(&self) -> Option<&str> {
        match self {
            KeyboardApi::Canvas { inputs } | KeyboardApi::ShaderEffect { inputs } => Some(inputs),
            KeyboardApi::Widget | KeyboardApi::KeySet { .. } | KeyboardApi::Layer { .. } | KeyboardApi::Controller | KeyboardApi::ScriptEffect => None,
        }
    }

    fn sub_layers(&self) -> Option<&str> {
        match self {
            KeyboardApi::Layer { sub_layers, .. } => Some(sub_layers),
            _ => None,
        }
    }

    fn actions(&self) -> Option<&str> {
        match self {
            KeyboardApi::KeySet { actions } | KeyboardApi::Layer { actions, .. } => Some(actions),
            _ => None,
        }
    }
}

/// `sub-layers.d.luau`: `sublayers`, with a field for each, where only a dynamic one has `set_keys`.
fn sub_layer_definitions(sub_layers: &[SubLayer]) -> String {
    let fields = sub_layers.iter().map(|SubLayer { name, keys, .. }| match keys {
        SubLayerKeys::Fixed(_) => format!("    {name}: SubLayer\n"),
        SubLayerKeys::Dynamic => format!("    {name}: DynamicSubLayer\n"),
    });
    format!("declare extern type SubLayers with\n{}end\n\n-- The layer's sub-layers, by the names the layer gives them.\ndeclare sublayers: SubLayers\n", fields.collect::<String>())
}

/// The sub-layers a layer's manifest has now.
pub(crate) fn sub_layers_of(folder: &Path) -> Result<Vec<SubLayer>> {
    let (deck, _) = DeckManifest::read(folder)?;
    let Kind::Layer(details) = deck.manifest()?.kind else { bail!("{} isn't a layer", folder.display()) };
    Ok(details.sub_layers().to_vec())
}

/// What each half's script hears: `bridge.luau`'s messages, and on the keyboard `script.on_options` if
/// there are options. Also what's wrong with `bridge.luau`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HalfTypes {
    keyboard_messages: String,
    host_messages: String,
    keyboard_options: &'static str,
    bridge_problems: Vec<Problem>,
}

impl HalfTypes {
    /// There are no messages without a `bridge.luau`, or if it has problems. Each script is None if it's
    /// missing or blank.
    pub fn of(bridge: Option<&str>, options: Option<&str>) -> Self {
        let (messages, bridge_problems) = match bridge.map(glassdeck_messages::parse) {
            Some(Ok(messages)) => (messages, Vec::new()),
            Some(Err(problems)) => (Default::default(), problems),
            None => (Default::default(), Vec::new()),
        };
        Self {
            keyboard_messages: glassdeck_messages::definitions(&messages, Half::Keyboard),
            host_messages: glassdeck_messages::definitions(&messages, Half::Host),
            keyboard_options: if options.is_some() { definitions::KEYBOARD_OPTIONS } else { NO_KEYBOARD_OPTIONS },
            bridge_problems,
        }
    }

    pub fn bridge_problems(&self) -> &[Problem] {
        &self.bridge_problems
    }
}

/// The types made from one package, kept in memory. The API's are built in.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ScriptTypes {
    keyboard: KeyboardApi,
    options: String,
    halves: HalfTypes,
    resources: ResourceTypes,
}

impl ScriptTypes {
    pub(crate) fn canvas(inputs: String, options: String, halves: HalfTypes) -> Self {
        Self { keyboard: KeyboardApi::Canvas { inputs }, options, halves, resources: ResourceTypes::none() }
    }

    pub(crate) fn shader_effect(inputs: String, options: String, halves: HalfTypes) -> Self {
        Self { keyboard: KeyboardApi::ShaderEffect { inputs }, options, halves, resources: ResourceTypes::none() }
    }

    pub(crate) fn widget(options: String, halves: HalfTypes, folder: &Path) -> Self {
        Self { keyboard: KeyboardApi::Widget, options, halves, resources: ResourceTypes::read(folder) }
    }

    /// `actions`: `key-set-actions.d.luau`, from its `config.luau`.
    pub(crate) fn key_set(options: String, actions: String, halves: HalfTypes, folder: &Path) -> Self {
        Self { keyboard: KeyboardApi::KeySet { actions }, options, halves, resources: ResourceTypes::read(folder) }
    }

    /// `actions` as a key set's, from its `config.luau`. A layer has no options of its own.
    pub(crate) fn layer(actions: String, sub_layers: &[SubLayer], halves: HalfTypes, folder: &Path) -> Self {
        let keyboard = KeyboardApi::Layer { actions, sub_layers: sub_layer_definitions(sub_layers) };
        Self { keyboard, options: Panel { items: Vec::new() }.definitions(), halves, resources: ResourceTypes::read(folder) }
    }

    pub(crate) fn controller(options: String, halves: HalfTypes, folder: &Path) -> Self {
        Self { keyboard: KeyboardApi::Controller, options, halves, resources: ResourceTypes::read(folder) }
    }

    pub(crate) fn effect(options: String, halves: HalfTypes, folder: &Path) -> Self {
        Self { keyboard: KeyboardApi::ScriptEffect, options, halves, resources: ResourceTypes::read(folder) }
    }

    /// For a package that hasn't worked yet: its inputs and options can be anything, so using them
    /// isn't an error.
    pub fn untyped(package: PackageType, folder: &Path) -> Result<Self> {
        let halves = ScriptSources::read(folder)?.halves();
        Ok(match package {
            PackageType::Widget => Self::widget(ANY_OPTIONS.into(), halves, folder),
            PackageType::KeySet => Self::key_set(ANY_OPTIONS.into(), ANY_ACTIONS.into(), halves, folder),
            PackageType::Controller => Self::controller(ANY_OPTIONS.into(), halves, folder),
            PackageType::Effect if folder.join(EFFECT_SOURCE).is_file() => Self::shader_effect(ANY_INPUTS.into(), ANY_OPTIONS.into(), halves),
            PackageType::Effect => Self::effect(ANY_OPTIONS.into(), halves, folder),
            PackageType::Layer => Self::layer(ANY_LAYER_ACTIONS.into(), &sub_layers_of(folder)?, halves, folder),
            PackageType::Background => Self::canvas(ANY_INPUTS.into(), ANY_OPTIONS.into(), halves),
        })
    }

    pub fn with_halves(self, halves: HalfTypes) -> Self {
        Self { halves, ..self }
    }

    /// With its `assets/` and sub-layers as they are now. While a layer's manifest is broken, it keeps the sub-layers it had.
    pub fn with_files(self, folder: &Path) -> Self {
        let keyboard = match self.keyboard {
            KeyboardApi::Canvas { .. } | KeyboardApi::ShaderEffect { .. } => return self,
            KeyboardApi::Layer { actions, sub_layers } => {
                let sub_layers = sub_layers_of(folder).map_or(sub_layers, |now| sub_layer_definitions(&now));
                KeyboardApi::Layer { actions, sub_layers }
            }
            other @ (KeyboardApi::Widget | KeyboardApi::KeySet { .. } | KeyboardApi::Controller | KeyboardApi::ScriptEffect) => other,
        };
        Self { keyboard, resources: ResourceTypes::read(folder), ..self }
    }

    pub fn bridge_problems(&self) -> &[Problem] {
        self.halves.bridge_problems()
    }

    /// What kept its `script.resources` from being typed in full.
    pub fn resource_problems(&self) -> &[ResourceProblem] {
        &self.resources.problems
    }

    /// In the order they have to load, as later ones use types from earlier ones.
    pub fn definitions(&self, script: ScriptFile) -> Vec<LuauFile<'_>> {
        let api = match script {
            ScriptFile::Keyboard => self.keyboard.api(),
            ScriptFile::Host if self.keyboard.sub_layers().is_some() => ScriptApi::LayerHost,
            ScriptFile::Host => ScriptApi::Host,
            ScriptFile::Options if self.keyboard.actions().is_some() => ScriptApi::KeySetOptions,
            ScriptFile::Options => ScriptApi::Options,
            ScriptFile::Bridge => ScriptApi::Bridge,
        };
        api.files().into_iter().map(|file| LuauFile { name: file.name, text: self.text(file.source) }).collect()
    }

    fn text(&self, source: TypeSource) -> &str {
        match source {
            TypeSource::Api(text) | TypeSource::Plain(text) => text,
            TypeSource::KeyboardOptions => self.halves.keyboard_options,
            TypeSource::Made(Made::Standard) => &STANDARD,
            TypeSource::Made(Made::RepeatableStandard) => &REPEATABLE,
            TypeSource::Made(Made::Options) => &self.options,
            TypeSource::Made(Made::KeyboardBridge) => &self.halves.keyboard_messages,
            TypeSource::Made(Made::HostBridge) => &self.halves.host_messages,
            TypeSource::Made(Made::Resources) => &self.resources.definitions,
            TypeSource::Made(Made::Inputs) => self.keyboard.inputs().expect("only a canvas's or shader effect's keyboard.luau has inputs"),
            TypeSource::Made(Made::KeyIds) => &KEY_IDS,
            TypeSource::Made(Made::KeySetActions) => self.keyboard.actions().expect("only a key set's or layer's keyboard.luau has actions"),
            TypeSource::Made(Made::SubLayers) => self.keyboard.sub_layers().expect("only a layer's keyboard.luau has sub-layers"),
        }
    }
}

/// A file or folder under `assets/` that keeps a half's `script.resources` from being typed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ResourceProblem {
    /// From the package's folder, such as `assets/keyboard/sparkle.sprite.json`
    pub file: String,
    pub mistake: ResourceMistake,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ResourceMistake {
    /// A name or folder that can't be used
    Name(NameMistake),
    Sprite(SpriteProblem),
    /// A file or folder that couldn't be read, in the system's words
    Unreadable(String),
}

impl From<PackageError> for ResourceMistake {
    fn from(error: PackageError) -> Self {
        match *error.problem {
            PackageProblem::Resource(problem) => Self::Name(problem),
            PackageProblem::Sprite(problem) => Self::Sprite(problem),
            _ => Self::Unreadable(error.to_string()),
        }
    }
}

impl fmt::Display for ResourceMistake {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Name(problem) => problem.fmt(f),
            Self::Sprite(problem) => problem.fmt(f),
            Self::Unreadable(message) => f.write_str(message),
        }
    }
}

impl fmt::Display for ResourceProblem {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: {}", self.file, self.mistake)
    }
}

/// What keeps a half's `script.resources` from being typed, such as two files with one key.
pub fn resource_problems(folder: &Path) -> Vec<ResourceProblem> {
    ResourceTypes::read(folder).problems
}

/// A package's `script.resources` types, and the problems that kept a half's tree empty or a sprite's
/// type without its frames, size and length.
#[derive(Clone, Debug, PartialEq, Eq)]
struct ResourceTypes {
    definitions: String,
    problems: Vec<ResourceProblem>,
}

impl ResourceTypes {
    fn none() -> Self {
        Self { definitions: NO_RESOURCES.into(), problems: Vec::new() }
    }

    /// From the folder's `assets/`.
    fn read(folder: &Path) -> Self {
        let mut problems = Vec::new();
        let resources = folder_resources(folder).unwrap_or_else(|e| {
            problems.push(ResourceProblem { file: "assets".to_owned(), mistake: e.into() });
            Vec::new()
        });
        let mut tree = |kind: ResourceKind| {
            ResourceTree::of(resources.iter().filter(|r| r.kind == kind).map(|r| &r.name)).unwrap_or_else(|e| {
                problems.push(ResourceProblem { file: format!("assets/{}", kind.folder()), mistake: ResourceMistake::Name(e) });
                ResourceTree::default()
            })
        };
        let (keyboard, host) = (tree(ResourceKind::Keyboard), tree(ResourceKind::Host));
        let mut notes = HashMap::new();
        for sheet in resources.iter().filter(|r| matches!(SpriteFile::of(r.name.as_str()), Some(SpriteFile::Sheet { .. }))) {
            match sprite_note(folder, sheet) {
                Ok(note) => {
                    notes.insert(sheet.clone(), note);
                }
                Err(e) => problems.push(ResourceProblem { file: sheet.to_string(), mistake: e.into() }),
            }
        }
        let definitions = resource_definitions(&keyboard, &host, &|resource| notes.get(resource).cloned());
        Self { definitions, problems }
    }
}

#[cfg(test)]
mod tests {
    use std::fs;

    use super::*;

    #[test]
    fn an_effect_with_a_shader_gets_the_shader_script_api_before_it_compiles() {
        let folder = std::env::temp_dir().join(format!("glassdeck-untyped-effect-{}", std::process::id()));
        fs::create_dir_all(&folder).unwrap();
        let names = |folder: &Path| ScriptTypes::untyped(PackageType::Effect, folder).unwrap().definitions(ScriptFile::Keyboard).iter().map(|f| f.name.to_owned()).collect::<Vec<_>>();
        assert!(names(&folder).contains(&"script-effect.d.luau".to_owned()));
        fs::write(folder.join(EFFECT_SOURCE), "").unwrap();
        assert!(names(&folder).contains(&"shader-effect.d.luau".to_owned()));
        fs::remove_dir_all(&folder).unwrap();
    }

    #[test]
    fn a_sprite_that_cant_be_read_is_a_problem() {
        let folder = std::env::temp_dir().join(format!("glassdeck-broken-sprite-{}", std::process::id()));
        fs::create_dir_all(folder.join("assets/keyboard")).unwrap();
        fs::write(folder.join("assets/keyboard/sparkle.sprite.json"), "{").unwrap();
        let types = ScriptTypes::untyped(PackageType::Widget, &folder).unwrap();
        let problems = resource_problems(&folder);
        fs::remove_dir_all(&folder).unwrap();
        assert_eq!(types.resource_problems(), problems);
        assert!(matches!(&problems[..], [problem] if problem.file == "assets/keyboard/sparkle.sprite.json"), "{problems:?}");
    }

    #[test]
    fn bridge_problems_come_with_the_types_they_leave_empty() {
        assert!(!HalfTypes::of(Some("export type city = Nothing<string>"), None).bridge_problems().is_empty());
        assert!(HalfTypes::of(Some("export type city = HostEvent<string>"), None).bridge_problems().is_empty());
        assert!(HalfTypes::of(None, None).bridge_problems().is_empty());
    }

    #[test]
    fn a_widgets_files_are_typed_and_a_canvas_has_none() {
        let folder = std::env::temp_dir().join(format!("glassdeck-types-{}", std::process::id()));
        fs::create_dir_all(folder.join("assets/keyboard/icons")).unwrap();
        let widget = ScriptTypes::untyped(PackageType::Widget, &folder).unwrap();
        fs::write(folder.join("assets/keyboard/icons/partly-cloudy.svg"), "<svg/>").unwrap();
        let text = |types: &ScriptTypes| types.definitions(ScriptFile::Keyboard).iter().map(|f| f.text).collect::<String>();
        assert!(!text(&widget).contains("partly_cloudy"));
        assert!(text(&widget.with_files(&folder)).contains("partly_cloudy: Resource"));

        let canvas = ScriptTypes::untyped(PackageType::Background, &folder).unwrap();
        assert_eq!(canvas.clone().with_files(&folder), canvas);
        fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    #[ignore = "needs the native libraries in GLASSDECK_NATIVE or target/native"]
    fn each_kind_of_keyboard_script_has_its_parts_and_nothing_else() {
        const ALL: &[&str] = &["widget", "script effect", "shader effect", "canvas"];
        const WITH_KEYS: &[&str] = &["script effect", "shader effect", "canvas"];
        const DRAWN: &[&str] = &["widget", "script effect"];
        const SHADED: &[&str] = &["shader effect", "canvas"];
        let luau = glassdeck_luau_check::LuauChecker::load(&crate::test_native()).unwrap();
        let halves = HalfTypes::of(None, None);
        let folder = Path::new("no-such-folder");
        let kinds = [
            ("widget", ScriptTypes::widget(ANY_OPTIONS.into(), halves.clone(), folder)),
            ("script effect", ScriptTypes::effect(ANY_OPTIONS.into(), halves.clone(), folder)),
            ("shader effect", ScriptTypes::shader_effect(ANY_INPUTS.into(), ANY_OPTIONS.into(), halves.clone())),
            ("canvas", ScriptTypes::canvas(ANY_INPUTS.into(), ANY_OPTIONS.into(), halves)),
        ];
        let table: &[(&str, &[&str])] = &[
            ("script.every(1, function() end)", ALL),
            ("print(system.cpu())", ALL),
            ("print(drift(1, vector.zero, vector.one, vector.one))", ALL),
            ("bridge.on_nothing = nil", &[]),
            ("print(script.keys[1].center)", WITH_KEYS),
            ("script.on_key(function(key, down) print(key.index, down) end)", WITH_KEYS),
            ("print(host.bridge)", &["widget"]),
            ("print(live.resource('photo'))", &["widget"]),
            ("script.on_draw(function(ui) end)", &["widget"]),
            ("script.redraw()", &["widget"]),
            ("script.on_draw_press(function(ui, press) print(press.age) end)", &["script effect"]),
            ("print(script.resources)", DRAWN),
            ("print(path.svg('M0 0 L1 1'))", DRAWN),
            ("script.on_frame(function(frame) print(frame.time) end)", SHADED),
            ("print(inputs)", SHADED),
        ];
        for (line, allowed) in table {
            let text = format!("--!strict
{line}
");
            for (kind, types) in &kinds {
                let problems = luau.check(&types.definitions(ScriptFile::Keyboard), LuauFile { name: "keyboard.luau", text: &text }).unwrap();
                assert_eq!(problems.is_empty(), allowed.contains(kind), "{kind}: {line}: {problems:?}");
            }
        }
    }

    #[test]
    #[ignore = "needs the native libraries in GLASSDECK_NATIVE or target/native"]
    fn a_layers_host_luau_has_what_a_widgets_has_except_live() {
        let luau = glassdeck_luau_check::LuauChecker::load(&crate::test_native()).unwrap();
        let (halves, folder) = (HalfTypes::of(None, None), Path::new("no-such-folder"));
        let widget = ScriptTypes::widget(ANY_OPTIONS.into(), halves.clone(), folder);
        let layer = ScriptTypes::layer(ANY_LAYER_ACTIONS.into(), &[], halves, folder);
        for (line, in_a_layer) in [("print(net.get('http://a.b').ok, store.get('a'), keyboard.connected())", true), ("live.clear('cover')", false)] {
            let problems = |types: &ScriptTypes| luau.check(&types.definitions(ScriptFile::Host), LuauFile { name: "host.luau", text: &format!("--!strict\n{line}\n") }).unwrap();
            assert_eq!(problems(&widget), []);
            assert_eq!(problems(&layer).is_empty(), in_a_layer, "{line}: {:?}", problems(&layer));
        }
    }

    #[test]
    #[ignore = "needs the native libraries in GLASSDECK_NATIVE or target/native"]
    fn the_keyboard_half_has_on_options_if_there_are_options() {
        let luau = glassdeck_luau_check::LuauChecker::load(&crate::test_native()).unwrap();
        let options = Some("option('speed', field.range(1, 0, 2)) secret('token')");
        let typed = "export type Options = { speed: number, token: string? }\nexport type Changed = { speed: boolean, token: boolean }\n\
            export type Current = { speed: number }\nexport type CurrentChanged = { speed: boolean }\n";
        let folder = Path::new("no-such-folder");
        let problems = |halves: HalfTypes, line: &str| {
            let widget = ScriptTypes::widget(typed.into(), halves.clone(), folder);
            let canvas = ScriptTypes::canvas(ANY_INPUTS.into(), typed.into(), halves);
            let text = format!("--!strict\n{line}\n");
            [widget, canvas].map(|types| luau.check(&types.definitions(ScriptFile::Keyboard), LuauFile { name: "keyboard.luau", text: &text }).unwrap().len())
        };
        let right = "script.on_options(function(options, changed) local speed: number = options.speed local moved: boolean = changed.speed end)";
        assert_eq!(problems(HalfTypes::of(None, options), right), [0, 0]);
        assert!(problems(HalfTypes::of(None, None), right).iter().all(|&count| count > 0));
        for wrong in [
            "script.on_options(function(options) print(options.sped) end)",
            "script.on_options(function(options) print(options.token) end)",
            "script.on_options(function(_, changed) print(changed.token) end)",
            "script.on_option(function() end)",
        ] {
            assert!(problems(HalfTypes::of(None, options), wrong).iter().all(|&count| count > 0), "{wrong}");
        }
        assert_eq!(problems(HalfTypes::of(None, options), "script.on_draw(function(ui) ui:text('hi') end)")[0], 0);
        assert_eq!(problems(HalfTypes::of(None, None), "script.on_frame(function(frame) local t: number = frame.time end)")[1], 0);
        assert!(problems(HalfTypes::of(None, options), "script.on_draw(function(ui) ui:nothing() end)")[0] > 0);
    }

    #[test]
    #[ignore = "needs the native libraries in GLASSDECK_NATIVE or target/native"]
    fn sprites_are_typed() {
        let luau = glassdeck_luau_check::LuauChecker::load(&crate::test_native()).unwrap();
        let folder = std::env::temp_dir().join(format!("glassdeck-sprite-types-{}", std::process::id()));
        fs::create_dir_all(folder.join("assets/keyboard")).unwrap();
        fs::write(folder.join("assets/keyboard/flame.sprite.json"), r#"{ "cell": { "w": 8, "h": 8 } }"#).unwrap();
        fs::write(folder.join("assets/keyboard/flame.sprite.1.png"), "png").unwrap();
        fs::write(folder.join("assets/keyboard/dot.png"), "png").unwrap();
        let types = ScriptTypes::untyped(PackageType::Widget, &folder).unwrap();
        fs::remove_dir_all(&folder).unwrap();
        let made = "local flame = sprite.auto(script.resources.flame)
local walk = sprite.manual(script.resources.flame)
";
        let problems = |line: &str| {
            let text = format!("--!strict
{made}{line}
");
            luau.check(&types.definitions(ScriptFile::Keyboard), LuauFile { name: "keyboard.luau", text: &text }).unwrap()
        };
        let right = [
            "local count: number, seconds: number = flame.frames, flame.duration",
            "local n: number, d: number = flame:frame(1.5), walk:delay(2)",
            "flame:reset() flame:reset(0.5)",
            "script.on_draw(function(ui) ui:sprite(flame, { time = 1.5, offset = ui.size / 2, pivot = 0.5, size = 16, radius = 2 }) end)",
            "script.on_draw(function(ui) ui:sprite(walk, { frame = 2, size = vector.create(16, 8) }) end)",
            "script.on_draw(function(ui) ui:row({}, function() ui:sprite(walk) end) end)",
            "script.on_draw(function(ui) ui:rect({ offset = ui.size, pivot = vector.create(1, 1), size = 10, fill = color.hex('#ffffff'), shadow = { offset = vector.one } }) end)",
            "script.on_draw(function(ui) ui:text('hi', { offset = ui.size / 2, pivot = 0.5, font_size = 12 }) ui:text('hi', { size = ui.size, font_size = 'fill' }) end)",
            "script.on_draw(function(ui) ui:row({ size = 'fit', offset = ui.size, pivot = 1 }, function() ui:text('hi', { position = 'absolute', left = 2, top = 2 }) end) end)",
            "script.on_draw(function(ui) ui:arc(ui.size / 2, 10, 0, 90) end)",
            "local p = path.polygon({ vector.zero, vector.one, vector.create(2, 0) }):move(vector.zero):quad(vector.one, vector.zero):arc(vector.one, 2, 0, 90)",
            "local p = path.rect(vector.zero, vector.create(4, 2), 1) local c = path.circle(vector.one, 3)",
            "script.on_resize(function(size) local w: number = size.x end)",
        ];
        for line in right {
            assert_eq!(problems(line), [], "{line}");
        }
        let wrong = [
            "local s = sprite.auto(script.resources.dot)",
            "local s = sprite.auto(script.resources.flame, { cell = { w = 8, h = 8 } })",
            "script.on_draw(function(ui) ui:sprite(script.resources.flame) end)",
            "script.on_draw(function(ui) ui:sprite(walk, { frame = 'two' }) end)",
            "script.on_draw(function(ui) ui:sprite(flame, { time = 'now' }) end)",
            "script.on_draw(function(ui) ui:image(script.resources.flame) end)",
            "script.on_draw(function(ui) ui:sprite(walk, { frame = 2, offset = 3 }) end)",
            "script.on_draw(function(ui) ui:rect(0, 0, 1, 1) end)",
            "script.on_draw(function(ui) ui:text('hi', { font_size = 'big' }) end)",
            "script.on_draw(function(ui) ui:arc(1, 2, 10, 0, 90) end)",
            "local p = path.new():move(1, 2)",
            "local w: number = 0 script.on_draw(function(ui) w = ui.width end)",
            "local name: string = flame.frames",
            "local p = script.resources.flame_sprite_1",
        ];
        for line in wrong {
            assert!(!problems(line).is_empty(), "{line}");
        }
    }

    #[test]
    #[ignore = "needs the native libraries in GLASSDECK_NATIVE or target/native"]
    fn scripts_are_typed_with_the_luau_they_get() {
        let luau = glassdeck_luau_check::LuauChecker::load(&crate::test_native()).unwrap();
        let types = ScriptTypes::untyped(PackageType::Widget, Path::new("no-such-folder")).unwrap();
        let problems = |script: ScriptFile, line: &str| {
            let text = format!("--!strict\n{line}\n");
            luau.check(&types.definitions(script), LuauFile { name: "script.luau", text: &text }).unwrap()
        };
        let wrong = [
            "coroutine.wrap(print)",
            "local t = setmetatable({}, {})",
            "buffer.create(4)",
            "print(debug.traceback())",
            "require('./x')",
            "loadstring('')",
            "print(string.pack('b', 1))",
            "table.foreach({}, print)",
            "print(os.difftime(1, 2))",
            // Luau's own special checks
            "print(string.format('%d', 'x'))",
            "local a: string, b: string, c: string = string.match('a1', '(a)(%d)')",
            "print(table.clone({ a = 1 }).b)",
            "local list: { number } = {} table.insert(list, 'x')",
        ];
        let right = [
            "local list: { number } = { 2, 1 } table.sort(list) table.clear(list) print(#list, table.concat({ 'a' }, ','))",
            "local n: number = math.clamp(bit32.band(3, 1), 0, 1) + vector.magnitude(vector.one) print(n, utf8.len('a'))",
            "local parts: { string } = ('a,b'):split(',') print(parts, string.find('ab', 'b', 1, true))",
            "for key, value in pairs({ a = 1 }) do print(key, value, pcall(tostring, value)) end",
        ];
        for script in [ScriptFile::Keyboard, ScriptFile::Host, ScriptFile::Options] {
            for line in wrong {
                assert!(!problems(script, line).is_empty(), "{script:?}: {line}");
            }
            for line in right {
                assert_eq!(problems(script, line), [], "{script:?}: {line}");
            }
        }
        for line in ["print(os.time())", "print(math.random())"] {
            assert_eq!(problems(ScriptFile::Host, line), [], "{line}");
            assert!(!problems(ScriptFile::Options, line).is_empty(), "{line}");
        }
    }

    #[test]
    #[ignore = "needs the native libraries in GLASSDECK_NATIVE or target/native"]
    fn untyped_definitions_load_and_allow_anything() {
        let luau = glassdeck_luau_check::LuauChecker::load(&crate::test_native()).unwrap();
        let folder = std::env::temp_dir().join(format!("glassdeck-untyped-{}", std::process::id()));
        for package in [PackageType::Widget, PackageType::Effect, PackageType::Background] {
            let types = ScriptTypes::untyped(package, &folder).unwrap();
            for script in ScriptFile::ALL {
                let text = match (script, package) {
                    (ScriptFile::Keyboard, PackageType::Background) => "--!strict\ninputs.speed = 2\n",
                    (ScriptFile::Host, _) => "--!strict\nscript.on_options(function(options, changed) print(options.city.name, changed.city) end)\n",
                    (ScriptFile::Options, _) => "--!strict\nprint(current.city.name)\n",
                    _ => "--!strict\n",
                };
                let problems = luau.check(&types.definitions(script), LuauFile { name: "script.luau", text }).unwrap();
                assert!(problems.is_empty(), "{package:?} {script:?}: {problems:?}");
            }
        }
    }

    #[test]
    #[ignore = "needs the native libraries in GLASSDECK_NATIVE or target/native"]
    fn an_effect_draws_presses_with_the_widget_ui() {
        let luau = glassdeck_luau_check::LuauChecker::load(&crate::test_native()).unwrap();
        let folder = std::env::temp_dir().join(format!("glassdeck-effect-types-{}", std::process::id()));
        fs::create_dir_all(folder.join("assets/keyboard")).unwrap();
        fs::write(folder.join("assets/keyboard/sparkle.sprite.json"), r#"{ "cell": { "w": 96, "h": 96 } }"#).unwrap();
        fs::write(folder.join("assets/keyboard/sparkle.sprite.1.png"), "png").unwrap();
        let types = ScriptTypes::untyped(PackageType::Effect, &folder).unwrap();
        fs::remove_dir_all(&folder).unwrap();
        let script = r##"--!strict
local burst = sprite.auto(script.resources.sparkle)
script.on_draw_press(function(ui: Ui, press: Press)
    if press.age >= burst.duration or (press.released and press.released > 1) then
        press.done()
        return
    end
    local key = press.key
    ui:sprite(burst, { time = press.age, offset = key.center, pivot = 0.5, size = key.size * 3 })
    local neighbour = script.keys[key.index + 1]
    ui:rect({ offset = neighbour.center - press.area.offset, pivot = 0.5, size = neighbour.size, radius = neighbour.radius, fill = color.hex("#ffffff40") })
end)
"##;
        let problems = luau.check(&types.definitions(ScriptFile::Keyboard), LuauFile { name: "keyboard.luau", text: script }).unwrap();
        assert!(problems.is_empty(), "{problems:?}");
        let widget_only = "--!strict\nscript.on_draw(function(ui: Ui) end)\n";
        let problems = luau.check(&types.definitions(ScriptFile::Keyboard), LuauFile { name: "keyboard.luau", text: widget_only }).unwrap();
        assert!(!problems.is_empty(), "an effect has no script.on_draw");
    }
}
