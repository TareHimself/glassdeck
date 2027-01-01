//! A widget's resources as the gallery edits them: the files under `assets/keyboard/` and `assets/host/`,
//! in folders.

use std::fmt;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use anyhow::anyhow;
use glassdeck_package::{ASSETS_FOLDER, ResourceKind, ResourceName, ResourceProblem, SpriteProblem, path_key};
use glassdeck_slang::types::{ResourceMistake, ResourceProblem as TypingProblem, resource_problems};
use serde::{Deserialize, Serialize};
use specta::Type;

use crate::library::{LibraryError, io, refused};
use crate::logged::logged;
use crate::sprites::{self, SpriteView};

/// The gallery reads an SVG whole for its size, so a bigger one shows its kind instead.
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
    /// With its parts' bytes, for a sprite
    pub bytes: u32,
    /// For a `.sprite.json`, whose parts aren't listed on their own
    pub sprite: Option<SpriteView>,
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
    pub problems: Vec<GalleryProblem>,
}

/// A file or folder that scripts can't use as it is.
#[derive(Clone, Debug, PartialEq, Serialize, Type)]
pub struct GalleryProblem {
    /// From the package's folder, such as `assets/keyboard/sparkle.sprite.json`
    pub file: String,
    pub mistake: GalleryMistake,
}

#[derive(Clone, Debug, PartialEq, Serialize, Type)]
#[serde(tag = "about", rename_all = "snake_case")]
pub enum GalleryMistake {
    Name { problem: ResourceProblem },
    Sprite { problem: SpriteProblem },
    /// The log says why
    Unreadable,
}

impl GalleryProblem {
    fn of(problem: TypingProblem) -> Self {
        let mistake = match &problem.mistake {
            ResourceMistake::Name(problem) => GalleryMistake::Name { problem: problem.clone() },
            ResourceMistake::Sprite(problem) => GalleryMistake::Sprite { problem: problem.clone() },
            ResourceMistake::Unreadable(_) => GalleryMistake::Unreadable,
        };
        logged("reading the resources", &anyhow!("{problem}"), Self { file: problem.file, mistake })
    }
}

/// Why the gallery can't do what was asked with a resource.
#[derive(Clone, Debug, PartialEq, Serialize, Type)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ResourceError {
    Name { name: String },
    /// A typed name without a single character that a resource name can have
    EmptyName { name: String },
    TooBigToShow { file: String },
    NotFound { file: String },
    NotAFile { file: String },
    AlreadyExists { file: String },
    IntoItself { folder: String },
    /// A sprite has to go on ending in `.sprite.json`
    SpriteEnding { file: String },
    /// What an undo asks for isn't kept any more
    NothingToRestore,
    GifTooBig { file: String, megabytes: u32 },
    GifUnreadable { file: String },
    GifWithoutFrames { file: String },
    FrameSize { width: u32, height: u32, longest: u32 },
    Sprite { file: String, problem: SpriteProblem },
    /// A sprite's files that can't be read; the log says why
    SpriteUnreadable { file: String },
    DelayCount { file: String, frames: u32, delays: u32 },
    NoDelay,
    /// The file is part of a sprite already
    PartOfASprite { file: String },
    NotAPng { file: String },
    UnevenSplit { file: String, width: u32, height: u32, across: u32, down: u32 },
    FrameCount { frames: u32, cells: u32 },
}

impl fmt::Display for ResourceError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Name { name } => ResourceProblem::Name { name: name.clone() }.fmt(f),
            Self::EmptyName { name } => write!(f, "{name:?} isn't a valid resource name. Use a to z, 0 to 9, '.', '_' and '-'"),
            Self::TooBigToShow { file } => write!(f, "{file} is too big to show"),
            Self::NotFound { file } => write!(f, "{file} isn't in the resources"),
            Self::NotAFile { file } => write!(f, "{file} isn't a file"),
            Self::AlreadyExists { file } => write!(f, "{file} already exists"),
            Self::IntoItself { folder } => write!(f, "{folder} can't be moved into itself"),
            Self::SpriteEnding { file } => write!(f, "{file} is a sprite, so its name must end in .sprite.json"),
            Self::NothingToRestore => f.write_str("the deleted resource isn't there any more"),
            Self::GifTooBig { file, megabytes } => write!(f, "{file} is over {megabytes} MB"),
            Self::GifUnreadable { file } => write!(f, "{file} isn't a valid GIF"),
            Self::GifWithoutFrames { file } => write!(f, "{file} has no frames"),
            Self::FrameSize { width, height, longest } => write!(f, "the frame is {width}x{height}, but each side must be from 1 to {longest}"),
            Self::Sprite { file, problem } => write!(f, "{file}: {problem}"),
            Self::SpriteUnreadable { file } => write!(f, "couldn't read the sprite {file}"),
            Self::DelayCount { file, frames, delays } => write!(f, "{file} has {frames} frames, but {delays} delays were given"),
            Self::NoDelay => f.write_str("the delay of a frame must be at least 1 ms"),
            Self::PartOfASprite { file } => write!(f, "{file} is already part of a sprite"),
            Self::NotAPng { file } => write!(f, "{file} isn't a PNG"),
            Self::UnevenSplit { file, width, height, across, down } => write!(f, "{file} is {width}x{height}, which can't be split evenly into {across} across and {down} down"),
            Self::FrameCount { frames, cells } => write!(f, "{frames} frames don't fit in {cells} cells"),
        }
    }
}

impl std::error::Error for ResourceError {}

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

pub(crate) fn invalid(problem: ResourceError) -> LibraryError {
    refused(problem.clone(), LibraryError::InvalidResource { problem })
}

pub fn half_folder(folder: &Path, half: Half) -> PathBuf {
    folder.join(ASSETS_FOLDER).join(half.kind().folder())
}

/// A path in a half that the gallery may touch: a resource name, so it stays inside the half.
pub fn resource_path(path: &str) -> Result<ResourceName, LibraryError> {
    ResourceName::parse(path).map_err(|_| invalid(ResourceError::Name { name: path.to_owned() }))
}

/// A folder in a half, or `None` for its top, which the frontend sends as "".
pub fn folder_path(folder: &str) -> Result<Option<ResourceName>, LibraryError> {
    if folder.is_empty() { Ok(None) } else { resource_path(folder).map(Some) }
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
        return Err(invalid(ResourceError::EmptyName { name: name.to_owned() }));
    }
    Ok(plain)
}

pub fn list(folder: &Path) -> Result<ResourceList, LibraryError> {
    let mut files = Vec::new();
    let mut folders = Vec::new();
    for half in Half::ALL {
        let root = half_folder(folder, half);
        if root.is_dir() {
            walk(&root, "", half, &mut files, &mut folders)?;
            gather_sprites(&root, half, &mut files)?;
        }
    }
    files.sort_by(|a, b| a.path.cmp(&b.path));
    folders.sort_by(|a, b| a.path.cmp(&b.path));
    Ok(ResourceList { files, folders, problems: resource_problems(folder).into_iter().map(GalleryProblem::of).collect() })
}

/// A sheet takes in its parts: their bytes count as its own, and they leave the list.
fn gather_sprites(root: &Path, half: Half, files: &mut Vec<ResourceFile>) -> Result<(), LibraryError> {
    let mut parts = Vec::new();
    for file in files.iter_mut().filter(|f| f.half == half && sprites::is_sheet(&f.path)) {
        for part in sprites::part_paths(root, &file.path)? {
            let bytes = fs::metadata(root.join(&part)).map_err(io(format!("reading {part}")))?.len();
            file.bytes = file.bytes.saturating_add(u32::try_from(bytes).unwrap_or(u32::MAX));
            parts.push(part);
        }
        file.sprite = Some(sprites::view(root, &file.path));
    }
    files.retain(|f| f.half != half || !parts.contains(&f.path));
    Ok(())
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
            files.push(ResourceFile { half, key: path_key(&path), path, bytes, sprite: None });
        }
    }
    Ok(())
}

pub fn read_text(folder: &Path, half: Half, path: &ResourceName) -> Result<String, LibraryError> {
    let file = half_folder(folder, half).join(path.as_str());
    let len = fs::metadata(&file).map_err(io(format!("reading {}", file.display())))?.len();
    if len > MAX_READ_BYTES {
        return Err(invalid(ResourceError::TooBigToShow { file: path.as_str().to_owned() }));
    }
    fs::read_to_string(&file).map_err(io(format!("reading {}", file.display())))
}

/// Where a resource's file is, once it's known to be there.
pub fn file(folder: &Path, half: Half, path: &ResourceName) -> Result<PathBuf, LibraryError> {
    let file = half_folder(folder, half).join(path.as_str());
    if !file.is_file() {
        return Err(invalid(ResourceError::NotFound { file: path.as_str().to_owned() }));
    }
    Ok(file)
}

/// `name` in `dir`, or `name-2`, `name-3`... before its extension, whichever isn't taken.
fn free_name(dir: &Path, name: &str) -> String {
    let (stem, ext) = match name.rsplit_once('.') {
        Some((stem, ext)) if !stem.is_empty() => (stem, format!(".{ext}")),
        _ => (name, String::new()),
    };
    (1..).map(|n| if n == 1 { name.to_owned() } else { format!("{stem}-{n}{ext}") }).find(|n| !dir.join(n).exists()).expect("some name is free")
}

/// Copies files from disk into `into` (a folder in the half, or `None` for its top); each keeps its name,
/// made plain, with a number added if it's taken.
pub fn add_files(folder: &Path, half: Half, into: Option<&ResourceName>, sources: &[String]) -> Result<ResourceList, LibraryError> {
    let dir = in_half(folder, half, into);
    fs::create_dir_all(&dir).map_err(io(format!("creating {}", dir.display())))?;
    for source in sources {
        let source = Path::new(source);
        if !source.is_file() {
            return Err(invalid(ResourceError::NotAFile { file: source.display().to_string() }));
        }
        let name = plain_name(&source.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default())?;
        let target = dir.join(free_name(&dir, &name));
        fs::copy(source, &target).map_err(io(format!("copying {} to {}", source.display(), target.display())))?;
    }
    list(folder)
}

pub fn in_half(folder: &Path, half: Half, path: Option<&ResourceName>) -> PathBuf {
    let top = half_folder(folder, half);
    match path {
        Some(path) => top.join(path.as_str()),
        None => top,
    }
}

pub fn make_folder(folder: &Path, half: Half, path: &ResourceName) -> Result<ResourceList, LibraryError> {
    let dir = half_folder(folder, half).join(path.as_str());
    if dir.exists() {
        return Err(invalid(ResourceError::AlreadyExists { file: path.as_str().to_owned() }));
    }
    fs::create_dir_all(&dir).map_err(io(format!("creating {}", dir.display())))?;
    list(folder)
}

/// Moves or renames a file or folder, within its half or to the other one.
pub fn move_to(folder: &Path, from_half: Half, from: &ResourceName, to_half: Half, to: &ResourceName) -> Result<ResourceList, LibraryError> {
    let (from, to) = (from.as_str(), to.as_str());
    let source = half_folder(folder, from_half).join(from);
    let target = half_folder(folder, to_half).join(to);
    if !source.exists() {
        return Err(invalid(ResourceError::NotFound { file: from.to_owned() }));
    }
    if target.exists() {
        return Err(invalid(ResourceError::AlreadyExists { file: to.to_owned() }));
    }
    if to_half == from_half && Path::new(to).starts_with(from) {
        return Err(invalid(ResourceError::IntoItself { folder: from.to_owned() }));
    }
    if let Some(parent) = target.parent() {
        fs::create_dir_all(parent).map_err(io(format!("creating {}", parent.display())))?;
    }
    let parts = moved_parts(&half_folder(folder, from_half), from, to)?;
    for (_, part_to) in &parts {
        if half_folder(folder, to_half).join(part_to).exists() {
            return Err(invalid(ResourceError::AlreadyExists { file: part_to.clone() }));
        }
    }
    fs::rename(&source, &target).map_err(io(format!("moving {} to {}", source.display(), target.display())))?;
    for (part_from, part_to) in parts {
        let (a, b) = (half_folder(folder, from_half).join(&part_from), half_folder(folder, to_half).join(&part_to));
        fs::rename(&a, &b).map_err(io(format!("moving {} to {}", a.display(), b.display())))?;
    }
    list(folder)
}

/// A sprite's parts go where its sheet goes, renamed along with it.
fn moved_parts(from_root: &Path, from: &str, to: &str) -> Result<Vec<(String, String)>, LibraryError> {
    if !sprites::is_sheet(from) {
        return Ok(Vec::new());
    }
    if !sprites::is_sheet(to) {
        return Err(invalid(ResourceError::SpriteEnding { file: from.to_owned() }));
    }
    let (from_stem, to_stem) = (from.trim_end_matches(".sprite.json"), to.trim_end_matches(".sprite.json"));
    Ok(sprites::part_paths(from_root, from)?.into_iter().map(|part| {
        let renamed = format!("{to_stem}{}", &part[from_stem.len()..]);
        (part, renamed)
    }).collect())
}

/// Moves a file or folder into `deleted`, where `restore` finds it by the token, until the editor next opens.
pub fn delete(folder: &Path, deleted: &Path, half: Half, path: &ResourceName) -> Result<DeletedResource, LibraryError> {
    let path = path.as_str();
    let source = half_folder(folder, half).join(path);
    if !source.exists() {
        return Err(invalid(ResourceError::NotFound { file: path.to_owned() }));
    }
    let millis = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_millis()).unwrap_or_default();
    let token = format!("{millis}");
    let aside = deleted.join(&token).join(half.kind().folder()).join(path);
    if let Some(parent) = aside.parent() {
        fs::create_dir_all(parent).map_err(io(format!("creating {}", parent.display())))?;
    }
    let parts = if sprites::is_sheet(path) { sprites::part_paths(&half_folder(folder, half), path)? } else { Vec::new() };
    fs::rename(&source, &aside).map_err(io(format!("moving {} aside", source.display())))?;
    for part in parts {
        let part_aside = deleted.join(&token).join(half.kind().folder()).join(&part);
        let part_source = half_folder(folder, half).join(&part);
        fs::rename(&part_source, &part_aside).map_err(io(format!("moving {} aside", part_source.display())))?;
    }
    Ok(DeletedResource { token, list: list(folder)? })
}

pub fn restore(folder: &Path, deleted: &Path, token: &str) -> Result<ResourceList, LibraryError> {
    if token.is_empty() || !token.bytes().all(|b| b.is_ascii_digit()) {
        return Err(invalid(ResourceError::NothingToRestore));
    }
    let aside = deleted.join(token);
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
            return Err(invalid(ResourceError::AlreadyExists { file: entry.file_name().to_string_lossy().into_owned() }));
        } else {
            fs::create_dir_all(to).map_err(io(format!("creating {}", to.display())))?;
            fs::rename(entry.path(), &target).map_err(io(format!("restoring {}", target.display())))?;
        }
    }
    Ok(())
}

/// Drops what earlier deletes kept for undo.
pub fn forget_deleted(deleted: &Path) -> Result<(), LibraryError> {
    if deleted.exists() {
        fs::remove_dir_all(deleted).map_err(io(format!("removing {}", deleted.display())))?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::ImageEncoder;

    fn name(text: &str) -> ResourceName {
        ResourceName::parse(text).unwrap()
    }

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
    fn a_sprites_parts_go_with_it() {
        let scratch = Scratch::new("sprite");
        let root = scratch.0.join("assets/keyboard");
        fs::write(root.join("run.sprite.json"), r#"{ "cell": { "w": 2, "h": 2 }, "delay": 50 }"#).unwrap();
        let mut png = Vec::new();
        image::codecs::png::PngEncoder::new(&mut png).write_image(&[0; 4 * 2 * 2 * 3], 2 * 3, 2, image::ExtendedColorType::Rgba8).unwrap();
        fs::write(root.join("run.sprite.1.png"), &png).unwrap();
        let listed = list(&scratch.0).unwrap();
        assert_eq!(paths(&listed), [(Half::Keyboard, "icons/rain.svg", "icons.rain"), (Half::Keyboard, "run.sprite.json", "run")]);
        assert!(matches!(listed.files[1].sprite, Some(SpriteView::Ready { cell_w: 2, ref delays, .. }) if delays.len() == 3));

        assert!(move_to(&scratch.0, Half::Keyboard, &name("run.sprite.json"), Half::Keyboard, &name("walk.json")).is_err(), "a sprite stays a sprite");
        move_to(&scratch.0, Half::Keyboard, &name("run.sprite.json"), Half::Keyboard, &name("pets/walk.sprite.json")).unwrap();
        assert!(root.join("pets/walk.sprite.1.png").is_file() && !root.join("run.sprite.1.png").exists());

        let deleted = scratch.0.join("deleted");
        let gone = delete(&scratch.0, &deleted, Half::Keyboard, &name("pets/walk.sprite.json")).unwrap();
        assert!(!root.join("pets/walk.sprite.1.png").exists());
        restore(&scratch.0, &deleted, &gone.token).unwrap();
        assert!(root.join("pets/walk.sprite.1.png").is_file());
    }

    #[test]
    fn lists_files_with_their_keys() {
        let scratch = Scratch::new("list");
        fs::write(scratch.0.join("assets/keyboard/icons/partly-cloudy.svg"), "<svg/>").unwrap();
        let list = list(&scratch.0).unwrap();
        assert_eq!(paths(&list), [(Half::Keyboard, "icons/partly-cloudy.svg", "icons.partly_cloudy"), (Half::Keyboard, "icons/rain.svg", "icons.rain")]);
        assert_eq!(list.folders.len(), 1);
    }

    #[test]
    fn moves_between_folders_and_halves() {
        let scratch = Scratch::new("move");
        make_folder(&scratch.0, Half::Keyboard, &name("icons/night")).unwrap();
        let list = move_to(&scratch.0, Half::Keyboard, &name("icons/rain.svg"), Half::Keyboard, &name("icons/night/rain.svg")).unwrap();
        assert_eq!(paths(&list), [(Half::Keyboard, "icons/night/rain.svg", "icons.night.rain")]);
        let list = move_to(&scratch.0, Half::Keyboard, &name("icons"), Half::Host, &name("art")).unwrap();
        assert_eq!(paths(&list), [(Half::Host, "art/night/rain.svg", "art.night.rain")]);
        assert!(move_to(&scratch.0, Half::Host, &name("art"), Half::Host, &name("art/inner")).is_err());
        assert!(resource_path("../x").is_err());
    }

    #[test]
    fn a_delete_comes_back_with_its_token() {
        let scratch = Scratch::new("delete");
        let library = scratch.0.join("library");
        let widget = library.join("widget.local.user.clock");
        fs::create_dir_all(&library).unwrap();
        fs::create_dir_all(&widget).unwrap();
        fs::rename(scratch.0.join("assets"), widget.join("assets")).unwrap();
        let aside = crate::library::deleted_folder(&library, &glassdeck_package::QualifiedId::parse("widget.local.user.clock").unwrap());
        assert!(!aside.starts_with(&library), "a widget's folder is only its own files");

        let deleted = delete(&widget, &aside, Half::Keyboard, &name("icons")).unwrap();
        assert!(deleted.list.files.is_empty());
        let list = restore(&widget, &aside, &deleted.token).unwrap();
        assert_eq!(paths(&list), [(Half::Keyboard, "icons/rain.svg", "icons.rain")]);
        assert!(restore(&widget, &aside, "../x").is_err());

        delete(&widget, &aside, Half::Keyboard, &name("icons")).unwrap();
        forget_deleted(&aside).unwrap();
        assert!(!aside.exists());
    }

    #[test]
    fn added_files_get_plain_free_names() {
        let scratch = Scratch::new("add");
        let source = scratch.0.join("Rain Drop.SVG");
        fs::write(&source, "<svg/>").unwrap();
        let from = source.display().to_string();
        add_files(&scratch.0, Half::Keyboard, Some(&name("icons")), &[from.clone(), from]).unwrap();
        let list = list(&scratch.0).unwrap();
        let names: Vec<&str> = list.files.iter().map(|f| f.path.as_str()).collect();
        assert_eq!(names, ["icons/rain-drop-2.svg", "icons/rain-drop.svg", "icons/rain.svg"]);
        assert!(plain_name("  ").is_err());
        assert_eq!(plain_name("Night Sky!").unwrap(), "night-sky");
    }
}
