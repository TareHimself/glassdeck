//! `store`: what a package's host half keeps between runs, as JSON values by key, up to 1 MB a package.
//! glassdeckd keeps each package's in a file, written once changes settle and when it stops; the app's
//! previews keep theirs in memory, so editing never touches what the running widget saved.

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::fmt;
use std::fs;
use std::io::ErrorKind;
use std::path::PathBuf;
use std::rc::Rc;
use std::time::{Duration, Instant};

use anyhow::{Context, Result, bail, ensure};
use glassdeck_package::QualifiedId;
use serde_json::{Map, Value};

pub const MAX_STORE_BYTES: usize = 1 << 20;
/// How long a store stays unchanged before it's written, so a script that sets a value every second
/// doesn't write a file every second.
const SETTLE: Duration = Duration::from_secs(2);

/// The stores of the host sides on one thread, each package's opened once and shared by its copies.
pub struct Stores {
    /// `None` keeps them in memory
    folder: Option<PathBuf>,
    open: RefCell<BTreeMap<QualifiedId, Rc<RefCell<Store>>>>,
    /// What `take_damaged` hasn't given yet
    damaged: RefCell<Vec<DamagedStore>>,
}

/// A file that isn't a store any more. It's moved aside, and its package's store starts empty.
#[derive(Debug)]
pub struct DamagedStore {
    pub file: PathBuf,
    pub moved_to: PathBuf,
    pub why: String,
}

impl fmt::Display for DamagedStore {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "couldn't read the store {} ({}); it's moved to {}, and the store starts empty", self.file.display(), self.why, self.moved_to.display())
    }
}

pub struct Store {
    file: Option<PathBuf>,
    values: Map<String, Value>,
    /// When it changed and hasn't been written since
    unwritten_since: Option<Instant>,
}

impl Stores {
    pub fn kept_in(folder: PathBuf) -> Self {
        Self { folder: Some(folder), open: RefCell::default(), damaged: RefCell::default() }
    }

    pub fn in_memory() -> Self {
        Self { folder: None, open: RefCell::default(), damaged: RefCell::default() }
    }

    /// `package`'s store, or a store of its own for a host side with no package.
    pub fn open(&self, package: Option<&QualifiedId>) -> Result<Rc<RefCell<Store>>> {
        let Some(package) = package else { return Ok(Rc::new(RefCell::new(Store::empty(None)))) };
        if let Some(open) = self.open.borrow().get(package) {
            return Ok(Rc::clone(open));
        }
        let store = match &self.folder {
            Some(folder) => {
                let (store, damaged) = Store::read(folder.join(format!("{package}.json")))?;
                self.damaged.borrow_mut().extend(damaged);
                store
            }
            None => Store::empty(None),
        };
        let store = Rc::new(RefCell::new(store));
        self.open.borrow_mut().insert(package.clone(), Rc::clone(&store));
        Ok(store)
    }

    /// The stores that were opened since the last call and turned out to be damaged.
    pub fn take_damaged(&self) -> Vec<DamagedStore> {
        self.damaged.take()
    }

    /// When the next store is due to be written.
    pub fn next_write(&self) -> Option<Instant> {
        self.open.borrow().values().filter_map(|store| store.borrow().unwritten_since.map(|since| since + SETTLE)).min()
    }

    /// Writes every store that has stayed unchanged long enough.
    pub fn write_settled(&self, now: Instant) -> Result<()> {
        self.write_where(|since| since + SETTLE <= now)
    }

    /// Call it before the stores go, or what changed just before is lost.
    pub fn write_all(&self) -> Result<()> {
        self.write_where(|_| true)
    }

    fn write_where(&self, due: impl Fn(Instant) -> bool) -> Result<()> {
        let mut failed = Vec::new();
        for (package, store) in self.open.borrow().iter() {
            let mut store = store.borrow_mut();
            if store.unwritten_since.is_some_and(&due)
                && let Err(e) = store.write()
            {
                failed.push(format!("{package}: {e:#}"));
            }
        }
        ensure!(failed.is_empty(), "{}", failed.join("; "));
        Ok(())
    }
}

impl Store {
    fn empty(file: Option<PathBuf>) -> Self {
        Self { file, values: Map::new(), unwritten_since: None }
    }

    /// A file that isn't a store any more is moved aside to `.bad`, and the store starts empty.
    fn read(file: PathBuf) -> Result<(Self, Option<DamagedStore>)> {
        let text = match fs::read_to_string(&file) {
            Ok(text) => text,
            Err(e) if e.kind() == ErrorKind::NotFound => return Ok((Self::empty(Some(file)), None)),
            Err(e) => return Err(e).with_context(|| format!("reading {}", file.display())),
        };
        match serde_json::from_str::<Map<String, Value>>(&text) {
            Ok(values) => Ok((Self { file: Some(file), values, unwritten_since: None }, None)),
            Err(e) => {
                let moved_to = file.with_extension("json.bad");
                fs::rename(&file, &moved_to).with_context(|| format!("moving {} aside", file.display()))?;
                Ok((Self::empty(Some(file.clone())), Some(DamagedStore { file, moved_to, why: e.to_string() })))
            }
        }
    }

    pub fn get(&self, key: &str) -> Option<&Value> {
        self.values.get(key)
    }

    /// `None` deletes. A change that would take the store past 1 MB is refused and leaves it as it was.
    pub fn set(&mut self, key: &str, value: Option<Value>, now: Instant) -> Result<()> {
        let before = match value {
            Some(value) => self.values.insert(key.to_owned(), value),
            None => self.values.remove(key),
        };
        let size = serde_json::to_string(&self.values).map_or(usize::MAX, |text| text.len());
        if size > MAX_STORE_BYTES {
            match before {
                Some(old) => self.values.insert(key.to_owned(), old),
                None => self.values.remove(key),
            };
            bail!("the store would be {} KB, but it can be up to {} KB", size.div_ceil(1024), MAX_STORE_BYTES >> 10);
        }
        self.unwritten_since.get_or_insert(now);
        Ok(())
    }

    fn write(&mut self) -> Result<()> {
        if let Some(file) = &self.file {
            glassdeck_paths::write_atomically(file, serde_json::to_string_pretty(&self.values).context("encoding a store")?.as_bytes())?;
        }
        self.unwritten_since = None;
        Ok(())
    }
}

/// `store.get(key)` and `store.set(key, value)` over one package's store.
pub(crate) fn store_api(lua: &mlua::Lua, store: Rc<RefCell<Store>>) -> Result<mlua::Table> {
    use glassdeck_luau::LuaResultExt;
    use glassdeck_luau::json::{json_to_value, value_to_json};
    let api = lua.create_table().lua_context("creating store")?;
    let reading = Rc::clone(&store);
    let get = lua
        .create_function(move |lua, key: String| match reading.borrow().get(&key) {
            Some(value) => json_to_value(lua, value).map_err(|e| mlua::Error::runtime(format!("store.get: {e:#}"))),
            None => Ok(mlua::Value::Nil),
        })
        .lua_context("creating store.get")?;
    api.set("get", get).lua_context("installing store.get")?;
    let set = lua
        .create_function(move |_, (key, value): (String, mlua::Value)| {
            let fail = |e: anyhow::Error| mlua::Error::runtime(format!("store.set: {e:#}"));
            let json = if value.is_nil() { None } else { Some(value_to_json(&value).map_err(fail)?) };
            store.borrow_mut().set(&key, json, Instant::now()).map_err(fail)
        })
        .lua_context("creating store.set")?;
    api.set("set", set).lua_context("installing store.set")?;
    Ok(api)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn id(text: &str) -> QualifiedId {
        QualifiedId::parse(text).unwrap()
    }

    fn folder(name: &str) -> PathBuf {
        let folder = std::env::temp_dir().join(format!("glassdeck-store-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&folder);
        folder
    }

    #[test]
    fn a_store_is_written_once_it_settles_and_read_back_later() {
        let dir = folder("settle");
        let start = Instant::now();
        let stores = Stores::kept_in(dir.clone());
        let store = stores.open(Some(&id("widget.local.user.counter"))).unwrap();
        assert!(Rc::ptr_eq(&store, &stores.open(Some(&id("widget.local.user.counter"))).unwrap()), "copies share one store");
        store.borrow_mut().set("count", Some(json!(3)), start).unwrap();
        store.borrow_mut().set("count", Some(json!(4)), start + Duration::from_secs(1)).unwrap();
        assert_eq!(stores.next_write(), Some(start + SETTLE));
        stores.write_settled(start + Duration::from_secs(1)).unwrap();
        assert!(!dir.join("widget.local.user.counter.json").exists(), "not settled yet");
        stores.write_settled(start + SETTLE).unwrap();
        assert_eq!(stores.next_write(), None);
        let again = Stores::kept_in(dir.clone());
        assert_eq!(again.open(Some(&id("widget.local.user.counter"))).unwrap().borrow().get("count"), Some(&json!(4)));
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_store_past_1_mb_is_refused_and_nil_deletes() {
        let stores = Stores::in_memory();
        let store = stores.open(Some(&id("widget.local.user.small"))).unwrap();
        let now = Instant::now();
        store.borrow_mut().set("small", Some(json!("x")), now).unwrap();
        let error = store.borrow_mut().set("big", Some(json!("x".repeat(MAX_STORE_BYTES))), now).unwrap_err().to_string();
        assert!(error.contains("the store would be 1025 KB, but it can be up to 1024 KB"), "{error}");
        assert_eq!(store.borrow().get("big"), None);
        store.borrow_mut().set("small", None, now).unwrap();
        assert_eq!(store.borrow().get("small"), None);
    }

    #[test]
    fn one_store_that_cant_be_written_doesnt_stop_the_others() {
        let dir = folder("one-fails");
        let stores = Stores::kept_in(dir.clone());
        for name in ["widget.local.user.a", "widget.local.user.b"] {
            stores.open(Some(&id(name))).unwrap().borrow_mut().set("x", Some(json!(1)), Instant::now()).unwrap();
        }
        fs::create_dir_all(dir.join("widget.local.user.a.json")).unwrap();
        let error = stores.write_all().unwrap_err().to_string();
        assert!(error.starts_with("widget.local.user.a: ") && !error.contains("user.b"), "{error}");
        assert!(dir.join("widget.local.user.b.json").is_file());
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_damaged_store_is_moved_aside_and_starts_empty() {
        let dir = folder("bad");
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("widget.local.user.small.json"), "not json").unwrap();
        let stores = Stores::kept_in(dir.clone());
        assert_eq!(stores.open(Some(&id("widget.local.user.small"))).unwrap().borrow().get("x"), None);
        assert_eq!(fs::read_to_string(dir.join("widget.local.user.small.json.bad")).unwrap(), "not json");
        let damaged = stores.take_damaged();
        assert!(damaged.len() == 1 && damaged[0].to_string().contains("widget.local.user.small.json ("), "{damaged:?}");
        assert!(stores.take_damaged().is_empty(), "given once");
        fs::remove_dir_all(dir).unwrap();
    }
}
