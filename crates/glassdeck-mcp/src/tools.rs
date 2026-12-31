//! The tools: their names, descriptions and arguments.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::{ApplyRequest, ControllerTest, KeyboardPictureRequest, PictureRequest, RunRequest};

/// One tool with its arguments.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "tool", content = "arguments", rename_all = "snake_case", deny_unknown_fields)]
pub enum Call {
    List {},
    Read { id: String },
    ApiTypes { kind: ApiKind },
    /// `target`: a library id, or a folder's full path
    Check { target: String },
    /// `folder` is a full path, here and below
    Make {
        folder: String,
        kind: ApiKind,
        title: String,
        #[serde(default)]
        id: Option<String>,
    },
    Copy { folder: String, ids: Vec<String> },
    /// `replace`: by id, the revision of the library's version that may be replaced
    Import {
        folder: String,
        #[serde(default)]
        replace: BTreeMap<String, String>,
    },
    Keyboard {},
    Picture(PictureRequest),
    KeyboardPicture(KeyboardPictureRequest),
    Run(RunRequest),
    TestController(ControllerTest),
    ScriptLog {},
    AskToApply(ApplyRequest),
}

impl Call {
    /// The call an AI made by a tool's name.
    pub fn parse(tool: &str, arguments: Value) -> Result<Self, String> {
        serde_json::from_value(json!({ "tool": tool, "arguments": arguments })).map_err(|e| e.to_string())
    }
}

/// What `api_types` can explain. A key effect and a background are each written in more than one way.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ApiKind {
    Widget,
    ScriptEffect,
    ShaderEffect,
    Canvas,
    KeySet,
    Controller,
    Layer,
}

impl ApiKind {
    pub const ALL: [ApiKind; 7] = [Self::Widget, Self::ScriptEffect, Self::ShaderEffect, Self::Canvas, Self::KeySet, Self::Controller, Self::Layer];
}

pub struct Tool {
    pub name: &'static str,
    pub description: &'static str,
    /// A JSON schema for the arguments
    pub arguments: Value,
    pub writes: Writes,
    /// Whether it runs scripts that may reach the internet
    pub internet: bool,
}

/// What a tool does to files, in a project folder or the library, or to the keyboard.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Writes {
    Nothing,
    /// New files, and never over what is there
    Adds,
    Replaces,
}

pub fn tools() -> Vec<Tool> {
    vec![
        Tool {
            name: "list",
            description: "List every package in the user's Glassdeck library: widgets, key effects, backgrounds, key sets, controllers and layers. \
                          One that can't be read says why.",
            arguments: arguments(&json!({}), &[]),
            writes: Writes::Nothing,
            internet: false,
        },
        Tool {
            name: "read",
            description: "Read a package from the user's Glassdeck library: its text files, and the name and size of the others. A layer's manifest.json says what it puts on each key.",
            arguments: arguments(&json!({ "id": { "type": "string", "description": "An id from `list`, such as widget.local.user.clock or layer.local.user.music" } }), &["id"]),
            writes: Writes::Nothing,
            internet: false,
        },
        Tool {
            name: "api_types",
            description: "Get what you need to write a Glassdeck package: the Luau types each of its scripts is checked against, and a small example that passes `check`. \
                          For a layer, also how its manifest.json is written. Read this before writing one.",
            arguments: arguments(&json!({ "kind": { "type": "string", "enum": ApiKind::ALL } }), &["kind"]),
            writes: Writes::Nothing,
            internet: false,
        },
        Tool {
            name: "check",
            description: "Find mistakes in a package, each with its file and line, or with its key in a layer. Checks one from the library, or a project folder: \
                          one package, or a folder with packages in it. Nothing is changed.",
            arguments: arguments(
                &json!({ "target": { "type": "string", "description": "A library id, such as widget.local.user.clock, or a folder's full path, such as C:\\projects\\my-keys" } }),
                &["target"],
            ),
            writes: Writes::Nothing,
            internet: false,
        },
        Tool {
            name: "make",
            description: "Start a package in a project folder: writes the same starter as the app's New button, which passes `check`. The folder is made if it isn't there. \
                          Nothing is written over, and the user's library isn't changed.",
            arguments: arguments(
                &json!({
                    "folder": folder_argument(),
                    "kind": { "type": "string", "enum": ApiKind::ALL },
                    "title": { "type": "string", "description": "The name the user sees" },
                    "id": { "type": "string", "description": "A package's id, such as local.user.clock. Left out, it's made from the title" }
                }),
                &["folder", "kind", "title"],
            ),
            writes: Writes::Adds,
            internet: false,
        },
        Tool {
            name: "copy",
            description: "Copy packages from the user's library to a project folder with all their files, to change them there. The folder is made if it isn't there. \
                          If one is in the folder already, nothing is written. The library isn't changed.",
            arguments: arguments(
                &json!({ "folder": folder_argument(), "ids": { "type": "array", "items": { "type": "string" }, "description": "Ids from `list`" } }),
                &["folder", "ids"],
            ),
            writes: Writes::Adds,
            internet: false,
        },
        Tool {
            name: "import",
            description: "Put a project folder's packages in the user's library, all or none. The folder is one package, or has packages in it. \
                          The keyboard only changes once the user applies it, which `ask_to_apply` asks for. If `check` finds mistakes, nothing is imported and you get them. If the user changed or \
                          deleted something since this folder last had it, nothing is imported and you get what differs: put it in your files, then import again with `replace`.",
            arguments: arguments(
                &json!({
                    "folder": folder_argument(),
                    "replace": {
                        "type": "object",
                        "additionalProperties": { "type": "string" },
                        "description": "Only after an import that stopped: the ids it named, each with the revision it gave, to import over that version of the user's"
                    }
                }),
                &["folder"],
            ),
            writes: Writes::Replaces,
            internet: false,
        },
        keyboard(),
        picture(),
        keyboard_picture(),
        run(),
        test_controller(),
        script_log(),
        ask_to_apply(),
    ]
}

fn keyboard() -> Tool {
    Tool {
        name: "keyboard",
        description: "Read the setup the user last applied to the keyboard, as text: the background, the key effect, each widget with its place, the options chosen for them, whether the background runs on the keyboard or the pc, and the ids of the \
                      key layers, topmost first. `read` a layer to see what it puts on each key. Runs no scripts. Use this for facts, and a picture only for how it looks. \
                      `keyboard_picture` takes the background, the effect and the widgets as they are here, and the layers by their ids.",
        arguments: arguments(&json!({}), &[]),
        writes: Writes::Nothing,
        internet: false,
    }
}

fn picture() -> Tool {
    Tool {
        name: "picture",
        description: "See what a widget, background, key effect, key set or layer looks like on the keyboard: runs it for a moment and gives a picture, with what its scripts printed and \
                      any error that stopped one. Use it to judge looks; `read` gives the facts. Works on a package in a project folder before it's imported. Nothing is playing, it gets no secrets, and its scripts may use the internet.",
        arguments: arguments(
            &json!({
                "target": package_argument("widget.local.user.clock"),
                "width": width_argument(),
                "height": { "type": "integer", "description": "As width" },
                "options": options_argument(),
                "keys": keys_argument(PACKAGE_KEYS),
                "messages": messages_argument("Only for a layer, which is drawn alone on the whole key area: what its keyboard.luau hears, in place of its host.luau. Without any, its host.luau runs"),
                "seconds": seconds_argument("How long it runs, in real time, before the picture is taken. Left out, 0.2")
            }),
            &["target"],
        ),
        writes: Writes::Nothing,
        internet: true,
    }
}

fn keyboard_picture() -> Tool {
    let layer_ids = |description: &str| json!({ "type": "array", "items": { "type": "string" }, "description": description });
    Tool {
        name: "keyboard_picture",
        description: "See the whole key area, 1920 x 1080 pixels, as the keyboard would show it: the background, the key effect over it, then the widgets and the keys, with the layers' scripts running. Starts from the setup the \
                      user last applied, and each part you name replaces that part, in the picture only. Use it to judge looks; `keyboard` gives the same setup as text. Nothing is playing, no script gets secrets, and scripts may use the internet.",
        arguments: arguments(
            &json!({
                "start_from": { "type": "string", "enum": ["keyboard", "empty"], "description": "keyboard: what the user last applied. empty: a dark background and the plain keys. Left out, keyboard" },
                "folder": { "type": "string", "description": "A project folder's full path. Its packages are used before the library's" },
                "background": chosen_background("Instead of the background", "Where it would run. The picture is the same either way"),
                "effect": chosen_package("Instead of the key effect"),
                "widgets": chosen_widgets("Instead of all the widgets, the topmost last. Places and sizes are in keyboard pixels"),
                "layers": layer_ids("Layer ids, such as layer.local.user.music, top first, all on, instead of the user's stack"),
                "fn_layers": layer_ids("The same for while Fn is held"),
                "controlled_on": layer_ids("The user's Controlled layers to turn on, by layer id. They are off otherwise"),
                "keys": keys_argument("Holding Fn or a Shift changes the keys as on the keyboard"),
                "seconds": seconds_argument("How long it runs, in real time, before the picture is taken. Left out, 0.2"),
                "area": {
                    "type": "object",
                    "description": "Only this part, in keyboard pixels, to see it in full detail",
                    "properties": { "x": { "type": "integer" }, "y": { "type": "integer" }, "w": { "type": "integer" }, "h": { "type": "integer" } },
                    "required": ["x", "y", "w", "h"],
                    "additionalProperties": false
                }
            }),
            &[],
        ),
        writes: Writes::Nothing,
        internet: true,
    }
}

fn run() -> Tool {
    Tool {
        name: "run",
        description: "Run a widget, key effect, canvas, key set or layer for a moment and read what its scripts printed, and the error that stopped one, with its file and line. Gives text only: use \
                      `picture` for how it looks. Works on a package in a project folder before it's imported. Nothing is playing, it gets no secrets, and the internet is off unless you ask for it.",
        arguments: arguments(
            &json!({
                "target": package_argument("widget.local.user.clock"),
                "width": width_argument(),
                "height": { "type": "integer", "description": "As width" },
                "options": options_argument(),
                "keys": keys_argument(PACKAGE_KEYS),
                "seconds": seconds_argument("How long it runs, in real time. Left out, 1"),
                "internet": { "type": "boolean", "description": "Whether its scripts can use the internet. Left out, every request fails and says that the internet is off" }
            }),
            &["target"],
        ),
        writes: Writes::Nothing,
        internet: true,
    }
}

fn test_controller() -> Tool {
    Tool {
        name: "test_controller",
        description: "Test which Controlled key layers a controller turns on, or which of its own sub-layers a layer does: runs its keyboard.luau, sends it the messages you give in place of its host.luau, and says which are on at the start, \
                      after each message, and when a timer changes them. For a layer, `filled` has the new keys of each dynamic sub-layer that got other ones, with option values by path such as look.size. A layer's keys are drawn and its key sets run, so their mistakes show too. Also gives what it printed and the error that stopped it. Works in a project folder. Nothing on the keyboard changes.",
        arguments: arguments(
            &json!({
                "target": package_argument("controller.local.user.my-keys"),
                "layers": { "type": "array", "items": { "type": "string" }, "description": "The names of the Controlled layers it can switch, such as Music. Left out, those of the setup the user last applied. Not for a layer" },
                "messages": messages_argument("In the order it hears them"),
                "seconds": seconds_argument("How long it runs, in real time. Left out, until right after the last message"),
                "host": { "type": "boolean", "description": "Runs its real host.luau too, which sees the app that is in front on the user's PC" },
                "internet": { "type": "boolean", "description": "Only with host: whether host.luau can use the internet. Left out, every request fails and says that the internet is off" }
            }),
            &["target"],
        ),
        writes: Writes::Nothing,
        internet: true,
    }
}

fn script_log() -> Tool {
    Tool {
        name: "script_log",
        description: "Read what the scripts of the setup the user last applied printed, and the errors that stopped them, each with its time and package. Covers host.luau on the PC and keyboard.luau \
                      on the keyboard, and a background or key effect without a script that failed. Gives the last 200 lines since glassdeckd started, oldest first, without those of older versions. Secrets show as ***. Use it to find out why something the user applied doesn't work. For a \
                      package that isn't applied, use `run`.",
        arguments: arguments(&json!({}), &[]),
        writes: Writes::Nothing,
        internet: false,
    }
}

fn ask_to_apply() -> Tool {
    let stack = |description: &str| {
        let layer = json!({
            "type": "object",
            "properties": { "id": { "type": "string", "description": "A layer's id, such as layer.local.user.music" }, "controlled": { "type": "boolean", "description": "Whether the controller turns it on and off. If not, it's always on" } },
            "required": ["id", "controlled"],
            "additionalProperties": false
        });
        json!({ "type": "array", "items": layer, "description": description })
    };
    Tool {
        name: "ask_to_apply",
        description: "Ask the user to put a setup on the keyboard: Glassdeck shows them what would change, and nothing is applied unless they accept. Takes the parts in the form `keyboard` gives them, \
                      and what you leave out stays as the user last applied it. With no arguments it asks to apply the new versions of what is on the keyboard, such as after an `import`. Takes only what is \
                      in the library, so `import` first. Waits up to 50 seconds for the answer; if there is none yet, ask the same again to keep waiting. If the answer is `saved`, the user accepted, but it isn't on the keyboard yet.",
        arguments: arguments(
            &json!({
                "layers": stack("The whole stack of key layers, topmost first. [] for none"),
                "fn_layers": stack("The same for while Fn is held"),
                "controller": { "type": ["string", "null"], "description": "A controller's id, or null for none" },
                "background": chosen_background("Instead of the background", "Where it runs. Left out, a canvas stays where the user's background runs now, and a picture or video goes on the keyboard. Only a canvas from the library can run on the pc"),
                "effect": or_null(chosen_package("Instead of the key effect, or null for none")),
                "widgets": chosen_widgets("Instead of all the widgets. Places and sizes are in keyboard pixels, and widgets can't overlap. [] for none")
            }),
            &[],
        ),
        writes: Writes::Replaces,
        internet: false,
    }
}

fn chosen_package(description: &str) -> Value {
    let package = json!({ "type": "string", "description": "A package's id" });
    json!({ "type": "object", "properties": { "package": package, "options": options_argument() }, "required": ["package"], "additionalProperties": false, "description": description })
}

fn chosen_background(description: &str, runs_on: &str) -> Value {
    let mut schema = chosen_package(description);
    schema["properties"]["runs_on"] = json!({ "type": "string", "enum": ["keyboard", "pc"], "description": runs_on });
    schema
}

fn chosen_widgets(description: &str) -> Value {
    let widget = json!({
        "type": "object",
        "properties": {
            "package": { "type": "string" },
            "x": { "type": "integer" }, "y": { "type": "integer" }, "w": { "type": "integer" }, "h": { "type": "integer" },
            "options": options_argument()
        },
        "required": ["package", "x", "y", "w", "h"],
        "additionalProperties": false
    });
    json!({ "type": "array", "items": widget, "description": description })
}

fn or_null(mut schema: Value) -> Value {
    schema["type"] = json!([schema["type"], "null"]);
    schema
}

const PACKAGE_KEYS: &str = "For a key set, a key's id in that set, such as play. For a layer, the keyboard's keys. Left out, a key effect gets J held";

fn package_argument(example: &str) -> Value {
    json!({ "type": "string", "description": format!("A library id, such as {example}, or the full path of one package's folder") })
}

fn messages_argument(description: &str) -> Value {
    let message = json!({
        "type": "object",
        "properties": {
            "message": { "type": "string", "description": "Its name in bridge.luau, such as focus" },
            "value": { "description": "What it carries, as bridge.luau says. null for an optional value that isn't there, \"#ff8800\" for a Color, [1, 2, 3] for a vector" },
            "at": { "type": "number", "minimum": 0, "maximum": 10, "description": "In seconds from the start. Left out, right after the message before it" }
        },
        "required": ["message", "value"],
        "additionalProperties": false
    });
    json!({ "type": "array", "items": message, "description": description })
}

fn width_argument() -> Value {
    json!({ "type": "integer", "description": "Only for a widget: a size it allows, in keyboard pixels. Left out, its own" })
}

fn options_argument() -> Value {
    json!({ "type": "object", "description": "Option values by name, as in the package's config.luau, such as {\"color\": \"#ff0000ff\"}. The rest have their defaults" })
}

fn seconds_argument(description: &str) -> Value {
    json!({ "type": "number", "minimum": 0, "maximum": 10, "description": description })
}

fn keys_argument(more: &str) -> Value {
    let time = |description: &str| json!({ "type": "number", "minimum": 0, "description": description });
    json!({
        "type": "array",
        "description": "Keys pressed while it runs",
        "items": {
            "type": "object",
            "properties": {
                "key": { "type": "string", "description": format!("A key id, such as F7, Digit1, PageUp, LeftShift or LeftFn. {more}") },
                "down_at": time("In seconds from the start. Left out, 0"),
                "up_at": time("Left out, it's still held")
            },
            "required": ["key"],
            "additionalProperties": false
        }
    })
}

fn folder_argument() -> Value {
    json!({ "type": "string", "description": "The project folder's full path, such as C:\\projects\\my-keys. Not in AppData" })
}

fn arguments(properties: &Value, required: &[&str]) -> Value {
    json!({ "type": "object", "properties": properties, "required": required, "additionalProperties": false })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_tool_is_a_call_with_the_arguments_it_lists() {
        for tool in tools() {
            let mut given = serde_json::Map::new();
            for (name, schema) in tool.arguments["properties"].as_object().unwrap() {
                given.insert(name.clone(), example_of(schema));
            }
            Call::parse(tool.name, given.into()).unwrap();
        }
    }

    fn example_of(schema: &Value) -> Value {
        let Some(kind) = schema["type"].as_str().or(schema["type"][0].as_str()) else { return json!("anything") };
        match (kind, &schema["enum"]) {
            ("boolean", _) => json!(true),
            ("string", Value::Null) => json!("anything"),
            ("string", values) => values[0].clone(),
            ("integer" | "number", _) => json!(1),
            ("array", _) => json!([example_of(&schema["items"])]),
            ("object", _) => match schema["properties"].as_object() {
                Some(properties) => properties.iter().map(|(name, schema)| (name.clone(), example_of(schema))).collect::<serde_json::Map<_, _>>().into(),
                None => json!({ "anything": "anything" }),
            },
            (other, _) => panic!("no example of {other}"),
        }
    }

    #[test]
    fn a_wrong_call_says_what_is_wrong() {
        assert!(Call::parse("delete", json!({})).unwrap_err().contains("delete"));
        assert!(Call::parse("read", json!({})).unwrap_err().contains("id"));
        assert!(Call::parse("list", json!({ "type": "widget" })).unwrap_err().contains("type"));
        assert!(Call::parse("api_types", json!({ "kind": "theme" })).unwrap_err().contains("script_effect"));
    }
}
