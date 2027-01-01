//! What can go wrong with a package. `Display` is for developers: logs, the command line and the AI tools.

use std::error::Error;
use std::fmt;
use std::io;
use std::path::{Path, PathBuf};

use crate::canvas::CanvasProblem;
use crate::manifest::SpecMismatch;
use crate::manifest_fields::{ManifestError, ManifestProblem};
use crate::murrine::MurrineProblem;
use crate::pictures::PictureProblem;
use crate::resource::ResourceProblem;
use crate::sprite::SpriteProblem;
use crate::zip::{NameProblem, ZipError};
use crate::{API, ApiVersion, IdError, MANIFEST, PackageId, VersionError};

pub type Result<T, E = PackageError> = std::result::Result<T, E>;

/// What a caller's own code failed with, such as the shader compiler.
pub type OtherError = Box<dyn Error + Send + Sync>;

#[derive(Debug)]
pub struct PackageError {
    /// The file or folder on disk, if it's about one
    pub path: Option<PathBuf>,
    /// The file inside the package, such as `assets/keyboard/run.sprite.json`
    pub entry: Option<String>,
    pub problem: Box<PackageProblem>,
}

#[derive(Debug)]
pub enum PackageProblem {
    System { doing: Doing, error: io::Error },
    Zip(ZipError),
    Json(serde_json::Error),
    Manifest(ManifestError),
    NoManifest { extension: &'static str },
    /// It's the other of the two package formats
    OtherFormat { found: &'static str, needed: &'static str },
    NotNamedForItsId { extension: &'static str, id: Option<IdError> },
    MissingApi,
    NeedsNewer { needed: ApiVersion },
    MissingFile { id: PackageId, name: String },
    /// A file that a package of its type can't have
    UnexpectedFile { id: PackageId, extension: &'static str, name: String },
    EntryName(NameProblem),
    /// Windows can't have a file with that name
    WindowsName,
    TooLarge,
    NotText,
    EndedEarly,
    ChangedWhileReading,
    WrongKind { id: PackageId, needed: &'static str },
    VideoFormat(SpecMismatch),
    Resource(ResourceProblem),
    Sprite(SpriteProblem),
    Picture(PictureProblem),
    Canvas(CanvasProblem),
    Murrine(MurrineProblem),
    /// A canvas's or shader effect's board was asked for without a compiler
    NothingToCompile,
    Compile(OtherError),
    Encode(OtherError),
    Id(IdError),
    Version(VersionError),
    /// A build's id or API fingerprint that isn't one
    BuildHex { what: &'static str, digits: usize, value: String },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Doing {
    Open,
    Read,
    Create,
    Write,
    Move,
}

impl PackageError {
    pub fn new(problem: impl Into<PackageProblem>) -> Self {
        Self { path: None, entry: None, problem: Box::new(problem.into()) }
    }

    /// Whether the package is for a newer Glassdeck than this one.
    pub fn needs_newer_glassdeck(&self) -> bool {
        match &*self.problem {
            PackageProblem::NeedsNewer { .. } => true,
            PackageProblem::Manifest(manifest) => matches!(*manifest.problem, ManifestProblem::NewerFormat { .. }),
            _ => false,
        }
    }

    pub fn manifest(&self) -> Option<&ManifestError> {
        match &*self.problem {
            PackageProblem::Manifest(manifest) => Some(manifest),
            _ => None,
        }
    }

    /// With the file on disk it's about, unless it has one.
    #[must_use]
    pub fn at(mut self, path: &Path) -> Self {
        self.path.get_or_insert_with(|| path.to_owned());
        self
    }

    /// With the file inside the package it's about, unless it has one.
    #[must_use]
    pub fn in_entry(mut self, entry: impl fmt::Display) -> Self {
        self.entry.get_or_insert_with(|| entry.to_string());
        self
    }
}

impl<P: Into<PackageProblem>> From<P> for PackageError {
    fn from(problem: P) -> Self {
        Self::new(problem)
    }
}

macro_rules! problems {
    ($($from:ty => $variant:ident),* $(,)?) => {
        $(impl From<$from> for PackageProblem {
            fn from(problem: $from) -> Self {
                Self::$variant(problem)
            }
        })*
    };
}

problems! {
    ZipError => Zip,
    serde_json::Error => Json,
    ManifestError => Manifest,
    NameProblem => EntryName,
    SpecMismatch => VideoFormat,
    ResourceProblem => Resource,
    SpriteProblem => Sprite,
    PictureProblem => Picture,
    CanvasProblem => Canvas,
    MurrineProblem => Murrine,
    IdError => Id,
    VersionError => Version,
}

/// `.at(path)` and `.in_entry(name)` on a result.
pub(crate) trait Located<T> {
    fn at(self, path: &Path) -> Result<T>;
    fn in_entry(self, entry: impl fmt::Display) -> Result<T>;
}

impl<T, E: Into<PackageError>> Located<T> for Result<T, E> {
    fn at(self, path: &Path) -> Result<T> {
        self.map_err(|e| e.into().at(path))
    }

    fn in_entry(self, entry: impl fmt::Display) -> Result<T> {
        self.map_err(|e| e.into().in_entry(entry))
    }
}

/// What the program was doing to which file when the system refused.
pub(crate) trait Io<T> {
    fn doing(self, doing: Doing) -> Result<T>;
}

impl<T> Io<T> for io::Result<T> {
    fn doing(self, doing: Doing) -> Result<T> {
        self.map_err(|error| PackageProblem::System { doing, error }.into())
    }
}

impl fmt::Display for Doing {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Open => "open",
            Self::Read => "read",
            Self::Create => "create",
            Self::Write => "write",
            Self::Move => "replace",
        })
    }
}

impl fmt::Display for PackageError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if let Some(path) = &self.path {
            write!(f, "{}: ", path.display())?;
        }
        if let Some(entry) = &self.entry {
            write!(f, "{entry}: ")?;
        }
        self.problem.fmt(f)
    }
}

impl Error for PackageError {}

impl fmt::Display for PackageProblem {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::System { doing, error } => write!(f, "couldn't {doing} it: {error}"),
            Self::Zip(problem) => problem.fmt(f),
            Self::Json(problem) => problem.fmt(f),
            Self::Manifest(problem) => problem.fmt(f),
            Self::NoManifest { extension } => write!(f, "the file isn't a .{extension}, because it has no {MANIFEST}"),
            Self::OtherFormat { found, needed } => write!(f, "this is a .{found}, not a .{needed}"),
            Self::NotNamedForItsId { extension, id: None } => write!(f, "the file name must end in .{extension}"),
            Self::NotNamedForItsId { extension, id: Some(id) } => write!(f, "the file name must be the package's type and id, then .{extension}: {id}"),
            Self::MissingApi => write!(f, "\"api\" is missing. A package with a script or shader needs the API version it was written for, for example \"api\": \"{API}\""),
            Self::NeedsNewer { needed } => write!(f, "the package needs API {needed}, and this Glassdeck has {API}. Update Glassdeck"),
            Self::MissingFile { id, name } => write!(f, "{id} is missing {name}"),
            Self::UnexpectedFile { id, extension, name } => write!(f, "{id} has {name}, which a .{extension} of its type can't have"),
            Self::EntryName(problem) => problem.fmt(f),
            Self::WindowsName => write!(f, "Windows doesn't allow this file name"),
            Self::TooLarge => write!(f, "the file is too large"),
            Self::NotText => write!(f, "the file isn't UTF-8 text"),
            Self::EndedEarly => write!(f, "the file ended early"),
            Self::ChangedWhileReading => write!(f, "the file changed while it was being read"),
            Self::WrongKind { id, needed } => write!(f, "{id} isn't a {needed}"),
            Self::VideoFormat(problem) => problem.fmt(f),
            Self::Resource(problem) => problem.fmt(f),
            Self::Sprite(problem) => problem.fmt(f),
            Self::Picture(problem) => problem.fmt(f),
            Self::Canvas(problem) => problem.fmt(f),
            Self::Murrine(problem) => problem.fmt(f),
            Self::NothingToCompile => write!(f, "the package has a shader, and there is no compiler here to compile it"),
            Self::Compile(error) => with_causes(f, &**error),
            Self::Encode(error) => {
                f.write_str("couldn't encode the picture: ")?;
                with_causes(f, &**error)
            }
            Self::Id(problem) => problem.fmt(f),
            Self::Version(problem) => problem.fmt(f),
            Self::BuildHex { what, digits, value } => write!(f, "{value:?} isn't {what}. It must be {digits} lowercase hex digits"),
        }
    }
}

fn with_causes(f: &mut fmt::Formatter<'_>, error: &(dyn Error + 'static)) -> fmt::Result {
    fmt::Display::fmt(error, f)?;
    let mut cause = error.source();
    while let Some(error) = cause {
        write!(f, ": {error}")?;
        cause = error.source();
    }
    Ok(())
}

/// The id a package is known by, for a message about one that is open.
pub(crate) fn missing(id: &PackageId, name: impl Into<String>) -> PackageProblem {
    PackageProblem::MissingFile { id: id.clone(), name: name.into() }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_message_has_the_file_the_entry_and_the_problem_once() {
        let error = PackageError::new(PackageProblem::NotText).in_entry("host.luau").at(Path::new("clock.deck")).at(Path::new("other"));
        assert_eq!(error.to_string(), "clock.deck: host.luau: the file isn't UTF-8 text");
        assert!(error.source().is_none(), "a chain would print it twice");
    }
}
