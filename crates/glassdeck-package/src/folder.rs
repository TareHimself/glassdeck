//! A package's source folder, which packs as it is into a `.deck` and unpacks from one. `manifest.json` says
//! what the package is. Files that aren't part of a `.deck`, such as where a video came from, stay out.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use serde_json::{Map, Value, json};

use crate::error::{Doing, Io, Located, PackageProblem, Result};
use crate::entry::{EntryKind, EntryName};
use crate::resource::{Resource, ResourceKind, ResourceName, ResourceProblem, ResourceTree};
use crate::sprite::{SpriteFile, SpriteProblem, SpriteSheet, SpriteSheetName, png_size};
use crate::{
    ASSETS_FOLDER, ApiVersion, Deck, DeckFormat, EntryReader, Format, MANIFEST, Manifest, PackageId, PackageType, PackageWriter, SourceCanvas, Version, format,
};
use crate::manifest::read_details;
use crate::manifest_fields::{ManifestError, ManifestProblem};

/// The `manifest.json` of a source folder and its `.deck`.
#[derive(Clone, Debug)]
pub struct DeckManifest {
    /// The API it's made for, which it needs if it has a script or shader. It's checked when it's
    /// packed or opened, so a folder for another version can still be edited
    pub api: Option<ApiVersion>,
    pub id: PackageId,
    pub title: String,
    pub version: Version,
    pub author: Option<String>,
    pub description: Option<String>,
    /// Its name, such as `MIT`. `LICENSE` can have the full text
    pub license: Option<String>,
    pub kind: PackageType,
    /// A folder doesn't need these until it's packed, as they aren't known while a video converts
    pub details: Option<Value>,
    /// Seconds into a canvas or video at which the app draws its still; 0 when left out
    pub preview_at: Option<f32>,
    /// The line `details` is on, for what is wrong in it
    details_line: Option<u32>,
}

impl DeckManifest {
    pub fn parse(text: &[u8]) -> Result<Self> {
        let fields = format::parse_manifest::<DeckFormat>(text)?;
        Ok(Self {
            api: fields.api()?,
            id: fields.id()?,
            title: fields.required("title")?,
            version: fields.version()?,
            author: fields.optional("author")?,
            description: fields.optional("description")?,
            license: fields.optional("license")?,
            kind: fields.package_type()?,
            details: fields.optional("details")?,
            preview_at: fields.optional("preview_at")?,
            details_line: fields.line("details"),
        })
    }

    /// The folder's `manifest.json`, and its text.
    pub fn read(folder: &Path) -> Result<(Self, Vec<u8>)> {
        let path = folder.join(MANIFEST);
        let text = fs::read(&path).doing(Doing::Read).at(&path)?;
        let source = Self::parse(&text).at(&path)?;
        Ok((source, text))
    }

    /// What it says with its details checked, as a `.deck` needs.
    pub fn manifest(&self) -> Result<Manifest<SourceCanvas>> {
        let details = self.details.as_ref().ok_or_else(|| ManifestError::in_field("details", ManifestProblem::Missing))?;
        let kind = read_details::<DeckFormat>(self.kind, details, self.details_line)?;
        Ok(Manifest { id: self.id.clone(), title: self.title.clone(), version: self.version.clone(), kind })
    }
}

/// A new package's `manifest.json`. `api` is for one with a script or shader, and `details`, as
/// `write_details` gives them, can wait until it's packed.
pub fn new_manifest(id: &PackageId, title: &str, version: &Version, api: Option<ApiVersion>, kind: PackageType, details: Option<Value>) -> Map<String, Value> {
    let mut manifest = Map::new();
    manifest.insert("format".into(), json!(DeckFormat::FORMAT));
    if let Some(api) = api {
        manifest.insert("api".into(), json!(api));
    }
    manifest.insert("id".into(), json!(id));
    manifest.insert("title".into(), json!(title));
    manifest.insert("version".into(), json!(version));
    manifest.insert("type".into(), json!(kind));
    if let Some(details) = details {
        manifest.insert("details".into(), details);
    }
    manifest
}

/// A script in a source folder; one that is missing or blank (only whitespace and comments) is `None`,
/// so an empty `config.luau` or `host.luau` means the same as none.
pub fn read_script(folder: &Path, name: &str) -> Result<Option<String>> {
    let path = folder.join(name);
    if !path.is_file() {
        return Ok(None);
    }
    let source = fs::read_to_string(&path).doing(Doing::Read).at(&path)?;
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

/// Packs a source folder: its `manifest.json` and the files its kind can have, as they are. Blank scripts
/// and anything else in the folder are left out. A widget's resources are
/// checked, and every one a script names as a literal must be there, on a side that script can use.
/// Canvases need `glassdeck_slang::pack` instead, which checks their shader and scripts first.
pub fn pack_folder(folder: &Path, out: &Path) -> Result<Deck> {
    let (source, text) = DeckManifest::read(folder)?;
    let manifest = source.manifest().at(&folder.join(MANIFEST))?;
    if matches!(source.kind, PackageType::Widget | PackageType::Effect | PackageType::Layer) {
        check_resources(folder)?;
    }
    let mut writer = PackageWriter::<DeckFormat>::create(out, &text)?;
    for (name, path) in deck_files(folder, &manifest)? {
        writer.add_file(&name, &path)?;
    }
    writer.finish()
}

/// The files that go in a folder's `.deck`, besides its manifest, by entry name and in order.
pub(crate) fn deck_files(folder: &Path, manifest: &Manifest<SourceCanvas>) -> Result<Vec<(String, PathBuf)>> {
    let needed = format::needed::<DeckFormat>(&manifest.kind)?;
    let mut files = Vec::new();
    for (name, path) in package_files(folder)? {
        let name = EntryName::new(name);
        let part = needed.iter().any(|n| n == name.as_str()) || format::may_hold::<DeckFormat>(&manifest.kind, &name);
        let blank_script = matches!(name.kind(), EntryKind::Script(_)) && read_script(folder, name.as_str())?.is_none();
        if part && !blank_script && *name.kind() != EntryKind::Manifest {
            files.push((name.as_str().to_owned(), path));
        }
    }
    Ok(files)
}

/// Every file in the folder, and in the folders inside it that a package can have, by entry name and
/// in order. Links are left out, as they could lead anywhere.
fn package_files(folder: &Path) -> Result<Vec<(String, PathBuf)>> {
    let mut files = Vec::new();
    let mut pending = vec![(String::new(), folder.to_path_buf())];
    while let Some((prefix, dir)) = pending.pop() {
        for entry in fs::read_dir(&dir).doing(Doing::Read).at(&dir)? {
            let entry = entry.doing(Doing::Read).at(&dir)?;
            let Some(name) = entry.file_name().to_str().map(|name| format!("{prefix}{name}")) else { continue };
            let file_type = entry.file_type().doing(Doing::Read).at(&entry.path())?;
            if file_type.is_dir() && (!prefix.is_empty() || name == ASSETS_FOLDER) {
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
            .in_entry(format_args!("{ASSETS_FOLDER}/{}", kind.folder()))?;
    }
    check_sprites(&resources)
}

fn part_size(part: &Resource, bytes: &[u8]) -> Result<(u32, u32), SpriteProblem> {
    png_size(bytes).ok_or_else(|| SpriteProblem::PartIsNoPng { part: part.to_string() })
}

/// A sprite's frames, size and length, as its type's comment shows them: "18 frames of 64 x 64, 0.72 s".
pub fn sprite_note(folder: &Path, sprite: &Resource) -> Result<String> {
    let read = |resource: &Resource| fs::read(folder.join(resource.entry())).doing(Doing::Read).at(&folder.join(resource.entry()));
    let sheet = SpriteSheet::parse(&read(sprite)?).in_entry(sprite)?;
    let sizes = SpriteSheetName::of(sprite.name.clone())?
        .parts(|part| {
            let part = Resource { kind: sprite.kind, name: part };
            if !folder.join(part.entry()).is_file() {
                return Ok(None);
            }
            part_size(&part, &read(&part)?).in_entry(sprite).map(Some)
        })
        .collect::<Result<Vec<_>>>()?;
    let layout = sheet.layout(&sizes).in_entry(sprite)?;
    let (w, h) = layout.cell;
    let seconds = format!("{:.3}", layout.duration_ms() as f64 / 1000.0);
    let seconds = seconds.trim_end_matches('0').trim_end_matches('.');
    Ok(format!("{} frames of {w} x {h}, {seconds} s", layout.frames()))
}

/// Each sprite's parts are numbered from 1 with no gaps and hold its frames, and every part has its sheet.
fn check_sprites(resources: &[(Resource, PathBuf)]) -> Result<()> {
    let has = |resource: &Resource| resources.iter().any(|(r, _)| r == resource);
    for (resource, path) in resources {
        match SpriteFile::of(resource.name.as_str()) {
            Some(SpriteFile::Sheet { .. }) => {
                let sheet = SpriteSheet::parse(&fs::read(path).doing(Doing::Read).at(path)?).in_entry(resource)?;
                if sheet.slot.is_some() {
                    return Err(SpriteProblem::HasSlots).in_entry(resource);
                }
                let sheet_name = SpriteSheetName::of(resource.name.clone())?;
                let sizes = sheet_name
                    .parts(|part| {
                        let part = Resource { kind: resource.kind, name: part };
                        let Some((_, part_path)) = resources.iter().find(|(r, _)| *r == part) else { return Ok(None) };
                        let bytes = fs::read(part_path).doing(Doing::Read).at(part_path)?;
                        part_size(&part, &bytes).in_entry(resource).map(Some)
                    })
                    .collect::<Result<Vec<_>>>()?;
                if sizes.is_empty() {
                    let first = Resource { kind: resource.kind, name: sheet_name.part(1) };
                    return Err(SpriteProblem::NoParts { first: first.to_string() }).in_entry(resource);
                }
                sheet.layout(&sizes).in_entry(resource)?;
            }
            Some(SpriteFile::Part { stem, number }) => {
                let sheet_name = SpriteSheetName::of(ResourceName::parse(&format!("{stem}.sprite.json"))?)?;
                let sheet = Resource { kind: resource.kind, name: sheet_name.name().clone() };
                if !has(&sheet) {
                    return Err(SpriteProblem::PartWithoutSheet { sheet: sheet.to_string() }).in_entry(resource);
                }
                let before = Resource { kind: resource.kind, name: sheet_name.part(number.max(2) - 1) };
                if number != 1 && !has(&before) {
                    return Err(SpriteProblem::PartMissing { missing: before.to_string() }).in_entry(sheet);
                }
            }
            None => {}
        }
    }
    Ok(())
}

impl Deck {
    /// Unpacks it into `folder`, which must not exist, as the source folder it was packed from.
    pub fn unpack(&self, folder: &Path) -> Result<()> {
        let mut names: Vec<&str> = self.entry_names().collect();
        names.sort();
        for name in &names {
            check_file_path(name)?;
        }
        fs::create_dir(folder).doing(Doing::Create).at(folder)?;
        for name in names {
            let path = folder.join(name);
            let parent = path.parent().expect("it's in the folder");
            fs::create_dir_all(parent).doing(Doing::Create).at(parent)?;
            // Two names can be the same file on Windows, such as a.js and A.js.
            let mut file = fs::File::create_new(&path).doing(Doing::Create).at(&path)?;
            let entry = self.entry(name).expect("it's listed");
            io::copy(&mut EntryReader::new(self, entry), &mut file).doing(Doing::Write).at(&path)?;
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
        if device || special {
            return Err(PackageProblem::WindowsName).in_entry(name);
        }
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
    for entry in fs::read_dir(assets).doing(Doing::Read).at(assets)? {
        let entry = entry.doing(Doing::Read).at(assets)?;
        let name = entry.file_name().to_string_lossy().into_owned();
        let kind = ResourceKind::ALL.into_iter().find(|k| k.folder() == name && entry.path().is_dir());
        let kind = kind.ok_or(ResourceProblem::NotInAHalf { name })?;
        collect_files(&entry.path(), "", kind, &mut found)?;
    }
    found.sort_by_key(|(resource, _)| resource.entry());
    Ok(found)
}

fn collect_files(folder: &Path, prefix: &str, kind: ResourceKind, found: &mut Vec<(Resource, PathBuf)>) -> Result<()> {
    for entry in fs::read_dir(folder).doing(Doing::Read).at(folder)? {
        let entry = entry.doing(Doing::Read).at(folder)?;
        let name = format!("{prefix}{}", entry.file_name().to_string_lossy());
        if entry.file_type().doing(Doing::Read).at(&entry.path())?.is_dir() {
            collect_files(&entry.path(), &format!("{name}/"), kind, found)?;
        } else {
            let name = ResourceName::parse(&name).in_entry(format_args!("{}{name}", kind.entry_prefix()))?;
            found.push((Resource { kind, name }, entry.path()));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::fs::File;

    use super::*;
    use crate::tests::Scratch;
    use crate::{HOST_SCRIPT, KEYBOARD_SCRIPT, CONFIG_SCRIPT};
    use crate::{Board, CANVAS_SOURCE, LICENSE};
    use crate::zip;

    const CLOCK: &str = r#"{
        "format": 1,
        "api": "0.3.0",
        "id": "local.user.clock",
        "title": "Clock",
        "version": "1.0.0",
        "type": "widget",
        "details": { "format": 1, "size": { "w": 240, "h": 120 }, "min": { "w": 160, "h": 80 }, "max": { "w": 480, "h": 240 } }
    }"#;

    fn resource(kind: ResourceKind, name: &str) -> Resource {
        Resource { kind, name: ResourceName::parse(name).unwrap() }
    }

    /// A clock folder with `keyboard.luau` and the given resource files, as (path under assets/, contents).
    fn clock_folder(scratch: &Scratch, script: &str, files: &[(&str, &str)]) -> PathBuf {
        let folder = scratch.0.join("clock");
        fs::create_dir_all(&folder).unwrap();
        fs::write(folder.join(MANIFEST), CLOCK).unwrap();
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
        let script = r#"local face = script.resources.dial.face return {}"#;
        let folder = clock_folder(&scratch, script, &[("keyboard/dial/face.svg", "<svg/>"), ("host/zones.json", "{}")]);
        let package = pack_folder(&folder, &scratch.0.join("widget.local.user.clock.deck")).unwrap();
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
    fn packing_refuses_misplaced_or_clashing_resources() {
        let refused = |name: &str, script: &str, files: &[(&str, &str)]| {
            let scratch = Scratch::new(name);
            let folder = clock_folder(&scratch, script, files);
            format!("{:#}", pack_folder(&folder, &scratch.0.join("widget.local.user.clock.deck")).err().expect("refused"))
        };
        assert!(refused("widget-flat-asset", "return {}", &[("face.svg", "<svg/>")]).contains("is in the wrong folder"));
        assert!(refused("widget-bad-name", "return {}", &[("keyboard/Face.svg", "<svg/>")]).contains("isn't a valid resource name"));
        let clash = refused("widget-clash", "return {}", &[("keyboard/rain.svg", "<svg/>"), ("keyboard/rain.png", "png")]);
        assert!(clash.contains("Rename one"), "{clash}");
    }

    fn png(width: u32, height: u32) -> Vec<u8> {
        let mut bytes = b"\x89PNG\r\n\x1a\n\0\0\0\x0dIHDR".to_vec();
        bytes.extend(width.to_be_bytes());
        bytes.extend(height.to_be_bytes());
        bytes
    }

    #[test]
    fn packing_checks_each_sprite_and_its_parts() {
        let packed = |name: &str, json: Option<&str>, parts: &[(&str, (u32, u32))]| {
            let scratch = Scratch::new(name);
            let files: Vec<(&str, &str)> = json.map(|json| ("keyboard/run.sprite.json", json)).into_iter().collect();
            let folder = clock_folder(&scratch, "return {}", &files);
            fs::create_dir_all(folder.join("assets/keyboard")).unwrap();
            for (part, (w, h)) in parts {
                fs::write(folder.join("assets/keyboard").join(part), png(*w, *h)).unwrap();
            }
            pack_folder(&folder, &scratch.0.join("widget.local.user.clock.deck")).map(drop).map_err(|e| format!("{e:#}"))
        };
        let cells = r#"{ "cell": { "w": 8, "h": 8 }, "cells": 3 }"#;
        assert_eq!(packed("sprite-ok", Some(cells), &[("run.sprite.1.png", (16, 8)), ("run.sprite.2.png", (8, 8))]), Ok(()));
        for (name, json, parts, says) in [
            ("sprite-no-parts", Some(cells), &[][..], "the sprite has no pictures"),
            ("sprite-gap", Some(cells), &[("run.sprite.1.png", (16, 8)), ("run.sprite.3.png", (8, 8))], "is missing assets/keyboard/run.sprite.2.png"),
            ("sprite-uneven", Some(cells), &[("run.sprite.1.png", (12, 8))], "whole number"),
            ("sprite-orphan", None, &[("run.sprite.1.png", (8, 8))], "but assets/keyboard/run.sprite.json is missing"),
        ] {
            let error = packed(name, json, parts).unwrap_err();
            assert!(error.contains(says), "{name}: {error}");
        }
    }

    #[test]
    fn a_widget_needs_its_keyboard_script() {
        let scratch = Scratch::new("widget-no-script");
        let folder = scratch.0.join("cpu");
        fs::create_dir_all(&folder).unwrap();
        fs::write(folder.join(MANIFEST), CLOCK).unwrap();
        assert!(pack_folder(&folder, &scratch.0.join("widget.local.user.clock.deck")).is_err());
    }

    #[test]
    fn a_board_leaves_host_files_behind() {
        let scratch = Scratch::new("widget-keyboard-copy");
        let folder = clock_folder(&scratch, "return {}", &[("keyboard/face.svg", "<svg/>"), ("host/zones.json", "{}")]);
        fs::write(folder.join(HOST_SCRIPT), "script.every(1, function() end)").unwrap();
        fs::write(folder.join(CONFIG_SCRIPT), r#"option("seconds", field.toggle(true))"#).unwrap();
        let package = pack_folder(&folder, &scratch.0.join("widget.local.user.clock.deck")).unwrap();
        assert!(package.runs_on_host());
        let copy = package.write_board(&scratch.0.join("clock.board"), crate::NothingToCompile, crate::BoardPictures::AsTheyAre).unwrap();

        assert_eq!(copy.keyboard_script().unwrap().as_deref(), Some("return {}"));
        assert_eq!(copy.resource(&resource(ResourceKind::Keyboard, "face.svg")).unwrap(), b"<svg/>");
        let entries = zip::read_directory(&mut File::open(copy.path().unwrap()).unwrap()).unwrap();
        let mut names: Vec<&str> = entries.keys().map(String::as_str).collect();
        names.sort();
        assert_eq!(names, ["assets/keyboard/face.svg", "keyboard.luau", MANIFEST]);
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

    const VIDEO: &str = r#"{ "format": 1, "content": "video", "file": "video.mp4", "codec": "hevc", "width": 1920, "height": 1080, "frame_rate": { "numerator": 30, "denominator": 1 } }"#;

    #[test]
    fn every_kind_unpacks_as_the_folder_it_was_packed_from() {
        let widget = r#"{ "format": 1, "size": { "w": 64, "h": 32 } }"#;
        type Files = &'static [(&'static str, &'static str)];
        let kinds: [(&str, &str, Files); 4] = [
            ("widget", widget, &[("keyboard.luau", "return 1"), ("host.luau", "return 2"), ("assets/keyboard/a/b.svg", "<svg/>"), ("assets/host/c.json", "{}")]),
            ("background", r#"{ "format": 1, "content": "canvas" }"#, &[(CANVAS_SOURCE, "slang"), ("config.luau", "return 1"), ("bridge.luau", "type a = 1")]),
            ("background", VIDEO, &[("video.mp4", "video")]),
            ("background", r#"{ "format": 2, "content": "image", "file": "image.png" }"#, &[("image.png", "png")]),
        ];
        for (n, (kind, details, files)) in kinds.into_iter().enumerate() {
            let scratch = Scratch::new(&format!("same-folder-{n}"));
            let folder = scratch.0.join("source");
            // Its own spacing and order, with every field
            let deck = format!(
                "{{\r\n\"preview_at\": 2.5,  \"license\": \"MIT\", \"author\": \"Someone\", \"description\": \"What it does\",\n\"type\": \"{kind}\",
                \"details\": {details}, \"version\": \"1.2.3\", \"title\": \"T\", \"id\": \"local.user.same\", \"api\": \"0.3.0\", \"new field\": [1], \"format\": 1, \"$schema\": \"x\"}}"
            );
            write(&folder, files);
            write(&folder, &[(MANIFEST, &deck), (LICENSE, "MIT License")]);
            let kept = contents(&folder);

            // None of these are part of a deck.
            write(&folder, &[("video.json", "me.mp4"), ("image.json", "me.jpg"), ("README.md", "notes"), (".glassdeck/host.d.luau", "types")]);
            write(&folder, &[("preview.jpg", "an old preview"), ("shader.essl", "code"), ("murrine/0.frag.bin", "code"), ("sub/keyboard.luau", "return 3")]);
            let packed = pack_folder(&folder, &scratch.0.join("a.deck")).unwrap();
            assert_eq!(packed.entry("preview.jpg"), None);
            assert_eq!(packed.about().author.as_deref(), Some("Someone"));
            assert_eq!(packed.bytes(MANIFEST).unwrap(), deck.as_bytes());

            let unpacked = scratch.0.join("unpacked");
            packed.unpack(&unpacked).unwrap();
            assert_eq!(contents(&unpacked), kept);
            assert!(packed.unpack(&unpacked).is_err(), "it never writes over a folder");

            let again = pack_folder(&unpacked, &scratch.0.join("b.deck")).unwrap();
            assert_eq!(again.digest().unwrap(), packed.digest().unwrap());
            assert_eq!(crate::content_hash(&unpacked).unwrap(), packed.content_hash().unwrap());
        }
    }

    #[test]
    fn blank_scripts_are_left_out() {
        let scratch = Scratch::new("blank-scripts");
        let folder = clock_folder(&scratch, "return {}", &[]);
        write(&folder, &[("config.luau", ""), ("host.luau", "-- nothing yet\n")]);
        let package = pack_folder(&folder, &scratch.0.join("clock.deck")).unwrap();
        assert!(!package.runs_on_host());
        let mut names: Vec<&str> = package.entry_names().collect();
        names.sort();
        assert_eq!(names, [KEYBOARD_SCRIPT, MANIFEST]);
    }

    #[test]
    fn a_manifest_says_what_is_wrong_with_it() {
        let error = |from: &str, to: &str| {
            assert!(CLOCK.contains(from), "{from}");
            let source = DeckManifest::parse(CLOCK.replacen(from, to, 1).as_bytes()).and_then(|source| source.manifest());
            format!("{:#}", source.unwrap_err())
        };
        assert!(error(r#""format": 1"#, r#""format": 4"#).contains("\"format\" is 4, and this Glassdeck reads 1"));
        assert!(error(r#""format": 1"#, r#""format": 0"#).contains("\"format\" is 0, which is too old"));
        assert!(error(r#""format": 1"#, r#""format": "deck 5""#).contains("\"format\" must be a number"));
        assert!(error(r#""format": 1"#, r#""deck": "a44f8ba5ba5d7a5d", "format": 1"#).contains("this is a .board, not a .deck"));
        assert!(error(r#""api": "0.3.0""#, r#""api": 1"#).contains("invalid type"));
        assert!(error(r#""api": "0.3.0""#, r#""api": "1.0""#).contains("\"api\" is wrong: \"1.0\" isn't a valid version"));
        assert!(error(r#""details": { "format": 1,"#, r#""details": {"#).contains("\"details.format\" must be a number"));
        assert!(error(r#""size": { "w": 240"#, r#""size": { "w": 1240"#).contains("must be between min and max"));
        assert!(error(r#""type": "widget""#, r#""type": "background""#).contains("must be canvas, video or image"));
    }

    #[test]
    fn an_effect_packs_its_script_and_sprite_sheets() {
        let scratch = Scratch::new("effect");
        let api = crate::API;
        let folder = scratch.0.join("sparkle");
        let manifest = |linger: &str| {
            format!(r#"{{ "format": 1, "api": "{api}", "id": "local.user.sparkle", "title": "Sparkle", "version": "1.0.0", "type": "effect", "details": {{ "format": 1, "area": "board", "linger": {linger} }} }}"#)
        };
        let script = r#"local burst = sprite.auto(script.resources.sparkle)"#;
        let sheet = r#"{ "cell": { "w": 96, "h": 96 } }"#;
        write(&folder, &[(MANIFEST, &manifest("0.6")), ("keyboard.luau", script), ("assets/keyboard/sparkle.sprite.json", sheet)]);
        fs::write(folder.join("assets/keyboard/sparkle.sprite.1.png"), png(96, 96)).unwrap();
        let deck = pack_folder(&folder, &scratch.0.join("sparkle.deck")).unwrap();
        assert_eq!(deck.manifest().effect(), Some(&crate::EffectDetails { program: crate::EffectProgram::Script, area: crate::EffectArea::Board, linger: 0.6 }));
        assert!(deck.entry("assets/keyboard/sparkle.sprite.1.png").is_some() && deck.entry(KEYBOARD_SCRIPT).is_some());

        write(&folder, &[(MANIFEST, &manifest("11"))]);
        let error = format!("{:#}", pack_folder(&folder, &scratch.0.join("long.deck")).err().expect("refused"));
        assert!(error.contains("\"details.linger\" is 11 seconds, but it must be 0 to 10"), "{error}");

        let plain = format!(r#"{{ "format": 1, "api": "{api}", "id": "local.user.plain", "title": "Plain", "version": "1.0.0", "type": "effect", "details": {{ "format": 1 }} }}"#);
        let details = *DeckManifest::parse(plain.as_bytes()).unwrap().manifest().unwrap().effect().unwrap();
        assert_eq!(details, crate::EffectDetails::starting(crate::EffectProgram::Script), "a script, around the key, lingering 0.3 s, when left out");
    }

    #[test]
    fn new_optional_fields_are_ignored() {
        let newer = CLOCK.replacen(r#""id""#, r#""new field": { "a": 1 }, "id""#, 1);
        assert_eq!(DeckManifest::parse(newer.as_bytes()).unwrap().title, "Clock");
    }

    #[test]
    fn only_scripts_and_shaders_need_an_api() {
        let scratch = Scratch::new("needs-api");
        let pack = |name: &str, manifest: &str, files: &[(&str, &str)]| {
            let folder = scratch.0.join(name);
            write(&folder, files);
            write(&folder, &[(MANIFEST, manifest)]);
            pack_folder(&folder, &scratch.0.join(format!("{name}.deck"))).map_err(|e| format!("{e:#}"))
        };
        let of = |api: &str, details: &str| format!(r#"{{ "format": 1, {api} "id": "a.b.c", "title": "T", "version": "1.0.0", "type": "background", "details": {details} }}"#);
        let canvas = r#"{ "format": 1, "content": "canvas" }"#;

        let future = r#""api": "99.0.0","#;
        for (n, api) in ["", future].into_iter().enumerate() {
            let film = pack(&format!("film-{n}"), &of(api, VIDEO), &[("video.mp4", "video")]).expect("a video doesn't use the API");
            film.write_board(&scratch.0.join("film.board"), crate::NothingToCompile, crate::BoardPictures::AsTheyAre).expect("nor does its board");
        }
        let error = pack("film-host", &of("", VIDEO), &[("video.mp4", "video"), ("host.luau", "return 1")]).err().unwrap();
        assert!(error.contains("\"api\" is missing") && error.contains(&format!(r#""api": "{}""#, crate::API)), "{error}");
        for (name, files) in [("shader", &[(CANVAS_SOURCE, "slang")][..]), ("scripted", &[(CANVAS_SOURCE, "slang"), ("keyboard.luau", "return 1")])] {
            assert!(pack(name, &of("", canvas), files).err().unwrap().contains("needs the API version it was written for"));
            let error = pack(name, &of(future, canvas), files).err().unwrap();
            assert!(error.contains(&format!("the package needs API 99.0.0, and this Glassdeck has {}", crate::API)), "{error}");
        }

        // A folder for a newer version can still be read, so it can be fixed.
        let newer = DeckManifest::read(&scratch.0.join("scripted")).unwrap().0;
        assert_eq!(newer.api, Some(ApiVersion::parse("99.0.0").unwrap()));

        // An older one is tried, and it's known by its deck, on the keyboard too.
        let widget = r#"{ "format": 1, "api": "0.1.0", "id": "a.b.c", "title": "T", "version": "1.0.0", "type": "widget", "details": { "format": 1, "size": { "w": 64, "h": 32 } } }"#;
        let older = pack("older", widget, &[("keyboard.luau", "return 1")]).unwrap();
        let unpromised = older.unpromised().unwrap().unwrap();
        assert_eq!((unpromised.deck.clone(), unpromised.made_for.to_string()), (older.digest().unwrap(), "0.1.0".to_owned()));
        let board = older.write_board(&scratch.0.join("older.board"), crate::NothingToCompile, crate::BoardPictures::AsTheyAre).unwrap();
        assert_eq!((board.deck_digest(), board.unpromised()), (unpromised.deck.as_str(), Some(unpromised.clone())));
        let current = pack("current", &widget.replace("0.1.0", "0.3.0"), &[("keyboard.luau", "return 1")]).unwrap();
        assert_eq!(current.unpromised().unwrap(), None);
        let film = pack("older-film", &of(r#""api": "0.1.0","#, VIDEO), &[("video.mp4", "video")]).unwrap();
        assert_eq!(film.unpromised().unwrap(), None, "a video doesn't use the API");
    }

    #[test]
    fn a_folder_can_wait_for_its_details_but_a_deck_cant() {
        let scratch = Scratch::new("no-details");
        let id = PackageId::parse("local.user.film").unwrap();
        let deck = new_manifest(&id, "Film", &Version::parse("1.0.0").unwrap(), None, PackageType::Background, None);
        fs::write(scratch.0.join(MANIFEST), serde_json::to_vec(&deck).unwrap()).unwrap();
        fs::write(scratch.0.join("video.mp4"), "video").unwrap();
        assert_eq!(DeckManifest::read(&scratch.0).unwrap().0.id, id);
        let error = format!("{:#}", pack_folder(&scratch.0, &scratch.0.join("film.deck")).err().unwrap());
        assert!(error.contains("\"details\" is missing"), "{error}");
    }

    #[test]
    fn a_folders_details_cant_name_files_outside_it() {
        for (n, file) in ["../secret.mp4", "/secret.mp4", "sub/video.mp4", "manifest.json"].into_iter().enumerate() {
            let scratch = Scratch::new(&format!("outside-{n}"));
            let folder = scratch.0.join("source");
            let id = PackageId::parse("local.user.film").unwrap();
            let details = serde_json::from_str(&VIDEO.replace("video.mp4", file)).unwrap();
            let deck = new_manifest(&id, "Film", &Version::parse("1.0.0").unwrap(), None, PackageType::Background, Some(details));
            write(&folder, &[(MANIFEST, &serde_json::to_string(&deck).unwrap()), ("sub/video.mp4", "video")]);
            fs::write(scratch.0.join("secret.mp4"), "secret").unwrap();
            assert!(pack_folder(&folder, &scratch.0.join("film.deck")).is_err(), "{file}");
        }
    }

    #[test]
    fn it_only_unpacks_plain_files() {
        for name in ["assets/js/app.js", "assets/console.js", "assets/com10", "assets/.hidden", "assets/a b.js", "LICENSE"] {
            assert!(check_file_path(name).is_ok(), "{name}");
        }
        let bad = ["assets/a:b", "assets/CON", "assets/nul.txt", "assets/com1.js", "assets/LPT².js", "assets/a.", "assets/a ", "assets/a?.js", "assets/con/a.js", "assets/NUL .txt", "assets/../a", "C:/a", "/a", "assets\\a", "assets/a\n"];
        for name in bad {
            assert!(check_file_path(name).is_err(), "{name}");
        }

        let scratch = Scratch::new("bad-unpack");
        for (n, extra) in ["assets/keyboard/con.svg", "assets/keyboard/a."].into_iter().enumerate() {
            let mut writer = PackageWriter::<DeckFormat>::create(&scratch.0.join("clock.deck"), CLOCK.as_bytes()).unwrap();
            writer.add_bytes(KEYBOARD_SCRIPT, b"return 1").unwrap();
            writer.add_bytes(extra, b"other").unwrap();
            assert!(writer.finish().unwrap().unpack(&scratch.0.join(format!("out-{n}"))).is_err(), "{extra}");
        }
    }

    #[test]
    fn a_board_knows_the_exact_deck_it_was_made_from() {
        let scratch = Scratch::new("made-from");
        let folder = clock_folder(&scratch, "return {}", &[("keyboard/face.svg", "<svg/>"), ("host/zones.json", "{}")]);
        let pack = |name: &str| pack_folder(&folder, &scratch.0.join(name)).unwrap();
        let first = pack("first.deck");
        let board: Board = first.write_board(&scratch.0.join("clock.board"), crate::NothingToCompile, crate::BoardPictures::AsTheyAre).unwrap();
        assert!(board.was_made_from(&first).unwrap() && board.was_made_from(&pack("same.deck")).unwrap());
        // The keyboard doesn't get this file, but it's still another deck.
        fs::write(folder.join("assets/host/zones.json"), "[]").unwrap();
        assert!(!board.was_made_from(&pack("changed.deck")).unwrap());
    }
}
