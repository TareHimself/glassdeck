//! Why something in the library couldn't be done. The screen picks its own sentence from the variant and its
//! fields. `Display` is for developers: the log and the AI tools.

use std::fmt;
use std::path::Path;

use glassdeck_key_layers::error::LayerError;
use glassdeck_package::{IdError, LingerError, ManifestProblem, PackageError, PackageType, VersionError};
use serde::Serialize;
use specta::Type;

use crate::images::ImageProblem;
use crate::library::SizeProblem;
use crate::logged::logged;
use crate::resources::ResourceError;
use crate::secrets::SecretProblem;
use crate::videos::CutError;

#[derive(Clone, Debug, PartialEq, Serialize, Type)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum LibraryError {
    MissingTitle,
    /// One of a key set's designed keys
    DesignedKeyUntitled { id: String },
    /// A designed key's id that is empty, or that another one has
    DesignedKeyId { id: String },
    InvalidId { problem: IdError },
    InvalidSize { problem: SizeProblem },
    AlreadyExists { id: String },
    NotFound { id: String },
    /// A layer that a setup uses
    LayerMissing { id: String },
    /// A background's video file that can't be read; the log says why
    BadVideo,
    /// A crop or loop that doesn't fit the video
    InvalidCut { problem: CutError },
    /// A video background whose files change until its conversion ends
    StillConverting { id: String },
    /// A picture for an image background that can't be read
    BadImage { file: String, problem: ImageProblem },
    /// A file to import that isn't a `.deck` this build reads; the log says why
    NotAPackage,
    /// A `.deck` to import that holds another type of package
    WrongType { id: String, wanted: PackageType },
    /// How long a key effect goes on after the key is released
    InvalidLinger { problem: LingerError },
    InvalidVersion { problem: VersionError },
    /// A preview time that isn't a number of seconds from 0 on
    InvalidTime,
    /// The type checker couldn't run, such as its native library missing
    CheckerUnavailable,
    /// A folder in the library that can't be opened as its package; `id` is the folder's name
    Unreadable { id: String, why: Unopenable },
    /// Files that changed since the editor opened them; saving over `revision` replaces them as they are now
    ChangedOnDisk { revision: String },
    /// A layer whose sub-layers can't be saved like that
    InvalidLayer { problem: LayerError },
    /// A layer deleted since the editor opened it
    DeletedOnDisk,
    /// A resource name, move or file the gallery can't use
    InvalidResource { problem: ResourceError },
    /// A secret's name or value that can't be kept
    InvalidSecret { problem: SecretProblem },
    /// A package whose board couldn't be built for the keyboard, mostly from its own shaders; the log says why
    NotBuilt { id: String },
    /// A file or folder that couldn't be read or written; the log says which.
    Io,
    /// Something else that went wrong; the log says why
    Failed { task: LibraryTask },
}

/// What couldn't be done.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum LibraryTask {
    Pack { id: String },
    BuildPackages,
    DrawKeys { id: String },
    ReadOptions,
    PickFile,
    Delete { id: String },
    DeleteSecrets { id: String },
    ShowInExplorer { id: String },
    SavePicture,
    /// The app's own mistake, such as a panic
    Internal,
}

/// Why a library folder can't be opened as its package.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum Unopenable {
    NeedsNewerGlassdeck,
    ManifestMistake,
    FilesUnreadable,
    /// A layer that says something Glassdeck can't use
    LayerMistake { problem: LayerError },
}

impl fmt::Display for LibraryError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::MissingTitle => f.write_str("the title is missing"),
            Self::DesignedKeyUntitled { id } => write!(f, "the designed key {id:?} has no title"),
            Self::DesignedKeyId { id } if id.is_empty() => f.write_str("a designed key has no id"),
            Self::DesignedKeyId { id } => write!(f, "two designed keys have the id {id:?}"),
            Self::InvalidId { problem } => problem.fmt(f),
            Self::InvalidSize { problem } => problem.fmt(f),
            Self::AlreadyExists { id } => write!(f, "{id} already exists in the library"),
            Self::NotFound { id } | Self::LayerMissing { id } => write!(f, "{id} isn't in the library"),
            Self::BadVideo => write!(f, "couldn't read the video. {LOGGED}"),
            Self::InvalidCut { problem } => problem.fmt(f),
            Self::StillConverting { id } => write!(f, "{id} is still being converted"),
            Self::BadImage { file, problem } => write!(f, "{file}: {problem}"),
            Self::NotAPackage => write!(f, "the file isn't a .deck. {LOGGED}"),
            Self::WrongType { id, wanted } => write!(f, "{id} isn't a {}", wanted.as_str()),
            Self::InvalidLinger { problem } => problem.fmt(f),
            Self::InvalidVersion { problem } => problem.fmt(f),
            Self::InvalidTime => f.write_str("the preview time must be 0 seconds or more"),
            Self::CheckerUnavailable => write!(f, "couldn't start the type checker. {LOGGED}"),
            Self::Unreadable { id, why } => write!(f, "couldn't open {id}: {why}"),
            Self::ChangedOnDisk { .. } => f.write_str("the files changed since they were opened"),
            Self::InvalidLayer { problem } => problem.fmt(f),
            Self::DeletedOnDisk => f.write_str("the layer was deleted since it was opened"),
            Self::InvalidResource { problem } => problem.fmt(f),
            Self::InvalidSecret { problem } => problem.fmt(f),
            Self::NotBuilt { id } => write!(f, "couldn't build {id} for the keyboard. {LOGGED}"),
            Self::Io => write!(f, "couldn't read or write a file. {LOGGED}"),
            Self::Failed { task } => write!(f, "{task}. {LOGGED}"),
        }
    }
}

impl fmt::Display for LibraryTask {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Pack { id } => write!(f, "couldn't pack {id}"),
            Self::BuildPackages => f.write_str("couldn't build the packages for the keyboard"),
            Self::DrawKeys { id } => write!(f, "couldn't draw the keys of {id}"),
            Self::ReadOptions => f.write_str("couldn't read the options"),
            Self::PickFile => f.write_str("couldn't open the file picker"),
            Self::Delete { id } => write!(f, "couldn't move {id} to the Recycle Bin"),
            Self::DeleteSecrets { id } => write!(f, "deleted {id}, but couldn't delete its secrets"),
            Self::ShowInExplorer { id } => write!(f, "couldn't show {id} in File Explorer"),
            Self::SavePicture => f.write_str("couldn't save the picture"),
            Self::Internal => f.write_str("Glassdeck has an internal error"),
        }
    }
}

const LOGGED: &str = "Glassdeck's log has the details";

impl fmt::Display for Unopenable {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NeedsNewerGlassdeck => f.write_str("it needs a newer Glassdeck"),
            Self::ManifestMistake => f.write_str("its manifest.json has a mistake"),
            Self::FilesUnreadable => f.write_str("couldn't read its files"),
            Self::LayerMistake { problem } => problem.fmt(f),
        }
    }
}

impl std::error::Error for LibraryError {}

/// What was typed or picked can't be used. The log gets `error` with its data, and the screen gets `shown`.
pub(crate) fn refused(error: impl Into<anyhow::Error>, shown: LibraryError) -> LibraryError {
    logged("checking the input", &error.into(), shown)
}

pub(crate) fn io(context: String) -> impl FnOnce(std::io::Error) -> LibraryError {
    move |e| logged(&context, &e.into(), LibraryError::Io)
}

pub(crate) fn failed<E: Into<anyhow::Error>>(task: LibraryTask) -> impl FnOnce(E) -> LibraryError {
    move |e| logged(&task.to_string(), &e.into(), LibraryError::Failed { task })
}

/// A mistake of the app itself while `doing` something.
pub(crate) fn internal<E: Into<anyhow::Error>>(doing: &str) -> impl FnOnce(E) -> LibraryError {
    move |e| logged(doing, &e.into(), LibraryError::Failed { task: LibraryTask::Internal })
}

pub(crate) fn not_a_package(e: PackageError) -> LibraryError {
    logged("importing a .deck", &e.into(), LibraryError::NotAPackage)
}

pub(crate) fn checker_unavailable(e: impl Into<anyhow::Error>) -> LibraryError {
    logged("starting the type checker", &e.into(), LibraryError::CheckerUnavailable)
}

pub(crate) fn unopenable(folder: &Path, why: Unopenable, e: &anyhow::Error) -> LibraryError {
    let id = folder.file_name().map_or_else(|| folder.display().to_string(), |name| name.to_string_lossy().into_owned());
    logged(&format!("opening {}", folder.display()), e, LibraryError::Unreadable { id, why })
}

/// For an error reading the folder's manifest.json.
pub(crate) fn bad_manifest(folder: &Path) -> impl FnOnce(PackageError) -> LibraryError {
    move |e| {
        let why = match e.manifest().map(|manifest| &*manifest.problem) {
            _ if e.needs_newer_glassdeck() => Unopenable::NeedsNewerGlassdeck,
            Some(ManifestProblem::Layer(problem)) => Unopenable::LayerMistake { problem: problem.clone() },
            _ => Unopenable::ManifestMistake,
        };
        unopenable(folder, why, &e.into())
    }
}

/// For an error reading any of the folder's other files.
pub(crate) fn unreadable_files<E: Into<anyhow::Error>>(folder: &Path) -> impl FnOnce(E) -> LibraryError {
    move |e| unopenable(folder, Unopenable::FilesUnreadable, &e.into())
}

#[cfg(test)]
mod tests {
    use glassdeck_api::{ApiError, ErrorCode, Event, StoppedLayer};
    use glassdeck_package::{PackageId, PackageProblem};

    use super::*;
    use crate::boards::BuildError;
    use crate::library::{NewPackage, parse_version};
    use crate::logged::child::log_of;
    use crate::{glassdeckd, resources, videos};

    #[test]
    fn the_log_has_what_the_screen_says_in_its_own_words() {
        let Some(log) = log_of("library_error::tests::the_log_has_what_the_screen_says_in_its_own_words") else {
            return cause_one_of_each();
        };
        let data = ["My Clock", "1.x", "a\\\\b.png", "12 s", "8.5 s", "from glassdeckd", "building background.local.user.aurora", "canvas.slang", "keyboard.luau:12: attempt to index nil"];
        for wanted in data {
            assert!(log.contains(wanted), "no {wanted:?} in: {log}");
        }
    }

    fn cause_one_of_each() {
        NewPackage::parse(PackageType::Widget, "My Clock", "My Clock").err().unwrap();
        parse_version("1.x").unwrap_err();
        resources::resource_path("a\\b.png").unwrap_err();
        videos::VideoCut { crop: 0.5, start: 0.0, end: 12.0 }.parse(Some(8.5)).err().unwrap();
        glassdeckd::refused(ApiError { code: ErrorCode::BrokenPackage, error: "from glassdeckd".into(), package: None });
        let missing = PackageError::from(PackageProblem::MissingFile { id: PackageId::parse("local.user.aurora").unwrap(), name: "canvas.slang".into() });
        let _ = LibraryError::from(BuildError::Board { id: "background.local.user.aurora".into(), error: missing });
        let stopped = StoppedLayer { layer: "layer.local.user.music".into(), error: "keyboard.luau:12: attempt to index nil".into() };
        glassdeckd::log_problems(&Event::StoppedLayers { layers: vec![stopped] });
    }
}
