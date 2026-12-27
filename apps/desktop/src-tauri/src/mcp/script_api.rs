//! Answers `api_types`: the types a package's scripts are checked against, and an example that passes.
//! The examples are what the app's New buttons make.

use std::path::Path;

use anyhow::{Context, Result, anyhow};
use glassdeck_mcp::{ApiKind, ApiTypes, ExampleFile, ScriptTypeFiles, TypeFile};
use glassdeck_package::{QualifiedId, ScriptFile, is_blank_script};
use glassdeck_slang::pack::API_FILES;
use glassdeck_slang::types::ScriptTypes;

use super::packages::files_under;
use crate::backgrounds::{NewBackground, NewContent, create_background};
use crate::controllers::create_controller;
use crate::effects::{NewEffect, Program, create_effect};
use crate::key_layers::{Layer, NewKeySet, Placed, create_key_set, in_own_folder, save_layer};
use crate::library::{Dims, LibraryError, NewWidget, Sizing, create_widget};

const TITLE: &str = "Example";
const ID: &str = "local.user.example";

pub fn api_types(kind: ApiKind, scratch: &Path) -> Result<ApiTypes> {
    in_own_folder(scratch, |project| {
        let package = make_example(kind, project, scratch).map_err(|e| anyhow!("making the example: {e:?}"))?;
        let (scripts, types) = match scripts_of(kind) {
            [] => (Vec::new(), Vec::new()),
            scripts => type_files(&project.join(&package), scripts)?,
        };
        Ok(ApiTypes { about: about(kind).to_owned(), scripts, types: types.into_iter().chain(shader_api(kind)).collect(), example: example_files(project)? })
    })
}

/// Makes a project folder's packages, and gives the id of the one the example is about.
fn make_example(kind: ApiKind, project: &Path, scratch: &Path) -> Result<String, LibraryError> {
    let (title, id) = (TITLE.to_owned(), ID.to_owned());
    match kind {
        ApiKind::Widget => create_widget(project, NewWidget { title, id, sizing: Sizing::Any { size: Dims { w: 320, h: 160 } } }).map(|made| made.id),
        ApiKind::ScriptEffect => create_effect(project, NewEffect { title, id, program: Program::Script }).map(|made| made.id),
        ApiKind::ShaderEffect => create_effect(project, NewEffect { title, id, program: Program::Shader }).map(|made| made.id),
        ApiKind::Canvas => create_background(project, NewBackground { title, id, content: NewContent::Canvas }).map(|(made, _)| made.id),
        ApiKind::KeySet => create_key_set(project, NewKeySet { title, id }, scratch).map(|made| made.id),
        ApiKind::Controller => create_controller(project).map(|made| made.id),
        ApiKind::Layer => {
            let set = create_key_set(project, NewKeySet { title, id }, scratch)?;
            save_layer(project, None, example_layer(&set.id, &set.keys[0].id))?;
            Ok(set.id)
        }
    }
}

fn example_layer(set: &str, key: &str) -> Layer {
    let placed = Placed { set: set.to_owned(), key: key.to_owned(), options: serde_json::Map::new() };
    Layer { name: TITLE.to_owned(), sets: [(set.to_owned(), serde_json::Map::new())].into(), slots: [("KC_F7".to_owned(), placed)].into() }
}

/// Blank scripts mean the same as none, so they are left out.
fn example_files(project: &Path) -> Result<Vec<ExampleFile>> {
    let files = files_under(project, "")?.into_iter().filter_map(|file| Some(ExampleFile { path: file.name, text: file.text? }));
    Ok(files.filter(|file| !file.path.ends_with(".luau") || !is_blank_script(&file.text)).collect())
}

fn scripts_of(kind: ApiKind) -> &'static [ScriptFile] {
    match kind {
        ApiKind::Widget | ApiKind::ScriptEffect | ApiKind::ShaderEffect | ApiKind::Canvas => &ScriptFile::ALL,
        ApiKind::KeySet => &[ScriptFile::Keyboard, ScriptFile::Options],
        ApiKind::Controller => &[ScriptFile::Keyboard, ScriptFile::Host, ScriptFile::Bridge],
        ApiKind::Layer => &[],
    }
}

/// Which type files each script gets, and each file once. Two scripts can have different files of one
/// name, so the second is named after its script too.
fn type_files(package: &Path, scripts: &[ScriptFile]) -> Result<(Vec<ScriptTypeFiles>, Vec<TypeFile>)> {
    let id = QualifiedId::parse(&crate::check::project::name_of(package))?;
    let types = ScriptTypes::untyped(id.package_type(), package).context("reading the script types")?;
    let mut files: Vec<TypeFile> = Vec::new();
    let mut by_script = Vec::new();
    for script in scripts {
        let mut names = Vec::new();
        for definition in types.definitions(*script) {
            let known = files.iter().find(|file| file.text == definition.text && file.name.ends_with(definition.name)).map(|file| file.name.clone());
            names.push(known.unwrap_or_else(|| {
                let taken = files.iter().any(|file| file.name == definition.name);
                let name = if taken { format!("{}/{}", script.name(), definition.name) } else { definition.name.to_owned() };
                files.push(TypeFile { name: name.clone(), text: definition.text.to_owned() });
                name
            }));
        }
        by_script.push(ScriptTypeFiles { script: script.name().to_owned(), types: names });
    }
    Ok((by_script, files))
}

/// The module a shader imports.
fn shader_api(kind: ApiKind) -> Option<TypeFile> {
    let shader = matches!(kind, ApiKind::Canvas | ApiKind::ShaderEffect);
    shader.then(|| API_FILES[0]).map(|(name, text)| TypeFile { name: name.to_owned(), text: text.to_owned() })
}

fn about(kind: ApiKind) -> &'static str {
    match kind {
        ApiKind::Widget => {
            "A widget draws on the keyboard's screen. keyboard.luau is needed and runs on the keyboard. The rest are optional: config.luau declares options, \
             host.luau runs on the PC and can use the network and system, and bridge.luau types the messages between keyboard.luau and host.luau."
        }
        ApiKind::ScriptEffect => "A key effect drawn by keyboard.luau when keys are pressed. config.luau, host.luau and bridge.luau are optional.",
        ApiKind::ShaderEffect => "A key effect drawn by effect.slang, which imports glassdeck.slang. The scripts are optional, and keyboard.luau sets the shader's inputs.",
        ApiKind::Canvas => "A background drawn by canvas.slang, which imports glassdeck.slang. The scripts are optional, and keyboard.luau sets the shader's inputs.",
        ApiKind::KeySet => {
            "A key set is keys that layers can put on the keyboard. config.luau declares each key with key(id, title, options), and keyboard.luau draws them and handles presses."
        }
        ApiKind::Controller => {
            "A controller turns a theme's Controlled layers on and off, by the layer's name. keyboard.luau is needed and switches them. host.luau runs on the PC and can use \
             the network and system. bridge.luau types the messages between the two."
        }
        ApiKind::Layer => {
            "A layer puts keys from key sets on keyboard keys. It is one file, layers/<id>.layer.json, whose id has only lowercase letters, digits and dashes. \
             `sets` lists every key set the layer uses, with that set's options. `slots` says which key goes where: by a key code such as KC_F7, or by position, such as key:84, \
             for a key with no code of its own. Each has `set`, `key`, and that key's `options`."
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_script_of_every_kind_lists_type_files_that_are_there() {
        let scratch = std::env::temp_dir().join(format!("glassdeck-api-types-{}", std::process::id()));
        for kind in ApiKind::ALL {
            let answer = api_types(kind, &scratch).unwrap();
            for script in &answer.scripts {
                assert!(!script.types.is_empty(), "{kind:?}: {}", script.script);
                assert!(script.types.iter().all(|name| answer.types.iter().filter(|file| file.name == *name).count() == 1), "{kind:?}: {}", script.script);
            }
            let size = serde_json::to_string(&answer).unwrap().len();
            println!("{kind:?}: {size} bytes");
            assert!(size < 90_000, "{kind:?} is {size} bytes, more than an AI takes in one answer");
        }
        std::fs::remove_dir_all(&scratch).unwrap();
    }
}
