//! What each of a package's scripts is typed by. The checks and the app's language servers share it.

use std::path::Path;

use anyhow::Result;
use glassdeck_luau_check::{LuauFile, definitions};
use glassdeck_messages::{Half, Problem};
use glassdeck_package::{BRIDGE_SCRIPT, HOST_SCRIPT, PackageType, ResourceKind, ResourceTree, folder_resources, read_script, resource_definitions};

/// A background's: it has no files of its own.
const NO_RESOURCES: &str = "export type KeyboardResources = {}\nexport type HostResources = {}\n";
const ANY_INPUTS: &str = "declare inputs: any\n";
const ANY_OPTIONS: &str = "export type Color = vector\n\nexport type Options = any\n\nexport type Changed = any\n";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Script {
    Keyboard,
    Host,
    Options,
    Bridge,
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum Keyboard {
    Widget,
    Canvas { inputs: String },
}

/// What `bridge.luau` gives each half's script.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MessageTypes {
    keyboard: String,
    host: String,
}

impl MessageTypes {
    /// None without a `bridge.luau`, or if it has problems. `implicit_options`: `host.luau` is blank, so
    /// the keyboard half hears the built-in `options`.
    pub fn of(bridge: Option<&str>, implicit_options: bool) -> Self {
        let messages = bridge.and_then(|source| glassdeck_messages::parse(source).ok()).unwrap_or_default();
        let half = |half| glassdeck_messages::definitions(&messages, half, implicit_options);
        Self { keyboard: half(Half::Keyboard), host: half(Half::Host) }
    }
}

pub fn message_problems(bridge: Option<&str>) -> Vec<Problem> {
    bridge.and_then(|source| glassdeck_messages::parse(source).err()).unwrap_or_default()
}

/// The types made from one package, kept in memory. The API's are built in.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ScriptTypes {
    keyboard: Keyboard,
    options: String,
    messages: MessageTypes,
    resources: String,
}

impl ScriptTypes {
    pub(crate) fn canvas(inputs: String, options: String, messages: MessageTypes) -> Self {
        Self { keyboard: Keyboard::Canvas { inputs }, options, messages, resources: NO_RESOURCES.into() }
    }

    pub(crate) fn widget(options: String, messages: MessageTypes, folder: &Path) -> Self {
        Self { keyboard: Keyboard::Widget, options, messages, resources: widget_resources(folder).0 }
    }

    /// For a package that hasn't worked yet: its inputs and options can be anything, so using them
    /// isn't an error.
    pub fn untyped(package: PackageType, folder: &Path) -> Result<Self> {
        let messages = MessageTypes::of(read_script(folder, BRIDGE_SCRIPT)?.as_deref(), read_script(folder, HOST_SCRIPT)?.is_none());
        Ok(match package {
            PackageType::Widget => Self::widget(ANY_OPTIONS.into(), messages, folder),
            PackageType::Background => Self::canvas(ANY_INPUTS.into(), ANY_OPTIONS.into(), messages),
        })
    }

    pub fn with_messages(self, messages: MessageTypes) -> Self {
        Self { messages, ..self }
    }

    /// With the widget's `assets/` as they are now.
    pub fn with_resources(self, folder: &Path) -> Self {
        match self.keyboard {
            Keyboard::Widget => Self { resources: widget_resources(folder).0, ..self },
            Keyboard::Canvas { .. } => self,
        }
    }

    /// In the order they have to load, as later ones use types from earlier ones.
    pub fn definitions(&self, script: Script) -> Vec<LuauFile<'_>> {
        let file = |name, text| LuauFile { name, text };
        let options = file("options.d.luau", self.options.as_str());
        match (script, &self.keyboard) {
            (Script::Keyboard, Keyboard::Widget) => vec![
                options,
                file("keyboard-bridge.d.luau", &self.messages.keyboard),
                file("common.d.luau", definitions::COMMON),
                file("resources.d.luau", &self.resources),
                file("keyboard.d.luau", definitions::KEYBOARD),
            ],
            (Script::Keyboard, Keyboard::Canvas { inputs }) => vec![
                options,
                file("keyboard-bridge.d.luau", &self.messages.keyboard),
                file("canvas.d.luau", definitions::CANVAS),
                file("inputs.d.luau", inputs),
            ],
            (Script::Host, _) => vec![
                options,
                file("host-bridge.d.luau", &self.messages.host),
                file("common.d.luau", definitions::COMMON),
                file("resources.d.luau", &self.resources),
                file("host.d.luau", definitions::HOST),
            ],
            (Script::Options, _) => vec![file("options-api.d.luau", definitions::OPTIONS_API), options, file("current.d.luau", definitions::CURRENT)],
            (Script::Bridge, _) => vec![file("bridge-api.d.luau", glassdeck_messages::wrapper_definitions())],
        }
    }
}

/// What keeps a half's `script.resources` from being typed, such as two files with one key.
pub fn resource_problems(folder: &Path) -> Vec<String> {
    widget_resources(folder).1
}

/// The types for the folder's `assets/`, and the problems that kept a half's tree empty.
fn widget_resources(folder: &Path) -> (String, Vec<String>) {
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

#[cfg(test)]
mod tests {
    use std::fs;

    use super::*;

    const SCRIPTS: [Script; 4] = [Script::Keyboard, Script::Host, Script::Options, Script::Bridge];

    #[test]
    fn a_widgets_files_are_typed_and_a_canvas_has_none() {
        let folder = std::env::temp_dir().join(format!("glassdeck-types-{}", std::process::id()));
        fs::create_dir_all(folder.join("assets/keyboard/icons")).unwrap();
        let widget = ScriptTypes::untyped(PackageType::Widget, &folder).unwrap();
        fs::write(folder.join("assets/keyboard/icons/partly-cloudy.svg"), "<svg/>").unwrap();
        let text = |types: &ScriptTypes| types.definitions(Script::Keyboard).iter().map(|f| f.text).collect::<String>();
        assert!(!text(&widget).contains("partly_cloudy"));
        assert!(text(&widget.with_resources(&folder)).contains("partly_cloudy: Resource"));

        let canvas = ScriptTypes::untyped(PackageType::Background, &folder).unwrap();
        assert_eq!(canvas.clone().with_resources(&folder), canvas);
        fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    #[ignore = "needs the native libraries in GLASSDECK_NATIVE or target/native"]
    fn untyped_definitions_load_and_allow_anything() {
        let luau = glassdeck_luau_check::LuauChecker::load(&crate::test_native()).unwrap();
        let folder = std::env::temp_dir().join(format!("glassdeck-untyped-{}", std::process::id()));
        for package in [PackageType::Widget, PackageType::Background] {
            let types = ScriptTypes::untyped(package, &folder).unwrap();
            for script in SCRIPTS {
                let text = match (script, package) {
                    (Script::Keyboard, PackageType::Background) => "--!strict\ninputs.speed = 2\n",
                    (Script::Host, _) => "--!strict\nscript.on_options(function(options, changed) print(options.city.name, changed.city) end)\n",
                    (Script::Options, _) => "--!strict\nprint(current.city.name)\n",
                    _ => "--!strict\n",
                };
                let problems = luau.check(&types.definitions(script), LuauFile { name: "script.luau", text }).unwrap();
                assert!(problems.is_empty(), "{package:?} {script:?}: {problems:?}");
            }
        }
    }
}
