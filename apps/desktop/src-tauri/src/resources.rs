//! A widget's resources as the gallery edits them: the files under `assets/keyboard/` and `assets/host/`,
//! in folders. Every change rewrites the folder's `resources.d.luau`, so the editor types the new tree.

use std::fs;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use glassdeck_package::{ASSETS_FOLDER, ResourceKind, ResourceName, resource_key};
use glassdeck_slang::pack::{TYPES_FOLDER, write_resource_types};
use serde::{Deserialize, Serialize};
use specta::Type;

use crate::library::{LibraryError, io};

/// Where deleted resources wait for an undo, until the editor next opens the widget.
const DELETED_FOLDER: &str = "deleted";
/// Thumbnails read the file whole, so anything bigger shows its kind instead.
const MAX_READ_BYTES: u64 = 4 * 1024 * 1024;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum Half {
    Keyboard,
    Host,
}

impl Half {
    fn kind(self) -> ResourceKind {
        match self {
            Self::Keyboard => ResourceKind::Keyboard,
            Self::Host => ResourceKind::Host,
        }
    }

    const ALL: [Half; 2] = [Half::Keyboard, Half::Host];
}

#[derive(Clone, Debug, Serialize, Type)]
pub struct ResourceFile {
    pub half: Half,
    /// Its name in the half, like `icons/rain.svg`
    pub path: String,
    /// Where it sits in `script.resources`, like `icons.rain`
    pub key: String,
    pub bytes: u32,
}

#[derive(Clone, Debug, Serialize, Type)]
pub struct ResourceFolder {
    pub half: Half,
    pub path: String,
}

#[derive(Clone, Debug, Serialize, Type)]
pub struct ResourceList {
    pub files: Vec<ResourceFile>,
    pub folders: Vec<ResourceFolder>,
    /// What keeps a half's `script.resources` from being typed, such as two files with one key
    pub problems: Vec<String>,
}

#[derive(Clone, Debug, Serialize, Type)]
pub struct Renamed {
    /// The name it got, made plain
    pub path: String,
    pub list: ResourceList,
}

#[derive(Clone, Debug, Serialize, Type)]
pub struct DeletedResource {
    /// Gives the file or folder back with `restore_resource`
    pub token: String,
    pub list: ResourceList,
}

fn invalid(reason: impl Into<String>) -> LibraryError {
    LibraryError::InvalidResource { reason: reason.into() }
}

fn half_folder(folder: &Path, half: Half) -> PathBuf {
    folder.join(ASSETS_FOLDER).join(half.kind().folder())
}

/// A path in a half that the gallery may touch: a checked resource name, so it stays inside the half.
fn checked_path(path: &str) -> Result<String, LibraryError> {
    ResourceName::parse(path).map(|name| name.as_str().to_owned()).map_err(|e| invalid(format!("{e:#}")))
}

/// A name typed or dropped in, as a resource name: lowercase, with anything else a name can't hold as `-`.
pub fn plain_name(name: &str) -> Result<String, LibraryError> {
    let mut plain = String::new();
    for c in name.trim().to_lowercase().chars() {
        let c = if c.is_ascii_lowercase() || c.is_ascii_digit() || "._-".contains(c) { c } else { '-' };
        if !(c == '-' && plain.ends_with('-')) {
            plain.push(c);
        }
    }
    let plain = plain.trim_matches('-').to_owned();
    if plain.is_empty() || plain == "." || plain == ".." {
        return Err(invalid(format!("{name:?} has nothing a resource name can use")));
    }
    Ok(plain)
}

/// `path`'s key in `script.resources`, segment by segment.
fn key_of(path: &str) -> String {
    let segments: Vec<&str> = path.split('/').collect();
    segments.iter().enumerate().map(|(i, s)| resource_key(s, i + 1 == segments.len())).collect::<Vec<_>>().join(".")
}

pub fn list(folder: &Path) -> Result<ResourceList, LibraryError> {
    let mut files = Vec::new();
    let mut folders = Vec::new();
    for half in Half::ALL {
        let root = half_folder(folder, half);
        if root.is_dir() {
            walk(&root, "", half, &mut files, &mut folders)?;
        }
    }
    files.sort_by(|a, b| a.path.cmp(&b.path));
    folders.sort_by(|a, b| a.path.cmp(&b.path));
    let problems = write_resource_types(folder).map_err(|e| LibraryError::Io { reason: format!("{e:#}") })?;
    Ok(ResourceList { files, folders, problems })
}

fn walk(dir: &Path, prefix: &str, half: Half, files: &mut Vec<ResourceFile>, folders: &mut Vec<ResourceFolder>) -> Result<(), LibraryError> {
    for entry in fs::read_dir(dir).map_err(io(format!("reading {}", dir.display())))? {
        let entry = entry.map_err(io(format!("reading {}", dir.display())))?;
        let path = format!("{prefix}{}", entry.file_name().to_string_lossy());
        let meta = entry.metadata().map_err(io(format!("reading {}", entry.path().display())))?;
        if meta.is_dir() {
            folders.push(ResourceFolder { half, path: path.clone() });
            walk(&entry.path(), &format!("{path}/"), half, files, folders)?;
        } else {
            let bytes = u32::try_from(meta.len()).unwrap_or(u32::MAX);
            files.push(ResourceFile { half, key: key_of(&path), path, bytes });
        }
    }
    Ok(())
}

pub fn read(folder: &Path, half: Half, path: &str) -> Result<Vec<u8>, LibraryError> {
    let file = half_folder(folder, half).join(checked_path(path)?);
    let len = fs::metadata(&file).map_err(io(format!("reading {}", file.display())))?.len();
    if len > MAX_READ_BYTES {
        return Err(invalid(format!("{path} is too big to show")));
    }
    fs::read(&file).map_err(io(format!("reading {}", file.display())))
}

/// `name` in `dir`, or `name-2`, `name-3`... before its extension, whichever isn't taken.
fn free_name(dir: &Path, name: &str) -> String {
    let (stem, ext) = match name.rsplit_once('.') {
        Some((stem, ext)) if !stem.is_empty() => (stem, format!(".{ext}")),
        _ => (name, String::new()),
    };
    (1..).map(|n| if n == 1 { name.to_owned() } else { format!("{stem}-{n}{ext}") }).find(|n| !dir.join(n).exists()).expect("some name is free")
}

/// Copies files from disk into `into` (a folder in the half, or "" for its top); each keeps its name,
/// made plain, with a number added if it's taken.
pub fn add_files(folder: &Path, half: Half, into: &str, sources: &[String]) -> Result<ResourceList, LibraryError> {
    let dir = if into.is_empty() { half_folder(folder, half) } else { half_folder(folder, half).join(checked_path(into)?) };
    fs::create_dir_all(&dir).map_err(io(format!("creating {}", dir.display())))?;
    for source in sources {
        let source = Path::new(source);
        if !source.is_file() {
            return Err(invalid(format!("{} isn't a file", source.display())));
        }
        let name = plain_name(&source.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default())?;
        let target = dir.join(free_name(&dir, &name));
        fs::copy(source, &target).map_err(io(format!("copying {} to {}", source.display(), target.display())))?;
    }
    list(folder)
}

pub fn make_folder(folder: &Path, half: Half, path: &str) -> Result<ResourceList, LibraryError> {
    let dir = half_folder(folder, half).join(checked_path(path)?);
    if dir.exists() {
        return Err(invalid(format!("{path} is already there")));
    }
    fs::create_dir_all(&dir).map_err(io(format!("creating {}", dir.display())))?;
    list(folder)
}

/// Moves or renames a file or folder, within its half or to the other one.
pub fn move_to(folder: &Path, from_half: Half, from: &str, to_half: Half, to: &str) -> Result<ResourceList, LibraryError> {
    let source = half_folder(folder, from_half).join(checked_path(from)?);
    let target = half_folder(folder, to_half).join(checked_path(to)?);
    if !source.exists() {
        return Err(invalid(format!("{from} isn't there")));
    }
    if target.exists() {
        return Err(invalid(format!("{to} is already there")));
    }
    if to_half == from_half && Path::new(to).starts_with(from) {
        return Err(invalid(format!("{from} can't go inside itself")));
    }
    if let Some(parent) = target.parent() {
        fs::create_dir_all(parent).map_err(io(format!("creating {}", parent.display())))?;
    }
    fs::rename(&source, &target).map_err(io(format!("moving {} to {}", source.display(), target.display())))?;
    list(folder)
}

/// Moves a file or folder aside, where `restore` finds it by the token, until the editor next opens.
pub fn delete(folder: &Path, half: Half, path: &str) -> Result<DeletedResource, LibraryError> {
    let source = half_folder(folder, half).join(checked_path(path)?);
    if !source.exists() {
        return Err(invalid(format!("{path} isn't there")));
    }
    let millis = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_millis()).unwrap_or_default();
    let token = format!("{millis}");
    let aside = deleted_folder(folder).join(&token).join(half.kind().folder()).join(path);
    if let Some(parent) = aside.parent() {
        fs::create_dir_all(parent).map_err(io(format!("creating {}", parent.display())))?;
    }
    fs::rename(&source, &aside).map_err(io(format!("moving {} aside", source.display())))?;
    Ok(DeletedResource { token, list: list(folder)? })
}

pub fn restore(folder: &Path, token: &str) -> Result<ResourceList, LibraryError> {
    if token.is_empty() || !token.bytes().all(|b| b.is_ascii_digit()) {
        return Err(invalid(format!("{token:?} isn't a deleted resource")));
    }
    let aside = deleted_folder(folder).join(token);
    for half in Half::ALL {
        let from = aside.join(half.kind().folder());
        if from.is_dir() {
            put_back(&from, &half_folder(folder, half))?;
        }
    }
    fs::remove_dir_all(&aside).map_err(io(format!("removing {}", aside.display())))?;
    list(folder)
}

fn put_back(from: &Path, to: &Path) -> Result<(), LibraryError> {
    for entry in fs::read_dir(from).map_err(io(format!("reading {}", from.display())))? {
        let entry = entry.map_err(io(format!("reading {}", from.display())))?;
        let target = to.join(entry.file_name());
        if target.exists() && entry.path().is_dir() {
            put_back(&entry.path(), &target)?;
        } else if target.exists() {
            return Err(invalid(format!("{} is already there", target.display())));
        } else {
            fs::create_dir_all(to).map_err(io(format!("creating {}", to.display())))?;
            fs::rename(entry.path(), &target).map_err(io(format!("restoring {}", target.display())))?;
        }
    }
    Ok(())
}

fn deleted_folder(folder: &Path) -> PathBuf {
    folder.join(TYPES_FOLDER).join(DELETED_FOLDER)
}

/// Drops what earlier deletes kept for undo.
pub fn forget_deleted(folder: &Path) -> Result<(), LibraryError> {
    let deleted = deleted_folder(folder);
    if deleted.exists() {
        fs::remove_dir_all(&deleted).map_err(io(format!("removing {}", deleted.display())))?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Scratch(PathBuf);

    impl Scratch {
        fn new(name: &str) -> Self {
            let dir = std::env::temp_dir().join(format!("glassdeck-resources-{name}-{}", std::process::id()));
            let _ = fs::remove_dir_all(&dir);
            fs::create_dir_all(dir.join("assets/keyboard/icons")).unwrap();
            fs::write(dir.join("assets/keyboard/icons/rain.svg"), "<svg/>").unwrap();
            Self(dir)
        }
    }

    impl Drop for Scratch {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn paths(list: &ResourceList) -> Vec<(Half, &str, &str)> {
        list.files.iter().map(|f| (f.half, f.path.as_str(), f.key.as_str())).collect()
    }

    #[test]
    fn lists_files_with_their_keys_and_writes_their_types() {
        let scratch = Scratch::new("list");
        fs::write(scratch.0.join("assets/keyboard/icons/partly-cloudy.svg"), "<svg/>").unwrap();
        let list = list(&scratch.0).unwrap();
        assert_eq!(paths(&list), [(Half::Keyboard, "icons/partly-cloudy.svg", "icons.partly_cloudy"), (Half::Keyboard, "icons/rain.svg", "icons.rain")]);
        assert_eq!(list.folders.len(), 1);
        let types = fs::read_to_string(scratch.0.join(".glassdeck/resources.d.luau")).unwrap();
        assert!(types.contains("partly_cloudy: Resource"), "{types}");
    }

    #[test]
    fn moves_between_folders_and_halves() {
        let scratch = Scratch::new("move");
        make_folder(&scratch.0, Half::Keyboard, "icons/night").unwrap();
        let list = move_to(&scratch.0, Half::Keyboard, "icons/rain.svg", Half::Keyboard, "icons/night/rain.svg").unwrap();
        assert_eq!(paths(&list), [(Half::Keyboard, "icons/night/rain.svg", "icons.night.rain")]);
        let list = move_to(&scratch.0, Half::Keyboard, "icons", Half::Host, "art").unwrap();
        assert_eq!(paths(&list), [(Half::Host, "art/night/rain.svg", "art.night.rain")]);
        assert!(move_to(&scratch.0, Half::Host, "art", Half::Host, "art/inner").is_err());
        assert!(move_to(&scratch.0, Half::Host, "../x", Half::Host, "y").is_err());
    }

    #[test]
    fn a_delete_comes_back_with_its_token() {
        let scratch = Scratch::new("delete");
        let deleted = delete(&scratch.0, Half::Keyboard, "icons").unwrap();
        assert!(deleted.list.files.is_empty());
        let list = restore(&scratch.0, &deleted.token).unwrap();
        assert_eq!(paths(&list), [(Half::Keyboard, "icons/rain.svg", "icons.rain")]);
        assert!(restore(&scratch.0, "../x").is_err());
    }

    #[test]
    fn added_files_get_plain_free_names() {
        let scratch = Scratch::new("add");
        let source = scratch.0.join("Rain Drop.SVG");
        fs::write(&source, "<svg/>").unwrap();
        let from = source.display().to_string();
        add_files(&scratch.0, Half::Keyboard, "icons", &[from.clone(), from]).unwrap();
        let list = list(&scratch.0).unwrap();
        let names: Vec<&str> = list.files.iter().map(|f| f.path.as_str()).collect();
        assert_eq!(names, ["icons/rain-drop-2.svg", "icons/rain-drop.svg", "icons/rain.svg"]);
        assert!(plain_name("  ").is_err());
        assert_eq!(plain_name("Night Sky!").unwrap(), "night-sky");
    }
}
