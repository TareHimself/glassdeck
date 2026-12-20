//! Backgrounds in the library: a canvas is a source folder packed with Slang; a video is converted once
//! and kept as the result (see `videos`).

use std::fs;
use std::path::{Path, PathBuf};

use glassdeck_package::{
    API, Content, Deck, DeckFormat, DeckManifest, HOST_SCRIPT, KEYBOARD_SCRIPT, Kind, MANIFEST, CONFIG_SCRIPT, PackageId, PackageType, QualifiedId, SourceCanvas,
    new_manifest, pack_folder, write_details,
};
use glassdeck_slang::pack::CANVAS_SOURCE;
use glassdeck_slang::compile::Compilers;
use glassdeck_slang::pack::pack_canvas;
use glassdeck_slang::types::ScriptTypes;
use serde::{Deserialize, Serialize};
use specta::Type;

use crate::library::{LibraryError, PackageFolder, UnreadablePackage, list_packages, manifest_text, first_version, SourceEdit, SourceFile, io, read_sources, typed_folder, unpack_into_library, write_sources};
use crate::videos::{self, Conversion, VideoCut, VideoRecord};

/// What marks a folder as a video background: where its video came from and how it was cut.
pub const VIDEO_RECORD: &str = "video.json";

/// A new canvas starts as the built-in gradient, which is known to compile.
const CANVAS_TEMPLATE: &str = include_str!("../../../../content/canvases/gradient/canvas.slang");
const CANVAS_SCRIPT_TEMPLATE: &str = include_str!("../../../../content/canvases/gradient/keyboard.luau");

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum BackgroundKind {
    Canvas,
    Video,
    Image,
}

#[derive(Clone, Debug, Serialize, Type)]
pub struct BackgroundSummary {
    pub id: String,
    pub title: String,
    pub version: String,
    pub kind: BackgroundKind,
    /// Its still, once drawn
    pub preview: Option<crate::stills::Still>,
    /// Set if semver doesn't promise that it works on this API
    pub older_api: Option<crate::trial::OlderApi>,
}

#[derive(Clone, Debug, Deserialize, Type)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum NewContent {
    Canvas,
    /// `source`: the video file to crop, trim and convert
    Video { source: String, cut: VideoCut },
    /// `source`: the picture to crop and scale to the panel
    Image { source: String },
}

#[derive(Clone, Debug, Deserialize, Type)]
pub struct NewBackground {
    pub title: String,
    pub id: String,
    pub content: NewContent,
}

/// A checked request to create a background: everything past here trusts it.
struct ValidNewBackground {
    title: String,
    id: PackageId,
    qualified: QualifiedId,
    content: ValidContent,
}

enum ValidContent {
    Canvas,
    Video { record: VideoRecord, conversion: Conversion },
    Image(crate::images::PreparedImage),
}

fn parse_new(root: &Path, new: NewBackground) -> Result<ValidNewBackground, LibraryError> {
    let title = new.title.trim().to_owned();
    if title.is_empty() {
        return Err(LibraryError::InvalidTitle { reason: "Give the background a title".into() });
    }
    let id = PackageId::parse(new.id.trim()).map_err(|e| LibraryError::InvalidId { reason: e.to_string() })?;
    let qualified = QualifiedId::new(PackageType::Background, &id);
    let content = match new.content {
        NewContent::Canvas => ValidContent::Canvas,
        NewContent::Video { source, cut } => {
            let (record, conversion) = videos::plan(&qualified, &root.join(qualified.as_str()), &PathBuf::from(source.trim()), cut)?;
            ValidContent::Video { record, conversion }
        }
        NewContent::Image { source } => ValidContent::Image(crate::images::prepare(&PathBuf::from(source.trim()))?),
    };
    Ok(ValidNewBackground { title, id, qualified, content })
}

/// The files a new background starts with, by name.
fn starting_files(new: &ValidNewBackground) -> Vec<(&'static str, String)> {
    let (api, content) = match &new.content {
        ValidContent::Canvas => (Some(API), Some(Content::Canvas(SourceCanvas {}))),
        ValidContent::Image(_) => (None, Some(Content::Image { file: crate::images::IMAGE_FILE.into() })),
        // Known once it's converted
        ValidContent::Video { .. } => (None, None),
    };
    let details = content.map(|content| write_details::<DeckFormat>(&Kind::Background(content)).expect("a background's details serialize"));
    let deck = new_manifest(&new.id, &new.title, &first_version(), api, PackageType::Background, details);
    let mut files = vec![(MANIFEST, manifest_text(&deck))];
    match &new.content {
        ValidContent::Canvas => files.extend([
            (CANVAS_SOURCE, CANVAS_TEMPLATE.to_owned()),
            (KEYBOARD_SCRIPT, CANVAS_SCRIPT_TEMPLATE.to_owned()),
            (CONFIG_SCRIPT, String::new()),
            (HOST_SCRIPT, String::new()),
        ]),
        ValidContent::Video { record, .. } => files.push((VIDEO_RECORD, videos::record_text(record))),
        ValidContent::Image(_) => {}
    }
    files
}

/// What the folder holds decides the kind: `canvas.slang` or `video.json`.
pub(crate) fn kind_of(folder: &Path) -> Option<BackgroundKind> {
    if folder.join(CANVAS_SOURCE).is_file() {
        Some(BackgroundKind::Canvas)
    } else if folder.join(VIDEO_RECORD).is_file() {
        Some(BackgroundKind::Video)
    } else if folder.join(crate::images::IMAGE_RECORD).is_file() {
        Some(BackgroundKind::Image)
    } else {
        None
    }
}

fn summarize(folder: &Path) -> Result<Option<BackgroundSummary>, LibraryError> {
    if !folder.join(MANIFEST).is_file() {
        return Ok(None);
    }
    let (deck, _) = DeckManifest::read(folder).map_err(crate::library::bad_manifest(folder))?;
    if deck.kind != PackageType::Background {
        return Ok(None);
    }
    let kind = kind_of(folder).ok_or_else(|| crate::library::unreadable_files(folder)(anyhow::anyhow!("a background folder holds {CANVAS_SOURCE} or {VIDEO_RECORD}")))?;
    Ok(Some(BackgroundSummary {
        id: QualifiedId::new(PackageType::Background, &deck.id).to_string(),
        title: deck.title,
        version: deck.version.to_string(),
        kind,
        preview: crate::stills::still_of(folder),
        older_api: crate::trial::older_api(folder),
    }))
}

#[derive(Clone, Debug, Serialize, Type)]
pub struct BackgroundList {
    pub backgrounds: Vec<BackgroundSummary>,
    pub unreadable: Vec<UnreadablePackage>,
}

pub fn list_backgrounds(root: &Path) -> Result<BackgroundList, LibraryError> {
    let (mut backgrounds, unreadable) = list_packages(root, PackageType::Background, summarize)?;
    backgrounds.sort_by_key(|b| b.title.to_lowercase());
    Ok(BackgroundList { backgrounds, unreadable })
}

/// Makes the background's folder; a video's conversion is returned for the caller to start.
pub fn create_background(root: &Path, new: NewBackground) -> Result<(BackgroundSummary, Option<Conversion>), LibraryError> {
    let new = parse_new(root, new)?;
    let folder = root.join(new.qualified.as_str());
    if folder.exists() {
        return Err(LibraryError::AlreadyExists { id: new.qualified.to_string() });
    }
    let staging = root.join(format!(".new-{}", new.qualified));
    fs::create_dir_all(&staging).map_err(io(format!("creating {}", staging.display())))?;
    for (name, text) in starting_files(&new) {
        let path = staging.join(name);
        fs::write(&path, text).map_err(io(format!("writing {}", path.display())))?;
    }
    if let ValidContent::Image(image) = &new.content {
        crate::images::write(&staging, image)?;
    }
    fs::rename(&staging, &folder).map_err(io(format!("moving {} into place", folder.display())))?;
    let conversion = match new.content {
        ValidContent::Canvas | ValidContent::Image(_) => None,
        ValidContent::Video { conversion, .. } => Some(conversion),
    };
    Ok((background_summary(&folder)?, conversion))
}

/// The summary of a folder known to hold a background.
/// Copies a background's `.deck` into the library, as Pack .deck made it.
pub fn import_background(root: &Path, deck: &Path) -> Result<BackgroundSummary, LibraryError> {
    let package = Deck::open(deck).map_err(crate::library::not_a_package)?;
    if !matches!(package.manifest().kind, Kind::Background(_)) {
        return Err(LibraryError::NotABackground { reason: format!("{} isn't a background", package.manifest().id) });
    }
    let folder = unpack_into_library(root, &package)?;
    background_summary(&folder)
}

pub fn background_summary(folder: &Path) -> Result<BackgroundSummary, LibraryError> {
    summarize(folder)?.ok_or_else(|| crate::library::unreadable_files(folder)(anyhow::anyhow!("it isn't a background")))
}

/// The folder of a background of one kind, by qualified id.
pub fn typed_background(root: &Path, id: &QualifiedId, kind: BackgroundKind) -> Result<PathBuf, LibraryError> {
    let folder = typed_folder(root, id, PackageType::Background)?;
    if kind_of(&folder) == Some(kind) { Ok(folder) } else { Err(LibraryError::NotFound { id: id.to_string() }) }
}

/// The files the canvas editor shows, in tab order.
pub const CANVAS_FILES: [&str; 5] = [CANVAS_SOURCE, KEYBOARD_SCRIPT, CONFIG_SCRIPT, HOST_SCRIPT, glassdeck_package::BRIDGE_SCRIPT];

/// A canvas as the editor opens it: its summary and every file, a missing one as empty.
#[derive(Clone, Debug, Serialize, Type)]
pub struct CanvasSource {
    pub background: BackgroundSummary,
    pub files: Vec<SourceFile>,
}

fn canvas_folder(root: &Path, id: &QualifiedId) -> Result<PathBuf, LibraryError> {
    typed_background(root, id, BackgroundKind::Canvas)
}

pub fn read_canvas(root: &Path, id: &QualifiedId) -> Result<CanvasSource, LibraryError> {
    let folder = canvas_folder(root, id)?;
    let background = summarize(&folder)?.ok_or(LibraryError::NotFound { id: id.to_string() })?;
    Ok(CanvasSource { background, files: read_sources(&folder, &CANVAS_FILES)? })
}

pub fn save_canvas(root: &Path, id: &QualifiedId, edit: SourceEdit) -> Result<BackgroundSummary, LibraryError> {
    let folder = canvas_folder(root, id)?;
    write_sources(&folder, edit, &CANVAS_FILES)?;
    summarize(&folder)?.ok_or(LibraryError::NotFound { id: id.to_string() })
}

/// Makes `at` seconds the moment the canvas's still is drawn from, in its `manifest.json`.
pub fn set_preview_time(root: &Path, id: &QualifiedId, at: f32) -> Result<BackgroundSummary, LibraryError> {
    if !at.is_finite() || at < 0.0 {
        return Err(LibraryError::InvalidTime { reason: format!("{at} isn't a time from 0 seconds on") });
    }
    let folder = canvas_folder(root, id)?;
    let editing = crate::library::editing();
    let mut deck = crate::library::read_manifest(&folder)?;
    deck.insert("preview_at".into(), serde_json::json!(at));
    crate::library::write_manifest(&folder, &deck)?;
    drop(editing);
    summarize(&folder)?.ok_or(LibraryError::NotFound { id: id.to_string() })
}

/// The files a new canvas starts with, for previewing it before it exists.
pub fn canvas_template() -> Vec<SourceFile> {
    [(CANVAS_SOURCE, CANVAS_TEMPLATE), (KEYBOARD_SCRIPT, CANVAS_SCRIPT_TEMPLATE), (CONFIG_SCRIPT, ""), (HOST_SCRIPT, "")]
        .into_iter()
        .map(|(name, text)| SourceFile { name: name.into(), text: text.into() })
        .collect()
}

/// What checking a canvas as saved found: Slang's error, if it didn't compile, and the scripts' type problems.
#[derive(Clone, Debug, Serialize, Type)]
pub struct CanvasCheck {
    pub shader_error: Option<String>,
    pub problems: Vec<String>,
    pub checked: u32,
}

/// The types are `None` when the shader or options don't work.
pub fn check_canvas(root: &Path, id: &QualifiedId, native: &Path) -> Result<(CanvasCheck, Option<ScriptTypes>), LibraryError> {
    let folder = canvas_folder(root, id)?;
    let slang = glassdeck_slang::Slang::load(native).map_err(crate::library::checker_unavailable)?;
    let luau = glassdeck_luau_check::LuauChecker::load(native).map_err(crate::library::checker_unavailable)?;
    let files = read_sources(&folder, &CANVAS_FILES)?;
    let text = |name: &str| files.iter().find(|f| f.name == name).map(|f| f.text.as_str()).filter(|t| !glassdeck_package::is_blank_script(t));
    let shader = text(CANVAS_SOURCE).unwrap_or_default();
    let sources = glassdeck_slang::pack::CanvasSources {
        shader,
        path: CANVAS_SOURCE,
        keyboard: text(KEYBOARD_SCRIPT),
        options: text(CONFIG_SCRIPT),
        host: text(HOST_SCRIPT),
        messages: text(glassdeck_package::BRIDGE_SCRIPT),
    };
    let compiled = match glassdeck_slang::pack::compile_canvas(&slang, &sources) {
        Ok(compiled) => compiled,
        Err(e) => return Ok((CanvasCheck { shader_error: Some(format!("{e:#}")), problems: Vec::new(), checked: 0 }, None)),
    };
    let check = glassdeck_slang::pack::canvas_problems(&luau, &compiled.types, &sources).map_err(crate::library::checker_unavailable)?;
    Ok((CanvasCheck { shader_error: None, problems: check.problems, checked: check.checked.len() as u32 }, Some(compiled.types)))
}

/// Puts a converted video's details in its manifest, which hashing and packing it need. Every other
/// package has its details from the start.
pub fn save_converted_details(folder: &Path) -> Result<(), LibraryError> {
    match kind_of(folder) {
        Some(BackgroundKind::Video) => videos::save_details(folder),
        _ => Ok(()),
    }
}

/// Packs a canvas, a converted video, or a picture, to `out`. `native`: where Slang and the Luau checker
/// are, which check a canvas.
pub fn export_background(background: &PackageFolder, out: &Path, native: &Path) -> Result<Deck, LibraryError> {
    let folder = &background.path;
    let failed = crate::library::failed("exporting a background");
    match kind_of(folder) {
        Some(BackgroundKind::Canvas) => {
            let compilers = Compilers::load(native).map_err(crate::library::checker_unavailable)?;
            let luau = glassdeck_luau_check::LuauChecker::load(native).map_err(crate::library::checker_unavailable)?;
            pack_canvas(&compilers, &luau, folder, out).map_err(failed)
        }
        Some(BackgroundKind::Video) => {
            videos::save_details(folder)?;
            pack_folder(folder, out).map_err(failed)
        }
        Some(BackgroundKind::Image) => pack_folder(folder, out).map_err(failed),
        None => Err(LibraryError::NotFound { id: background.id.to_string() }),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::library::{Unopenable, duplicate_package, list_widgets, rename_package};

    fn scratch(name: &str) -> PathBuf {
        let root = std::env::temp_dir().join(format!("glassdeck-backgrounds-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        root
    }

    fn new(title: &str, id: &str, content: NewContent) -> NewBackground {
        NewBackground { title: title.into(), id: id.into(), content }
    }

    #[test]
    fn a_canvas_remembers_the_moment_its_still_is_drawn_from() {
        let root = scratch("preview-time");
        create_background(&root, new("Aurora", "local.user.aurora", NewContent::Canvas)).unwrap();
        set_preview_time(&root, &QualifiedId::parse("background.local.user.aurora").unwrap(), 2.5).unwrap();
        let (deck, _) = DeckManifest::read(&root.join("background.local.user.aurora")).unwrap();
        assert_eq!(deck.preview_at, Some(2.5));
        assert!(matches!(set_preview_time(&root, &QualifiedId::parse("background.local.user.aurora").unwrap(), -1.0), Err(LibraryError::InvalidTime { .. })));
        assert!(matches!(set_preview_time(&root, &QualifiedId::parse("background.local.user.aurora").unwrap(), f32::NAN), Err(LibraryError::InvalidTime { .. })));
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn a_canvas_starts_as_the_gradient_with_every_script_and_lists_as_a_canvas() {
        let root = scratch("canvas");
        let (made, conversion) = create_background(&root, new("Aurora", "local.user.aurora", NewContent::Canvas)).unwrap();
        assert!(conversion.is_none());
        assert_eq!((made.id.as_str(), made.kind), ("background.local.user.aurora", BackgroundKind::Canvas));
        let folder = root.join("background.local.user.aurora");
        for name in [CANVAS_SOURCE, KEYBOARD_SCRIPT, CONFIG_SCRIPT, HOST_SCRIPT] {
            assert!(folder.join(name).is_file(), "{name}");
        }
        assert!(matches!(create_background(&root, new("Aurora", "local.user.aurora", NewContent::Canvas)), Err(LibraryError::AlreadyExists { .. })));
        assert!(list_widgets(&root).unwrap().widgets.is_empty(), "a background isn't a widget");
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn importing_a_widget_as_a_background_is_refused() {
        let root = scratch("import-widget");
        let widget = crate::library::NewWidget { title: "Clock".into(), id: "local.user.clock".into(), sizing: crate::library::Sizing::Fixed { size: crate::library::Dims { w: 64, h: 32 } } };
        crate::library::create_widget(&root, widget).unwrap();
        let deck = root.join("clock.deck");
        crate::library::export_widget(&root.join("widget.local.user.clock"), &deck).unwrap();
        let elsewhere = root.join("elsewhere");
        assert!(matches!(import_background(&elsewhere, &deck), Err(LibraryError::NotABackground { .. })));
        assert!(!elsewhere.exists(), "nothing is written for a refused .deck");
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn one_bad_package_doesnt_hide_the_others() {
        let root = scratch("one-bad");
        create_background(&root, new("Aurora", "local.user.aurora", NewContent::Canvas)).unwrap();
        let widget = |id: &str| crate::library::NewWidget { title: id.into(), id: id.into(), sizing: crate::library::Sizing::Fixed { size: crate::library::Dims { w: 64, h: 32 } } };
        crate::library::create_widget(&root, widget("local.user.clock")).unwrap();
        crate::library::create_widget(&root, widget("local.user.newer")).unwrap();

        let bad = |name: &str, manifest: &str| {
            fs::create_dir_all(root.join(name)).unwrap();
            fs::write(root.join(name).join(MANIFEST), manifest).unwrap();
        };
        bad("widget.local.user.broken", "{");
        bad("widget.local.user.future", r#"{ "format": 2 }"#);
        bad("background.local.user.empty", r#"{ "format": 1, "id": "local.user.empty", "title": "Empty", "version": "1.0.0", "type": "background" }"#);
        bad("odd name", "[]");
        // One for a newer API still lists, so it can be edited.
        let newer = root.join("widget.local.user.newer").join(MANIFEST);
        fs::write(&newer, fs::read_to_string(&newer).unwrap().replace(&API.to_string(), "99.0.0")).unwrap();

        let widgets = list_widgets(&root).unwrap();
        let names = |unreadable: &[UnreadablePackage]| unreadable.iter().map(|u| u.id.clone()).collect::<Vec<_>>();
        assert_eq!(widgets.widgets.iter().map(|w| w.title.as_str()).collect::<Vec<_>>(), ["local.user.clock", "local.user.newer"]);
        assert_eq!(names(&widgets.unreadable), ["odd name", "widget.local.user.broken", "widget.local.user.future"]);
        assert_eq!(widgets.unreadable[2].why, Unopenable::NeedsNewerGlassdeck, "{:?}", widgets.unreadable[2]);
        let backgrounds = list_backgrounds(&root).unwrap();
        assert_eq!(backgrounds.backgrounds.iter().map(|b| b.title.as_str()).collect::<Vec<_>>(), ["Aurora"]);
        assert_eq!(names(&backgrounds.unreadable), ["background.local.user.empty", "odd name"]);
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn a_video_that_isnt_one_or_isnt_there_is_refused_before_anything_is_written() {
        let root = scratch("video");
        fs::create_dir_all(&root).unwrap();
        let cut = VideoCut { crop: 0.5, start: 0.0, end: 4.0 };
        let fake = root.join("rain.mp4");
        fs::write(&fake, b"not really a video").unwrap();
        for source in [fake, root.join("gone.mp4")] {
            let video = new("Rain", "local.user.rain", NewContent::Video { source: source.display().to_string(), cut });
            assert!(matches!(create_background(&root, video), Err(LibraryError::BadVideo { .. })), "{}", source.display());
        }
        assert!(!root.join("background.local.user.rain").exists());
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn the_canvas_editor_reads_every_file_and_saves_title_and_version() {
        let root = scratch("editor");
        create_background(&root, new("Aurora", "local.user.aurora", NewContent::Canvas)).unwrap();
        let source = read_canvas(&root, &QualifiedId::parse("background.local.user.aurora").unwrap()).unwrap();
        let names: Vec<&str> = source.files.iter().map(|f| f.name.as_str()).collect();
        assert_eq!(names, CANVAS_FILES);
        let edit = SourceEdit { title: "Dawn".into(), version: "1.1.0".into(), files: vec![SourceFile { name: HOST_SCRIPT.into(), text: "-- later\n".into() }] };
        let saved = save_canvas(&root, &QualifiedId::parse("background.local.user.aurora").unwrap(), edit).unwrap();
        assert_eq!((saved.title.as_str(), saved.version.as_str()), ("Dawn", "1.1.0"));
        let stray = SourceEdit { title: "Dawn".into(), version: "1.1.0".into(), files: vec![SourceFile { name: "manifest.json".into(), text: String::new() }] };
        assert!(save_canvas(&root, &QualifiedId::parse("background.local.user.aurora").unwrap(), stray).is_err());
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn card_actions_work_on_backgrounds_too() {
        let root = scratch("actions");
        create_background(&root, new("Aurora", "local.user.aurora", NewContent::Canvas)).unwrap();
        let copy = duplicate_package(&root, &QualifiedId::parse("background.local.user.aurora").unwrap()).unwrap();
        assert_eq!(copy.as_str(), "background.local.user.aurora-copy");
        rename_package(&root, &copy, "Dawn").unwrap();
        let titles: Vec<String> = list_backgrounds(&root).unwrap().backgrounds.into_iter().map(|b| b.title).collect();
        assert_eq!(titles, ["Aurora", "Dawn"]);
        assert!(matches!(parse_new(&root, new(" ", "local.user.x", NewContent::Canvas)), Err(LibraryError::InvalidTitle { .. })));
        assert!(matches!(parse_new(&root, new("X", "aurora", NewContent::Canvas)), Err(LibraryError::InvalidId { .. })));
        fs::remove_dir_all(&root).unwrap();
    }
}
