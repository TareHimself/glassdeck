//! Puts new packages and layers in the library, all or none, even if Glassdeck stops halfway.
//!
//! In the `importing` folder, `new` has what goes in, `old` gets what it replaces, and `moves.json` is there
//! while the library may be half changed. It becomes `undone.json` once a stopped import is undone, and then
//! `new` has what was in the library since, which could have edits by the user.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use anyhow::{Context, Result, anyhow, ensure};
use serde::{Deserialize, Serialize};

use crate::check::project::sorted_paths;

const FORMAT: u32 = 1;
/// How long to wait for a file that is in use
const PATIENCE: Duration = Duration::from_secs(2);
const RETRY_EVERY: Duration = Duration::from_millis(20);

/// One item's way into the library.
#[derive(Serialize, Deserialize)]
pub struct Move {
    pub id: String,
    pub new: PathBuf,
    pub place: PathBuf,
    /// Where what is in `place` goes
    pub old: PathBuf,
}

#[derive(Serialize, Deserialize)]
struct Moves {
    format: u32,
    moves: Vec<Move>,
}

pub fn new_folder(importing: &Path) -> PathBuf {
    importing.join("new")
}

pub fn old_folder(importing: &Path) -> PathBuf {
    importing.join("old")
}

fn moves_file(importing: &Path) -> PathBuf {
    importing.join("moves.json")
}

fn undone_file(importing: &Path) -> PathBuf {
    importing.join("undone.json")
}

/// Makes every one of `moves` and then runs `finish`, or leaves the library as it was.
pub fn swap(importing: &Path, moves: Vec<Move>, finish: impl FnOnce() -> Result<()>) -> Result<()> {
    let moves = Moves { format: FORMAT, moves };
    write_moves(importing, &moves)?;
    let swapped = put_in_place(&moves.moves).and_then(|()| finish()).and_then(|()| forget_moves(importing));
    let Err(why) = swapped else { return Ok(()) };
    match undo(&moves.moves).and_then(|()| forget_moves(importing)) {
        Ok(()) => Err(why.context("nothing was imported, and the library isn't changed")),
        Err(e) => Err(why.context(format!("the import failed halfway, and restoring the library failed too ({e:#}). Glassdeck tries again when it next starts"))),
    }
}

/// Puts the library back if an import stopped halfway. What this takes out of it, and what finished imports
/// replaced, goes to the Recycle Bin.
pub fn settle(importing: &Path) -> Result<()> {
    if !importing.exists() {
        return Ok(());
    }
    let (stopped, undone) = (moves_file(importing), undone_file(importing));
    if let Some(moves) = read_moves(&stopped)? {
        undo(&moves)?;
        fs::rename(&stopped, &undone).with_context(|| format!("renaming {}", stopped.display()))?;
    }
    for Move { new, .. } in read_moves(&undone)?.unwrap_or_default() {
        recycle(&new)?;
    }
    let old = old_folder(importing);
    if old.is_dir() {
        sorted_paths(&old)?.iter().try_for_each(|replaced| recycle(replaced))?;
    }
    fs::remove_dir_all(importing).with_context(|| format!("deleting {}", importing.display()))
}

fn read_moves(file: &Path) -> Result<Option<Vec<Move>>> {
    if !file.is_file() {
        return Ok(None);
    }
    let reading = || format!("reading {}", file.display());
    let moves: Moves = serde_json::from_slice(&fs::read(file).with_context(reading)?).with_context(reading)?;
    ensure!(moves.format == FORMAT, "{} has the format {}, not {FORMAT}", file.display(), moves.format);
    Ok(Some(moves.moves))
}

fn recycle(path: &Path) -> Result<()> {
    if path.exists() {
        trash::delete(path).with_context(|| format!("moving {} to the Recycle Bin", path.display()))?;
    }
    Ok(())
}

/// It has to be on the disk before the first move, as the PC could stop at any time.
fn write_moves(importing: &Path, moves: &Moves) -> Result<()> {
    let file = moves_file(importing);
    let text = serde_json::to_vec(moves).context("saving the list of folders that the import moves")?;
    glassdeck_paths::write_atomically(&file, &text)?;
    fs::File::options().write(true).open(&file).and_then(|file| file.sync_all()).with_context(|| format!("saving {}", file.display()))
}

fn forget_moves(importing: &Path) -> Result<()> {
    let file = moves_file(importing);
    fs::remove_file(&file).with_context(|| format!("deleting {}", file.display()))
}

fn put_in_place(moves: &[Move]) -> Result<()> {
    let until = Instant::now() + PATIENCE;
    for Move { id, new, place, old } in moves {
        if place.exists() {
            rename_once_free(place, old, until).map_err(|e| stopped_by(id, e))?;
        }
        rename_once_free(new, place, until).map_err(|e| stopped_by(id, e))?;
    }
    Ok(())
}

/// Goes by which files are there, so it also works after a stop at any point, one of its own too.
fn undo(moves: &[Move]) -> Result<()> {
    let until = Instant::now() + PATIENCE;
    for Move { new, place, old, .. } in moves.iter().rev() {
        let putting_back = || format!("restoring {}", place.display());
        if place.exists() && !new.exists() {
            rename_once_free(place, new, until).with_context(putting_back)?;
        }
        if old.exists() {
            rename_once_free(old, place, until).with_context(putting_back)?;
        }
    }
    Ok(())
}

fn rename_once_free(from: &Path, to: &Path, until: Instant) -> io::Result<()> {
    if let Some(folder) = to.parent() {
        fs::create_dir_all(folder)?;
    }
    loop {
        match fs::rename(from, to) {
            Err(e) if is_in_use(&e) && Instant::now() < until => std::thread::sleep(RETRY_EVERY),
            result => return result,
        }
    }
}

/// Windows answers "access denied" for a folder with an open file in it.
fn is_in_use(error: &io::Error) -> bool {
    const ACCESS_DENIED: i32 = 5;
    const SHARING_VIOLATION: i32 = 32;
    const LOCK_VIOLATION: i32 = 33;
    matches!(error.raw_os_error(), Some(ACCESS_DENIED | SHARING_VIOLATION | LOCK_VIOLATION))
}

fn stopped_by(id: &str, error: io::Error) -> anyhow::Error {
    if is_in_use(&error) { anyhow!("a file of {id} is in use by a program, so it can't be replaced. Close it, then import again") } else { anyhow::Error::from(error).context(format!("replacing {id}")) }
}
