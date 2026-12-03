//! `store`: what a package's host half keeps between runs, as JSON values by key, up to 1 MB a package.
//! glassdeckd keeps each package's in a file, written once changes settle and when it stops; the app's
//! previews keep theirs in memory, so editing never touches what the running widget saved.

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::{Duration, Instant};

use anyhow::{Context, Result, bail};
use serde_json::{Map, Value};

pub const MAX_STORE_BYTES: usize = 1 << 20;
/// How long a store stays unchanged before it's written, so a script that sets a value every second
/// doesn't write a file every second.
const SETTLE: Duration = Duration::from_secs(2);

/// The stores of the host sides on one thread, each package's opened once and shared by its copies.
pub struct Stores {
    /// `None` keeps them in memory
    folder: Option<PathBuf>,
    open: RefCell<BTreeMap<String, Rc<RefCell<Store>>>>,
}

pub struct Store {
    file: Option<PathBuf>,
    values: Map<String, Value>,
    /// When it changed and hasn't been written since
    unwritten_since: Option<Instant>,
}

impl Stores {
    pub fn kept_in(folder: PathBuf) -> Self {
        Self { folder: Some(folder), open: RefCell::default() }
    }

    pub fn in_memory() -> Self {
        Self { folder: None, open: RefCell::default() }
    }

    /// `package`'s store, or a store of its own for a host side with no package.
    pub fn open(&self, package: Option<&str>) -> Result<Rc<RefCell<Store>>> {
        let Some(package) = package else { return Ok(Rc::new(RefCell::new(Store::empty(None)))) };
        if let Some(open) = self.open.borrow().get(package) {
            return Ok(Rc::clone(open));
        }
        let store = match &self.folder {
            Some(folder) => Store::read(folder.join(format!("{package}.json")))?,
            None => Store::empty(None),
        };
        let store = Rc::new(RefCell::new(store));
        self.open.borrow_mut().insert(package.to_owned(), Rc::clone(&store));
        Ok(store)
    }

    /// When the next store is due to be written.
    pub fn next_write(&self) -> Option<Instant> {
        self.open.borrow().values().filter_map(|store| store.borrow().unwritten_since.map(|since| since + SETTLE)).min()
    }

    /// Writes every store that has stayed unchanged long enough.
    pub fn write_settled(&self, now: Instant) -> Result<()> {
        self.write_where(|since| since + SETTLE <= now)
    }

    pub fn write_all(&self) -> Result<()> {
        self.write_where(|_| true)
    }

    fn write_where(&self, due: impl Fn(Instant) -> bool) -> Result<()> {
        for store in self.open.borrow().values() {
            let mut store = store.borrow_mut();
            if store.unwritten_since.is_some_and(&due) {
                store.write()?;
            }
        }
        Ok(())
    }
}

impl Drop for Stores {
    fn drop(&mut self) {
        if let Err(e) = self.write_all() {
            eprintln!("error: saving a store: {e:#}");
        }
    }
}

impl Store {
    fn empty(file: Option<PathBuf>) -> Self {
        Self { file, values: Map::new(), unwritten_since: None }
    }

    /// A file that isn't a store any more is moved aside to `.bad`, and the store starts empty.
    fn read(file: PathBuf) -> Result<Self> {
        let text = match fs::read_to_string(&file) {
            Ok(text) => text,
            Err(e) if e.kind() == ErrorKind::NotFound => return Ok(Self::empty(Some(file))),
            Err(e) => return Err(e).with_context(|| format!("reading {}", file.display())),
        };
        match serde_json::from_str::<Map<String, Value>>(&text) {
            Ok(values) => Ok(Self { file: Some(file), values, unwritten_since: None }),
            Err(e) => {
                let aside = file.with_extension("json.bad");
                fs::rename(&file, &aside).with_context(|| format!("moving {} aside", file.display()))?;
                eprintln!("error: {} isn't a store ({e}); it's moved to {} and the store starts empty", file.display(), aside.display());
                Ok(Self::empty(Some(file)))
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
            bail!("that would make the store {} KB, past its {} KB", size >> 10, MAX_STORE_BYTES >> 10);
        }
        self.unwritten_since.get_or_insert(now);
        Ok(())
    }

    fn write(&mut self) -> Result<()> {
        if let Some(file) = &self.file {
            write_atomically(file, &serde_json::to_string_pretty(&self.values).context("encoding a store")?)?;
        }
        self.unwritten_since = None;
        Ok(())
    }
}

/// Writes beside the file first, so a crash mid-write leaves the old store whole.
fn write_atomically(file: &Path, text: &str) -> Result<()> {
    if let Some(folder) = file.parent() {
        fs::create_dir_all(folder).with_context(|| format!("creating {}", folder.display()))?;
    }
    let partial = file.with_extension("json.partial");
    fs::write(&partial, text).with_context(|| format!("writing {}", partial.display()))?;
    fs::rename(&partial, file).with_context(|| format!("replacing {}", file.display()))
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
        let store = stores.open(Some("widget.local.user.counter")).unwrap();
        assert!(Rc::ptr_eq(&store, &stores.open(Some("widget.local.user.counter")).unwrap()), "copies share one store");
        store.borrow_mut().set("count", Some(json!(3)), start).unwrap();
        store.borrow_mut().set("count", Some(json!(4)), start + Duration::from_secs(1)).unwrap();
        assert_eq!(stores.next_write(), Some(start + SETTLE));
        stores.write_settled(start + Duration::from_secs(1)).unwrap();
        assert!(!dir.join("widget.local.user.counter.json").exists(), "not settled yet");
        stores.write_settled(start + SETTLE).unwrap();
        assert_eq!(stores.next_write(), None);
        drop(stores);
        let again = Stores::kept_in(dir.clone());
        assert_eq!(again.open(Some("widget.local.user.counter")).unwrap().borrow().get("count"), Some(&json!(4)));
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_store_past_1_mb_is_refused_and_nil_deletes() {
        let stores = Stores::in_memory();
        let store = stores.open(Some("a.b")).unwrap();
        let now = Instant::now();
        store.borrow_mut().set("small", Some(json!("x")), now).unwrap();
        let error = store.borrow_mut().set("big", Some(json!("x".repeat(MAX_STORE_BYTES))), now).unwrap_err().to_string();
        assert!(error.contains("past its 1024 KB"), "{error}");
        assert_eq!(store.borrow().get("big"), None);
        store.borrow_mut().set("small", None, now).unwrap();
        assert_eq!(store.borrow().get("small"), None);
    }

    #[test]
    fn a_damaged_store_is_moved_aside_and_starts_empty() {
        let dir = folder("bad");
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("a.b.json"), "not json").unwrap();
        let stores = Stores::kept_in(dir.clone());
        assert_eq!(stores.open(Some("a.b")).unwrap().borrow().get("x"), None);
        assert_eq!(fs::read_to_string(dir.join("a.b.json.bad")).unwrap(), "not json");
        drop(stores);
        fs::remove_dir_all(dir).unwrap();
    }
}
