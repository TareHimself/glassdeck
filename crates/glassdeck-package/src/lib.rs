//! A package is a `.deck` to share or a `.board` for the keyboard (see `format`). Both are one ZIP
//! file of stored entries, each aligned to 4 KB and read in place. Its first is the manifest, which says
//! what the package is. Scripts and resources are found by name. Packages are replaced whole.

mod blocked;
mod api;
mod canvas;
mod content;
mod effect;
mod entry;
mod folder;
mod format;
mod murrine;
pub mod keyboard_build;
mod manifest;
mod resource;
mod sprite;
mod pictures;
mod zip;

use std::collections::HashMap;
use std::fs::{self, File};
use std::io::{Cursor, Read};
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail, ensure};

pub use api::{API, API_FINGERPRINT, ApiVersion, NeedsNewer, check_api, unpromised};
pub use blocked::{BlockList, Blocked, Unpromised};
pub use canvas::{
    ArmCode, Canvas, CanvasCode, CanvasFiles, CanvasSource, InputField, InputKind, MAX_PASSES, MAX_TARGETS, Pass, RenderTarget, TargetFormat,
};
pub use content::{content_hash, data_hash, json_hash};
pub use entry::ScriptFile;
pub use effect::{CANVAS_ROOT_WORDS, EFFECT_ROOT_WORDS, EFFECT_SOURCE, EffectArmCode, EffectCode, EffectShaderFiles, EffectSource};
pub use format::{BoardFormat, CANVAS_SOURCE, DeckFormat, Format, LICENSE, MadeFrom, SourceCanvas};
pub use folder::{DeckManifest, folder_resources, sprite_note, is_blank_script, new_manifest, pack_folder, read_script};
pub use murrine::{MURRINE_CANVAS_CODE, MURRINE_CODE, MURRINE_EFFECT_CODE, MurrineCode, MurrineFunction};
pub use manifest::{
    Content, ControllerDetails, DesignedKey, EffectArea, EffectDetails, EffectProgram, FrameRate, KeySetDetails, Kind, Manifest, NewerFormat, PackageId, PackageType, ProbedCodec, QualifiedId, ProbedVideo, Resize, Size, SpecMismatch, Version, VideoFormat,
    WidgetSize, check, write_details,
};
pub use resource::{Resource, ResourceKind, ResourceName, ResourceTree, TreeEntry, path_key, resource_definitions, resource_key};
pub use pictures::{BoardPictures, PART_SIDE, Picture, PictureEncoder, recut_sprite, slot_of};
pub use sprite::{DEFAULT_DELAY_MS, MAX_CELL_SIDE, SpriteFile, SpriteLayout, SpriteSheet, SpriteSheetName, png_size};
pub use zip::{ALIGNMENT, Entry, check_name};

use entry::{EntryKind, EntryName};
use format::BoardManifest;

/// What every package, and its source folder, says about itself
pub const MANIFEST: &str = "manifest.json";
pub const KEYBOARD_SCRIPT: &str = "keyboard.luau";
pub const HOST_SCRIPT: &str = "host.luau";
/// What the user can set, declared in Luau. Only the host runs it, so it never reaches the keyboard,
/// except a key set's, which also declares its keys.
pub const CONFIG_SCRIPT: &str = "config.luau";
/// The messages between the package's two halves, as Luau types; read by both, so on both sides
pub const BRIDGE_SCRIPT: &str = "bridge.luau";
/// A canvas's compiled GLSL ES 3.00 fragment shader
pub const SHADER: &str = "shader.essl";

/// Pass `n`'s fragment shader in a canvas package.
pub fn pass_shader(n: usize) -> String {
    format!("pass{n}.essl")
}
pub const ASSETS_FOLDER: &str = "assets";
/// The Flux panel; every background video is exactly this size, so nothing scales on the keyboard.
pub const PANEL: (u16, u16) = (1920, 1080);
const MAX_MANIFEST_LEN: u64 = 16 << 20;
const MAX_TEXT_LEN: u64 = 16 << 20;

/// Where a package's bytes are.
enum Source {
    File { path: PathBuf, file: File },
    /// Built into a program, such as the built-in gradient
    BuiltIn(&'static [u8]),
}

impl Source {
    fn read_at(&self, offset: u64, buf: &mut [u8]) -> std::io::Result<usize> {
        match self {
            Self::File { file, .. } => read_at(file, offset, buf),
            Self::BuiltIn(bytes) => {
                let start = usize::try_from(offset).unwrap_or(usize::MAX).min(bytes.len());
                let n = buf.len().min(bytes.len() - start);
                buf[..n].copy_from_slice(&bytes[start..start + n]);
                Ok(n)
            }
        }
    }

    fn describe(&self) -> String {
        match self {
            Self::File { path, .. } => path.display().to_string(),
            Self::BuiltIn(_) => "the built-in package".to_owned(),
        }
    }
}

/// Sources, to share and edit
pub type Deck = Package<DeckFormat>;
/// What the keyboard runs. Only made from a [`Deck`] on this PC
pub type Board = Package<BoardFormat>;

/// An opened package whose manifest parsed, and which holds all it needs and nothing it can't.
pub struct Package<F: Format> {
    source: Source,
    manifest: Manifest<F::Canvas>,
    about: F::About,
    id: QualifiedId,
    entries: HashMap<EntryName, Entry>,
}

impl<F: Format> Package<F> {
    pub const EXTENSION: &'static str = F::EXTENSION;

    /// A package's name in a folder of them, `<qualified id>.<extension>`.
    pub fn file_name(id: &QualifiedId) -> String {
        format!("{id}.{}", F::EXTENSION)
    }

    /// The id in a package's file name, which can't name anything outside its folder.
    pub fn check_file_name(name: &str) -> Result<QualifiedId> {
        let extension = F::EXTENSION;
        let stem = name.strip_suffix(&format!(".{extension}")).with_context(|| format!("{name:?} does not end in .{extension}"))?;
        QualifiedId::parse(stem).with_context(|| format!("{name:?} is not <qualified id>.{extension}"))
    }

    /// Whether `path` is a file with this format's extension.
    pub fn is_file(path: &Path) -> bool {
        path.is_file() && path.extension().is_some_and(|e| e.eq_ignore_ascii_case(F::EXTENSION))
    }

    pub fn open(path: &Path) -> Result<Self> {
        let mut file = File::open(path).with_context(|| format!("opening {}", path.display()))?;
        let entries = zip::read_directory(&mut file).with_context(|| format!("reading {}", path.display()))?;
        Self::from_parts(Source::File { path: path.to_path_buf(), file }, entries)
    }

    pub fn built_in(bytes: &'static [u8]) -> Result<Self> {
        let entries = zip::read_directory(&mut Cursor::new(bytes)).context("reading the built-in package")?;
        Self::from_parts(Source::BuiltIn(bytes), entries)
    }

    fn from_parts(source: Source, entries: HashMap<String, Entry>) -> Result<Self> {
        let name = MANIFEST;
        let raw = entries.get(name).copied().with_context(|| format!("{} isn't a .{}: it has no {name}", source.describe(), F::EXTENSION))?;
        ensure!(raw.len <= MAX_MANIFEST_LEN, "{name} is too large");
        let mut text = vec![0; raw.len as usize];
        read_exact_at(&source, raw.offset, &mut text).with_context(|| format!("reading {}", source.describe()))?;
        let (manifest, about) = F::parse(&text).with_context(|| format!("parsing {name} in {}", source.describe()))?;
        let entries: HashMap<EntryName, Entry> = entries.into_iter().map(|(name, entry)| (EntryName::new(name), entry)).collect();
        format::check_entries::<F>(&manifest, &about, entries.keys()).with_context(|| format!("checking {}", source.describe()))?;
        let id = manifest.qualified_id();
        Ok(Self { source, manifest, about, id, entries })
    }

    /// `None` for a built-in package.
    pub fn path(&self) -> Option<&Path> {
        match &self.source {
            Source::File { path, .. } => Some(path),
            Source::BuiltIn(_) => None,
        }
    }

    pub fn manifest(&self) -> &Manifest<F::Canvas> {
        &self.manifest
    }

    /// What only this format's manifest says.
    pub fn about(&self) -> &F::About {
        &self.about
    }

    pub fn id(&self) -> &QualifiedId {
        &self.id
    }

    pub fn entry(&self, name: &str) -> Option<Entry> {
        self.entries.get(name).copied()
    }

    pub fn entry_names(&self) -> impl Iterator<Item = &str> {
        self.entries.keys().map(EntryName::as_str)
    }

    /// The API it's made for, if it uses it and semver doesn't promise that it works on this build's.
    fn unpromised_api(&self) -> Option<ApiVersion> {
        let uses_api = self.entries.keys().any(EntryName::uses_api);
        unpromised(F::api(&self.about).filter(|_| uses_api))
    }

    /// Reads from `at` bytes into `entry`, up to `buf.len()` or the entry's end; 0 means the end.
    pub fn read_range(&self, entry: Entry, at: u64, buf: &mut [u8]) -> Result<usize> {
        if at >= entry.len {
            return Ok(0);
        }
        let want = buf.len().min((entry.len - at) as usize);
        self.source.read_at(entry.offset + at, &mut buf[..want]).with_context(|| format!("reading {}", self.source.describe()))
    }

    pub fn read_entry(&self, entry: Entry) -> Result<Vec<u8>> {
        let mut data = vec![0; usize::try_from(entry.len)?];
        read_exact_at(&self.source, entry.offset, &mut data).with_context(|| format!("reading {}", self.source.describe()))?;
        Ok(data)
    }

    pub fn bytes(&self, name: &str) -> Result<Vec<u8>> {
        let entry = self.entry(name).with_context(|| format!("{} has no {name}", self.manifest.id))?;
        self.read_entry(entry)
    }

    /// A text entry such as a script; `None` when the package doesn't have it.
    pub fn text(&self, name: &str) -> Result<Option<String>> {
        let Some(entry) = self.entry(name) else { return Ok(None) };
        ensure!(entry.len <= MAX_TEXT_LEN, "{name} in {} is too large", self.manifest.id);
        let text = String::from_utf8(self.read_entry(entry)?).with_context(|| format!("{name} in {} isn't UTF-8", self.manifest.id))?;
        Ok(Some(text))
    }

    pub fn keyboard_script(&self) -> Result<Option<String>> {
        self.text(KEYBOARD_SCRIPT)
    }

    /// A board holds it only for a key set or a layer, whose actions and their options it declares.
    pub fn options_script(&self) -> Result<Option<String>> {
        self.text(CONFIG_SCRIPT)
    }

    pub fn bridge_script(&self) -> Result<Option<String>> {
        self.text(BRIDGE_SCRIPT)
    }

    /// One half's files, by name.
    pub fn resources(&self, kind: ResourceKind) -> Vec<ResourceName> {
        self.entries
            .keys()
            .filter_map(|name| match name.kind() {
                EntryKind::Resource(resource) if resource.kind == kind => Some(resource.name.clone()),
                _ => None,
            })
            .collect()
    }

    pub fn resource(&self, resource: &Resource) -> Result<Vec<u8>> {
        let full = resource.entry();
        ensure!(self.entries.contains_key(full.as_str()), "{} has no {full}, which {resource} names", self.manifest.id);
        self.bytes(&full)
    }

}

impl Deck {
    pub fn host_script(&self) -> Result<Option<String>> {
        self.text(HOST_SCRIPT)
    }

    /// Whether either half has a script that does something.
    pub fn runs_a_script(&self) -> Result<bool> {
        let scripts = [self.keyboard_script()?, self.host_script()?];
        Ok(scripts.iter().flatten().any(|script| !is_blank_script(script)))
    }

    /// A digest of the whole `.deck`, so its board can say which one it was made from.
    pub fn digest(&self) -> Result<String> {
        let (mut at, mut hash) = (0, Fnv::new());
        let read = hash.add_all(|buf| {
            let n = self.source.read_at(at, buf)?;
            at += n as u64;
            Ok(n)
        });
        read.with_context(|| format!("reading {}", self.source.describe()))?;
        Ok(hash.hex())
    }

    /// Set if it might crash because it's made for an older API.
    pub fn unpromised(&self) -> Result<Option<Unpromised>> {
        let Some(made_for) = self.unpromised_api() else { return Ok(None) };
        Ok(Some(Unpromised { package: self.id.clone(), deck: self.digest()?, made_for }))
    }

    /// Whether the host runs part of this package: it has options or a host half.
    pub fn runs_on_host(&self) -> bool {
        self.entries.contains_key(CONFIG_SCRIPT) || self.entries.contains_key(HOST_SCRIPT)
    }

    /// Writes the `.board` the keyboard gets: what it runs, without what only the host uses. `compiler`
    /// is only used for a canvas or a shader effect, and the keyboard gets its code in place of its
    /// source. The keyboard's PNGs go in as `pictures` makes them, under the same names, and sprites
    /// are cut again into slots.
    pub fn write_board(&self, out: &Path, compiler: impl BoardCompiler, pictures: BoardPictures) -> Result<Board> {
        let (kind, code) = self.compile(compiler)?;
        let needed = format::needed::<BoardFormat>(&kind)?;
        let mut names: Vec<&EntryName> = self
            .entries
            .keys()
            .filter(|name| needed.iter().any(|n| n == name.as_str()) || format::may_hold::<BoardFormat>(&kind, name))
            .collect();
        names.sort_by(|a, b| a.as_str().cmp(b.as_str()));
        let Manifest { id, title, version, .. } = self.manifest.clone();
        let manifest = BoardManifest {
            format: BoardFormat::FORMAT,
            deck: self.digest()?,
            api: self.about.api,
            id,
            title,
            version,
            kind: kind.package_type(),
            details: write_details::<BoardFormat>(&kind)?,
        };
        let mut writer = PackageWriter::<BoardFormat>::create(out, &serde_json::to_vec_pretty(&manifest)?)?;
        for name in names {
            let copy = |writer: &mut PackageWriter<BoardFormat>| writer.add_entry(name.as_str(), self, self.entries[name]).with_context(|| format!("copying {name}"));
            let (BoardPictures::ForTheKeyboard(pictures), EntryKind::Resource(Resource { kind: ResourceKind::Keyboard, name: file })) = (pictures, name.kind()) else {
                copy(&mut writer)?;
                continue;
            };
            match SpriteFile::of(file.as_str()) {
                Some(SpriteFile::Part { .. }) => {}
                Some(SpriteFile::Sheet { .. }) => {
                    let sheet = SpriteSheetName::of(file.clone())?;
                    self.write_sprite(&mut writer, &sheet, pictures).with_context(|| format!("cutting {name} into slots"))?
                }
                None if file.as_str().ends_with(".png") => {
                    let picture = Picture::decode_png(&self.bytes(name.as_str())?).with_context(|| format!("reading {name}"))?;
                    let encoded = pictures.encode(&picture.rgba, picture.width, picture.height).with_context(|| format!("encoding {name}"))?;
                    writer.add_bytes(name.as_str(), &encoded)?;
                }
                None => copy(&mut writer)?,
            }
        }
        match &code {
            Some(BoardCode::Canvas(canvas)) => canvas.write(&mut writer)?,
            Some(BoardCode::Effect(effect)) => effect.write(&mut writer)?,
            None => {}
        }
        writer.finish()
    }

    /// What the board's manifest says it is, and its code, compiled from this deck's source.
    fn compile(&self, compiler: impl BoardCompiler) -> Result<(Kind<Canvas>, Option<BoardCode>)> {
        let scripted = self.entries.contains_key(KEYBOARD_SCRIPT);
        let source = |name: &str| self.text(name)?.with_context(|| format!("{} has no {name}", self.id));
        Ok(match &self.manifest.kind {
            Kind::Background(Content::Canvas(SourceCanvas {})) => {
                let code = compiler.compile_canvas(&CanvasSource { shader: source(CANVAS_SOURCE)?, scripted })?;
                (Kind::Background(Content::Canvas(code.arm.canvas.clone())), Some(BoardCode::Canvas(code)))
            }
            Kind::Background(Content::Video { file, format }) => (Kind::Background(Content::Video { file: file.clone(), format: *format }), None),
            Kind::Background(Content::Image { file }) => (Kind::Background(Content::Image { file: file.clone() }), None),
            Kind::Widget(size) => (Kind::Widget(*size), None),
            Kind::KeySet(details) => (Kind::KeySet(details.clone()), None),
            Kind::Controller(details) => (Kind::Controller(*details), None),
            Kind::Layer(details) => (Kind::Layer(details.clone()), None),
            Kind::Effect(details @ EffectDetails { program: EffectProgram::Shader, .. }) => {
                let code = compiler.compile_effect(&EffectSource { shader: source(EFFECT_SOURCE)?, scripted })?;
                (Kind::Effect(*details), Some(BoardCode::Effect(code)))
            }
            Kind::Effect(details @ EffectDetails { program: EffectProgram::Script, .. }) => (Kind::Effect(*details), None),
        })
    }
}

impl Deck {
    fn write_sprite(&self, writer: &mut PackageWriter<BoardFormat>, sheet_name: &SpriteSheetName, pictures: &dyn PictureEncoder) -> Result<()> {
        let entry = |name: ResourceName| Resource { kind: ResourceKind::Keyboard, name }.entry();
        let sheet = SpriteSheet::parse(&self.bytes(&entry(sheet_name.name().clone()))?)?;
        let parts = sheet_name
            .parts(|part| {
                let part = entry(part);
                if !self.entries.contains_key(part.as_str()) {
                    return Ok(None);
                }
                Picture::decode_png(&self.bytes(&part)?).with_context(|| format!("reading {part}")).map(Some)
            })
            .collect::<Result<Vec<_>>>()?;
        let layout = sheet.layout(&parts.iter().map(|p| (p.width, p.height)).collect::<Vec<_>>())?;
        let (json, cut) = recut_sprite(&sheet, &layout, &parts)?;
        writer.add_bytes(&entry(sheet_name.name().clone()), &json)?;
        for (number, part) in (1..).zip(&cut) {
            let name = entry(sheet_name.part(number));
            writer.add_bytes(&name, &pictures.encode(&part.rgba, part.width, part.height).with_context(|| format!("encoding {name}"))?)?;
        }
        Ok(())
    }
}

/// Compiles a board's code, for a canvas or a shader effect. Only the one the deck is gets called.
pub trait BoardCompiler {
    fn compile_canvas(self, source: &CanvasSource) -> Result<CanvasCode>;
    fn compile_effect(self, source: &EffectSource) -> Result<EffectCode>;
}

/// For a deck with no code to compile, such as a widget's: a canvas or a shader effect is an error.
pub struct NothingToCompile;

impl BoardCompiler for NothingToCompile {
    fn compile_canvas(self, _: &CanvasSource) -> Result<CanvasCode> {
        bail!("a canvas's board needs its code compiled, and this was made with nothing to compile it")
    }

    fn compile_effect(self, _: &EffectSource) -> Result<EffectCode> {
        bail!("a shader effect's board needs its code compiled, and this was made with nothing to compile it")
    }
}

/// A board's compiled code.
enum BoardCode {
    Canvas(CanvasCode),
    Effect(EffectCode),
}

impl Board {
    /// The digest of the deck it was made from.
    pub fn deck_digest(&self) -> &str {
        &self.about.digest
    }

    /// Set if it might crash because it's made for an older API.
    pub fn unpromised(&self) -> Option<Unpromised> {
        let made_for = self.unpromised_api()?;
        Some(Unpromised { package: self.id.clone(), deck: self.about.digest.clone(), made_for })
    }

    /// Its entry on the blocked list, whatever API it's made for. One with no script or shader counts as
    /// made for this build's.
    pub fn blocked_for(&self, error: &str) -> Blocked {
        let made_for = BoardFormat::api(&self.about).unwrap_or(API);
        Blocked::on_this_api(self.id.clone(), self.about.digest.clone(), made_for, error)
    }

    pub fn was_made_from(&self, deck: &Deck) -> Result<bool> {
        Ok(self.about.digest == deck.digest()?)
    }

    /// A canvas board without Murrine code, which only the host can draw.
    pub fn host_only(&self) -> bool {
        matches!(self.manifest.kind, Kind::Background(Content::Canvas(_))) && !murrine::is_in(self)
    }
}

/// Builds `<path>.tmp` with the manifest first, then renames it over `path`.
pub struct PackageWriter<F: Format> {
    path: PathBuf,
    staging: PathBuf,
    manifest: Manifest<F::Canvas>,
    about: F::About,
    zip: zip::ZipWriter,
}

impl<F: Format> PackageWriter<F> {
    /// `manifest` is kept as it is, once it parses.
    pub fn create(path: &Path, manifest: &[u8]) -> Result<Self> {
        let text = manifest;
        let (manifest, about) = F::parse(text).with_context(|| format!("parsing {MANIFEST} for {}", path.display()))?;
        if let Some(parent) = path.parent().filter(|p| !p.as_os_str().is_empty()) {
            fs::create_dir_all(parent).with_context(|| format!("creating {}", parent.display()))?;
        }
        let staging = staging_path(path)?;
        let file = File::create(&staging).with_context(|| format!("creating {}", staging.display()))?;
        let mut zip = zip::ZipWriter::new(file);
        zip.add(MANIFEST, &mut &text[..])?;
        Ok(Self { path: path.to_path_buf(), staging, manifest, about, zip })
    }

    pub fn add_bytes(&mut self, name: &str, data: &[u8]) -> Result<()> {
        self.zip.add(name, &mut &data[..])
    }

    pub fn add_file(&mut self, name: &str, source: &Path) -> Result<()> {
        let mut file = File::open(source).with_context(|| format!("opening {}", source.display()))?;
        self.zip.add(name, &mut file).with_context(|| format!("adding {}", source.display()))
    }

    /// Copies an entry of another package without reading it all at once.
    fn add_entry<G: Format>(&mut self, name: &str, from: &Package<G>, entry: Entry) -> Result<()> {
        self.zip.add(name, &mut EntryReader::new(from, entry))
    }

    /// Checks what the package holds, then replaces any package at the path.
    pub fn finish(self) -> Result<Package<F>> {
        let names: Vec<EntryName> = self.zip.names().map(EntryName::new).collect();
        format::check_entries::<F>(&self.manifest, &self.about, &names)?;
        drop(self.zip.finish()?);
        fs::rename(&self.staging, &self.path).with_context(|| format!("moving {} into place", self.path.display()))?;
        Package::open(&self.path)
    }
}

/// A digest of a file's bytes (FNV-1a, 64-bit), so host and keyboard can tell whether they hold the same copy.
pub fn file_digest(path: &Path) -> Result<u64> {
    let mut file = File::open(path).with_context(|| format!("opening {}", path.display()))?;
    let mut hash = Fnv::new();
    hash.add_all(|buf| file.read(buf)).with_context(|| format!("reading {}", path.display()))?;
    Ok(hash.0)
}

/// FNV-1a, 64-bit.
struct Fnv(u64);

impl Fnv {
    fn new() -> Self {
        Self(0xcbf2_9ce4_8422_2325)
    }

    fn add(&mut self, bytes: &[u8]) {
        for &byte in bytes {
            self.0 = (self.0 ^ u64::from(byte)).wrapping_mul(0x0000_0100_0000_01b3);
        }
    }

    /// Adds everything `read` gives, and says how many bytes that was.
    fn add_all(&mut self, mut read: impl FnMut(&mut [u8]) -> std::io::Result<usize>) -> std::io::Result<u64> {
        let mut total = 0;
        let mut buf = vec![0u8; 1 << 20];
        loop {
            let n = read(&mut buf)?;
            if n == 0 {
                return Ok(total);
            }
            self.add(&buf[..n]);
            total += n as u64;
        }
    }

    fn hex(&self) -> String {
        format!("{:016x}", self.0)
    }
}

pub(crate) fn staging_path(path: &Path) -> Result<PathBuf> {
    let mut name = path.file_name().with_context(|| format!("{} has no file name", path.display()))?.to_os_string();
    name.push(".tmp");
    Ok(path.with_file_name(name))
}

fn read_exact_at(source: &Source, offset: u64, buf: &mut [u8]) -> Result<()> {
    let mut filled = 0;
    while filled < buf.len() {
        let n = source.read_at(offset + filled as u64, &mut buf[filled..])?;
        ensure!(n > 0, "the file ended early");
        filled += n;
    }
    Ok(())
}

#[cfg(windows)]
fn read_at(file: &File, offset: u64, buf: &mut [u8]) -> std::io::Result<usize> {
    std::os::windows::fs::FileExt::seek_read(file, buf, offset)
}

#[cfg(unix)]
fn read_at(file: &File, offset: u64, buf: &mut [u8]) -> std::io::Result<usize> {
    std::os::unix::fs::FileExt::read_at(file, buf, offset)
}

/// Elsewhere, such as WebAssembly, a package's files can't be read in place; built-in packages still work.
#[cfg(not(any(windows, unix)))]
fn read_at(_: &File, _: u64, _: &mut [u8]) -> std::io::Result<usize> {
    Err(std::io::Error::new(std::io::ErrorKind::Unsupported, "reading a package file in place needs Windows or Unix"))
}

/// Reads all of `entry` through `read_range`, in pieces, for callers holding only a reader.
pub struct EntryReader<'a, F: Format> {
    package: &'a Package<F>,
    entry: Entry,
    at: u64,
}

impl<'a, F: Format> EntryReader<'a, F> {
    pub fn new(package: &'a Package<F>, entry: Entry) -> Self {
        Self { package, entry, at: 0 }
    }
}

impl<F: Format> Read for EntryReader<'_, F> {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        let n = self.package.read_range(self.entry, self.at, buf).map_err(std::io::Error::other)?;
        self.at += n as u64;
        Ok(n)
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use std::io::Write;

    use glassdeck_proto::Codec;

    use super::*;

    const SIXTY: FrameRate = FrameRate { numerator: 60, denominator: 1 };

    pub(crate) struct Scratch(pub PathBuf);

    impl Scratch {
        pub(crate) fn new(name: &str) -> Self {
            let dir = std::env::temp_dir().join(format!("glassdeck-package-{name}-{}", std::process::id()));
            let _ = fs::remove_dir_all(&dir);
            fs::create_dir_all(&dir).unwrap();
            Self(dir)
        }
    }

    impl Drop for Scratch {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    pub(crate) fn manifest<C>(id: &str, kind: Kind<C>) -> Manifest<C> {
        Manifest { id: PackageId::parse(id).unwrap(), title: "Test".into(), version: Version::parse("1.0.0").unwrap(), kind }
    }

    fn manifest_json(manifest: &Manifest<SourceCanvas>) -> Vec<u8> {
        let details = Some(write_details::<DeckFormat>(&manifest.kind).unwrap());
        serde_json::to_vec(&new_manifest(&manifest.id, &manifest.title, &manifest.version, Some(API), manifest.kind.package_type(), details)).unwrap()
    }

    pub(crate) fn board_json(manifest: Manifest<Canvas>) -> Vec<u8> {
        let Manifest { id, title, version, kind } = manifest;
        let details = write_details::<BoardFormat>(&kind).unwrap();
        let board = BoardManifest { format: BoardFormat::FORMAT, deck: "test".into(), api: Some(API), id, title, version, kind: kind.package_type(), details };
        serde_json::to_vec(&board).unwrap()
    }

    fn video_manifest() -> Manifest<SourceCanvas> {
        let video = Content::Video {
            file: "video.mp4".into(),
            format: VideoFormat { codec: Codec::Hevc, width: 1920, height: 1080, frame_rate: SIXTY },
        };
        manifest("com.wallpaperengine.1184945377", Kind::Background(video))
    }

    fn widget_manifest() -> Manifest<SourceCanvas> {
        manifest("local.user.clock", Kind::Widget(WidgetSize { size: Size { w: 64, h: 32 }, resize: Resize::Fixed }))
    }

    #[test]
    fn round_trip_keeps_manifest_and_bytes_at_aligned_offsets() {
        let scratch = Scratch::new("round-trip");
        let path = scratch.0.join("late.deck");
        let video: Vec<u8> = (0..10_000u32).map(|i| i as u8).collect();
        let mut w = PackageWriter::<DeckFormat>::create(&path, &manifest_json(&video_manifest())).unwrap();
        w.add_bytes(LICENSE, b"MIT License").unwrap();
        w.add_bytes("video.mp4", &video).unwrap();
        let package = w.finish().unwrap();

        assert_eq!(package.manifest(), &video_manifest());
        for name in [MANIFEST, LICENSE, "video.mp4"] {
            assert_eq!(package.entry(name).unwrap().offset % ALIGNMENT, 0, "{name}");
        }
        assert_eq!(package.bytes("video.mp4").unwrap(), video);
        assert!(!scratch.0.join("late.deck.tmp").exists());
        let built_in = Deck::built_in(Box::leak(fs::read(&path).unwrap().into_boxed_slice())).unwrap();
        assert_eq!(built_in.bytes("video.mp4").unwrap(), video);
        assert_eq!(built_in.path(), None);
    }

    #[test]
    fn range_reads_stop_at_the_entry_end() {
        let scratch = Scratch::new("range");
        let path = scratch.0.join("clock.deck");
        let mut w = PackageWriter::<DeckFormat>::create(&path, &manifest_json(&widget_manifest())).unwrap();
        w.add_bytes(KEYBOARD_SCRIPT, b"<html>hello</html>").unwrap();
        w.add_bytes("assets/keyboard/next.txt", b"NEXT").unwrap();
        let package = w.finish().unwrap();

        let page = package.entry(KEYBOARD_SCRIPT).unwrap();
        let mut buf = [0u8; 64];
        let n = package.read_range(page, 6, &mut buf).unwrap();
        assert_eq!(&buf[..n], b"hello</html>");
        assert_eq!(package.read_range(page, page.len, &mut buf).unwrap(), 0);
        let mut small = [0u8; 4];
        assert_eq!(package.read_range(page, 1, &mut small).unwrap(), 4);
        assert_eq!(&small, b"html");
    }

    #[test]
    fn a_package_missing_what_its_type_needs_is_refused_before_replacing() {
        let scratch = Scratch::new("missing");
        let path = scratch.0.join("late.deck");
        let w = PackageWriter::<DeckFormat>::create(&path, &manifest_json(&video_manifest())).unwrap();
        assert!(w.finish().is_err());
        assert!(!path.exists());
    }

    #[test]
    fn a_deflated_entry_is_refused_by_name() {
        let scratch = Scratch::new("deflated");
        let path = scratch.0.join("clock.deck");
        let mut w = PackageWriter::<DeckFormat>::create(&path, &manifest_json(&widget_manifest())).unwrap();
        w.add_bytes(KEYBOARD_SCRIPT, b"return 1").unwrap();
        w.finish().unwrap();

        let mut bytes = fs::read(&path).unwrap();
        let central = bytes.windows(4).rposition(|w| w == 0x0201_4b50u32.to_le_bytes()).unwrap();
        bytes[central + 10] = 8;
        File::create(&path).unwrap().write_all(&bytes).unwrap();

        let error = format!("{:#}", Deck::open(&path).err().unwrap());
        assert!(error.contains(KEYBOARD_SCRIPT) && error.contains("compressed"), "{error}");
    }

    #[test]
    fn the_digest_follows_the_bytes() {
        let scratch = Scratch::new("digest");
        let (a, b) = (scratch.0.join("a"), scratch.0.join("b"));
        fs::write(&a, b"same").unwrap();
        fs::write(&b, b"same").unwrap();
        assert_eq!(file_digest(&a).unwrap(), file_digest(&b).unwrap());
        fs::write(&b, b"other").unwrap();
        assert_ne!(file_digest(&a).unwrap(), file_digest(&b).unwrap());
    }

    /// The keyboard works it out too, so it can't change on one side only.
    #[test]
    fn the_digest_is_64_bit_fnv_1a() {
        let scratch = Scratch::new("digest-known");
        let file = scratch.0.join("file");
        for (bytes, digest) in [("", 0xcbf2_9ce4_8422_2325), ("a", 0xaf63_dc4c_8601_ec8c), ("foobar", 0x8594_4171_f739_67e8)] {
            fs::write(&file, bytes).unwrap();
            assert_eq!(file_digest(&file).unwrap(), digest, "{bytes:?}");
        }
    }

    #[test]
    fn file_names_are_ids() {
        assert_eq!(Board::check_file_name("widget.local.user.clock.board").unwrap().as_str(), "widget.local.user.clock");
        assert!(Board::check_file_name("widget.local.user.clock.deck").is_err());
        for bad in ["clock.deck", "local.user.clock.deck", "widget.local.user.clock.deckbg", "../widget.a.b.deck", "widget.A.b.c.deck", "widget.x!.y.z.deck"] {
            assert!(Deck::check_file_name(bad).is_err(), "{bad}");
        }
    }

    fn glow() -> Manifest<SourceCanvas> {
        manifest("local.user.glow", Kind::Background(Content::Canvas(SourceCanvas {})))
    }

    /// A canvas deck with its source, plus `extra`.
    fn canvas_deck(scratch: &Scratch, extra: &[&str]) -> Result<Deck> {
        let mut writer = PackageWriter::<DeckFormat>::create(&scratch.0.join("glow.deck"), &manifest_json(&glow()))?;
        writer.add_bytes(CANVAS_SOURCE, b"slang")?;
        for name in extra {
            writer.add_bytes(name, b"extra")?;
        }
        writer.finish()
    }

    /// Stands in for Slang: compiles the source "slang", checking whether the deck has a `keyboard.luau`.
    struct TestCompiler {
        scripted: bool,
    }

    impl BoardCompiler for TestCompiler {
        fn compile_canvas(self, source: &CanvasSource) -> Result<CanvasCode> {
            assert_eq!((source.shader.as_str(), source.scripted), ("slang", self.scripted));
            let canvas = Canvas { scale: 0.5, frame_rate: 30, inputs: vec![], targets: vec![], passes: vec![] };
            let function = MurrineFunction { json: "{}".into(), vertex: vec![1], fragment: vec![2], pilot: None };
            let murrine = MurrineCode::new(vec![function]);
            Ok(CanvasCode { arm: ArmCode { canvas, fragment: "gl".into(), passes: vec![] }, murrine: Some(murrine) })
        }

        fn compile_effect(self, source: &EffectSource) -> Result<EffectCode> {
            assert_eq!((source.shader.as_str(), source.scripted), ("slang", self.scripted));
            let inputs = vec![InputField { name: "colour".into(), kind: InputKind::Float { components: 3 } }];
            let murrine = MurrineFunction { json: "{}".into(), vertex: vec![1], fragment: vec![2], pilot: None };
            Ok(EffectCode { arm: EffectArmCode { inputs, fragment: "gl".into() }, murrine })
        }
    }

    /// An effect deck of `program`, with its source if it's a shader, plus `extra`.
    fn effect_deck(scratch: &Scratch, program: &str, extra: &[&str]) -> Result<Deck> {
        let manifest = format!(
            r#"{{ "format": 1, "api": "{API}", "id": "local.user.glow", "title": "Glow", "version": "1.0.0", "type": "effect", "details": {{ "format": 1, "program": "{program}" }} }}"#
        );
        let mut writer = PackageWriter::<DeckFormat>::create(&scratch.0.join("glow.deck"), manifest.as_bytes())?;
        if program == "shader" {
            writer.add_bytes(EFFECT_SOURCE, b"slang")?;
        }
        for name in extra {
            writer.add_bytes(name, b"extra")?;
        }
        writer.finish()
    }

    #[test]
    fn a_shader_effects_board_has_its_code_and_a_script_effect_isnt_compiled() {
        let scratch = Scratch::new("effect-board");
        let deck = effect_deck(&scratch, "shader", &[KEYBOARD_SCRIPT, CONFIG_SCRIPT]).unwrap();
        let board = deck.write_board(&scratch.0.join("glow.board"), TestCompiler { scripted: true }, crate::BoardPictures::AsTheyAre).unwrap();
        let mut names: Vec<&str> = board.entry_names().collect();
        names.sort();
        assert_eq!(names, ["effect.json", KEYBOARD_SCRIPT, MANIFEST, "murrine/0.frag.bin", "murrine/0.json", "murrine/0.vert.bin", "murrine/info.json", SHADER]);
        let files = EffectShaderFiles::read(&board).unwrap();
        assert_eq!((files.fragment.as_str(), files.inputs.len(), files.script.as_deref()), ("gl", 1, Some("extra")));

        let error = format!("{:#}", effect_deck(&Scratch::new("effect-deck-code"), "shader", &[SHADER]).err().unwrap());
        assert!(error.contains("can't hold") && error.contains(SHADER), "{error}");
        let error = format!("{:#}", effect_deck(&Scratch::new("effect-no-source"), "shader", &[]).err().map_or(String::new(), |e| format!("{e:#}")));
        assert!(error.is_empty(), "a deck with its source is fine: {error}");

        let script = Scratch::new("script-effect-board");
        let deck = effect_deck(&script, "script", &[KEYBOARD_SCRIPT]).unwrap();
        let board = deck.write_board(&script.0.join("sparkle.board"), NothingToCompile, crate::BoardPictures::AsTheyAre).unwrap();
        assert!(EffectShaderFiles::read(&board).is_err(), "it isn't a shader effect");
    }

    #[test]
    fn a_deck_cant_hold_compiled_code() {
        for (n, name) in ["shader.essl", "pass0.essl", "murrine/info.json", "murrine/0.frag.bin", "mali/0.frag.bin", "other.txt", "assets/keyboard/a.png"].iter().enumerate() {
            let scratch = Scratch::new(&format!("deck-code-{n}"));
            let error = format!("{:#}", canvas_deck(&scratch, &[name]).err().unwrap());
            assert!(error.contains("can't hold") && error.contains(name), "{error}");

            // Not even one that another program wrote.
            let path = scratch.0.join("made-elsewhere.deck");
            let mut zip = zip::ZipWriter::new(File::create(&path).unwrap());
            zip.add(MANIFEST, &mut manifest_json(&glow()).as_slice()).unwrap();
            zip.add(CANVAS_SOURCE, &mut &b"slang"[..]).unwrap();
            zip.add(name, &mut &b"code"[..]).unwrap();
            drop(zip.finish().unwrap());
            let error = format!("{:#}", Deck::open(&path).err().unwrap());
            assert!(error.contains("can't hold") && error.contains(name), "{error}");
        }
        let scratch = Scratch::new("deck-scripts");
        assert!(canvas_deck(&scratch, &[KEYBOARD_SCRIPT, CONFIG_SCRIPT, HOST_SCRIPT, BRIDGE_SCRIPT]).is_ok());
    }

    #[test]
    fn a_board_has_a_canvass_code_and_neither_its_source_nor_host_files() {
        let scratch = Scratch::new("board");
        let deck = canvas_deck(&scratch, &[KEYBOARD_SCRIPT, CONFIG_SCRIPT, HOST_SCRIPT, BRIDGE_SCRIPT]).unwrap();
        let error = format!("{:#}", deck.write_board(&scratch.0.join("glow.board"), NothingToCompile, crate::BoardPictures::AsTheyAre).err().unwrap());
        assert!(error.contains("nothing to compile it"), "{error}");
        let board = deck.write_board(&scratch.0.join("glow.board"), TestCompiler { scripted: true }, crate::BoardPictures::AsTheyAre).unwrap();
        let mut names: Vec<&str> = board.entry_names().collect();
        names.sort();
        assert_eq!(
            names,
            [BRIDGE_SCRIPT, KEYBOARD_SCRIPT, MANIFEST, "murrine/0.frag.bin", "murrine/0.json", "murrine/0.vert.bin", "murrine/info.json", SHADER]
        );
        let files = CanvasFiles::read(&board).unwrap();
        assert_eq!((files.fragment.as_str(), files.script.as_deref()), ("gl", Some("extra")));
        assert!(MurrineCode::read(&board, &files.canvas).is_ok());
        assert!(!board.host_only());

        let plain = canvas_deck(&Scratch::new("board-plain"), &[]);
        assert_eq!(plain.unwrap().manifest(), deck.manifest());
    }

    #[test]
    fn a_canvas_board_without_murrine_code_is_only_for_the_host() {
        let scratch = Scratch::new("host-only");
        let deck = canvas_deck(&scratch, &[KEYBOARD_SCRIPT]).unwrap();
        struct WithoutMurrine;
        impl BoardCompiler for WithoutMurrine {
            fn compile_canvas(self, source: &CanvasSource) -> Result<CanvasCode> {
                Ok(CanvasCode { murrine: None, ..TestCompiler { scripted: true }.compile_canvas(source)? })
            }

            fn compile_effect(self, _: &EffectSource) -> Result<EffectCode> {
                unreachable!("a canvas compiles as a canvas")
            }
        }
        let board = deck.write_board(&scratch.0.join("glow.board"), WithoutMurrine, crate::BoardPictures::AsTheyAre).unwrap();
        assert!(board.host_only());
        assert!(!board.entry_names().any(|name| name.starts_with("murrine/")));
        assert_eq!(CanvasFiles::read(&board).unwrap().fragment, "gl");
    }

    #[test]
    fn renaming_a_package_doesnt_change_its_format() {
        let scratch = Scratch::new("renamed");
        let deck = canvas_deck(&scratch, &[]).unwrap();
        let board = deck.write_board(&scratch.0.join("glow.board"), TestCompiler { scripted: false }, crate::BoardPictures::AsTheyAre).unwrap();
        let (as_board, as_deck) = (scratch.0.join("deck.board"), scratch.0.join("board.deck"));
        fs::copy(deck.path().unwrap(), &as_board).unwrap();
        fs::copy(board.path().unwrap(), &as_deck).unwrap();
        let error = format!("{:#}", Board::open(&as_board).err().unwrap());
        assert!(error.contains("this is a .deck, not a .board"), "{error}");
        let error = format!("{:#}", Deck::open(&as_deck).err().unwrap());
        assert!(error.contains("this is a .board, not a .deck"), "{error}");
    }

    #[test]
    fn a_board_keeps_its_decks_api_and_is_checked_against_it() {
        let scratch = Scratch::new("board-api");
        let deck = canvas_deck(&scratch, &[KEYBOARD_SCRIPT]).unwrap();
        let path = scratch.0.join("glow.board");
        let board = deck.write_board(&path, TestCompiler { scripted: true }, crate::BoardPictures::AsTheyAre).unwrap();
        assert_eq!(board.about().api, Some(API));
        let mut manifest: serde_json::Value = serde_json::from_slice(&board.bytes(MANIFEST).unwrap()).unwrap();

        // As a keyboard with older software would see it
        let newer = |manifest: &serde_json::Value, script: bool| {
            let mut writer = PackageWriter::<BoardFormat>::create(&path, &serde_json::to_vec(manifest).unwrap()).unwrap();
            writer.add_bytes(SHADER, b"gl").unwrap();
            if script {
                writer.add_bytes(KEYBOARD_SCRIPT, b"return 1").unwrap();
            }
            writer.finish().map_err(|e| format!("{e:#}"))
        };
        drop(board);
        manifest["api"] = "99.0.0".into();
        let error = newer(&manifest, true).err().unwrap();
        assert!(error.contains("needs a newer Glassdeck, with API 99.0.0"), "{error}");
        newer(&manifest, false).expect("compiled code doesn't use the API");
    }

    #[test]
    fn a_file_too_short_to_be_a_zip_is_an_error() {
        let scratch = Scratch::new("short");
        let path = scratch.0.join("short.deck");
        for len in 0..=21 {
            for start in [&b""[..], b"PK\x05\x06"] {
                let mut bytes = start.to_vec();
                bytes.resize(len, 0);
                fs::write(&path, bytes).unwrap();
                assert!(Deck::open(&path).is_err(), "{len} bytes");
            }
        }
    }
}
