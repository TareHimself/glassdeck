//! glassdeckd's copies of the active theme's packages, and nothing else. The app keeps the library;
//! these copies let glassdeckd run host sides and restore at login without it. Each package has its
//! `.deck`, for its host side, and the `.board` the keyboard gets. The board's digest is kept too, so
//! the keyboard is sent only what it lacks.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::thread::ScopedJoinHandle;
use std::time::UNIX_EPOCH;

use anyhow::{Context, Result, ensure};
use glassdeck_api::PushedPackage;
use glassdeck_package::{Board, Deck, PackageError, QualifiedId, file_digest};
use serde::{Deserialize, Serialize};

use crate::error::broken_package;

const RECORD: &str = "packages.json";
const BOARDS: &str = "keyboard";

/// Where a copy came from, so pushing the same file again doesn't copy it again.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct Source {
    path: PathBuf,
    len: u64,
    modified_ms: u128,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
struct Held {
    deck: Source,
    board: Source,
    /// As the keyboard reports it
    board_digest: u64,
}

/// Which copy of a package was applied.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AppliedCopy {
    pub content_hash: String,
    pub board_digest: u64,
}

pub struct ActivePackages {
    folder: PathBuf,
    held: BTreeMap<QualifiedId, Held>,
    /// Each held deck's, worked out when it's opened or taken in
    content_hashes: BTreeMap<QualifiedId, String>,
}

impl ActivePackages {
    pub fn open(folder: PathBuf) -> Result<Self> {
        fs::create_dir_all(folder.join(BOARDS)).with_context(|| format!("creating {}", folder.display()))?;
        let record = folder.join(RECORD);
        let held = match fs::read_to_string(&record) {
            Ok(text) => serde_json::from_str(&text).with_context(|| format!("parsing {}", record.display()))?,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => BTreeMap::new(),
            Err(e) => return Err(e).with_context(|| format!("reading {}", record.display())),
        };
        let mut active = Self { folder, held, content_hashes: BTreeMap::new() };
        for id in active.held.keys().cloned().collect::<Vec<_>>() {
            match active.hash_deck(&id) {
                Ok(hash) => {
                    active.content_hashes.insert(id, hash);
                }
                Err(e) => eprintln!("error: working out the content hash of {id}, so it has to be applied again: {e:#}"),
            }
        }
        Ok(active)
    }

    fn hash_deck(&self, id: &QualifiedId) -> Result<String> {
        Ok(Deck::open(&self.places(id).0)?.content_hash()?)
    }

    pub fn folder(&self) -> &Path {
        &self.folder
    }

    /// Where `id`'s copies are kept.
    fn places(&self, id: &QualifiedId) -> (PathBuf, PathBuf) {
        (self.folder.join(Deck::file_name(id)), self.folder.join(BOARDS).join(Board::file_name(id)))
    }

    /// The board to upload for `id`, and its digest.
    pub fn board(&self, id: &QualifiedId) -> Option<(PathBuf, u64)> {
        let held = self.held.get(id)?;
        Some((self.places(id).1, held.board_digest))
    }

    /// Which copies of `ids` are held now. One whose deck couldn't be read is left out.
    pub fn copies(&self, ids: &BTreeSet<QualifiedId>) -> BTreeMap<QualifiedId, AppliedCopy> {
        let copy = |id: &QualifiedId| {
            let (content_hash, held) = (self.content_hashes.get(id)?.clone(), self.held.get(id)?);
            Some((id.clone(), AppliedCopy { content_hash, board_digest: held.board_digest }))
        };
        ids.iter().filter_map(copy).collect()
    }

    /// Whether the keyboard can be given `id`: its board is recorded, and opens.
    pub fn check_board(&self, id: &QualifiedId) -> Result<()> {
        let (path, _) = self.board(id).context("glassdeckd holds no board for it")?;
        let board = Board::open(&path)?;
        ensure!(*board.id() == *id, "its board holds {}", board.id());
        Ok(())
    }

    /// Copies `pushed`'s files in as `id`, unless the same ones are already held. The copies are what's
    /// checked, as the files can change at any time.
    pub fn take_in(&mut self, id: &QualifiedId, pushed: &PushedPackage) -> Result<()> {
        let (deck_path, board_path) = (Path::new(&pushed.deck), Path::new(&pushed.board));
        let refused = |e: anyhow::Error| broken_package(id.as_str(), format!("{e:#}"));
        let (deck, board) = (source_of(deck_path).map_err(refused)?, source_of(board_path).map_err(refused)?);
        let (held_deck, held_board) = self.places(id);
        let same = self.held.get(id).is_some_and(|held| held.deck == deck && held.board == board);
        let hashed = self.content_hashes.contains_key(id);
        if same && hashed && held_deck.is_file() && self.check_board(id).is_ok() {
            return Ok(());
        }

        let (new_deck, new_board) = (Staged::copy(deck_path, &held_deck)?, Staged::copy(board_path, &held_board)?);
        let (content_hash, board_digest) = checked_hashes(id, (deck_path, &new_deck.0), (board_path, &new_board.0))?;
        // Without a record, a pair that's only half moved is never used
        self.content_hashes.remove(id);
        if self.held.remove(id).is_some() {
            self.save()?;
        }
        new_board.move_to(&held_board)?;
        new_deck.move_to(&held_deck)?;
        println!("Active: took in {id} from {}", deck_path.display());
        self.held.insert(id.clone(), Held { deck, board, board_digest });
        self.content_hashes.insert(id.clone(), content_hash);
        self.save()
    }

    /// Drops every copy the active theme doesn't use.
    pub fn keep_only(&mut self, used: &BTreeSet<QualifiedId>) -> Result<()> {
        let unused: Vec<QualifiedId> = self.held.keys().filter(|id| !used.contains(*id)).cloned().collect();
        for id in unused {
            let (deck, board) = self.places(&id);
            for path in [deck, board] {
                match fs::remove_file(&path) {
                    Ok(()) => {}
                    Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
                    Err(e) => return Err(e).with_context(|| format!("removing {}", path.display())),
                }
            }
            self.held.remove(&id);
            self.content_hashes.remove(&id);
            println!("Active: dropped {id}");
        }
        self.save()
    }

    fn save(&self) -> Result<()> {
        Ok(glassdeck_paths::write_atomically(&self.folder.join(RECORD), &serde_json::to_vec_pretty(&self.held)?)?)
    }
}

fn source_of(path: &Path) -> Result<Source> {
    let meta = fs::metadata(path).with_context(|| format!("reading {}", path.display()))?;
    let modified_ms = meta.modified()?.duration_since(UNIX_EPOCH).unwrap_or_default().as_millis();
    let path = fs::canonicalize(path).with_context(|| format!("finding {}", path.display()))?;
    Ok(Source { path, len: meta.len(), modified_ms })
}

/// `check_pair`, then the deck's content hash and the board's digest. Each reads a whole file, a video's
/// hundreds of MB, so the three run at once.
fn checked_hashes(id: &QualifiedId, deck: (&Path, &Path), board: (&Path, &Path)) -> Result<(String, u64)> {
    let (checked, content_hash, board_digest) = std::thread::scope(|s| {
        let checked = s.spawn(|| check_pair(id, deck, board));
        let content_hash = s.spawn(|| -> Result<String> { Ok(Deck::open(deck.1)?.content_hash()?) });
        let board_digest = file_digest(board.1);
        (joined(checked), joined(content_hash), board_digest)
    });
    checked?;
    Ok((content_hash?, board_digest?))
}

fn joined<T>(thread: ScopedJoinHandle<'_, T>) -> T {
    thread.join().unwrap_or_else(|panic| std::panic::resume_unwind(panic))
}

/// Checks that copies of a pushed deck and board are both `id`'s, and that the board was made from the
/// deck. Each comes after the path it was copied from, for errors.
fn check_pair(id: &QualifiedId, (deck_path, deck): (&Path, &Path), (board_path, board): (&Path, &Path)) -> Result<()> {
    let refused = |path: &Path, e: &PackageError| broken_package(id.as_str(), format!("{}: {}", path.display(), e.problem));
    let deck = Deck::open(deck).map_err(|e| refused(deck_path, &e))?;
    let board = Board::open(board).map_err(|e| refused(board_path, &e))?;
    for (path, holds) in [(deck_path, deck.id()), (board_path, board.id())] {
        if holds != id {
            return Err(broken_package(id.as_str(), format!("{} holds {holds}, not {id}", path.display())));
        }
    }
    if !board.was_made_from(&deck)? {
        return Err(broken_package(id.as_str(), format!("{} wasn't made from {}", board_path.display(), deck_path.display())));
    }
    Ok(())
}

/// A copy that isn't in place yet, deleted when dropped unless it's moved there.
struct Staged(PathBuf);

impl Staged {
    /// Copies `from` beside `to`, where it will go.
    fn copy(from: &Path, to: &Path) -> Result<Self> {
        let staged = Self(to.with_extension("tmp"));
        fs::copy(from, &staged.0).with_context(|| format!("copying {} to {}", from.display(), staged.0.display()))?;
        Ok(staged)
    }

    fn move_to(self, to: &Path) -> Result<()> {
        fs::rename(&self.0, to).with_context(|| format!("moving {} into place", to.display()))
    }
}

impl Drop for Staged {
    fn drop(&mut self) {
        if let Err(e) = fs::remove_file(&self.0)
            && e.kind() != std::io::ErrorKind::NotFound
        {
            eprintln!("error: removing {}: {e}", self.0.display());
        }
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// A widget's deck and the board made from it.
    pub(crate) fn widget(folder: &Path, name: &str, script: &str) -> PushedPackage {
        let source = folder.join(name);
        fs::create_dir_all(&source).unwrap();
        let deck = r#"{ "format": 1, "api": "0.3.0", "id": "local.user.clock", "title": "Clock", "version": "1.0.0", "type": "widget", "details": { "format": 1, "size": { "w": 64, "h": 32 } } }"#;
        fs::write(source.join("manifest.json"), deck).unwrap();
        fs::write(source.join("keyboard.luau"), script).unwrap();
        let (deck, board) = (folder.join(format!("{name}.deck")), folder.join(format!("{name}.board")));
        glassdeck_package::pack_folder(&source, &deck).unwrap().write_board(&board, glassdeck_package::NothingToCompile, glassdeck_package::BoardPictures::AsTheyAre).unwrap();
        let path = |path: PathBuf| path.to_string_lossy().into_owned();
        PushedPackage { deck: path(deck), board: path(board) }
    }

    #[test]
    fn it_takes_in_a_deck_with_the_board_made_from_it() {
        let folder = std::env::temp_dir().join(format!("glassdeckd-active-{}", std::process::id()));
        let _ = fs::remove_dir_all(&folder);
        let (first, second) = (widget(&folder, "first", "return 1"), widget(&folder, "second", "return 2"));
        let mut active = ActivePackages::open(folder.join("active")).unwrap();
        let parsed = QualifiedId::parse("widget.local.user.clock").unwrap();
        let id = &parsed;
        let other = QualifiedId::parse("widget.local.user.other").unwrap();

        let refused = [
            (id, PushedPackage { deck: first.deck.clone(), board: second.board.clone() }, "wasn't made from"),
            (id, PushedPackage { deck: first.board.clone(), board: first.board.clone() }, "this is a .board"),
            (id, PushedPackage { deck: first.deck.clone(), board: first.deck.clone() }, "this is a .deck"),
            (&other, first.clone(), "not widget.local.user.other"),
        ];
        for (id, pushed, why) in refused {
            let error = format!("{:#}", active.take_in(id, &pushed).unwrap_err());
            assert!(error.contains(why), "{error}");
            assert!(active.board(&parsed).is_none());
            assert_eq!(files(&folder.join("active")), ["keyboard"], "nothing is left behind");
            assert!(files(&folder.join("active").join(BOARDS)).is_empty());
        }

        active.take_in(id, &first).unwrap();
        let (board, digest) = active.board(&parsed).unwrap();
        assert_eq!(fs::read(&board).unwrap(), fs::read(&first.board).unwrap());
        active.take_in(id, &second).unwrap();
        assert_ne!(active.board(&parsed).unwrap().1, digest);

        let mixed = PushedPackage { deck: first.deck.clone(), board: second.board.clone() };
        assert!(active.take_in(id, &mixed).is_err());
        assert_eq!(fs::read(&board).unwrap(), fs::read(&second.board).unwrap(), "a refused pair changes nothing");
        active.check_board(&parsed).unwrap();

        fs::write(&board, "cut off").unwrap();
        assert!(active.check_board(&parsed).is_err());
        active.take_in(id, &second).unwrap();
        active.check_board(&parsed).unwrap();

        let mut reopened = ActivePackages::open(folder.join("active")).unwrap();
        assert_eq!(reopened.board(&parsed), active.board(&parsed));
        reopened.keep_only(&BTreeSet::new()).unwrap();
        assert!(reopened.board(&parsed).is_none() && !board.exists() && !folder.join("active").join(Deck::file_name(&parsed)).exists());
        fs::remove_dir_all(&folder).unwrap();
    }

    #[test]
    fn a_pair_thats_only_half_moved_isnt_used() {
        let folder = std::env::temp_dir().join(format!("glassdeckd-half-moved-{}", std::process::id()));
        let _ = fs::remove_dir_all(&folder);
        let (first, second) = (widget(&folder, "first", "return 1"), widget(&folder, "second", "return 2"));
        let mut active = ActivePackages::open(folder.join("active")).unwrap();
        let parsed = QualifiedId::parse("widget.local.user.clock").unwrap();
        let id = &parsed;
        active.take_in(id, &first).unwrap();

        // A folder in the deck's place can't be replaced by a file, so the deck's move fails.
        let deck = folder.join("active").join(Deck::file_name(&parsed));
        fs::remove_file(&deck).unwrap();
        fs::create_dir(&deck).unwrap();
        fs::write(deck.join("in the way"), "").unwrap();
        assert!(active.take_in(id, &second).is_err());
        assert!(active.check_board(&parsed).is_err());
        assert!(ActivePackages::open(folder.join("active")).unwrap().check_board(&parsed).is_err());

        fs::remove_dir_all(&deck).unwrap();
        active.take_in(id, &first).unwrap();
        active.check_board(&parsed).unwrap();
        fs::remove_dir_all(&folder).unwrap();
    }

    #[test]
    fn it_knows_each_copys_content_hash_and_takes_in_one_it_couldnt_read_again() {
        let folder = std::env::temp_dir().join(format!("glassdeckd-content-{}", std::process::id()));
        let _ = fs::remove_dir_all(&folder);
        let (first, second) = (widget(&folder, "first", "return 1"), widget(&folder, "second", "return 2"));
        let hash = |name: &str| glassdeck_package::content_hash(&folder.join(name)).unwrap();
        let id = &QualifiedId::parse("widget.local.user.clock").unwrap();
        let ids = BTreeSet::from([id.clone(), QualifiedId::parse("widget.local.user.other").unwrap()]);
        let mut active = ActivePackages::open(folder.join("active")).unwrap();
        assert!(active.copies(&ids).is_empty());

        for (pushed, name) in [(&first, "first"), (&second, "second")] {
            active.take_in(id, pushed).unwrap();
            let copies = active.copies(&ids);
            assert_eq!((copies.len(), &copies[id].content_hash), (1, &hash(name)));
            assert_eq!(copies[id].board_digest, file_digest(Path::new(&pushed.board)).unwrap());
            assert_eq!(ActivePackages::open(folder.join("active")).unwrap().copies(&ids), copies, "after a restart");
        }
        assert!(active.copies(&BTreeSet::new()).is_empty(), "only the ones that were asked for");

        fs::write(folder.join("active").join(format!("{id}.deck")), "cut off").unwrap();
        let mut reopened = ActivePackages::open(folder.join("active")).unwrap();
        assert!(reopened.copies(&ids).is_empty());
        reopened.take_in(id, &second).unwrap();
        assert_eq!(reopened.copies(&ids)[id].content_hash, hash("second"));
        reopened.keep_only(&BTreeSet::new()).unwrap();
        assert!(reopened.copies(&ids).is_empty());
        fs::remove_dir_all(&folder).unwrap();
    }

    fn files(folder: &Path) -> Vec<String> {
        fs::read_dir(folder).unwrap().map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned()).collect()
    }
}
