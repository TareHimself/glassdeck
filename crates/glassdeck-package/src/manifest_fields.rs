//! Reads a `manifest.json` field by field, so that an error says which field is wrong, what it has and on
//! which line.

use std::fmt;

use glassdeck_key_layers::error::LayerError;
use serde::de::DeserializeOwned;
use serde_json::{Map, Value};

use crate::manifest::{IdError, LingerError, VersionError, WidgetSizeProblem};
use crate::{ApiVersion, PackageId, PackageType, Version};

/// What is wrong in a `manifest.json`, and where.
#[derive(Clone, Debug, PartialEq)]
pub struct ManifestError {
    /// Such as `version` or `details.format`; none when the file isn't JSON
    pub field: Option<String>,
    /// What the field has, unless it's missing or an object
    pub value: Option<String>,
    /// From 1
    pub line: Option<u32>,
    pub column: Option<u32>,
    pub problem: Box<ManifestProblem>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum ManifestProblem {
    /// It isn't JSON; the message is serde's
    NotJson { message: String },
    Missing,
    /// It has another type than the field takes; the message is serde's
    WrongType { message: String },
    Id(IdError),
    Version(VersionError),
    UnknownPackageType,
    UnknownContent,
    MissingFormat { ours: u32 },
    OldFormat { ours: u32 },
    NewerFormat { ours: u32 },
    WidgetSize(WidgetSizeProblem),
    Linger(LingerError),
    Layer(LayerError),
}

impl ManifestError {
    pub(crate) fn in_field(field: &str, problem: ManifestProblem) -> Self {
        Self { field: Some(field.to_owned()), value: None, line: None, column: None, problem: Box::new(problem) }
    }

    pub(crate) fn with_value(mut self, value: Option<&Value>) -> Self {
        self.value = match value {
            None | Some(Value::Object(_) | Value::Array(_)) => None,
            Some(Value::String(text)) => Some(text.clone()),
            Some(other) => Some(other.to_string()),
        };
        self
    }

    pub(crate) fn on_line(mut self, line: Option<u32>) -> Self {
        self.line = line;
        self
    }

    fn not_json(error: &serde_json::Error) -> Self {
        let from_one = |at: usize| u32::try_from(at).ok().filter(|at| *at > 0);
        let problem = ManifestProblem::NotJson { message: without_place(error) };
        Self { field: None, value: None, line: from_one(error.line()), column: from_one(error.column()), problem: Box::new(problem) }
    }
}

/// What's wrong, without the line and column that serde writes after it.
pub(crate) fn without_place(error: &serde_json::Error) -> String {
    let text = error.to_string();
    text.split_once(" at line ").map_or(text.clone(), |(message, _)| message.to_owned())
}

impl fmt::Display for ManifestError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if let Some(line) = self.line {
            write!(f, "line {line}: ")?;
        }
        if let Some(field) = &self.field {
            write!(f, "\"{field}\" ")?;
        }
        let has = self.value.as_deref().unwrap_or("something else");
        match &*self.problem {
            ManifestProblem::NotJson { message } => write!(f, "the file isn't valid JSON: {message}"),
            ManifestProblem::Missing => write!(f, "is missing"),
            ManifestProblem::WrongType { message } => write!(f, "is wrong: {message}"),
            ManifestProblem::Id(problem) => write!(f, "is wrong: {problem}"),
            ManifestProblem::Version(problem) => write!(f, "is wrong: {problem}"),
            ManifestProblem::UnknownPackageType => write!(f, "is {has}, but it must be one of {}", PackageType::names()),
            ManifestProblem::UnknownContent => write!(f, "is {has}, but it must be canvas, video or image"),
            ManifestProblem::MissingFormat { ours } => write!(f, "must be a number, for example \"format\": {ours}"),
            ManifestProblem::OldFormat { ours } => write!(f, "is {has}, which is too old. This Glassdeck reads {ours}"),
            ManifestProblem::NewerFormat { ours } => write!(f, "is {has}, and this Glassdeck reads {ours}. Update Glassdeck"),
            ManifestProblem::WidgetSize(problem) => write!(f, "is wrong: {problem}"),
            ManifestProblem::Linger(LingerError { linger, longest }) => write!(f, "is {linger} seconds, but it must be 0 to {longest}"),
            ManifestProblem::Layer(problem) => write!(f, "is wrong: {problem}"),
        }
    }
}

impl std::error::Error for ManifestError {}

/// Checks a `format` against this build's.
pub(crate) fn check_format(field: &str, found: Option<&Value>, ours: u32) -> Result<(), ManifestError> {
    let problem = match found.and_then(Value::as_u64) {
        Some(found) if found == u64::from(ours) => return Ok(()),
        Some(found) if found > u64::from(ours) => ManifestProblem::NewerFormat { ours },
        Some(_) => ManifestProblem::OldFormat { ours },
        None => ManifestProblem::MissingFormat { ours },
    };
    Err(ManifestError::in_field(field, problem).with_value(found))
}

/// A manifest's fields, and its text to find their lines.
pub(crate) struct Fields<'a> {
    text: &'a [u8],
    values: Map<String, Value>,
}

impl<'a> Fields<'a> {
    pub(crate) fn of(text: &'a [u8]) -> Result<Self, ManifestError> {
        Ok(Self { text, values: serde_json::from_slice(text).map_err(|e| ManifestError::not_json(&e))? })
    }

    pub(crate) fn into_values(self) -> Map<String, Value> {
        self.values
    }

    pub(crate) fn has(&self, field: &str) -> bool {
        self.values.contains_key(field)
    }

    /// The line the field is on.
    pub(crate) fn line(&self, field: &str) -> Option<u32> {
        let key = format!("\"{field}\"");
        let text = String::from_utf8_lossy(self.text);
        let is_field = |line: &str| line.split_once(&key).is_some_and(|(_, after)| after.trim_start().starts_with(':'));
        text.lines().position(is_field).and_then(|line| u32::try_from(line + 1).ok())
    }

    pub(crate) fn check_format(&self, ours: u32) -> Result<(), ManifestError> {
        check_format("format", self.values.get("format"), ours).map_err(|e| e.on_line(self.line("format")))
    }

    pub(crate) fn required<T: DeserializeOwned>(&self, field: &str) -> Result<T, ManifestError> {
        self.optional(field)?.ok_or_else(|| ManifestError::in_field(field, ManifestProblem::Missing))
    }

    /// A field that is `null` counts as left out.
    pub(crate) fn optional<T: DeserializeOwned>(&self, field: &str) -> Result<Option<T>, ManifestError> {
        let Some(value) = self.values.get(field) else { return Ok(None) };
        serde_json::from_value(value.clone()).map_err(|e| self.refused(field, ManifestProblem::WrongType { message: e.to_string() }))
    }

    pub(crate) fn id(&self) -> Result<PackageId, ManifestError> {
        PackageId::parse(&self.required::<String>("id")?).map_err(|e| self.refused("id", ManifestProblem::Id(e)))
    }

    pub(crate) fn version(&self) -> Result<Version, ManifestError> {
        Version::parse(&self.required::<String>("version")?).map_err(|e| self.refused("version", ManifestProblem::Version(e)))
    }

    pub(crate) fn api(&self) -> Result<Option<ApiVersion>, ManifestError> {
        let Some(text) = self.optional::<String>("api")? else { return Ok(None) };
        ApiVersion::parse(&text).map(Some).map_err(|e| self.refused("api", ManifestProblem::Version(e)))
    }

    pub(crate) fn package_type(&self) -> Result<PackageType, ManifestError> {
        PackageType::parse(&self.required::<String>("type")?).ok_or_else(|| self.refused("type", ManifestProblem::UnknownPackageType))
    }

    fn refused(&self, field: &str, problem: ManifestProblem) -> ManifestError {
        ManifestError::in_field(field, problem).with_value(self.values.get(field)).on_line(self.line(field))
    }
}

#[cfg(test)]
mod tests {
    use crate::DeckManifest;

    const CLOCK: &str = "{\n  \"format\": 1,\n  \"id\": \"local.user.clock\",\n  \"title\": \"Clock\",\n  \"version\": \"1.0.0\",\n  \"type\": \"widget\"\n}";

    #[test]
    fn a_wrong_field_is_named_with_its_value_and_line() {
        for (from, to, line, says) in [
            ("1.0.0", "1.x", 5, "line 5: \"version\" is wrong: \"1.x\" isn't a valid version. Use three numbers separated by dots, for example 1.0.0"),
            ("local.user.clock", "Clock", 3, "line 3: \"id\" is wrong: \"Clock\" isn't a package id. Use three parts with a to z, 0 to 9 and -, for example local.user.clock"),
            ("\"Clock\"", "5", 4, "line 4: \"title\" is wrong: invalid type: integer `5`, expected a string"),
            ("\"widget\"", "\"wigdet\"", 6, "line 6: \"type\" is wigdet, but it must be one of background, widget, effect, key_set, controller, layer"),
            ("\"format\": 1", "\"format\": 9", 2, "line 2: \"format\" is 9, and this Glassdeck reads 1. Update Glassdeck"),
        ] {
            let error = DeckManifest::parse(CLOCK.replace(from, to).as_bytes()).unwrap_err();
            assert_eq!(error.manifest().unwrap().line, Some(line));
            assert_eq!(error.to_string(), says);
        }
        let missing = DeckManifest::parse(CLOCK.replace("title", "tittle").as_bytes()).unwrap_err();
        assert_eq!(missing.to_string(), "\"title\" is missing");
        let broken = DeckManifest::parse(b"{\n  \"format\" 1 }").unwrap_err();
        assert_eq!(broken.to_string(), "line 2: the file isn't valid JSON: expected `:`");
    }
}
