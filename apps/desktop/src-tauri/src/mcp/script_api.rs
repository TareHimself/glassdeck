//! Answers `api_types`: the types a package's scripts are checked against, and an example that passes.
//! The examples are what the app's New buttons make.

use std::path::Path;

use anyhow::{Context, Result, anyhow};
use glassdeck_layout::key_id::KeyId;
use glassdeck_mcp::{ApiKind, ApiTypes, ExampleFile, ScriptTypeFiles, TypeFile};
use glassdeck_package::{QualifiedId, ScriptFile, is_blank_script};
use glassdeck_slang::pack::API_FILES;
use glassdeck_slang::types::ScriptTypes;

use super::packages::found_files;
use crate::key_layers::{Layer, Placed, SubLayer, SubLayerKeys, in_own_folder, open_layer, save_layer};
use crate::projects::starter::write_starter;

const TITLE: &str = "Example";

pub fn api_types(kind: ApiKind, scratch: &Path) -> Result<ApiTypes> {
    in_own_folder(scratch, |project| {
        let package = write_example(kind, project, scratch).context("making the example")?;
        let (scripts, types) = match scripts_of(kind) {
            [] => (Vec::new(), Vec::new()),
            scripts => type_files(&project.join(package.as_str()), scripts)?,
        };
        Ok(ApiTypes { about: about(kind), scripts, types: types.into_iter().chain(shader_api(kind)).collect(), example: example_files(project)? })
    })
}

/// Writes a project folder's packages, and gives the id of the one the example is about.
fn write_example(kind: ApiKind, project: &Path, scratch: &Path) -> Result<QualifiedId> {
    let example = write_starter(project, kind, TITLE, None, scratch)?;
    if kind == ApiKind::Layer {
        let set = write_starter(project, ApiKind::KeySet, TITLE, None, scratch)?;
        let opened = open_layer(project, &example).map_err(|e| anyhow!("reading the layer: {e:?}"))?;
        save_layer(project, &example, Some(&opened.revision), &example_layer(set.as_str(), "main")).map_err(|e| anyhow!("writing the layer: {e:?}"))?;
    }
    Ok(example)
}

/// Two sub-layers, as a layer has more than one to show that the higher one covers the other.
fn example_layer(set: &str, action: &str) -> Layer {
    let on = |key: &str| {
        let placed = Placed::Action { set: set.to_owned(), id: action.to_owned(), options: serde_json::Map::new() };
        SubLayerKeys::Fixed { slots: [(key.to_owned(), placed)].into() }
    };
    let sub_layer = |name: &str, on_by_default: bool, key: &str| SubLayer { name: name.to_owned(), on_by_default, keys: on(key) };
    Layer { sets: [(set.to_owned(), serde_json::Map::new())].into(), sub_layers: vec![sub_layer("extra", false, "F8"), sub_layer("main", true, "F7")], ..Layer::starting(TITLE) }
}

/// Blank scripts mean the same as none, so they are left out.
fn example_files(project: &Path) -> Result<Vec<ExampleFile>> {
    let files = found_files(project)?.into_iter().filter_map(|file| Some(ExampleFile { path: file.name, text: file.text? }));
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

fn about(kind: ApiKind) -> String {
    let about = match kind {
        ApiKind::Widget => {
            "A widget draws on the keyboard's screen. keyboard.luau is needed and runs on the keyboard. The rest are optional: config.luau declares options, \
             host.luau runs on the PC and can use the network and system, and bridge.luau types the messages between keyboard.luau and host.luau."
        }
        ApiKind::ScriptEffect => "A key effect drawn by keyboard.luau when keys are pressed. config.luau, host.luau and bridge.luau are optional.",
        ApiKind::ShaderEffect => "A key effect drawn by effect.slang, which imports glassdeck.slang. The scripts are optional, and keyboard.luau sets the shader's inputs.",
        ApiKind::Canvas => "A background drawn by canvas.slang, which imports glassdeck.slang. The scripts are optional, and keyboard.luau sets the shader's inputs.",
        ApiKind::KeySet => {
            "A key set is actions that layers can put on the keyboard's keys. config.luau declares each with action(id, title, flags, body), and keyboard.luau draws it and handles presses with \
             script.actions.<id>. keyboard.send(keyboard.keys.F13) sends a key to the PC, and key.id is the key an action is on."
        }
        ApiKind::Controller => {
            "A controller turns a theme's Controlled layers on and off, by the layer's name. keyboard.luau is needed and switches them. host.luau runs on the PC and can use \
             the network and system. bridge.luau types the messages between the two."
        }
        ApiKind::Layer => {
            "A layer puts keys from key sets on the keyboard's keys. manifest.json says it all, under `details`: `sets` lists every key set the layer uses, with that set's options, and \
             `sub_layers` lists its sub-layers, topmost first. While two that are on have the same key, the higher one shows, and a key that none of them has shows the layer below. \
             A sub-layer's `name` has only lowercase letters, digits and _. Those that are `on_by_default` show. The `slots` of a `fixed` one say what goes on which key, by the key's id: \
             each has a `set`, an `id` from that set, and a `type`. An `action` is one that config.luau of the set declares: a script draws it and runs when it's pressed, and it can have \
             `options`. A `visual` is one of the `designed` ones in the set's manifest.json: it only changes how the key looks, the key still types as usual, and it has no `options`."
        }
    };
    if kind == ApiKind::Layer { format!("{about} The key ids: {}.", placeable_ids().join(", ")) } else { about.to_owned() }
}

fn placeable_ids() -> Vec<&'static str> {
    KeyId::all().filter(|key| key.is_on_a_board() && key.sends().is_some()).map(KeyId::as_str).collect()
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
