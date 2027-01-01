//! Turns what the checkers found into problems at a file, line and column.

use std::path::Path;

use glassdeck_key_layers::error::LayerError;
use glassdeck_luau::ScriptError;
use glassdeck_luau_check::TypeProblem;
use glassdeck_mcp::{Mistake, Place, Problem, Severity};
use glassdeck_package::{MANIFEST, ManifestError, ManifestProblem, PackageError, PackageProblem, ResourceProblem as NameMistake, SpriteProblem};
use glassdeck_slang::ShaderError;
use glassdeck_slang::pack::ScriptCheck;
use glassdeck_slang::types::{ResourceMistake, ResourceProblem};
use serde::Serialize;

pub fn error_at(within: &str, place: Place, mistake: Mistake, message: impl Into<String>) -> Problem {
    Problem { error: Some(mistake), ..source_error(within, place, message) }
}

/// What Luau or Slang says about a script or a shader, which has only a place and a message.
fn source_error(within: &str, place: Place, message: impl Into<String>) -> Problem {
    Problem { within: within.to_owned(), place, severity: Severity::Error, message: message.into(), error: None }
}

pub fn mistake(kind: &str, value: Option<&str>) -> Mistake {
    Mistake { kind: kind.to_owned(), field: None, value: value.map(str::to_owned) }
}

fn in_file(file: &str, line: Option<u32>, column: Option<u32>) -> Place {
    Place::File { file: file.to_owned(), line, column }
}

pub fn script_problems(within: &str, check: &ScriptCheck) -> Vec<Problem> {
    let typed = check.problems.iter().map(|TypeProblem { file, line, column, message }| source_error(within, in_file(file, Some(*line), Some(*column)), message));
    let resources = check.resources.iter().map(|ResourceProblem { file, mistake }| error_at(within, in_file(file, None, None), resource_mistake(mistake), mistake.to_string()));
    typed.chain(resources).collect()
}

/// From a check that stopped: a shader that doesn't compile, which can have several mistakes, a package that
/// can't be packed, or a script that failed while it ran. `folder` is the package's.
pub fn failure_problems(within: &str, folder: &Path, error: &anyhow::Error) -> Vec<Problem> {
    if let Some(shader) = error.downcast_ref::<ShaderError>()
        && !shader.mistakes.is_empty()
    {
        return shader.mistakes.iter().map(|mistake| source_error(within, in_file(&mistake.file, Some(mistake.line), None), &mistake.message)).collect();
    }
    if let Some(package) = error.downcast_ref::<PackageError>() {
        return vec![package_problem(within, folder, package)];
    }
    if !error.is::<ScriptError>() && !error.is::<ShaderError>() {
        return vec![error_at(within, Place::Unknown {}, mistake("not_checked", None), format!("{error:#}"))];
    }
    let script = ScriptError::of(error);
    let place = script.file.map_or(Place::Unknown {}, |file| in_file(&file, script.line, None));
    vec![source_error(within, place, script.message)]
}

fn package_problem(within: &str, folder: &Path, error: &PackageError) -> Problem {
    if let Some(manifest) = error.manifest() {
        return field_problem(within, manifest);
    }
    let on_disk = || error.path.as_ref()?.strip_prefix(folder).ok().map(|file| file.to_string_lossy().replace('\\', "/")).filter(|file| !file.is_empty());
    let place = error.entry.clone().or_else(on_disk).map_or(Place::Unknown {}, |file| in_file(&file, None, None));
    error_at(within, place, package_mistake(&error.problem), error.problem.to_string())
}

fn package_mistake(problem: &PackageProblem) -> Mistake {
    match problem {
        PackageProblem::Resource(problem) => name_mistake(problem),
        PackageProblem::Sprite(problem) => sprite_mistake(problem),
        PackageProblem::Manifest(problem) => manifest_mistake(problem),
        PackageProblem::MissingApi => Mistake { field: Some("api".to_owned()), ..mistake("missing", None) },
        PackageProblem::NeedsNewer { needed } => Mistake { field: Some("api".to_owned()), ..mistake("needs_newer_glassdeck", Some(&needed.to_string())) },
        PackageProblem::System { .. } => mistake("unreadable", None),
        PackageProblem::Zip(_) => mistake("invalid_package_file", None),
        PackageProblem::Json(_) => mistake("not_json", None),
        PackageProblem::NoManifest { .. } => mistake("missing_file", Some(MANIFEST)),
        PackageProblem::OtherFormat { found, .. } => mistake("wrong_package_file", Some(found)),
        PackageProblem::NotNamedForItsId { .. } | PackageProblem::EntryName(_) | PackageProblem::WindowsName => mistake("invalid_file_name", None),
        PackageProblem::MissingFile { name, .. } => mistake("missing_file", Some(name)),
        PackageProblem::UnexpectedFile { name, .. } => mistake("unexpected_file", Some(name)),
        PackageProblem::TooLarge => mistake("too_large", None),
        PackageProblem::NotText => mistake("not_text", None),
        PackageProblem::EndedEarly => mistake("incomplete", None),
        PackageProblem::ChangedWhileReading => mistake("changed_while_reading", None),
        PackageProblem::WrongKind { id, .. } => mistake("wrong_type", Some(&id.to_string())),
        PackageProblem::VideoFormat(_) => mistake("invalid_video", None),
        PackageProblem::Picture(_) => mistake("invalid_picture", None),
        PackageProblem::Canvas(_) => mistake("invalid_canvas", None),
        PackageProblem::Murrine(_) => mistake("invalid_compiled_code", None),
        PackageProblem::NothingToCompile => mistake("missing_compiler", None),
        PackageProblem::Compile(_) => mistake("not_compiled", None),
        PackageProblem::Encode(_) => mistake("not_encoded", None),
        PackageProblem::Id(problem) => mistake("invalid_id", Some(&problem.id)),
        PackageProblem::Version(problem) => mistake("invalid_version", Some(&problem.version)),
        PackageProblem::BuildHex { value, .. } => mistake("invalid_build_id", Some(value)),
    }
}

/// What an error's own JSON has as its type, which is also what the app's screen gets.
fn type_of(error: &impl Serialize) -> String {
    let fields = serde_json::to_value(error).expect("writing an error as JSON should always work");
    fields["type"].as_str().expect("an error must have a type in its JSON").to_owned()
}

fn resource_mistake(problem: &ResourceMistake) -> Mistake {
    match problem {
        ResourceMistake::Name(problem) => name_mistake(problem),
        ResourceMistake::Sprite(problem) => sprite_mistake(problem),
        ResourceMistake::Unreadable(_) => mistake("unreadable", None),
    }
}

fn name_mistake(problem: &NameMistake) -> Mistake {
    let value = match problem {
        NameMistake::Name { name } | NameMistake::NotInAHalf { name } | NameMistake::Missing { name } => name,
        NameMistake::SameKey { key, .. } => key,
    };
    Mistake { kind: type_of(problem), field: None, value: Some(value.clone()) }
}

fn sprite_mistake(problem: &SpriteProblem) -> Mistake {
    let size = |w: &u32, h: &u32| Some(format!("{w}x{h}"));
    let (field, value) = match problem {
        SpriteProblem::Malformed { .. } | SpriteProblem::TooManyFrames => (None, None),
        SpriteProblem::CellSize { w, h } => (Some("cell"), size(w, h)),
        SpriteProblem::NoCells => (Some("cells"), Some("0".to_owned())),
        SpriteProblem::HasSlots | SpriteProblem::SlotTooSmall => (Some("slot"), None),
        SpriteProblem::NoDelay { frame: None } => (Some("delay"), Some("0".to_owned())),
        SpriteProblem::NoDelay { frame: Some(frame) } | SpriteProblem::DelayPastTheEnd { frame, .. } => (Some("delays"), Some(frame.to_string())),
        SpriteProblem::NotAFrame { frame } => (Some("delays"), Some(frame.clone())),
        SpriteProblem::TooFewCells { cells, .. } => (Some("cells"), Some(cells.to_string())),
        SpriteProblem::EmptyPart { frames } => (Some("cells"), Some(frames.to_string())),
        SpriteProblem::PartSize { width, height, .. } => (None, size(width, height)),
        SpriteProblem::NotASheet { name } | SpriteProblem::NoParts { first: name } | SpriteProblem::PartMissing { missing: name } => (None, Some(name.clone())),
        SpriteProblem::PartWithoutSheet { sheet: name } | SpriteProblem::PartIsNoPng { part: name } => (None, Some(name.clone())),
    };
    Mistake { kind: type_of(problem), field: field.map(str::to_owned), value }
}

/// From reading a package's manifest.
pub fn manifest_problem(within: &str, error: &PackageError) -> Problem {
    match error.manifest() {
        Some(manifest) => field_problem(within, manifest),
        None => error_at(within, in_file(MANIFEST, None, None), package_mistake(&error.problem), error.problem.to_string()),
    }
}

fn field_problem(within: &str, error: &ManifestError) -> Problem {
    let message = ManifestError { line: None, ..error.clone() }.to_string();
    error_at(within, in_file(MANIFEST, error.line, error.column), manifest_mistake(error), message)
}

fn manifest_mistake(error: &ManifestError) -> Mistake {
    Mistake { kind: kind_of(&error.problem), field: error.field.clone(), value: error.value.clone().or_else(|| layer_value(&error.problem)) }
}

fn layer_value(problem: &ManifestProblem) -> Option<String> {
    match problem {
        ManifestProblem::Layer(problem) => layer_mistake(problem).value,
        _ => None,
    }
}

fn kind_of(problem: &ManifestProblem) -> String {
    let kind = match problem {
        ManifestProblem::NotJson { .. } => "not_json",
        ManifestProblem::Missing | ManifestProblem::MissingFormat { .. } => "missing",
        ManifestProblem::WrongType { .. } => "wrong_type",
        ManifestProblem::Id(_) => "invalid_id",
        ManifestProblem::Version(_) => "invalid_version",
        ManifestProblem::UnknownPackageType => "unknown_package_type",
        ManifestProblem::UnknownContent => "unknown_content",
        ManifestProblem::OldFormat { .. } => "old_format",
        ManifestProblem::NewerFormat { .. } => "needs_newer_glassdeck",
        ManifestProblem::WidgetSize(_) => "invalid_widget_size",
        ManifestProblem::Linger(_) => "invalid_linger",
        ManifestProblem::Layer(problem) => return layer_mistake(problem).kind,
    };
    kind.to_owned()
}

pub fn layer_mistake(error: &LayerError) -> Mistake {
    let value = match error {
        LayerError::OnKey { problem, .. } => return layer_mistake(problem),
        LayerError::Malformed { .. } | LayerError::NoSubLayers => None,
        LayerError::SubLayerName { name, .. } | LayerError::SubLayerNameTaken { name } | LayerError::DynamicWithSlots { sub_layer: name } => Some(name),
        LayerError::OldPlacedKey { set } | LayerError::PlacedKeyWithoutId { set } | LayerError::SetNotListed { set } | LayerError::SetNotInstalled { set, .. } => Some(set),
        LayerError::PlacedKeyWithoutType { id } | LayerError::VisualWithOptions { id } | LayerError::NotDeclared { id, .. } | LayerError::WrongType { id, .. } => Some(id),
        LayerError::NotAKey { key, .. } => Some(key),
        LayerError::LayerNotSent { layer } => Some(layer),
    };
    Mistake { kind: type_of(error), field: None, value: value.cloned() }
}

pub fn unread_manifest(within: &str, error: &std::io::Error) -> Problem {
    error_at(within, in_file(MANIFEST, None, None), mistake("unreadable", None), format!("couldn't read the file: {error}"))
}

#[cfg(test)]
mod tests {
    use glassdeck_package::DeckManifest;

    use super::*;

    fn at(problem: &Problem) -> (&str, Option<u32>, Option<u32>) {
        match &problem.place {
            Place::File { file, line, column } => (file, *line, *column),
            other => panic!("no file: {other:?}"),
        }
    }

    fn problem_in(manifest: &str) -> Problem {
        let error = DeckManifest::parse(manifest.as_bytes()).and_then(|source| source.manifest()).unwrap_err();
        manifest_problem("w", &error)
    }

    #[test]
    fn a_manifest_mistake_is_at_its_line_with_its_type_field_and_value() {
        assert_eq!(at(&problem_in("{ \"format\": 1, \"title\" \n")).1, Some(2));
        let wrong = "{\n  \"format\": 1,\n  \"id\": \"local.user.a\",\n  \"title\": \"A\",\n  \"version\": \"1.x\",\n  \"type\": \"widget\"\n}";
        let problem = problem_in(wrong);
        assert_eq!(at(&problem), ("manifest.json", Some(5), None));
        assert!(!problem.message.contains("line 5"), "{problem:?}");
        assert_eq!(problem.error, Some(Mistake { kind: "invalid_version".into(), field: Some("version".into()), value: Some("1.x".into()) }));
    }

    #[test]
    fn a_file_that_cant_be_read_is_named_from_the_package_folder() {
        let folder = Path::new("library").join("w");
        let unreadable = PackageError { path: Some(folder.join("assets").join("host.luau")), ..PackageError::new(PackageProblem::NotText) };
        let problems = failure_problems("w", &folder, &anyhow::Error::from(unreadable));
        assert_eq!(at(&problems[0]), ("assets/host.luau", None, None));
    }

    #[test]
    fn a_package_mistake_has_its_type_and_the_file_it_names() {
        let missing = PackageError::new(PackageProblem::MissingFile { id: glassdeck_package::PackageId::parse("local.user.clock").unwrap(), name: "keyboard.luau".into() });
        let problems = failure_problems("w", Path::new("w"), &anyhow::Error::from(missing));
        assert_eq!(problems[0].error, Some(Mistake { kind: "missing_file".into(), field: None, value: Some("keyboard.luau".into()) }));
    }

    #[test]
    fn a_resource_mistake_has_its_type_field_and_value() {
        let mistake = |kind: &str, field: Option<&str>, value: &str| Mistake { kind: kind.into(), field: field.map(Into::into), value: Some(value.into()) };
        let sprite = ResourceMistake::Sprite(SpriteProblem::NoCells);
        assert_eq!(resource_mistake(&sprite), mistake("no_cells", Some("cells"), "0"));
        let name = ResourceMistake::Name(NameMistake::Name { name: "My Sun.svg".into() });
        assert_eq!(resource_mistake(&name), mistake("name", None, "My Sun.svg"));
    }

    #[test]
    fn a_layer_mistake_has_its_type_and_value_also_when_it_is_on_a_key() {
        let missing = LayerError::SetNotListed { set: "keyset.local.user.icons".into() };
        let wanted = Mistake { kind: "set_not_listed".into(), field: None, value: Some("keyset.local.user.icons".into()) };
        assert_eq!(layer_mistake(&missing), wanted);
        let on_key = LayerError::OnKey { layer: "layer.a".into(), sub_layer: "main".into(), key: "F7".into(), problem: Box::new(missing) };
        assert_eq!(layer_mistake(&on_key), wanted);
    }

    #[test]
    fn only_luaus_and_slangs_messages_have_no_type() {
        let problem = |error: anyhow::Error| failure_problems("w", Path::new("w"), &error).remove(0).error;
        assert_eq!(problem(anyhow::anyhow!("couldn't create the folder")).map(|mistake| mistake.kind), Some("not_checked".into()));
        assert_eq!(problem(ScriptError::message("attempt to index nil".into()).into()), None);
        assert_eq!(problem(ShaderError { status: glassdeck_slang::Status::CompileFailed, mistakes: Vec::new(), diagnostics: "no entry point".into() }.into()), None);
    }

    #[test]
    fn a_shader_error_is_a_problem_for_each_mistake() {
        use glassdeck_slang::ShaderMistake;
        let mistake = |line, message: &str| ShaderMistake { file: "canvas.slang".into(), line, code: 20001, message: message.into() };
        let error = ShaderError { status: glassdeck_slang::Status::CompileFailed, mistakes: vec![mistake(18, "unexpected '{'"), mistake(30, "undefined identifier 'nope'")], diagnostics: String::new() };
        let problems = failure_problems("c", Path::new("c"), &anyhow::Error::from(error).context("compiling"));
        assert_eq!(problems.iter().map(|problem| (at(problem).1, problem.message.as_str())).collect::<Vec<_>>(), [(Some(18), "unexpected '{'"), (Some(30), "undefined identifier 'nope'")]);
    }
}
