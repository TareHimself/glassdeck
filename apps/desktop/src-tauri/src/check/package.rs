//! Checks one package folder: its manifest, its shader and scripts, then that it packs.

use std::collections::BTreeSet;
use std::fs;
use std::path::Path;

use anyhow::{Context, Result};
use glassdeck_luau_check::LuauChecker;
use glassdeck_mcp::{Checked, Place, Problem, Severity};
use glassdeck_package::{CANVAS_SOURCE, Content, DeckManifest, EFFECT_SOURCE, EffectProgram, Kind, MANIFEST, Manifest, QualifiedId, SourceCanvas, check_api, pack_folder};
use glassdeck_slang::Slang;
use glassdeck_slang::pack::{self, CheckedScripts};

use super::Folders;
use super::problem::{details_problem, failure_problems, manifest_problem, type_problems, unread_manifest};
use super::layers::{layer_problems, set_keys};
use super::project::{FoundPackage, Project};
use crate::key_layers::{declared, in_own_folder};

/// Which checker a package's code needs.
enum Code {
    Widget,
    ScriptEffect,
    ShaderEffect,
    KeySet,
    Controller,
    Canvas,
}

impl Code {
    /// None for a picture, a video or a layer.
    fn of(manifest: &Manifest<SourceCanvas>) -> Option<Self> {
        match &manifest.kind {
            Kind::Widget(_) => Some(Self::Widget),
            Kind::Effect(details) => Some(match details.program {
                EffectProgram::Script => Self::ScriptEffect,
                EffectProgram::Shader => Self::ShaderEffect,
            }),
            Kind::KeySet(_) => Some(Self::KeySet),
            Kind::Controller(_) => Some(Self::Controller),
            Kind::Background(Content::Canvas(_)) => Some(Self::Canvas),
            Kind::Background(Content::Video { .. } | Content::Image { .. }) | Kind::Layer(_) => None,
        }
    }

    fn shader(&self) -> Option<&'static str> {
        match self {
            Self::Canvas => Some(CANVAS_SOURCE),
            Self::ShaderEffect => Some(EFFECT_SOURCE),
            Self::Widget | Self::ScriptEffect | Self::KeySet | Self::Controller => None,
        }
    }
}

/// An error means the check itself couldn't run; the package's mistakes are the problems.
pub fn check_package(package: &FoundPackage, project: &Project, folders: &Folders) -> Result<(Checked, Vec<Problem>)> {
    let FoundPackage { id, path } = package;
    let checked = |files| Checked { within: id.clone(), files };
    let text = match fs::read(path.join(MANIFEST)) {
        Ok(text) => text,
        Err(e) => return Ok((checked(Vec::new()), vec![unread_manifest(id, &e)])),
    };
    let mut files = vec![MANIFEST.to_owned()];
    let manifest = match read_manifest(id, &text) {
        Ok(manifest) => manifest,
        Err(problem) => return Ok((checked(files), vec![problem])),
    };
    if let Kind::Layer(details) = &manifest.kind {
        let problems = layer_problems(id, details, |set| set_keys(set, project, folders));
        if problems.iter().any(|problem| problem.severity == Severity::Error) {
            return Ok((checked(files), problems));
        }
        let packing = packing_problems(package, None, &folders.scratch)?;
        return Ok((checked(files), problems.into_iter().chain(packing).collect()));
    }
    let code = Code::of(&manifest);
    if let Some(code) = &code {
        let found = check_code(id, path, code, &folders.native)?;
        files.extend(found.files);
        if !found.problems.is_empty() {
            return Ok((checked(files), found.problems));
        }
    }
    Ok((checked(files), packing_problems(package, code.as_ref(), &folders.scratch)?))
}

fn read_manifest(id: &str, text: &[u8]) -> Result<Manifest<SourceCanvas>, Problem> {
    let source = DeckManifest::parse(text).map_err(|e| manifest_problem(id, text, &e))?;
    let manifest = source.manifest().map_err(|e| details_problem(id, text, &e))?;
    if Code::of(&manifest).is_some() {
        check_api(source.api).map_err(|e| manifest_problem(id, text, &e))?;
    }
    Ok(manifest)
}

/// The files the check got to, and what it found in them.
struct CheckedCode {
    files: Vec<String>,
    problems: Vec<Problem>,
}

fn check_code(id: &str, folder: &Path, code: &Code, native: &Path) -> Result<CheckedCode> {
    let luau = LuauChecker::load(native).context("the type checker couldn't start")?;
    let slang = || Slang::load(native).context("the shader compiler couldn't start");
    let found = match code {
        Code::Widget => pack::widget_problems(&luau, folder),
        Code::ScriptEffect => pack::effect_problems(&luau, folder),
        Code::KeySet => pack::key_set_problems(&luau, folder),
        Code::Controller => pack::controller_problems(&luau, folder),
        Code::Canvas => pack::canvas_folder_problems(&slang()?, &luau, folder),
        Code::ShaderEffect => pack::shader_effect_folder_problems(&slang()?, &luau, folder),
    };
    Ok(match found {
        Ok(CheckedScripts { check, types }) => CheckedCode {
            files: code.shader().into_iter().chain(check.checked).map(str::to_owned).collect(),
            problems: type_problems(id, &check.problems, types.resource_problems()),
        },
        Err(e) => {
            let problems = failure_problems(id, &e);
            CheckedCode { files: files_named(&problems), problems }
        }
    })
}

/// A check that stopped only surely got to the files it complains about.
fn files_named(problems: &[Problem]) -> Vec<String> {
    let files: BTreeSet<&String> = problems.iter().filter_map(|problem| if let Place::File { file, .. } = &problem.place { Some(file) } else { None }).collect();
    files.into_iter().cloned().collect()
}

/// Packing finds what the checkers don't, such as a file the package needs and doesn't have. A key set's keys
/// are read from its packed copy too, as Glassdeck refuses two with the same id.
fn packing_problems(package: &FoundPackage, code: Option<&Code>, scratch: &Path) -> Result<Vec<Problem>> {
    let FoundPackage { id, path } = package;
    let packed = match code {
        Some(Code::KeySet) => declared(path, &QualifiedId::parse(id)?, scratch).map(drop),
        _ => in_own_folder(scratch, |own| pack_folder(path, &own.join("check.deck"))).map(drop),
    };
    Ok(packed.err().map_or_else(Vec::new, |e| failure_problems(id, &e)))
}
