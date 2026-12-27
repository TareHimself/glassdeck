//! The tools: their names, descriptions and arguments.

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

/// One tool with its arguments.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "tool", content = "arguments", rename_all = "snake_case", deny_unknown_fields)]
pub enum Call {
    List {},
    Read { id: String },
    ApiTypes { kind: ApiKind },
    /// `target`: a library id, or a folder's full path
    Check { target: String },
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
}

pub fn tools() -> Vec<Tool> {
    vec![
        Tool {
            name: "list",
            description: "List every package and key layer in the user's Glassdeck library: widgets, key effects, backgrounds, key sets, controllers and layers. \
                          One that can't be read says why.",
            arguments: arguments(&json!({}), &[]),
        },
        Tool {
            name: "read",
            description: "Read a package or layer from the user's Glassdeck library: its text files, and the name and size of the others.",
            arguments: arguments(&json!({ "id": { "type": "string", "description": "An id from `list`, such as widget.local.user.clock, or a layer's, such as music" } }), &["id"]),
        },
        Tool {
            name: "api_types",
            description: "Get what you need to write a Glassdeck package: the Luau types each of its scripts is checked against, and a small example that passes `check`. \
                          For a layer, the file format instead. Read this before writing one.",
            arguments: arguments(&json!({ "kind": { "type": "string", "enum": ApiKind::ALL } }), &["kind"]),
        },
        Tool {
            name: "check",
            description: "Find mistakes in a package or layer, each with its file and line or its key. Checks one from the library, or a project folder: \
                          one package, or a folder of packages with their layers in layers/. Nothing is changed.",
            arguments: arguments(
                &json!({ "target": { "type": "string", "description": "A library id, such as widget.local.user.clock, or a folder's full path, such as C:\\projects\\my-keys" } }),
                &["target"],
            ),
        },
    ]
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
                given.insert(name.clone(), schema.get("enum").map_or_else(|| json!("anything"), |values| values[0].clone()));
            }
            Call::parse(tool.name, given.into()).unwrap();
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
