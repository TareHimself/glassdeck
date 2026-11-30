//! A package's source folder, which packs as it is into a `.deck` and unpacks from one. `deck.json` says
//! what the package is. Files that aren't part of a `.deck`, such as where a video came from, stay out.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, ensure};
use serde::Deserialize;
use serde::de::IgnoredAny;
use serde_json::{Map, Value, json};

use crate::resource::{Resource, ResourceKind, ResourceName, ResourceTree, literal_resources};
use crate::{
    ASSETS_FOLDER, BRIDGE_SCRIPT, Deck, DeckFormat, EntryReader, Format, HOST_SCRIPT, KEYBOARD_SCRIPT, Kind, Manifest, OPTIONS_SCRIPT, PackageId, PackageType,
    PackageWriter, SourceCanvas, Version, WEB_ROOT, format,
};

/// What a source folder and its `.deck` say about themselves.
pub const DECK_SOURCE: &str = "deck.json";
/// The canvas, widget and script API this build has, which `deck.json`'s `api` must be.
pub const DECK_API: u32 = 1;
pub(crate) const PREVIEWS: [&str; 2] = ["preview.jpg", "preview.png"];

/// `deck.json`.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DeckSource {
    /// Lets editors find the schema; not used otherwise
    #[serde(rename = "$schema", default)]
    _schema: Option<String>,
    #[serde(rename = "format")]
    _format: IgnoredAny,
    #[serde(rename = "api")]
    _api: IgnoredAny,
    pub id: PackageId,
    pub title: String,
    pub version: Version,
    #[serde(default)]
    pub author: Option<String>,
    #[serde(default)]
    pub description: Option<String>,
    /// Its name, such as `MIT`. `LICENSE` can have the full text
    #[serde(default)]
    pub license: Option<String>,
    #[serde(rename = "type")]
    pub kind: PackageType,
    /// A folder doesn't need these until it's packed, as they aren't known while a video converts
    #[serde(default)]
    pub details: Option<Value>,
    /// Seconds into a canvas or video at which the app draws its still; 0 when left out
    #[serde(default)]
    pub preview_at: Option<f32>,
}

impl DeckSource {
    pub fn parse(text: &[u8]) -> Result<Self> {
        let source = format::parse_manifest(text, DeckFormat::TAG)?;
        let api = source.get("api").unwrap_or(&Value::Null);
        ensure!(*api == DECK_API, "it's made for API {api}, and this Glassdeck has API {DECK_API}");
        Ok(serde_json::from_value(source)?)
    }

    /// The folder's `deck.json`, and its text.
    pub fn read(folder: &Path) -> Result<(Self, Vec<u8>)> {
        let path = folder.join(DECK_SOURCE);
        let text = fs::read(&path).with_context(|| format!("reading {}", path.display()))?;
        let source = Self::parse(&text).with_context(|| format!("parsing {}", path.display()))?;
        Ok((source, text))
    }

    /// What it says with its details checked, as a `.deck` needs.
    pub fn manifest(&self) -> Result<Manifest<SourceCanvas>> {
        let details = self.details.as_ref().context("it has no details")?;
        let kind: Kind<SourceCanvas> = serde_json::from_value(json!({ "type": self.kind, "details": details })).context("reading its details")?;
        Ok(Manifest { id: self.id.clone(), title: self.title.clone(), version: self.version.clone(), kind })
    }
}

/// A new package's `deck.json`. `details` can wait until it's packed.
pub fn new_deck_json(id: &PackageId, title: &str, version: &Version, kind: PackageType, details: Option<Value>) -> Map<String, Value> {
    let mut deck = Map::new();
    deck.insert("format".into(), json!(DeckFormat::TAG));
    deck.insert("api".into(), json!(DECK_API));
    deck.insert("id".into(), json!(id));
    deck.insert("title".into(), json!(title));
    deck.insert("version".into(), json!(version));
    deck.insert("type".into(), json!(kind));
    if let Some(details) = details {
        deck.insert("details".into(), details);
    }
    deck
}

/// An image of a package for a `.deck`, made from pixels so it has no hidden details.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Preview {
    Jpeg(Vec<u8>),
    Png(Vec<u8>),
}

impl Preview {
    pub(crate) fn entry(&self) -> (&'static str, &[u8]) {
        match self {
            Self::Jpeg(bytes) => (PREVIEWS[0], bytes),
            Self::Png(bytes) => (PREVIEWS[1], bytes),
        }
    }
}

/// A script in a source folder; one that is missing or blank (only whitespace and comments) is `None`,
/// so an empty `options.luau` or `host.luau` means the same as none.
pub fn read_script(folder: &Path, name: &str) -> Result<Option<String>> {
    let path = folder.join(name);
    if !path.is_file() {
        return Ok(None);
    }
    let source = fs::read_to_string(&path).with_context(|| format!("reading {}", path.display()))?;
    Ok((!is_blank_script(&source)).then_some(source))
}

/// Only whitespace and Luau comments: `-- line` and `--[[ block ]]`, with any number of `=`.
pub fn is_blank_script(source: &str) -> bool {
    let mut rest = source.trim_start();
    while let Some(comment) = rest.strip_prefix("--") {
        let level = comment.strip_prefix('[').map(|open| open.bytes().take_while(|b| *b == b'=').count());
        rest = match level {
            Some(level) if comment[1 + level..].starts_with('[') => {
                let close = format!("]{}]", "=".repeat(level));
                match comment.find(&close) {
                    Some(end) => &comment[end + close.len()..],
                    None => return false,
                }
            }
            _ => comment.find('\n').map_or("", |end| &comment[end..]),
        }
        .trim_start();
    }
    rest.is_empty()
}

/// Packs a source folder: its `deck.json` and the files its kind can have, as they are. Blank scripts,
/// anything else in the folder and any preview already there are left out. A widget's resources are
/// checked, and every one a script names as a literal must be there, on a side that script can use.
/// Canvases need `glassdeck_slang::pack` instead, which checks their shader and scripts first.
pub fn pack_folder(folder: &Path, out: &Path, preview: Option<&Preview>) -> Result<Deck> {
    let (source, text) = DeckSource::read(folder)?;
    let manifest = source.manifest().with_context(|| format!("parsing {}", folder.join(DECK_SOURCE).display()))?;
    if source.kind == PackageType::Widget {
        check_resources(folder)?;
    }
    let mut writer = PackageWriter::<DeckFormat>::create(out, &text)?;
    if let Some(preview) = preview {
        writer.add_preview(preview)?;
    }
    let needed = format::needed::<DeckFormat>(&manifest.kind)?;
    for (name, path) in package_files(folder)? {
        let part = needed.contains(&name) || format::may_hold::<DeckFormat>(&manifest.kind, &name);
        let blank_script = DeckFormat::SCRIPTS.contains(&name.as_str()) && read_script(folder, &name)?.is_none();
        if part && !blank_script && name != DECK_SOURCE && !PREVIEWS.contains(&name.as_str()) {
            writer.add_file(&name, &path)?;
        }
    }
    writer.finish()
}

/// Every file in the folder, and in the folders inside it that a package can have, by entry name and
/// in order. Links are left out, as they could lead anywhere.
fn package_files(folder: &Path) -> Result<Vec<(String, PathBuf)>> {
    let mut files = Vec::new();
    let mut pending = vec![(String::new(), folder.to_path_buf())];
    while let Some((prefix, dir)) = pending.pop() {
        for entry in fs::read_dir(&dir).with_context(|| format!("reading {}", dir.display()))? {
            let entry = entry?;
            let Some(name) = entry.file_name().to_str().map(|name| format!("{prefix}{name}")) else { continue };
            let file_type = entry.file_type()?;
            if file_type.is_dir() && (!prefix.is_empty() || [ASSETS_FOLDER, WEB_ROOT].contains(&name.as_str())) {
                pending.push((format!("{name}/"), entry.path()));
            } else if file_type.is_file() {
                files.push((name, entry.path()));
            }
        }
    }
    files.sort();
    Ok(files)
}

fn check_resources(folder: &Path) -> Result<()> {
    let resources = resource_files(&folder.join(ASSETS_FOLDER))?;
    for kind in ResourceKind::ALL {
        ResourceTree::of(resources.iter().filter(|(r, _)| r.kind == kind).map(|(r, _)| &r.name))
            .with_context(|| format!("{ASSETS_FOLDER}/{}", kind.folder()))?;
    }
    for script in [KEYBOARD_SCRIPT, OPTIONS_SCRIPT, HOST_SCRIPT, BRIDGE_SCRIPT] {
        if let Some(source) = read_script(folder, script)? {
            check_literal_resources(script, &source, &resources)?;
        }
    }
    Ok(())
}

impl Deck {
    /// Unpacks it into `folder`, which must not exist, as the source folder it was packed from. Its
    /// preview is left out: the app draws its own.
    pub fn unpack(&self, folder: &Path) -> Result<()> {
        let mut names: Vec<&str> = self.entry_names().filter(|name| !PREVIEWS.contains(name)).collect();
        names.sort();
        for name in &names {
            check_file_path(name)?;
        }
        fs::create_dir(folder).with_context(|| format!("creating {}", folder.display()))?;
        for name in names {
            let path = folder.join(name);
            let parent = path.parent().expect("it's in the folder");
            fs::create_dir_all(parent).with_context(|| format!("creating {}", parent.display()))?;
            // Two names can be the same file on Windows, such as a.js and A.js.
            let mut file = fs::File::create_new(&path).with_context(|| format!("creating {}", path.display()))?;
            let entry = self.entry(name).expect("it's listed");
            io::copy(&mut EntryReader::new(self, entry), &mut file).with_context(|| format!("unpacking {name}"))?;
        }
        Ok(())
    }
}

/// Checks that an entry's name is one plain file inside a folder, on Windows too, where `a:b` is part
/// of `a`, `CON` is a device, and a dot or space at the end is dropped.
fn check_file_path(name: &str) -> Result<()> {
    crate::check_name(name)?;
    for part in name.split('/') {
        let stem = part.split('.').next().unwrap_or(part).trim_end().to_ascii_uppercase();
        let numbered = ["COM", "LPT"].iter().any(|port| stem.strip_prefix(port).is_some_and(|n| n.chars().count() == 1 && "0123456789¹²³".contains(n)));
        let device = numbered || ["CON", "PRN", "AUX", "NUL", "CONIN$", "CONOUT$"].contains(&stem.as_str());
        let special = part.chars().any(|c| c.is_control() || r#"<>:"|?*"#.contains(c)) || part.ends_with(['.', ' ']);
        ensure!(!device && !special, "{name:?} isn't a file name Windows can use");
    }
    Ok(())
}

/// A widget folder's resources, without their paths on disk.
pub fn folder_resources(folder: &Path) -> Result<Vec<Resource>> {
    Ok(resource_files(&folder.join(ASSETS_FOLDER))?.into_iter().map(|(resource, _)| resource).collect())
}

/// Every file under `assets/keyboard/` and `assets/host/`, each with a name a script can use.
fn resource_files(assets: &Path) -> Result<Vec<(Resource, PathBuf)>> {
    let mut found = Vec::new();
    if !assets.is_dir() {
        return Ok(found);
    }
    for entry in fs::read_dir(assets).with_context(|| format!("reading {}", assets.display()))? {
        let entry = entry?;
        let name = entry.file_name().to_string_lossy().into_owned();
        let kind = ResourceKind::ALL.into_iter().find(|k| k.folder() == name && entry.path().is_dir());
        let kind = kind.with_context(|| format!("{ASSETS_FOLDER}/{name}: {ASSETS_FOLDER}/ holds only the keyboard/ and host/ folders"))?;
        collect_files(&entry.path(), "", kind, &mut found)?;
    }
    found.sort_by_key(|(resource, _)| resource.entry());
    Ok(found)
}

fn collect_files(folder: &Path, prefix: &str, kind: ResourceKind, found: &mut Vec<(Resource, PathBuf)>) -> Result<()> {
    for entry in fs::read_dir(folder).with_context(|| format!("reading {}", folder.display()))? {
        let entry = entry?;
        let name = format!("{prefix}{}", entry.file_name().to_string_lossy());
        if entry.file_type()?.is_dir() {
            collect_files(&entry.path(), &format!("{name}/"), kind, found)?;
        } else {
            let name = ResourceName::parse(&name).with_context(|| format!("{ASSETS_FOLDER}/{}/{name}", kind.folder()))?;
            found.push((Resource { kind, name }, entry.path()));
        }
    }
    Ok(())
}

fn check_literal_resources(script: &str, source: &str, resources: &[(Resource, PathBuf)]) -> Result<()> {
    for (kind, name) in literal_resources(script, source) {
        let resource = Resource { kind, name: ResourceName::parse(&name).with_context(|| format!("{script} names {name:?}"))? };
        ensure!(resources.iter().any(|(r, _)| *r == resource), "{script} names {name:?}, but {resource} isn't in the folder");
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::fs::File;

    use super::*;
    use crate::tests::Scratch;
    use crate::{Board, BoardFormat, CANVAS_SOURCE, LICENSE};
    use crate::zip;

    const CLOCK: &str = r#"{
        "format": "deck 5",
        "api": 1,
        "id": "local.user.clock",
        "title": "Clock",
        "version": "1.0.0",
        "type": "widget",
        "details": { "size": { "w": 240, "h": 120 }, "min": { "w": 160, "h": 80 }, "max": { "w": 480, "h": 240 } }
    }"#;

    fn resource(kind: ResourceKind, name: &str) -> Resource {
        Resource { kind, name: ResourceName::parse(name).unwrap() }
    }

    /// A clock folder with `keyboard.luau` and the given resource files, as (path under assets/, contents).
    fn clock_folder(scratch: &Scratch, script: &str, files: &[(&str, &str)]) -> PathBuf {
        let folder = scratch.0.join("clock");
        fs::create_dir_all(&folder).unwrap();
        fs::write(folder.join(DECK_SOURCE), CLOCK).unwrap();
        fs::write(folder.join(KEYBOARD_SCRIPT), script).unwrap();
        for (path, contents) in files {
            let path = folder.join(ASSETS_FOLDER).join(path);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, contents).unwrap();
        }
        folder
    }

    #[test]
    fn whitespace_and_comments_are_a_blank_script() {
        for blank in ["", "  \n\t", "-- nothing yet\n", "--[[ a\nblock ]]\n-- and a line", "--[==[ ]] still ]==]"] {
            assert!(is_blank_script(blank), "{blank:?}");
        }
        for code in ["x = 1", "-- note\nsend({})", "--[[ open", "--[==[ ]] ]==] y()"] {
            assert!(!is_blank_script(code), "{code:?}");
        }
    }

    #[test]
    fn packs_and_opens_a_widget_folder() {
        let scratch = Scratch::new("widget-pack");
        let script = r#"local face = script.resource("dial/face.svg") return {}"#;
        let folder = clock_folder(&scratch, script, &[("keyboard/dial/face.svg", "<svg/>"), ("host/zones.json", "{}")]);
        let package = pack_folder(&folder, &scratch.0.join("widget.local.user.clock.deck"), None).unwrap();
        assert_eq!(package.id().as_str(), "widget.local.user.clock");
        assert!(package.manifest().widget().is_some());
        assert_eq!(package.keyboard_script().unwrap().as_deref(), Some(script));
        assert_eq!(package.host_script().unwrap(), None);
        assert!(!package.runs_on_host());
        assert_eq!(package.resource(&resource(ResourceKind::Keyboard, "dial/face.svg")).unwrap(), b"<svg/>");
        assert_eq!(package.resource(&resource(ResourceKind::Host, "zones.json")).unwrap(), b"{}");
        assert!(package.resource(&resource(ResourceKind::Host, "dial/face.svg")).is_err());
    }

    #[test]
    fn packing_refuses_misplaced_or_missing_resources() {
        let refused = |name: &str, script: &str, files: &[(&str, &str)]| {
            let scratch = Scratch::new(name);
            let folder = clock_folder(&scratch, script, files);
            format!("{:#}", pack_folder(&folder, &scratch.0.join("widget.local.user.clock.deck"), None).err().expect("refused"))
        };
        assert!(refused("widget-flat-asset", "return {}", &[("face.svg", "<svg/>")]).contains("holds only the keyboard/ and host/"));
        assert!(refused("widget-bad-name", "return {}", &[("keyboard/Face.svg", "<svg/>")]).contains("isn't a resource name"));
        assert!(refused("widget-missing", r#"script.resource("face.svg")"#, &[]).contains("isn't in the folder"));
        let clash = refused("widget-clash", "return {}", &[("keyboard/rain.svg", "<svg/>"), ("keyboard/rain.png", "png")]);
        assert!(clash.contains("rename one"), "{clash}");
    }

    #[test]
    fn a_widget_needs_its_keyboard_script() {
        let scratch = Scratch::new("widget-no-script");
        let folder = scratch.0.join("cpu");
        fs::create_dir_all(&folder).unwrap();
        fs::write(folder.join(DECK_SOURCE), CLOCK).unwrap();
        assert!(pack_folder(&folder, &scratch.0.join("widget.local.user.clock.deck"), None).is_err());
    }

    #[test]
    fn a_board_leaves_host_files_behind() {
        let scratch = Scratch::new("widget-keyboard-copy");
        let folder = clock_folder(&scratch, "return {}", &[("keyboard/face.svg", "<svg/>"), ("host/zones.json", "{}")]);
        fs::write(folder.join(HOST_SCRIPT), "every(1, function() end)").unwrap();
        fs::write(folder.join(OPTIONS_SCRIPT), r#"option("seconds", toggle(true))"#).unwrap();
        let package = pack_folder(&folder, &scratch.0.join("widget.local.user.clock.deck"), None).unwrap();
        assert!(package.runs_on_host());
        let copy = package.write_board(&scratch.0.join("clock.board"), |_| panic!("it's a widget")).unwrap();

        assert_eq!(copy.keyboard_script().unwrap().as_deref(), Some("return {}"));
        assert_eq!(copy.resource(&resource(ResourceKind::Keyboard, "face.svg")).unwrap(), b"<svg/>");
        let entries = zip::read_directory(&mut File::open(copy.path().unwrap()).unwrap()).unwrap();
        let mut names: Vec<&str> = entries.keys().map(String::as_str).collect();
        names.sort();
        assert_eq!(names, ["assets/keyboard/face.svg", "keyboard.luau", BoardFormat::MANIFEST]);
    }

    /// A folder's files by name, with their contents.
    fn contents(folder: &Path) -> Vec<(String, Vec<u8>)> {
        package_files(folder).unwrap().into_iter().map(|(name, path)| (name, fs::read(path).unwrap())).collect()
    }

    fn write(folder: &Path, files: &[(&str, &str)]) {
        for (name, text) in files {
            let path = folder.join(name);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, text).unwrap();
        }
    }

    const VIDEO: &str = r#"{ "content": "video", "file": "video.mp4", "codec": "hevc", "width": 1920, "height": 1080, "frame_rate": { "numerator": 30, "denominator": 1 } }"#;

    #[test]
    fn every_kind_unpacks_as_the_folder_it_was_packed_from() {
        let widget = r#"{ "size": { "w": 64, "h": 32 } }"#;
        type Files = &'static [(&'static str, &'static str)];
        let kinds: [(&str, &str, Files); 5] = [
            ("widget", widget, &[("keyboard.luau", "return 1"), ("host.luau", "return 2"), ("assets/keyboard/a/b.svg", "<svg/>"), ("assets/host/c.json", "{}")]),
            ("background", r#"{ "content": "canvas" }"#, &[(CANVAS_SOURCE, "slang"), ("options.luau", "return 1"), ("bridge.luau", "type a = 1")]),
            ("background", VIDEO, &[("video.mp4", "video")]),
            ("background", r#"{ "content": "image", "file": "image.jpg" }"#, &[("image.jpg", "jpeg")]),
            ("background", r#"{ "content": "web", "entry": "web/index.html", "properties": {} }"#, &[("web/index.html", "<html>"), ("web/js/app.js", "1")]),
        ];
        for (n, (kind, details, files)) in kinds.into_iter().enumerate() {
            let scratch = Scratch::new(&format!("same-folder-{n}"));
            let folder = scratch.0.join("source");
            // Its own spacing and order, with every field
            let deck = format!(
                "{{\r\n\"preview_at\": 2.5,  \"license\": \"MIT\", \"author\": \"Someone\", \"description\": \"What it does\",\n\"type\": \"{kind}\",
                \"details\": {details}, \"version\": \"1.2.3\", \"title\": \"T\", \"id\": \"local.user.same\", \"api\": 1, \"format\": \"deck 5\", \"$schema\": \"x\"}}"
            );
            write(&folder, files);
            write(&folder, &[(DECK_SOURCE, &deck), (LICENSE, "MIT License")]);
            let kept = contents(&folder);

            // None of these are part of a deck.
            write(&folder, &[("video.json", "me.mp4"), ("image.json", "me.jpg"), ("README.md", "notes"), (".glassdeck/host.d.luau", "types")]);
            write(&folder, &[("preview.jpg", "an old preview"), ("shader.essl", "code"), ("murrine/0.frag.bin", "code"), ("sub/keyboard.luau", "return 3")]);
            let preview = Preview::Png(b"png".to_vec());
            let packed = pack_folder(&folder, &scratch.0.join("a.deck"), Some(&preview)).unwrap();
            assert_eq!(packed.bytes("preview.png").unwrap(), b"png");
            assert_eq!(packed.entry("preview.jpg"), None);
            assert_eq!(packed.about().author.as_deref(), Some("Someone"));
            assert_eq!(packed.bytes(DECK_SOURCE).unwrap(), deck.as_bytes());

            let unpacked = scratch.0.join("unpacked");
            packed.unpack(&unpacked).unwrap();
            assert_eq!(contents(&unpacked), kept);
            assert!(packed.unpack(&unpacked).is_err(), "it never writes over a folder");

            let again = pack_folder(&unpacked, &scratch.0.join("b.deck"), Some(&preview)).unwrap();
            assert_eq!(again.digest().unwrap(), packed.digest().unwrap());
        }
    }

    #[test]
    fn blank_scripts_are_left_out() {
        let scratch = Scratch::new("blank-scripts");
        let folder = clock_folder(&scratch, "return {}", &[]);
        write(&folder, &[("options.luau", ""), ("host.luau", "-- nothing yet\n")]);
        let package = pack_folder(&folder, &scratch.0.join("clock.deck"), None).unwrap();
        assert!(!package.runs_on_host());
        let mut names: Vec<&str> = package.entry_names().collect();
        names.sort();
        assert_eq!(names, [DECK_SOURCE, KEYBOARD_SCRIPT]);
    }

    #[test]
    fn deck_json_says_what_is_wrong_with_it() {
        let error = |from: &str, to: &str| {
            assert!(CLOCK.contains(from), "{from}");
            let source = DeckSource::parse(CLOCK.replace(from, to).as_bytes()).and_then(|source| source.manifest());
            format!("{:#}", source.unwrap_err())
        };
        assert!(error(r#""deck 5""#, r#""deck 99""#).contains(r#"format is "deck 99", not "deck 5""#));
        assert!(error(r#""format": "deck 5","#, "").contains("format is null"));
        assert!(error(r#""api": 1"#, r#""api": 2"#).contains("made for API 2, and this Glassdeck has API 1"));
        assert!(error(r#""api": 1,"#, "").contains("made for API null"));
        assert!(error(r#""title""#, r#""network": [], "title""#).contains("unknown field `network`"));
        assert!(error(r#""details""#, r#""preview_at": 1, "details": null, "x""#).contains("unknown field `x`"));
        assert!(error(r#""size": { "w": 240"#, r#""size": { "w": 1240"#).contains("outside min and max"));
        assert!(error(r#""type": "widget""#, r#""type": "background""#).contains("reading its details"));
    }

    #[test]
    fn a_folder_can_wait_for_its_details_but_a_deck_cant() {
        let scratch = Scratch::new("no-details");
        let id = PackageId::parse("local.user.film").unwrap();
        let deck = new_deck_json(&id, "Film", &Version::parse("1.0.0").unwrap(), PackageType::Background, None);
        fs::write(scratch.0.join(DECK_SOURCE), serde_json::to_vec(&deck).unwrap()).unwrap();
        fs::write(scratch.0.join("video.mp4"), "video").unwrap();
        assert_eq!(DeckSource::read(&scratch.0).unwrap().0.id, id);
        let error = format!("{:#}", pack_folder(&scratch.0, &scratch.0.join("film.deck"), None).err().unwrap());
        assert!(error.contains("no details"), "{error}");
    }

    #[test]
    fn a_folders_details_cant_name_files_outside_it() {
        for (n, file) in ["../secret.mp4", "/secret.mp4", "sub/video.mp4", "deck.json"].into_iter().enumerate() {
            let scratch = Scratch::new(&format!("outside-{n}"));
            let folder = scratch.0.join("source");
            let id = PackageId::parse("local.user.film").unwrap();
            let details = serde_json::from_str(&VIDEO.replace("video.mp4", file)).unwrap();
            let deck = new_deck_json(&id, "Film", &Version::parse("1.0.0").unwrap(), PackageType::Background, Some(details));
            write(&folder, &[(DECK_SOURCE, &serde_json::to_string(&deck).unwrap()), ("sub/video.mp4", "video")]);
            fs::write(scratch.0.join("secret.mp4"), "secret").unwrap();
            assert!(pack_folder(&folder, &scratch.0.join("film.deck"), None).is_err(), "{file}");
        }
    }

    #[test]
    fn it_only_unpacks_plain_files() {
        for name in ["web/js/app.js", "web/console.js", "web/com10", "web/.hidden", "web/a b.js", "LICENSE"] {
            assert!(check_file_path(name).is_ok(), "{name}");
        }
        let bad = ["web/a:b", "web/CON", "web/nul.txt", "web/com1.js", "web/LPT².js", "web/a.", "web/a ", "web/a?.js", "web/con/a.js", "web/NUL .txt", "web/../a", "C:/a", "/a", "web\\a", "web/a\n"];
        for name in bad {
            assert!(check_file_path(name).is_err(), "{name}");
        }

        let scratch = Scratch::new("bad-unpack");
        let folder = scratch.0.join("source");
        write(&folder, &[(DECK_SOURCE, r#"{ "format": "deck 5", "api": 1, "id": "a.b.c", "title": "T", "version": "1.0.0", "type": "background",
            "details": { "content": "web", "entry": "web/index.html", "properties": {} } }"#), ("web/index.html", "<html>")]);
        let text = fs::read(folder.join(DECK_SOURCE)).unwrap();
        for (n, extra) in ["web/a:b", "web/INDEX.html"].into_iter().enumerate() {
            let mut writer = PackageWriter::<DeckFormat>::create(&scratch.0.join("page.deck"), &text).unwrap();
            writer.add_bytes("web/index.html", b"<html>").unwrap();
            writer.add_bytes(extra, b"other").unwrap();
            let unpacked = writer.finish().unwrap().unpack(&scratch.0.join(format!("out-{n}")));
            if extra.contains(':') || cfg!(windows) {
                assert!(unpacked.is_err(), "{extra}");
            }
        }
    }

    #[test]
    fn a_board_knows_the_exact_deck_it_was_made_from() {
        let scratch = Scratch::new("made-from");
        let folder = clock_folder(&scratch, "return {}", &[("keyboard/face.svg", "<svg/>"), ("host/zones.json", "{}")]);
        let pack = |name: &str| pack_folder(&folder, &scratch.0.join(name), None).unwrap();
        let first = pack("first.deck");
        let board: Board = first.write_board(&scratch.0.join("clock.board"), |_| panic!("it's a widget")).unwrap();
        assert!(board.was_made_from(&first).unwrap() && board.was_made_from(&pack("same.deck")).unwrap());
        // The keyboard doesn't get this file, but it's still another deck.
        fs::write(folder.join("assets/host/zones.json"), "[]").unwrap();
        assert!(!board.was_made_from(&pack("changed.deck")).unwrap());
    }
}
