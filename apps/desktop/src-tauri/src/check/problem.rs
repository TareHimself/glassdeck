//! Turns what the checkers say, which is text, into problems at a file, line and column.

use glassdeck_mcp::{Place, Problem, Severity};
use glassdeck_package::{DeckManifest, MANIFEST};

use crate::script_errors::located;

pub fn error_at(within: &str, place: Place, message: impl Into<String>) -> Problem {
    Problem { within: within.to_owned(), place, severity: Severity::Error, message: message.into() }
}

fn in_file(file: &str, line: Option<u32>, column: Option<u32>) -> Place {
    Place::File { file: file.to_owned(), line, column }
}

/// From a script check: `lines` are "name:line:column: message", where a long message goes on in the lines
/// after it, and end with the `resource` problems, which have no place.
pub fn type_problems(within: &str, lines: &[String], resource: &[String]) -> Vec<Problem> {
    let typed = &lines[..lines.len().saturating_sub(resource.len())];
    let mut problems: Vec<Problem> = Vec::new();
    for line in typed {
        match (type_problem(line), problems.last_mut()) {
            (Some((place, message)), _) => problems.push(error_at(within, place, message)),
            (None, Some(last)) => {
                last.message.push('\n');
                last.message.push_str(line);
            }
            (None, None) => problems.push(error_at(within, Place::Unknown {}, line)),
        }
    }
    problems.extend(resource.iter().map(|problem| error_at(within, Place::Unknown {}, problem)));
    problems
}

fn type_problem(line: &str) -> Option<(Place, &str)> {
    let mut parts = line.splitn(4, ':');
    let (file, line, column, message) = (parts.next()?, parts.next()?, parts.next()?, parts.next()?);
    let place = in_file(file, Some(line.parse().ok()?), Some(column.parse().ok()?));
    file.ends_with(".luau").then_some((place, message.trim_start()))
}

/// From a check that stopped: a shader that doesn't compile, which can have several mistakes, or a script
/// that failed while it ran.
pub fn failure_problems(within: &str, error: &anyhow::Error) -> Vec<Problem> {
    let text = format!("{error:#}");
    let shader: Vec<Problem> = text.lines().filter_map(shader_problem).map(|(place, message)| error_at(within, place, message)).collect();
    if !shader.is_empty() {
        return shader;
    }
    let found = located(&text);
    let place = found.file.map_or(Place::Unknown {}, |file| in_file(&file, found.line, None));
    vec![error_at(within, place, found.message)]
}

/// Slang's "canvas.slang(18): error 20001: message", also with its own text before the file.
/// It counts lines from 1, and 0 means the compiler itself.
fn shader_problem(text: &str) -> Option<(Place, &str)> {
    let (before, message) = text.split_once("): error ").or_else(|| text.split_once("): fatal error "))?;
    let (file, line) = before.rsplit_once('(')?;
    let file = file.rsplit(' ').next().filter(|file| !file.is_empty())?;
    let line = line.parse().ok().filter(|line| *line > 0)?;
    let message = message.split_once(": ").map_or(message, |(_code, message)| message);
    Some((in_file(file, Some(line), None), message))
}

/// `error` is from parsing the manifest `text`. A mistake in one field comes without a line, and reading
/// the text straight into a manifest finds it.
pub fn manifest_problem(within: &str, text: &[u8], error: &anyhow::Error) -> Problem {
    let with_line = |e: &serde_json::Error| (e.line() > 0).then(|| json_error(within, MANIFEST, e));
    let broken = error.chain().find_map(|cause| cause.downcast_ref()).and_then(with_line);
    let wrong_field = || serde_json::from_slice::<DeckManifest>(text).err().as_ref().and_then(with_line);
    broken.or_else(wrong_field).unwrap_or_else(|| error_at(within, in_file(MANIFEST, None, None), format!("{error:#}")))
}

pub fn unread_manifest(within: &str, error: &std::io::Error) -> Problem {
    error_at(within, in_file(MANIFEST, None, None), format!("reading it: {error}"))
}

/// At the line `details` starts on, as what's wrong is somewhere in it.
pub fn details_problem(within: &str, text: &[u8], error: &anyhow::Error) -> Problem {
    let line = String::from_utf8_lossy(text).lines().position(|line| line.trim_start().starts_with("\"details\"")).and_then(|line| u32::try_from(line + 1).ok());
    error_at(within, in_file(MANIFEST, line, None), format!("details: {error:#}"))
}

pub fn json_error(within: &str, file: &str, error: &serde_json::Error) -> Problem {
    let from_one = |at: usize| u32::try_from(at).ok().filter(|at| *at > 0);
    error_at(within, in_file(file, from_one(error.line()), from_one(error.column())), json_message(error))
}

/// What's wrong, without the line and column that serde writes after it.
pub fn json_message(error: &serde_json::Error) -> String {
    let text = error.to_string();
    text.split_once(" at line ").map_or(text.clone(), |(message, _)| message.to_owned())
}

#[cfg(test)]
mod tests {
    use anyhow::anyhow;

    use super::*;

    fn at(problem: &Problem) -> (&str, Option<u32>, Option<u32>) {
        match &problem.place {
            Place::File { file, line, column } => (file, *line, *column),
            other => panic!("no file: {other:?}"),
        }
    }

    #[test]
    fn a_long_type_message_stays_one_problem_and_resources_have_no_place() {
        let lines = ["keyboard.luau:20:19: Type", "\t'string'", "could not be converted into", "\t'number'", "config.luau:1:1: Unknown global", "assets/keyboard: two files are named a"].map(str::to_owned);
        let problems = type_problems("w", &lines, &lines[5..]);
        assert_eq!(problems.len(), 3);
        assert_eq!(at(&problems[0]), ("keyboard.luau", Some(20), Some(19)));
        assert_eq!(problems[0].message, "Type\n\t'string'\ncould not be converted into\n\t'number'");
        assert_eq!(at(&problems[1]), ("config.luau", Some(1), Some(1)));
        assert_eq!(problems[2].place, Place::Unknown {});
    }

    #[test]
    fn every_shader_mistake_is_a_problem_but_not_the_compiler_giving_up() {
        let text = "CompileFailed: canvas.slang(18): error 20001: unexpected '{', expected identifier\nfloat broken( { return nope; }\n              ^\ncanvas.slang(30): error 30015: undefined identifier 'nope'\n(0): error 39999: import of module 'canvas' failed\n(0): fatal error 39999: compilation ceased";
        let problems = failure_problems("c", &anyhow!(text));
        assert_eq!(problems.iter().map(at).collect::<Vec<_>>(), [("canvas.slang", Some(18), None), ("canvas.slang", Some(30), None)]);
        assert_eq!(problems[0].message, "unexpected '{', expected identifier");
    }

    #[test]
    fn a_manifest_mistake_is_at_its_line_also_when_the_json_is_fine() {
        let broken = b"{ \"format\": 1, \"title\" \n";
        assert_eq!(at(&manifest_problem("w", broken, &DeckManifest::parse(broken).unwrap_err())).1, Some(2));
        let wrong = b"{\n  \"format\": 1,\n  \"id\": \"local.user.a\",\n  \"title\": 5,\n  \"version\": \"1.0.0\",\n  \"type\": \"widget\"\n}";
        let problem = manifest_problem("w", wrong, &DeckManifest::parse(wrong).unwrap_err());
        assert_eq!(at(&problem).1, Some(4), "{problem:?}");
        assert!(!problem.message.contains("at line"), "{problem:?}");
    }
}
