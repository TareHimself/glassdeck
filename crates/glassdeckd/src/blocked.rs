//! The packages glassdeckd doesn't run any more, whether they crashed here or on the keyboard.

use std::path::PathBuf;
use std::sync::{Mutex, MutexGuard};

use glassdeck_api::BlockedPackage;
use glassdeck_package::{BlockList, Blocked, Unpromised};

type OnBlocked = Box<dyn Fn(&[Blocked]) + Send + Sync>;

pub struct BlockedPackages {
    list: Mutex<BlockList>,
    /// Told of every blocked package whenever another one is
    changed: OnBlocked,
}

impl BlockedPackages {
    pub fn open(file: PathBuf, changed: impl Fn(&[Blocked]) + Send + Sync + 'static) -> Self {
        let list = BlockList::open(&file).unwrap_or_else(|e| {
            eprintln!("error: couldn't read the list of blocked packages, so none are blocked: {e:#}");
            BlockList::empty(file)
        });
        Self { list: Mutex::new(list), changed: Box::new(changed) }
    }

    pub fn all(&self) -> Vec<Blocked> {
        self.lock().all()
    }

    pub fn is_blocked(&self, package: &Unpromised) -> bool {
        self.lock().find(&package.package, &package.deck).is_some()
    }

    /// Blocks a package that crashed. Returns whether it wasn't blocked already.
    pub fn crashed(&self, package: &Unpromised, error: &str) -> bool {
        let all = {
            let mut list = self.lock();
            if !list.add(package.crashed(error)) {
                return false;
            }
            if let Err(e) = list.save() {
                eprintln!("error: saving which packages are blocked: {e:#}; they run again after a restart");
            }
            list.all()
        };
        println!("Blocked: {}, made for API {}, crashed: {error}", package.package, package.made_for);
        (self.changed)(&all);
        true
    }

    fn lock(&self) -> MutexGuard<'_, BlockList> {
        self.list.lock().expect("blocked packages poisoned")
    }
}

/// As the API carries it.
pub fn to_api(blocked: &Blocked) -> BlockedPackage {
    let Blocked { package, deck, made_for, crashed_on, error } = blocked;
    BlockedPackage {
        package: package.to_string(),
        deck: deck.clone(),
        made_for: made_for.to_string(),
        crashed_on: crashed_on.to_string(),
        error: error.clone(),
    }
}
