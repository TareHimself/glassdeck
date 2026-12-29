use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard, PoisonError};

use glassdeck_package::{
    API, Deck, DeckFormat, DeckManifest, HOST_SCRIPT, KEYBOARD_SCRIPT, Kind, MANIFEST, CONFIG_SCRIPT, PackageId, PackageType, QualifiedId, Resize, Size, Version,
    WidgetSize, new_manifest, read_script, write_details,
};
use glassdeck_paths::DataFolder;
use serde::{Deserialize, Serialize};
use serde_json::json;
use specta::Type;

use anyhow::anyhow;
use glassdeck_package::{NeedsNewer, NewerFormat};

use crate::logged::logged;
use crate::revision::{self, Saved};

/// A widget's smallest side, when it may be any size.
pub const SMALLEST_WIDGET: u32 = 8;

pub(crate) fn first_version() -> Version {
    Version::parse("1.0.0").expect("it's a version")
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
pub struct Dims {
    pub w: u32,
    pub h: u32,
}

/// How a widget may be sized when placed.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Sizing {
    Fixed { size: Dims },
    Range { size: Dims, min: Dims, max: Dims },
    /// Any size on the panel; stored as the smallest widget up to the whole panel
    Any { size: Dims },
}

#[derive(Clone, Debug, Serialize, Type)]
pub struct WidgetSummary {
    pub id: String,
    pub title: String,
    pub version: String,
    pub sizing: Sizing,
    pub has_options: bool,
    pub runs_on_host: bool,
    /// Its still, once drawn
    pub preview: Option<crate::stills::Still>,
    /// Set if semver doesn't promise that it works on this API
    pub older_api: Option<crate::trial::OlderApi>,
}

#[derive(Clone, Debug, Deserialize, Type)]
pub struct NewWidget {
    pub title: String,
    pub id: String,
    pub sizing: Sizing,
}

#[derive(Clone, Debug, PartialEq, Serialize, Type)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum LibraryError {
    InvalidTitle { reason: String },
    InvalidId { reason: String },
    InvalidSize { reason: String },
    AlreadyExists { id: String },
    NotFound { id: String },
    /// A background's video file that can't be read; the log says why
    BadVideo,
    /// A crop or loop that doesn't fit the video
    InvalidCut { reason: String },
    /// A video background whose files change until its conversion ends
    StillConverting { id: String },
    /// A picture for an image background that can't be read
    BadImage { reason: String },
    /// A file to import that isn't a `.deck` this build reads; the log says why
    NotAPackage,
    /// A `.deck` to import that holds another type of package
    NotAWidget { reason: String },
    NotAnEffect { reason: String },
    NotABackground { reason: String },
    /// A key effect setting out of range, such as its linger
    InvalidEffect { reason: String },
    InvalidVersion { reason: String },
    /// A preview time that isn't a number of seconds from 0 on
    InvalidTime { reason: String },
    /// The type checker couldn't run, such as its native library missing
    CheckerUnavailable,
    /// A folder in the library that can't be opened as its package; `id` is the folder's name
    Unreadable { id: String, why: Unopenable },
    /// Files that changed since the editor opened them; saving over `revision` replaces them as they are now
    ChangedOnDisk { revision: String },
    /// A layer deleted since the editor opened it
    DeletedOnDisk,
    /// A resource name, move or file the gallery can't use
    InvalidResource { reason: String },
    /// A secret's name or value that can't be kept
    InvalidSecret { reason: String },
    /// A package whose board couldn't be built for the keyboard, mostly from its own shaders
    NotBuilt { reason: String },
    /// A file or folder that couldn't be read or written; the log says which.
    Io,
}

/// Why a library folder can't be opened as its package.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum Unopenable {
    NeedsNewerGlassdeck,
    ManifestMistake,
    FilesUnreadable,
    /// A layer file that says something Glassdeck can't use; `reason` says what to write
    LayerMistake { reason: String },
}

pub(crate) fn io(context: String) -> impl FnOnce(std::io::Error) -> LibraryError {
    move |e| logged(&context, &e.into(), LibraryError::Io)
}

pub(crate) fn failed(doing: &str) -> impl FnOnce(anyhow::Error) -> LibraryError + '_ {
    move |e| logged(doing, &e, LibraryError::Io)
}

pub(crate) fn not_a_package(e: anyhow::Error) -> LibraryError {
    logged("importing a .deck", &e, LibraryError::NotAPackage)
}

pub(crate) fn checker_unavailable(e: anyhow::Error) -> LibraryError {
    logged("loading the type checker", &e, LibraryError::CheckerUnavailable)
}

fn unopenable(folder: &Path, why: Unopenable, e: &anyhow::Error) -> LibraryError {
    let id = folder.file_name().map_or_else(|| folder.display().to_string(), |name| name.to_string_lossy().into_owned());
    logged(&format!("opening {}", folder.display()), e, LibraryError::Unreadable { id, why })
}

/// For an error reading the folder's manifest.json.
pub(crate) fn bad_manifest(folder: &Path) -> impl FnOnce(anyhow::Error) -> LibraryError + '_ {
    move |e| {
        let newer = e.chain().any(|cause| cause.is::<NeedsNewer>() || cause.is::<NewerFormat>());
        let why = if newer { Unopenable::NeedsNewerGlassdeck } else { Unopenable::ManifestMistake };
        unopenable(folder, why, &e)
    }
}

/// For an error reading any of the folder's other files.
pub(crate) fn unreadable_files(folder: &Path) -> impl FnOnce(anyhow::Error) -> LibraryError + '_ {
    move |e| unopenable(folder, Unopenable::FilesUnreadable, &e)
}

/// Where the app keeps the packages it edits, one source folder per package id.
pub fn root() -> Result<PathBuf, LibraryError> {
    Ok(data()?.library())
}

pub fn data() -> Result<DataFolder, LibraryError> {
    DataFolder::find().map_err(|e| logged("finding the app's folder", &e.into(), LibraryError::Io))
}

/// The panel's size: the most room a widget can take, as glassdeckd and the keyboard check themes.
pub fn panel_size() -> Dims {
    let panel = glassdeck_luau::placement::PANEL;
    Dims { w: panel.w, h: panel.h }
}

/// The widget area's size on whole pixels: the guide widgets snap to, which the new widget dialog pictures.
pub fn widget_area() -> Dims {
    let area = glassdeck_layout::Layout::new(glassdeck_layout::Variant::Ansi).widget_area;
    Dims { w: area.width.floor() as u32, h: area.height.floor() as u32 }
}

const ANY_MIN: Dims = Dims { w: SMALLEST_WIDGET, h: SMALLEST_WIDGET };

fn sizing_of(widget: &WidgetSize) -> Sizing {
    let dims = |size: Size| Dims { w: size.w, h: size.h };
    let size = dims(widget.size);
    match widget.resize {
        Resize::Fixed => Sizing::Fixed { size },
        Resize::Between { min, max } if dims(min) == ANY_MIN && dims(max) == panel_size() => Sizing::Any { size },
        Resize::Between { min, max } => Sizing::Range { size, min: dims(min), max: dims(max) },
    }
}

fn widget_size(sizing: Sizing) -> WidgetSize {
    let size_of = |dims: Dims| Size { w: dims.w, h: dims.h };
    let between = |min, max| Resize::Between { min: size_of(min), max: size_of(max) };
    let (size, resize) = match sizing {
        Sizing::Fixed { size } => (size, Resize::Fixed),
        Sizing::Range { size, min, max } => (size, between(min, max)),
        Sizing::Any { size } => (size, between(ANY_MIN, panel_size())),
    };
    WidgetSize { size: size_of(size), resize }
}

fn check_sizing(sizing: Sizing) -> Result<(), String> {
    let panel = panel_size();
    let empty = |d: Dims| d.w == 0 || d.h == 0;
    let fits = |d: Dims| d.w <= panel.w && d.h <= panel.h;
    let within = |d: Dims, lo: Dims, hi: Dims| (lo.w..=hi.w).contains(&d.w) && (lo.h..=hi.h).contains(&d.h);
    let (size, bounds) = match sizing {
        Sizing::Fixed { size } | Sizing::Any { size } => (size, None),
        Sizing::Range { size, min, max } => (size, Some((min, max))),
    };
    let all: Vec<Dims> = [Some(size), bounds.map(|b| b.0), bounds.map(|b| b.1)].into_iter().flatten().collect();
    if let Some(d) = all.iter().find(|d| empty(**d)) {
        return Err(format!("{}×{} has no area", d.w, d.h));
    }
    if let Some(d) = all.iter().find(|d| !fits(**d)) {
        return Err(format!("{}×{} is bigger than the panel, {}×{}", d.w, d.h, panel.w, panel.h));
    }
    if let Some((min, max)) = bounds
        && !within(size, min, max)
    {
        return Err(format!("The default size {}×{} is outside min and max", size.w, size.h));
    }
    Ok(())
}

/// A checked request to create a widget: everything past here trusts it.
struct ValidNewWidget {
    package: NewPackage,
    sizing: Sizing,
}

fn parse_new(new: NewWidget) -> Result<ValidNewWidget, LibraryError> {
    let package = NewPackage::parse(PackageType::Widget, &new.title, &new.id)?;
    check_sizing(new.sizing).map_err(|reason| LibraryError::InvalidSize { reason })?;
    Ok(ValidNewWidget { package, sizing: new.sizing })
}

pub(crate) fn luau_string(text: &str) -> String {
    format!("\"{}\"", text.replace('\\', "\\\\").replace('"', "\\\""))
}

/// The files a new widget starts with, by name: a `keyboard.luau` that draws its title, and an empty
/// `config.luau` and `host.luau`, which mean no options and no host half until something is written there.
fn starting_files(new: &ValidNewWidget) -> Vec<(&'static str, String)> {
    let details = write_details::<DeckFormat>(&Kind::Widget(widget_size(new.sizing))).expect("a widget's details serialize");
    let deck = new_manifest(&new.package.id, &new.package.title, &first_version(), Some(API), PackageType::Widget, Some(details));
    let mut files = vec![
        (MANIFEST, manifest_text(&deck)),
        (KEYBOARD_SCRIPT, keyboard_script(new)),
    ];
    files.push((CONFIG_SCRIPT, String::new()));
    files.push((HOST_SCRIPT, String::new()));
    files
}

fn keyboard_script(new: &ValidNewWidget) -> String {
    let title = luau_string(&new.package.title);
    format!(
        "local text = {title}\n\nscript.on_draw(function(ui: Ui)\n    ui:text(text, {{ size = ui.size, font_size = ui.size.y * 0.3, align = \"center\" }})\nend)\n"
    )
}

fn summarize(folder: &Path) -> Result<Option<WidgetSummary>, LibraryError> {
    if !folder.join(MANIFEST).is_file() {
        return Ok(None);
    }
    let (deck, _) = DeckManifest::read(folder).map_err(bad_manifest(folder))?;
    if deck.kind != PackageType::Widget {
        return Ok(None);
    }
    let checked = deck.manifest().map_err(bad_manifest(folder))?;
    let sizing = sizing_of(checked.widget().expect("its type is widget"));
    Ok(Some(WidgetSummary {
        id: QualifiedId::new(deck.kind, &deck.id).to_string(),
        title: deck.title.clone(),
        version: deck.version.to_string(),
        sizing,
        has_options: has_script(folder, CONFIG_SCRIPT)?,
        runs_on_host: has_script(folder, HOST_SCRIPT)?,
        preview: crate::stills::still_of(folder),
        older_api: crate::trial::older_api(folder),
    }))
}

/// A missing or blank script is the same as none.
pub(crate) fn has_script(folder: &Path, name: &str) -> Result<bool, LibraryError> {
    Ok(read_script(folder, name).map_err(unreadable_files(folder))?.is_some())
}

/// A library folder that can't be read. The rest still list.
#[derive(Clone, Debug, PartialEq, Serialize, Type)]
pub struct UnreadablePackage {
    /// Its folder's name, which is its id
    pub id: String,
    pub why: Unopenable,
}

#[derive(Clone, Debug, Serialize, Type)]
pub struct WidgetList {
    pub widgets: Vec<WidgetSummary>,
    pub unreadable: Vec<UnreadablePackage>,
}

pub fn list_widgets(root: &Path) -> Result<WidgetList, LibraryError> {
    let (mut widgets, unreadable) = list_packages(root, PackageType::Widget, summarize)?;
    widgets.sort_by_key(|w| w.title.to_lowercase());
    Ok(WidgetList { widgets, unreadable })
}

/// What `summarize` makes of each folder, and the ones it can't read. Those only list with the type
/// their folder is named for, or with both if it isn't named for one.
pub(crate) fn list_packages<T>(
    root: &Path,
    kind: PackageType,
    summarize: impl Fn(&Path) -> Result<Option<T>, LibraryError>,
) -> Result<(Vec<T>, Vec<UnreadablePackage>), LibraryError> {
    let entries = match fs::read_dir(root) {
        Ok(entries) => entries,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok((Vec::new(), Vec::new())),
        Err(e) => return Err(io(format!("reading {}", root.display()))(e)),
    };
    let (mut packages, mut unreadable) = (Vec::new(), Vec::new());
    for entry in entries {
        let entry = entry.map_err(io(format!("reading {}", root.display())))?;
        if !entry.path().is_dir() {
            continue;
        }
        let id = entry.file_name().to_string_lossy().into_owned();
        match summarize(&entry.path()) {
            Ok(package) => packages.extend(package),
            Err(_) if QualifiedId::parse(&id).is_ok_and(|id| id.package_type() != kind) => {}
            Err(LibraryError::Unreadable { why, .. }) => unreadable.push(UnreadablePackage { id, why }),
            Err(LibraryError::Io) => unreadable.push(UnreadablePackage { id, why: Unopenable::FilesUnreadable }),
            Err(other) => return Err(other),
        }
    }
    unreadable.sort_by(|a, b| a.id.cmp(&b.id));
    Ok((packages, unreadable))
}

pub fn create_widget(root: &Path, new: NewWidget) -> Result<WidgetSummary, LibraryError> {
    let new = parse_new(new)?;
    let folder = create_package(root, &new.package, |folder| write_files(folder, starting_files(&new)))?;
    summarize(&folder)?.ok_or_else(|| unreadable_files(&folder)(anyhow!("the new widget didn't read back")))
}

/// A new package's title and id, checked.
pub struct NewPackage {
    pub title: String,
    pub id: PackageId,
    pub qualified: QualifiedId,
}

impl NewPackage {
    pub fn parse(kind: PackageType, title: &str, id: &str) -> Result<Self, LibraryError> {
        let title = title.trim().to_owned();
        if title.is_empty() {
            return Err(LibraryError::InvalidTitle { reason: format!("Give the {} a title", kind.as_str().replace('_', " ")) });
        }
        let id = PackageId::parse(id.trim()).map_err(|e| LibraryError::InvalidId { reason: e.to_string() })?;
        Ok(Self { title, qualified: QualifiedId::new(kind, &id), id })
    }

    /// Under `base`, or the first of `base`-2, `base`-3 and so on that the library doesn't have.
    pub fn numbered(root: &Path, kind: PackageType, title: &str, base: &PackageId) -> Self {
        let (id, qualified) = (1..)
            .map(|n| if n == 1 { base.clone() } else { PackageId::parse(&format!("{}-{n}", base.as_str())).expect("a numbered id is an id") })
            .map(|id| (id.clone(), QualifiedId::new(kind, &id)))
            .find(|(_, qualified)| !root.join(qualified.as_str()).exists())
            .expect("some number is free");
        Self { title: title.to_owned(), id, qualified }
    }
}

/// Makes a package's folder with what `fill` puts in it, and gives its path. The library only has it
/// once it's whole.
pub fn create_package(root: &Path, new: &NewPackage, fill: impl FnOnce(&Path) -> Result<(), LibraryError>) -> Result<PathBuf, LibraryError> {
    let folder = root.join(new.qualified.as_str());
    if folder.exists() {
        return Err(LibraryError::AlreadyExists { id: new.qualified.to_string() });
    }
    let staging = root.join(format!(".new-{}", new.qualified.as_str()));
    if staging.exists() {
        fs::remove_dir_all(&staging).map_err(io(format!("deleting {}", staging.display())))?;
    }
    fs::create_dir_all(&staging).map_err(io(format!("creating {}", staging.display())))?;
    fill(&staging)?;
    fs::rename(&staging, &folder).map_err(io(format!("moving {} into place", folder.display())))?;
    Ok(folder)
}

pub fn write_files(folder: &Path, files: impl IntoIterator<Item = (&'static str, String)>) -> Result<(), LibraryError> {
    for (name, text) in files {
        let path = folder.join(name);
        fs::write(&path, text).map_err(io(format!("writing {}", path.display())))?;
    }
    Ok(())
}

/// A package's id as the frontend sends it, parsed where a command takes it.
pub fn parse_id(id: &str) -> Result<QualifiedId, LibraryError> {
    QualifiedId::parse(id).map_err(|e| LibraryError::InvalidId { reason: format!("{e:#}") })
}

/// The `.layer.json` of each of `ids`, by id, which all must be in the library.
pub fn layer_files(root: &Path, ids: &[String]) -> Result<std::collections::BTreeMap<String, String>, LibraryError> {
    let folder = root.join(glassdeck_key_layers::doc::LAYERS_FOLDER);
    let mut files = std::collections::BTreeMap::new();
    for id in ids {
        let name = glassdeck_key_layers::doc::layer_file_name(id).map_err(|e| LibraryError::InvalidId { reason: e.to_string() })?;
        let path = folder.join(name);
        if !path.is_file() {
            return Err(LibraryError::NotFound { id: id.clone() });
        }
        files.insert(id.clone(), path.display().to_string());
    }
    Ok(files)
}

/// The key set packages that `layers`, which are files by id, use.
pub fn layer_key_sets(layers: &std::collections::BTreeMap<String, String>) -> Result<std::collections::BTreeSet<String>, LibraryError> {
    let mut sets = std::collections::BTreeSet::new();
    for (id, path) in layers {
        let layer = crate::key_layers::usable_layer(Path::new(path)).map_err(|why| LibraryError::Unreadable { id: id.clone(), why })?;
        sets.extend(layer.sets.into_keys());
    }
    Ok(sets)
}

pub struct PackageFolder {
    pub id: QualifiedId,
    pub path: PathBuf,
}

pub fn package_folder(root: &Path, id: &QualifiedId) -> Result<PackageFolder, LibraryError> {
    let path = root.join(id.as_str());
    if !path.join(MANIFEST).is_file() {
        return Err(LibraryError::NotFound { id: id.to_string() });
    }
    Ok(PackageFolder { id: id.clone(), path })
}

/// Where a widget's deleted resources wait for an undo: beside the library, so they're on its drive but
/// never in the widget. `id` is an existing package's.
pub fn deleted_folder(root: &Path, id: &QualifiedId) -> PathBuf {
    root.with_file_name("deleted").join(id.as_str())
}

pub fn typed_folder(root: &Path, id: &QualifiedId, package_type: PackageType) -> Result<PathBuf, LibraryError> {
    if id.package_type() != package_type {
        return Err(LibraryError::NotFound { id: id.to_string() });
    }
    Ok(package_folder(root, id)?.path)
}

pub fn widget_folder(root: &Path, id: &QualifiedId) -> Result<PathBuf, LibraryError> {
    typed_folder(root, id, PackageType::Widget)
}

/// The folder of a widget, key effect, key set or controller: the packages whose resources the gallery edits.
pub fn resources_folder(root: &Path, id: &QualifiedId) -> Result<PathBuf, LibraryError> {
    if !matches!(id.package_type(), PackageType::Widget | PackageType::Effect | PackageType::KeySet | PackageType::Controller) {
        return Err(LibraryError::NotFound { id: id.to_string() });
    }
    Ok(package_folder(root, id)?.path)
}

static EDITING: Mutex<()> = Mutex::new(());

/// Held while a package's files change, so saving it and updating its `api` can't mix.
pub(crate) fn editing() -> MutexGuard<'static, ()> {
    EDITING.lock().unwrap_or_else(PoisonError::into_inner)
}

pub(crate) fn read_manifest(folder: &Path) -> Result<serde_json::Map<String, serde_json::Value>, LibraryError> {
    let path = folder.join(MANIFEST);
    let text = fs::read_to_string(&path).map_err(io(format!("reading {}", path.display())))?;
    serde_json::from_str(&text).map_err(|e| bad_manifest(folder)(e.into()))
}

pub(crate) fn write_manifest(folder: &Path, deck: &serde_json::Map<String, serde_json::Value>) -> Result<(), LibraryError> {
    let path = folder.join(MANIFEST);
    fs::write(&path, manifest_text(deck)).map_err(io(format!("writing {}", path.display())))
}

pub(crate) fn manifest_text(deck: &serde_json::Map<String, serde_json::Value>) -> String {
    format!("{}\n", serde_json::to_string_pretty(deck).expect("a JSON map serializes"))
}

fn copy_folder(from: &Path, to: &Path) -> Result<(), LibraryError> {
    fs::create_dir_all(to).map_err(io(format!("creating {}", to.display())))?;
    for entry in fs::read_dir(from).map_err(io(format!("reading {}", from.display())))? {
        let entry = entry.map_err(io(format!("reading {}", from.display())))?;
        let target = to.join(entry.file_name());
        if entry.path().is_dir() {
            copy_folder(&entry.path(), &target)?;
        } else {
            fs::copy(entry.path(), &target).map_err(io(format!("copying {}", entry.path().display())))?;
        }
    }
    Ok(())
}

/// The first free id of the form `<id>-copy`, `<id>-copy-2`, ... among packages of `id`'s type.
fn free_copy_id(root: &Path, id: &QualifiedId) -> QualifiedId {
    let bare = id.id();
    (1..)
        .map(|n| if n == 1 { format!("{bare}-copy") } else { format!("{bare}-copy-{n}") })
        .map(|text| QualifiedId::new(id.package_type(), &PackageId::parse(&text).expect("a suffix on the last part keeps an id valid")))
        .find(|candidate| !root.join(candidate.as_str()).exists())
        .expect("an unbounded range finds a free id")
}

/// Copies a package of any type under the next free `-copy` id, titled "<title> copy".
pub fn duplicate_package(root: &Path, id: &QualifiedId) -> Result<QualifiedId, LibraryError> {
    let from = package_folder(root, id)?.path;
    let copy = free_copy_id(root, id);
    let staging = root.join(format!(".new-{copy}"));
    copy_folder(&from, &staging)?;
    let mut deck = read_manifest(&staging)?;
    let title = deck.get("title").and_then(|t| t.as_str()).unwrap_or(id.as_str()).to_owned();
    deck.insert("id".into(), json!(copy.id().as_str()));
    deck.insert("title".into(), json!(format!("{title} copy")));
    write_manifest(&staging, &deck)?;
    let folder = root.join(copy.as_str());
    fs::rename(&staging, &folder).map_err(io(format!("moving {} into place", folder.display())))?;
    Ok(copy)
}

pub fn rename_package(root: &Path, id: &QualifiedId, title: &str) -> Result<(), LibraryError> {
    let title = title.trim();
    if title.is_empty() {
        return Err(LibraryError::InvalidTitle { reason: "Give it a title".into() });
    }
    let folder = package_folder(root, id)?.path;
    let _editing = editing();
    let mut deck = read_manifest(&folder)?;
    deck.insert("title".into(), json!(title));
    write_manifest(&folder, &deck)
}

/// Moves the package's folder to the Recycle Bin, so a mistaken delete can be undone there.
pub fn delete_package(root: &Path, id: &QualifiedId) -> Result<(), LibraryError> {
    let _editing = editing();
    let folder = package_folder(root, id)?.path;
    trash::delete(&folder).map_err(|e| failed(&format!("moving {} to the Recycle Bin", folder.display()))(e.into()))
}

pub fn export_widget(folder: &Path, out: &Path) -> Result<Deck, LibraryError> {
    glassdeck_package::pack_folder(folder, out).map_err(failed("packing a widget"))
}

/// Unpacks a widget `.deck` as a source folder.
pub fn import_widget(root: &Path, deck: &Path) -> Result<WidgetSummary, LibraryError> {
    let package = Deck::open(deck).map_err(not_a_package)?;
    if package.manifest().widget().is_none() {
        return Err(LibraryError::NotAWidget { reason: format!("{} isn't a widget", package.manifest().id) });
    }
    let folder = unpack_into_library(root, &package)?;
    summarize(&folder)?.ok_or(LibraryError::NotFound { id: package.id().to_string() })
}

/// Puts a `.deck` already known to be the right kind into the library as its own folder.
pub fn unpack_into_library(root: &Path, package: &Deck) -> Result<PathBuf, LibraryError> {
    let folder = root.join(package.id().as_str());
    if folder.exists() {
        return Err(LibraryError::AlreadyExists { id: package.id().to_string() });
    }
    let staging = root.join(format!(".new-{}", package.id()));
    if staging.exists() {
        fs::remove_dir_all(&staging).map_err(io(format!("clearing {}", staging.display())))?;
    }
    fs::create_dir_all(root).map_err(io(format!("creating {}", root.display())))?;
    package.unpack(&staging).map_err(not_a_package)?;
    fs::rename(&staging, &folder).map_err(io(format!("moving {} into place", folder.display())))?;
    Ok(folder)
}

/// The scripts the widget editor shows, in tab order.
pub const SCRIPTS: [&str; 4] = [KEYBOARD_SCRIPT, CONFIG_SCRIPT, HOST_SCRIPT, glassdeck_package::BRIDGE_SCRIPT];

#[derive(Clone, Debug, Serialize, Deserialize, Type)]
pub struct SourceFile {
    pub name: String,
    pub text: String,
}

/// A widget as the editor opens it: its summary and every script, a missing one as empty.
#[derive(Clone, Debug, Serialize, Type)]
pub struct WidgetSource {
    pub widget: WidgetSummary,
    pub files: Vec<SourceFile>,
    pub revision: String,
}

/// What an editor saves: its scripts, and the title and version for `manifest.json`.
#[derive(Clone, Debug, Deserialize, Type)]
pub struct SourceEdit {
    pub title: String,
    pub version: String,
    pub files: Vec<SourceFile>,
}

/// Every one of `names` in `folder`, a missing one as empty.
pub(crate) fn read_sources(folder: &Path, names: &[&str]) -> Result<Vec<SourceFile>, LibraryError> {
    let mut files = Vec::new();
    for name in names {
        let path = folder.join(name);
        let text = if path.is_file() { fs::read_to_string(&path).map_err(io(format!("reading {}", path.display())))? } else { String::new() };
        files.push(SourceFile { name: (*name).to_owned(), text });
    }
    Ok(files)
}

/// Writes an editor's files, which must be among `names`, and the title and version into `manifest.json`.
/// A save into the library goes through [`revision::save_over`].
pub(crate) fn write_sources(folder: &Path, edit: SourceEdit, names: &[&str]) -> Result<(), LibraryError> {
    write_sources_and(folder, edit, names, |_| Ok(()))
}

/// Writes the edit, and `change`s the manifest in the same write.
pub(crate) fn write_sources_and(folder: &Path, edit: SourceEdit, names: &[&str], change: impl FnOnce(&mut serde_json::Map<String, serde_json::Value>) -> Result<(), LibraryError>) -> Result<(), LibraryError> {
    let title = edit.title.trim();
    if title.is_empty() {
        return Err(LibraryError::InvalidTitle { reason: "Give it a title".into() });
    }
    let version = Version::parse(edit.version.trim()).map_err(|e| LibraryError::InvalidVersion { reason: e.to_string() })?;
    if let Some(stray) = edit.files.iter().find(|f| !names.contains(&f.name.as_str())) {
        return Err(failed("saving a widget")(anyhow!("{} isn't a file the editor writes", stray.name)));
    }
    let mut deck = read_manifest(folder)?;
    deck.insert("title".into(), json!(title));
    deck.insert("version".into(), json!(version.to_string()));
    change(&mut deck)?;
    for file in &edit.files {
        let path = folder.join(&file.name);
        fs::write(&path, &file.text).map_err(io(format!("writing {}", path.display())))?;
    }
    write_manifest(folder, &deck)
}

pub fn read_widget(root: &Path, id: &QualifiedId) -> Result<WidgetSource, LibraryError> {
    let folder = widget_folder(root, id)?;
    let (files, revision) = revision::open(&folder, &SCRIPTS)?;
    let widget = summarize(&folder)?.ok_or(LibraryError::NotFound { id: id.to_string() })?;
    Ok(WidgetSource { widget, files, revision })
}

pub fn save_widget(root: &Path, id: &QualifiedId, opened: &str, edit: SourceEdit) -> Result<Saved<WidgetSummary>, LibraryError> {
    let folder = widget_folder(root, id)?;
    let revision = revision::save_over(&folder, &SCRIPTS, opened, || write_sources(&folder, edit, &SCRIPTS))?;
    let summary = summarize(&folder)?.ok_or(LibraryError::NotFound { id: id.to_string() })?;
    Ok(Saved { summary, revision })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn id(text: &str) -> QualifiedId {
        QualifiedId::parse(text).unwrap()
    }

    fn new(sizing: Sizing) -> NewWidget {
        NewWidget { title: "Weather \"now\"".into(), id: "local.user.weather".into(), sizing }
    }

    const SIZE: Dims = Dims { w: 320, h: 160 };

    #[test]
    fn every_sizing_round_trips_through_its_manifest() {
        for sizing in [
            Sizing::Fixed { size: SIZE },
            Sizing::Range { size: SIZE, min: Dims { w: 160, h: 80 }, max: Dims { w: 640, h: 240 } },
            Sizing::Any { size: SIZE },
        ] {
            assert_eq!(sizing_of(&widget_size(sizing)), sizing);
        }
    }

    #[test]
    fn sizes_must_have_area_and_fit_the_panel_and_bounds() {
        assert!(check_sizing(Sizing::Fixed { size: Dims { w: 321, h: 161 } }).is_ok());
        assert!(check_sizing(Sizing::Fixed { size: Dims { w: 0, h: 160 } }).is_err());
        assert!(check_sizing(Sizing::Fixed { size: Dims { w: 320, h: 4000 } }).is_err());
        assert!(check_sizing(Sizing::Range { size: Dims { w: 800, h: 160 }, min: SIZE, max: Dims { w: 640, h: 240 } }).is_err());
        assert!(check_sizing(Sizing::Any { size: SIZE }).is_ok());
    }

    #[test]
    fn bad_ids_and_titles_are_refused_at_the_edge() {
        let mut bad = new(Sizing::Fixed { size: SIZE });
        bad.id = "Weather".into();
        assert!(matches!(parse_new(bad), Err(LibraryError::InvalidId { .. })));
        let mut untitled = new(Sizing::Fixed { size: SIZE });
        untitled.title = "  ".into();
        assert!(matches!(parse_new(untitled), Err(LibraryError::InvalidTitle { .. })));
    }

    #[test]
    fn a_new_widget_has_every_script_and_its_manifest_reads_back() {
        let files = starting_files(&parse_new(new(Sizing::Any { size: SIZE })).unwrap());
        let names: Vec<&str> = files.iter().map(|(n, _)| *n).collect();
        assert_eq!(names, [MANIFEST, KEYBOARD_SCRIPT, CONFIG_SCRIPT, HOST_SCRIPT]);
        let deck = DeckManifest::parse(files[0].1.as_bytes()).unwrap();
        assert_eq!(deck.api, Some(API));
        assert_eq!(sizing_of(deck.manifest().unwrap().widget().unwrap()), Sizing::Any { size: SIZE });
        assert!(files[1].1.contains("\"Weather \\\"now\\\"\""));
    }

    #[test]
    fn create_then_list_finds_it_and_a_second_create_is_refused() {
        let root = std::env::temp_dir().join(format!("glassdeck-library-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let made = create_widget(&root, new(Sizing::Fixed { size: SIZE })).unwrap();
        assert_eq!(made.id, "widget.local.user.weather");
        assert!(!made.has_options && !made.runs_on_host, "empty scripts are no options and no host half");
        assert_eq!(list_widgets(&root).unwrap().widgets.len(), 1);
        glassdeck_package::pack_folder(&root.join("widget.local.user.weather"), &root.join("packed.deck")).expect("a new widget packs as it is");
        assert!(matches!(create_widget(&root, new(Sizing::Fixed { size: SIZE })), Err(LibraryError::AlreadyExists { .. })));
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn duplicate_rename_export_and_import_round_trip() {
        let root = std::env::temp_dir().join(format!("glassdeck-library-actions-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        create_widget(&root, new(Sizing::Any { size: SIZE })).unwrap();
        assert_eq!(duplicate_package(&root, &id("widget.local.user.weather")).unwrap().as_str(), "widget.local.user.weather-copy");
        assert_eq!(duplicate_package(&root, &id("widget.local.user.weather")).unwrap().as_str(), "widget.local.user.weather-copy-2");
        rename_package(&root, &id("widget.local.user.weather-copy"), "Sky").unwrap();
        assert!(list_widgets(&root).unwrap().widgets.iter().any(|w| w.title == "Sky" && w.id == "widget.local.user.weather-copy"));
        assert!(matches!(rename_package(&root, &id("widget.local.user.weather-copy"), " "), Err(LibraryError::InvalidTitle { .. })));
        let deck = root.join("out.deck");
        let folder = root.join("widget.local.user.weather");
        let mut source = read_manifest(&folder).unwrap();
        source.insert("author".into(), json!("Someone"));
        source.insert("preview_at".into(), json!(1.5));
        write_manifest(&folder, &source).unwrap();
        fs::write(folder.join("LICENSE"), "MIT License").unwrap();
        export_widget(&root.join("widget.local.user.weather"), &deck).unwrap();
        assert!(matches!(import_widget(&root, &deck), Err(LibraryError::AlreadyExists { .. })));
        let elsewhere = root.join("elsewhere");
        let imported = import_widget(&elsewhere, &deck).unwrap();
        assert_eq!(imported.sizing, Sizing::Any { size: SIZE });
        let copy = elsewhere.join("widget.local.user.weather");
        for name in [MANIFEST, KEYBOARD_SCRIPT, "LICENSE"] {
            assert_eq!(fs::read(copy.join(name)).unwrap(), fs::read(folder.join(name)).unwrap(), "{name}");
        }
        assert_eq!(fs::read_dir(&copy).unwrap().count(), 3);
        assert!(matches!(widget_folder(&root, &id("widget.local.user.nope")), Err(LibraryError::NotFound { .. })));
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn the_editor_reads_and_saves_scripts_title_and_version() {
        let root = std::env::temp_dir().join(format!("glassdeck-library-editor-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        create_widget(&root, new(Sizing::Fixed { size: SIZE })).unwrap();
        let source = read_widget(&root, &id("widget.local.user.weather")).unwrap();
        let names: Vec<&str> = source.files.iter().map(|f| f.name.as_str()).collect();
        assert_eq!(names, SCRIPTS);
        assert!(!source.widget.runs_on_host, "an empty host.luau is no host half");
        let opened = source.revision;
        let host = SourceFile { name: HOST_SCRIPT.into(), text: "script.every(1, function() end)\n".into() };
        let Saved { summary: saved, revision } = save_widget(&root, &id("widget.local.user.weather"), &opened, SourceEdit { title: "Sky".into(), version: "1.1.0".into(), files: vec![host] }).unwrap();
        assert_eq!((saved.title.as_str(), saved.version.as_str(), saved.runs_on_host), ("Sky", "1.1.0", true));
        let bad_version = SourceEdit { title: "Sky".into(), version: "1.1".into(), files: vec![] };
        assert!(matches!(save_widget(&root, &id("widget.local.user.weather"), &revision, bad_version), Err(LibraryError::InvalidVersion { .. })));
        let stray = SourceEdit { title: "Sky".into(), version: "1.1.0".into(), files: vec![SourceFile { name: "../x.luau".into(), text: String::new() }] };
        assert!(save_widget(&root, &id("widget.local.user.weather"), &revision, stray).is_err());
        fs::remove_dir_all(&root).unwrap();
    }
}
