//! The packages the keyboard doesn't run any more. The host is told when one is blocked here, and tells
//! us about the ones it has blocked.

use std::path::Path;
use std::sync::{Arc, Mutex, MutexGuard};

use glassdeck_package::{BlockList, Blocked, Board, Unpromised};
use glassdeck_proto::{BlockedPackage, Message};

use crate::upstream::Upstream;

/// In the keyboard's state folder
const BLOCKED_FILE: &str = "blocked.json";

pub struct BlockedPackages {
    list: Mutex<BlockList>,
    upstream: Arc<Upstream>,
}

impl BlockedPackages {
    pub fn open(state: &Path, upstream: Arc<Upstream>) -> Self {
        let file = state.join(BLOCKED_FILE);
        let list = BlockList::open(&file).unwrap_or_else(|e| {
            eprintln!("error: forgetting which packages are blocked: {e:#}");
            BlockList::empty(file)
        });
        Self { list: Mutex::new(list), upstream }
    }

    /// Why `board` isn't run, if it's blocked.
    pub fn error(&self, board: &Board) -> Option<String> {
        self.lock().find(board.id(), board.deck_digest()).map(|blocked| blocked.error.clone())
    }

    /// Blocks a package that crashed, and tells the host. Returns whether it wasn't blocked already.
    pub fn crashed(&self, package: &Unpromised, error: &str) -> bool {
        println!("Blocked: {} was made for API {}, and crashed: {error}", package.package, package.made_for);
        let added = self.add([package.crashed(error)]);
        // With no host connected, it's told on the next connect.
        if added && let Err(e) = self.upstream.send(&self.message()) {
            eprintln!("Blocked: the host isn't told yet: {e:#}");
        }
        added
    }

    /// Adds what the host has blocked, and returns whether any are new.
    pub fn heard(&self, packages: &[BlockedPackage]) -> bool {
        let known = packages.iter().filter_map(|wire| {
            Blocked::from_wire(wire).inspect_err(|e| eprintln!("error: a package the host blocked, {}: {e:#}", wire.package)).ok()
        });
        self.add(known.collect::<Vec<_>>())
    }

    pub fn message(&self) -> Message {
        Message::Blocked { packages: self.lock().all().iter().map(Blocked::to_wire).collect() }
    }

    fn add(&self, blocked: impl IntoIterator<Item = Blocked>) -> bool {
        let mut list = self.lock();
        let mut added = false;
        for blocked in blocked {
            added |= list.add(blocked);
        }
        if added && let Err(e) = list.save() {
            eprintln!("error: saving which packages are blocked, so they'd be tried again after a restart: {e:#}");
        }
        added
    }

    fn lock(&self) -> MutexGuard<'_, BlockList> {
        self.list.lock().expect("blocked packages poisoned")
    }
}
