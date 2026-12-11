//! Packages the host installs on the keyboard. Pieces go into `<name>.tmp`, which is opened as a
//! package to check it, then renamed into place; the director and widget host pick it up as usual.

use std::fs::{self, File};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::mpsc::Receiver;

use anyhow::{Context, Result};
use std::collections::HashMap;
use std::time::SystemTime;

use glassdeck_package::{Board, QualifiedId, file_digest};
use glassdeck_proto::{FileTarget, HeldPackage, Message, PutFile};

use crate::director::{SharedDirector, lock};
use crate::indicator::UploadProgress;
use crate::report;
use crate::upstream::Upstream;

/// Pieces waiting for the disk (8 MB) before the connection waits too.
pub const QUEUED_PIECES: usize = 32;

/// The file writer thread for one connection: disk writes and the final flush, which takes seconds
/// for a large file on an SD card, happen here so the receive thread keeps decoding frames. Each file's
/// progress shows on the bottom line, full during the flush.
pub fn write_files(folders: &Folders, pieces: Receiver<PutFile>, upstream: &Upstream, progress: &UploadProgress, director: &SharedDirector) {
    let mut uploads = Uploads::new(folders);
    for put in pieces {
        let fraction = if put.completes() || put.total == 0 { 1.0 } else { put.end() as f32 / put.total as f32 };
        progress.set(Some(fraction));
        let answer = uploads.put(&put);
        if put.completes() || matches!(answer, Some(Message::PutRefused { .. })) {
            progress.set(None);
        }
        if let Some(Message::PutDone { target: FileTarget::Package(file_name) }) = &answer {
            report(lock(director).board_replaced(file_name));
        }
        if let Some(answer) = answer
            && let Err(e) = upstream.send(&answer)
        {
            eprintln!("error: answering {}: {e:#}", put.target);
        }
    }
    uploads.abandon();
    progress.set(None);
}

pub struct Folders {
    pub packages: PathBuf,
}

impl Folders {
    fn place(&self, package: &PackageFile) -> PathBuf {
        self.packages.join(&package.name)
    }

    fn unfinished(&self, package: &PackageFile) -> PathBuf {
        let mut name = package.name.clone();
        name.push_str(".tmp");
        self.packages.join(name)
    }
}

/// Each package file's digest, kept while its size and time stay the same, so a reconnect doesn't
/// read every package again.
#[derive(Default)]
pub struct Digests(HashMap<PathBuf, (u64, SystemTime, u64)>);

impl Digests {
    /// What the packages folder holds, for the host to compare with what it wants there.
    pub fn inventory(&mut self, folders: &Folders) -> Result<Vec<HeldPackage>> {
        let mut held = Vec::new();
        let entries = match fs::read_dir(&folders.packages) {
            Ok(entries) => entries,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(held),
            Err(e) => return Err(e).with_context(|| format!("reading {}", folders.packages.display())),
        };
        for entry in entries {
            let path = entry?.path();
            if !Board::is_file(&path) {
                continue;
            }
            let meta = fs::metadata(&path)?;
            let stamp = (meta.len(), meta.modified()?);
            let digest = match self.0.get(&path) {
                Some(&(len, at, digest)) if (len, at) == stamp => digest,
                _ => {
                    let digest = file_digest(&path)?;
                    self.0.insert(path.clone(), (stamp.0, stamp.1, digest));
                    digest
                }
            };
            let name = path.file_name().and_then(|n| n.to_str()).context("package file names are UTF-8")?.to_owned();
            held.push(HeldPackage { name, digest });
        }
        held.sort_by(|a, b| a.name.cmp(&b.name));
        Ok(held)
    }
}

/// Deletes packages the host's active theme no longer uses. Each name is checked first, so nothing
/// outside the packages folder can go.
pub fn remove_packages(folders: &Folders, names: &[String]) -> Result<()> {
    for name in names {
        let path = folders.place(&PackageFile::parse(name)?);
        match fs::remove_file(&path) {
            Ok(()) => println!("Removed {name}"),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => return Err(e).with_context(|| format!("removing {}", path.display())),
        }
    }
    Ok(())
}

/// A package file name from the host, checked to be `<qualified id>.board`, so it stays inside the
/// packages folder.
#[derive(Clone, Debug, PartialEq, Eq)]
struct PackageFile {
    name: String,
    id: QualifiedId,
}

impl PackageFile {
    fn parse(name: &str) -> Result<Self> {
        Ok(Self { id: Board::check_file_name(name)?, name: name.to_owned() })
    }

    fn of(target: &FileTarget) -> Result<Self, String> {
        let FileTarget::Package(name) = target;
        Self::parse(name).map_err(|e| format!("{e:#}"))
    }

    fn is(&self, target: &FileTarget) -> bool {
        let FileTarget::Package(name) = target;
        *name == self.name
    }

    fn target(&self) -> FileTarget {
        FileTarget::Package(self.name.clone())
    }
}

/// A package file on its way in: its unfinished file, open for the pieces still to come.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Upload<F> {
    file: F,
    package: PackageFile,
    written: u64,
    total: u64,
}

impl<F> Upload<F> {
    fn continues_with(&self, put: &PutFile) -> bool {
        self.package.is(&put.target) && self.written == put.offset && self.total == put.total
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum Phase<F> {
    Idle,
    Receiving(Upload<F>),
    /// Pieces of a file that won't be installed, read until its last piece so the refusal answers it.
    Refusing { reason: String },
}

impl Phase<File> {
    /// A piece that doesn't belong in the open file discards it anyway, so it goes in before step
    /// checks that it belongs.
    fn write_into_open_file(&mut self, data: &[u8]) -> Result<(), String> {
        match self {
            Self::Receiving(upload) => upload.file.write_all(data).map_err(|e| format!("writing package {}: {e}", upload.package.name)),
            Self::Idle | Self::Refusing { .. } => Ok(()),
        }
    }
}

#[derive(Debug)]
enum Event<'a, F> {
    /// A piece at byte 0, already in a new unfinished file, or why it couldn't go in one.
    First { put: &'a PutFile, opened: Result<Upload<F>, String> },
    /// A later piece, after it went into the open unfinished file, if there is one.
    Later { put: &'a PutFile, wrote: Result<(), String> },
    InstallFailed { target: FileTarget, reason: String },
    /// The connection closed.
    Gone,
}

#[derive(Debug, PartialEq, Eq)]
enum Effect<F> {
    /// Close an upload's file and delete it
    Discard(Upload<F>),
    /// Close a restarted upload's old file, whose name its new file now has
    Close(F),
    /// Move the finished file into place and answer `PutDone`
    Install(Upload<F>),
    /// Answer `PutRefused`
    Refuse(FileTarget, String),
}

/// Every move between upload phases goes through here; the test walks the full table.
fn step<F>(phase: Phase<F>, event: Event<'_, F>) -> (Phase<F>, Vec<Effect<F>>) {
    let mut effects = Vec::new();
    match event {
        Event::First { put, opened } => {
            if let Phase::Receiving(old) = phase {
                effects.push(match &opened {
                    Ok(new) if new.package == old.package => Effect::Close(old.file),
                    _ => Effect::Discard(old),
                });
            }
            let phase = match opened {
                Ok(upload) => Phase::Receiving(upload),
                Err(reason) => Phase::Refusing { reason },
            };
            finish(phase, put, effects)
        }
        Event::Later { put, wrote } => {
            let len = put.data.len() as u64;
            let phase = match (phase, wrote) {
                (Phase::Receiving(upload), Err(reason)) => {
                    effects.push(Effect::Discard(upload));
                    Phase::Refusing { reason }
                }
                (Phase::Receiving(upload), Ok(())) if upload.continues_with(put) => Phase::Receiving(Upload { written: upload.written + len, ..upload }),
                (Phase::Receiving(upload), Ok(())) => {
                    let reason = format!("pieces of package {} arrived out of order", upload.package.name);
                    effects.push(Effect::Discard(upload));
                    Phase::Refusing { reason }
                }
                (Phase::Idle, _) => Phase::Refusing { reason: format!("a piece at byte {} arrived with no start", put.offset) },
                (refusing @ Phase::Refusing { .. }, _) => refusing,
            };
            finish(phase, put, effects)
        }
        Event::InstallFailed { target, reason } => (phase, vec![Effect::Refuse(target, reason)]),
        Event::Gone => {
            if let Phase::Receiving(upload) = phase {
                effects.push(Effect::Discard(upload));
            }
            (Phase::Idle, effects)
        }
    }
}

/// The last piece of a file ends its upload: installed if every byte came, refused otherwise.
fn finish<F>(phase: Phase<F>, put: &PutFile, mut effects: Vec<Effect<F>>) -> (Phase<F>, Vec<Effect<F>>) {
    if !put.completes() {
        return (phase, effects);
    }
    match phase {
        Phase::Receiving(upload) if upload.written == upload.total => effects.push(Effect::Install(upload)),
        Phase::Receiving(upload) => {
            let reason = format!("got {} bytes of {}", upload.written, upload.total);
            effects.extend([Effect::Discard(upload), Effect::Refuse(put.target.clone(), reason)]);
        }
        Phase::Refusing { reason } => effects.push(Effect::Refuse(put.target.clone(), reason)),
        Phase::Idle => unreachable!("a piece always leaves an upload receiving or refusing"),
    }
    (Phase::Idle, effects)
}

/// One connection's uploads.
struct Uploads<'a> {
    folders: &'a Folders,
    phase: Phase<File>,
}

impl<'a> Uploads<'a> {
    fn new(folders: &'a Folders) -> Self {
        Self { folders, phase: Phase::Idle }
    }

    /// Writes a piece, and returns the answer when the piece completes its file.
    fn put(&mut self, put: &PutFile) -> Option<Message> {
        let event = match put.offset {
            0 => Event::First { put, opened: self.open(put) },
            _ => Event::Later { put, wrote: self.phase.write_into_open_file(&put.data) },
        };
        self.follow(event)
    }

    /// Deletes an unfinished file, as when the connection drops mid-upload.
    fn abandon(&mut self) {
        self.follow(Event::Gone);
    }

    fn follow(&mut self, event: Event<'_, File>) -> Option<Message> {
        let (next, effects) = step(std::mem::replace(&mut self.phase, Phase::Idle), event);
        self.phase = next;
        let mut answer = None;
        for effect in effects {
            match effect {
                Effect::Discard(upload) => {
                    drop(upload.file);
                    remove_unfinished(&self.folders.unfinished(&upload.package));
                }
                Effect::Close(file) => drop(file),
                Effect::Install(upload) => {
                    let target = upload.package.target();
                    answer = match self.install(upload) {
                        Ok(()) => {
                            println!("Installed {target}");
                            Some(Message::PutDone { target })
                        }
                        Err(e) => self.follow(Event::InstallFailed { target, reason: format!("{e:#}") }),
                    };
                }
                Effect::Refuse(target, reason) => answer = Some(refused(target, reason)),
            }
        }
        answer
    }

    /// A first piece's new unfinished file, holding the piece.
    fn open(&self, put: &PutFile) -> Result<Upload<File>, String> {
        let package = PackageFile::of(&put.target)?;
        let file = create(&self.folders.unfinished(&package), &put.data).map_err(|e| format!("{e:#}"))?;
        Ok(Upload { file, package, written: put.data.len() as u64, total: put.total })
    }

    /// Writes the finished file out, checks it, and moves it into place. A file that fails is deleted.
    fn install(&self, upload: Upload<File>) -> Result<()> {
        let Upload { file, package, .. } = upload;
        let path = self.folders.unfinished(&package);
        let checked = file.sync_all().context("writing it out").and_then(|()| {
            drop(file);
            check_package(&path, &package)
        });
        if let Err(e) = checked {
            remove_unfinished(&path);
            return Err(e);
        }
        let place = self.folders.place(&package);
        if let Err(e) = fs::rename(&path, &place) {
            remove_unfinished(&path);
            return Err(e).with_context(|| format!("installing {}", place.display()));
        }
        Ok(())
    }
}

/// A new file holding `data`; one that can't be written is deleted again.
fn create(path: &Path, data: &[u8]) -> Result<File> {
    if let Some(folder) = path.parent() {
        fs::create_dir_all(folder).with_context(|| format!("creating {}", folder.display()))?;
    }
    let mut file = File::create(path).with_context(|| format!("creating {}", path.display()))?;
    if let Err(e) = file.write_all(data) {
        drop(file);
        remove_unfinished(path);
        return Err(e).with_context(|| format!("writing {}", path.display()));
    }
    Ok(file)
}

/// A complete upload opens as the package its file name says, before it replaces anything.
fn check_package(path: &Path, package: &PackageFile) -> Result<()> {
    let opened = Board::open(path)?;
    anyhow::ensure!(*opened.id() == package.id, "{} holds the package {}", package.name, opened.id());
    Ok(())
}

fn refused(target: FileTarget, reason: String) -> Message {
    eprintln!("Refused {target}: {reason}");
    Message::PutRefused { target, reason }
}

fn remove_unfinished(path: &Path) {
    match fs::remove_file(path) {
        Ok(()) => {}
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
        Err(e) => eprintln!("error: removing the unfinished {}: {e}", path.display()),
    }
}

#[cfg(test)]
mod tests {
    use super::Effect::{Close, Discard, Install, Refuse};
    use super::*;

    const A: &str = "widget.a.b.c.board";
    const C: &str = "widget.c.d.e.board";

    fn piece(name: &str, offset: u64, len: usize, total: u64) -> PutFile {
        PutFile { target: FileTarget::Package(name.into()), offset, total, data: vec![0; len] }
    }

    /// An upload whose open file is called `file`.
    fn upload(file: &'static str, name: &str, written: u64, total: u64) -> Upload<&'static str> {
        Upload { file, package: PackageFile::parse(name).unwrap(), written, total }
    }

    fn receiving(file: &'static str, name: &str, written: u64, total: u64) -> Phase<&'static str> {
        Phase::Receiving(upload(file, name, written, total))
    }

    fn refusing(reason: &str) -> Phase<&'static str> {
        Phase::Refusing { reason: reason.into() }
    }

    fn refuse(name: &str, reason: &str) -> Effect<&'static str> {
        Refuse(FileTarget::Package(name.into()), reason.into())
    }

    const BAD_NAME: &str = "\"../widget.a.b.c.board\" is not <qualified id>.board: \"../widget.a.b.c\" does not start with widget. or background.";

    #[test]
    fn walks_the_whole_transition_table() {
        type Row<'a> = (Phase<&'static str>, Event<'a, &'static str>, Phase<&'static str>, Vec<Effect<&'static str>>);
        let out_of_order = "pieces of package widget.a.b.c.board arrived out of order";
        let no_start = "a piece at byte 4 arrived with no start";
        let pieces = [
            piece(A, 0, 4, 10),
            piece(A, 0, 10, 10),
            piece(A, 0, 0, 0),
            piece(C, 0, 2, 10),
            piece(A, 0, 2, 10),
            piece(A, 4, 4, 10),
            piece(A, 4, 6, 10),
            piece(A, 4, 8, 10),
            piece(A, 6, 2, 10),
            piece(C, 4, 2, 10),
            piece(A, 4, 2, 10),
        ];
        let [a_starts, a_whole, a_empty, c_starts, a_restarts, a_middle, a_end, a_too_long, a_gap, c_later, a_short] = &pieces;
        let first = |put, opened| Event::First { put, opened };
        let later = |put| Event::Later { put, wrote: Ok(()) };
        let table: Vec<Row> = vec![
            (Phase::Idle, first(a_starts, Ok(upload("a", A, 4, 10))), receiving("a", A, 4, 10), vec![]),
            (Phase::Idle, first(a_whole, Ok(upload("a", A, 10, 10))), Phase::Idle, vec![Install(upload("a", A, 10, 10))]),
            (Phase::Idle, first(a_empty, Ok(upload("a", A, 0, 0))), Phase::Idle, vec![Install(upload("a", A, 0, 0))]),
            (Phase::Idle, first(a_starts, Err(BAD_NAME.into())), refusing(BAD_NAME), vec![]),
            (Phase::Idle, first(a_whole, Err("disk full".into())), Phase::Idle, vec![refuse(A, "disk full")]),
            (receiving("a", A, 4, 10), first(a_restarts, Ok(upload("a2", A, 2, 10))), receiving("a2", A, 2, 10), vec![Close("a")]),
            (receiving("a", A, 4, 10), first(c_starts, Ok(upload("c", C, 2, 10))), receiving("c", C, 2, 10), vec![Discard(upload("a", A, 4, 10))]),
            (receiving("a", A, 4, 10), first(a_restarts, Err("disk full".into())), refusing("disk full"), vec![Discard(upload("a", A, 4, 10))]),
            (refusing("full"), first(a_restarts, Ok(upload("a", A, 2, 10))), receiving("a", A, 2, 10), vec![]),
            (Phase::Idle, later(a_middle), refusing(no_start), vec![]),
            (Phase::Idle, later(a_end), Phase::Idle, vec![refuse(A, no_start)]),
            (receiving("a", A, 4, 10), later(a_middle), receiving("a", A, 8, 10), vec![]),
            (receiving("a", A, 4, 10), later(a_end), Phase::Idle, vec![Install(upload("a", A, 10, 10))]),
            (
                receiving("a", A, 4, 10),
                later(a_too_long),
                Phase::Idle,
                vec![Discard(upload("a", A, 12, 10)), refuse(A, "got 12 bytes of 10")],
            ),
            (receiving("a", A, 4, 10), later(a_gap), refusing(out_of_order), vec![Discard(upload("a", A, 4, 10))]),
            (receiving("a", A, 4, 10), later(c_later), refusing(out_of_order), vec![Discard(upload("a", A, 4, 10))]),
            (
                receiving("a", A, 4, 10),
                Event::Later { put: a_short, wrote: Err("disk full".into()) },
                refusing("disk full"),
                vec![Discard(upload("a", A, 4, 10))],
            ),
            (
                receiving("a", A, 4, 10),
                Event::Later { put: a_end, wrote: Err("disk full".into()) },
                Phase::Idle,
                vec![Discard(upload("a", A, 4, 10)), refuse(A, "disk full")],
            ),
            (refusing("full"), later(a_short), refusing("full"), vec![]),
            (refusing("full"), later(a_end), Phase::Idle, vec![refuse(A, "full")]),
            (
                Phase::Idle,
                Event::InstallFailed { target: FileTarget::Package(A.into()), reason: "it holds another".into() },
                Phase::Idle,
                vec![refuse(A, "it holds another")],
            ),
            (receiving("a", A, 4, 10), Event::Gone, Phase::Idle, vec![Discard(upload("a", A, 4, 10))]),
            (Phase::Idle, Event::Gone, Phase::Idle, vec![]),
            (refusing("full"), Event::Gone, Phase::Idle, vec![]),
        ];
        for (from, event, phase, effects) in table {
            let label = format!("from {from:?} on {event:?}");
            assert_eq!(step(from, event), (phase, effects), "{label}");
        }
    }

    #[test]
    fn only_package_ids_with_the_deck_extension() {
        assert!(PackageFile::parse("background.com.wallpaperengine.1.board").is_ok());
        for bad in ["", ".board", "widget.a/b.c.d.board", "widget.a\\b.c.d.board", "..", "c:widget.a.b.c.board", "widget.a.b.c.board.tmp", "widget.a.b.c.mp4", "nodot.board", "a.b.c.board"] {
            assert!(PackageFile::parse(bad).is_err(), "{bad:?}");
        }
    }

    #[test]
    fn a_bad_first_piece_says_why() {
        assert_eq!(PackageFile::of(&FileTarget::Package("../widget.a.b.c.board".into())).unwrap_err(), BAD_NAME);
        assert_eq!(PackageFile::of(&FileTarget::Package("widget.a.b.c.boardbg".into())).unwrap_err(), "\"widget.a.b.c.boardbg\" does not end in .board");
    }

    #[test]
    fn a_complete_upload_must_open_as_its_package_and_an_abandoned_one_is_removed() {
        let root = std::env::temp_dir().join(format!("glassdeck-put-{}", std::process::id()));
        let folders = Folders { packages: root.join("packages") };
        let mut uploads = Uploads::new(&folders);
        let target = FileTarget::Package(A.into());
        let answer = uploads.put(&PutFile { target: target.clone(), offset: 0, total: 4, data: b"junk".to_vec() });
        assert!(matches!(answer, Some(Message::PutRefused { .. })), "{answer:?}");
        assert!(!folders.packages.join(A).exists());
        assert!(!folders.packages.join("widget.a.b.c.board.tmp").exists());

        assert_eq!(uploads.put(&PutFile { target, offset: 0, total: 10, data: vec![1; 4] }), None);
        assert!(folders.packages.join("widget.a.b.c.board.tmp").exists());
        uploads.abandon();
        assert!(!folders.packages.join("widget.a.b.c.board.tmp").exists());
        fs::remove_dir_all(&root).unwrap();
    }
}
