//! glassdeckd's copies of the active theme's packages, and nothing else. The app keeps the library;
//! these copies let glassdeckd run host sides and restore at login without it. Each package has its
//! `.deck`, for its host side, and the `.board` the keyboard gets. The board's digest is kept too, so
//! the keyboard is sent only what it lacks.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

use anyhow::{Context, Result};
use glassdeck_api::PushedPackage;
use glassdeck_package::{Board, Deck, Manifest, QualifiedId, file_digest};
use serde::{Deserialize, Serialize};

use crate::error::bad_request;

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

pub struct ActivePackages {
    folder: PathBuf,
    held: BTreeMap<String, Held>,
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
        Ok(Self { folder, held })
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
        let held = self.held.get(id.as_str())?;
        Some((self.places(id).1, held.board_digest))
    }

    /// Copies `pushed`'s files in as `id`, unless the same ones are already held.
    pub fn take_in(&mut self, id: &str, pushed: &PushedPackage) -> Result<()> {
        let (deck_path, board_path) = (Path::new(&pushed.deck), Path::new(&pushed.board));
        let refused = |e: anyhow::Error| bad_request(format!("{e:#}"));
        let deck = Deck::open(deck_path).map_err(refused)?;
        let board = Board::open(board_path).map_err(refused)?;
        let id = QualifiedId::parse(id).map_err(refused)?;
        for (path, holds) in [(deck_path, deck.id()), (board_path, board.id())] {
            if *holds != id {
                return Err(bad_request(format!("{} holds {holds}, not {id}", path.display())));
            }
        }
        if made_from(deck.manifest()) != made_from(board.manifest()) {
            return Err(bad_request(format!("{} wasn't made from {}", board_path.display(), deck_path.display())));
        }
        drop((deck, board));

        let (held_deck, held_board) = self.places(&id);
        let (deck, board) = (source_of(deck_path)?, source_of(board_path)?);
        let same = self.held.get(id.as_str()).is_some_and(|held| held.deck == deck && held.board == board);
        if same && held_deck.is_file() && held_board.is_file() {
            return Ok(());
        }
        copy_into_place(deck_path, &held_deck)?;
        copy_into_place(board_path, &held_board)?;
        let board_digest = file_digest(&held_board)?;
        println!("Active: took in {id} from {}", deck_path.display());
        self.held.insert(id.to_string(), Held { deck, board, board_digest });
        self.save()
    }

    /// Drops every copy the active theme doesn't use.
    pub fn keep_only(&mut self, used: &BTreeSet<String>) -> Result<()> {
        let unused: Vec<String> = self.held.keys().filter(|id| !used.contains(*id)).cloned().collect();
        for id in unused {
            let (deck, board) = self.places(&QualifiedId::parse(&id)?);
            for path in [deck, board] {
                match fs::remove_file(&path) {
                    Ok(()) => {}
                    Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
                    Err(e) => return Err(e).with_context(|| format!("removing {}", path.display())),
                }
            }
            self.held.remove(&id);
            println!("Active: dropped {id}");
        }
        self.save()
    }

    fn save(&self) -> Result<()> {
        let record = self.folder.join(RECORD);
        let staging = record.with_extension("json.tmp");
        fs::write(&staging, serde_json::to_vec_pretty(&self.held)?).with_context(|| format!("writing {}", staging.display()))?;
        fs::rename(&staging, &record).with_context(|| format!("moving {} into place", record.display()))
    }
}

/// What a deck and the board made from it both say.
fn made_from<C>(manifest: &Manifest<C>) -> (&glassdeck_package::Version, &glassdeck_package::Origin) {
    (&manifest.version, &manifest.origin)
}

fn source_of(path: &Path) -> Result<Source> {
    let meta = fs::metadata(path).with_context(|| format!("reading {}", path.display()))?;
    let modified_ms = meta.modified()?.duration_since(UNIX_EPOCH).unwrap_or_default().as_millis();
    let path = fs::canonicalize(path).with_context(|| format!("finding {}", path.display()))?;
    Ok(Source { path, len: meta.len(), modified_ms })
}

fn copy_into_place(from: &Path, to: &Path) -> Result<()> {
    if fs::canonicalize(from).ok() == fs::canonicalize(to).ok() && to.exists() {
        return Ok(());
    }
    let staging = to.with_extension("tmp");
    fs::copy(from, &staging).with_context(|| format!("copying {} to {}", from.display(), staging.display()))?;
    fs::rename(&staging, to).with_context(|| format!("moving {} into place", to.display()))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A widget's deck and the board made from it.
    fn widget(folder: &Path, name: &str, script: &str) -> PushedPackage {
        let source = folder.join(name);
        fs::create_dir_all(&source).unwrap();
        let deck = r#"{ "id": "local.user.clock", "title": "Clock", "version": "1.0.0", "type": "widget", "details": { "size": { "w": 64, "h": 32 } } }"#;
        fs::write(source.join("deck.json"), deck).unwrap();
        fs::write(source.join("keyboard.luau"), script).unwrap();
        let (deck, board) = (folder.join(format!("{name}.deck")), folder.join(format!("{name}.board")));
        glassdeck_package::pack_folder(&source, &deck).unwrap().write_board(&board, |_| unreachable!("it's a widget")).unwrap();
        let path = |path: PathBuf| path.to_string_lossy().into_owned();
        PushedPackage { deck: path(deck), board: path(board) }
    }

    #[test]
    fn it_takes_in_a_deck_with_the_board_made_from_it() {
        let folder = std::env::temp_dir().join(format!("glassdeckd-active-{}", std::process::id()));
        let _ = fs::remove_dir_all(&folder);
        let (first, second) = (widget(&folder, "first", "return 1"), widget(&folder, "second", "return 2"));
        let mut active = ActivePackages::open(folder.join("active")).unwrap();
        let id = "widget.local.user.clock";
        let parsed = QualifiedId::parse(id).unwrap();

        let refused = [
            (id, PushedPackage { deck: first.deck.clone(), board: second.board.clone() }, "wasn't made from"),
            (id, PushedPackage { deck: first.board.clone(), board: first.board.clone() }, "the format"),
            (id, PushedPackage { deck: first.deck.clone(), board: first.deck.clone() }, "the format"),
            ("widget.local.user.other", first.clone(), "not widget.local.user.other"),
        ];
        for (id, pushed, why) in refused {
            let error = format!("{:#}", active.take_in(id, &pushed).unwrap_err());
            assert!(error.contains(why), "{error}");
            assert!(active.board(&parsed).is_none());
        }

        active.take_in(id, &first).unwrap();
        let (board, digest) = active.board(&parsed).unwrap();
        assert_eq!(fs::read(&board).unwrap(), fs::read(&first.board).unwrap());
        active.take_in(id, &second).unwrap();
        assert_ne!(active.board(&parsed).unwrap().1, digest);

        let mut reopened = ActivePackages::open(folder.join("active")).unwrap();
        assert_eq!(reopened.board(&parsed), active.board(&parsed));
        reopened.keep_only(&BTreeSet::new()).unwrap();
        assert!(reopened.board(&parsed).is_none() && !board.exists() && !folder.join("active").join(Deck::file_name(&parsed)).exists());
        fs::remove_dir_all(&folder).unwrap();
    }
}
