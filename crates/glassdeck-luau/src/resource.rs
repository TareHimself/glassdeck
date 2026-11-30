//! Resource handles. A script's own files are `script.resources.<path>` and `script.resource(name)`;
//! `host.luau` names the keyboard half's as `keyboard.resources` and `keyboard.resource`. On the
//! keyboard, `live.resource(name)` names what the host half sent. Each handle is an opaque `Resource`,
//! made only for a file the package has, so `keyboard.luau` can't even name a host resource.

use std::fmt;
use std::rc::Rc;

use anyhow::{Context, Result, ensure};
use glassdeck_package::{Format, Package, Resource, ResourceKind, ResourceName, ResourceTree, TreeEntry};
use mlua::{AnyUserData, Lua, MetaMethod, Table, UserData, UserDataMethods, Value};

use crate::{LuaResultExt, Vm};

/// Live resources travel in one Link message; anything bigger should be resized on the host first.
pub const MAX_LIVE_RESOURCE_BYTES: usize = 1024 * 1024;
const MAX_LIVE_NAME_BYTES: usize = 64;

/// Reads a resource's bytes for `Resource:read()`.
pub type ResourceReader = Rc<dyn Fn(&Resource) -> Result<Vec<u8>>>;

/// A package's files, and what reads them.
#[derive(Clone)]
pub struct PackageResources {
    pub files: Vec<Resource>,
    pub reader: ResourceReader,
}

impl PackageResources {
    pub fn of<F: Format>(package: &Rc<Package<F>>) -> Self {
        let files = ResourceKind::ALL.into_iter().flat_map(|kind| package.resources(kind).into_iter().map(move |name| Resource { kind, name })).collect();
        let readable = Rc::clone(package);
        Self { files, reader: Rc::new(move |resource| readable.resource(resource)) }
    }

    fn names(&self, kind: ResourceKind) -> Vec<ResourceName> {
        self.files.iter().filter(|r| r.kind == kind).map(|r| r.name.clone()).collect()
    }
}

/// A live resource's name: one segment of the characters a resource name allows.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct LiveName(String);

impl LiveName {
    pub fn parse(name: &str) -> Result<Self> {
        ensure!(
            !name.contains('/') && name.len() <= MAX_LIVE_NAME_BYTES,
            "{name:?} isn't a live resource name: one word of up to {MAX_LIVE_NAME_BYTES} characters"
        );
        ResourceName::parse(name)?;
        Ok(Self(name.to_owned()))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// What a handle points at: a file in the module, or a resource the host half sent at run time.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum ResourceRef {
    Packaged(Resource),
    Live(LiveName),
}

impl fmt::Display for ResourceRef {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Packaged(resource) => resource.fmt(f),
            Self::Live(name) => write!(f, "live.resource({:?})", name.as_str()),
        }
    }
}

struct Handle(ResourceRef);

impl UserData for Handle {
    fn add_methods<M: UserDataMethods<Self>>(methods: &mut M) {
        methods.add_method("read", |lua, handle, ()| {
            let ResourceRef::Packaged(resource) = &handle.0 else {
                return Err(mlua::Error::runtime(format!("{} can only be drawn, not read", handle.0)));
            };
            let reader = lua.app_data_ref::<ResourceReader>().ok_or_else(|| mlua::Error::runtime("resources can't be read here"))?;
            let bytes = reader(resource).map_err(|e| mlua::Error::runtime(format!("{e:#}")))?;
            lua.create_string(bytes)
        });
        methods.add_meta_method(MetaMethod::ToString, |_, handle, ()| Ok(handle.0.to_string()));
    }
}

/// What a handle points at, for host APIs that take one, like `ui:image`.
pub fn resource_of(value: &AnyUserData) -> mlua::Result<ResourceRef> {
    match value.borrow::<Handle>() {
        Ok(handle) => Ok(handle.0.clone()),
        Err(_) => Err(mlua::Error::runtime("expected a resource from script.resources, script.resource(...) or live.resource(...)")),
    }
}

impl Vm {
    /// Puts `own`'s files on `script` as `resource(name)` and the `resources` tree, and each of `others`
    /// on its own global table the same way, with the reader behind `:read()`.
    pub fn install_resources(&self, script: &Table, own: ResourceKind, others: &[ResourceKind], resources: &PackageResources) -> Result<()> {
        let lua = self.lua();
        fill_resources(lua, script, "script", own, resources)?;
        for &kind in others {
            let table = match lua.globals().get::<Option<Table>>(kind.folder()).lua_context("reading a resource table")? {
                Some(table) => table,
                None => {
                    let table = lua.create_table().lua_context("creating a resource table")?;
                    lua.globals().set(kind.folder(), &table).lua_context("installing a resource table")?;
                    table
                }
            };
            fill_resources(lua, &table, kind.folder(), kind, resources)?;
        }
        lua.set_app_data(Rc::clone(&resources.reader));
        Ok(())
    }

    /// Installs `live.resource(name)` for the keyboard half: a handle to what the host half sends.
    pub fn install_live_resources(&self) -> Result<()> {
        let lua = self.lua();
        let resource = lua
            .create_function(|_, name: String| {
                let name = LiveName::parse(&name).map_err(|e| mlua::Error::runtime(format!("live.resource: {e:#}")))?;
                Ok(Handle(ResourceRef::Live(name)))
            })
            .lua_context("creating live.resource")?;
        let table = lua.create_table().lua_context("creating live")?;
        table.set("resource", resource).lua_context("filling live")?;
        lua.globals().set("live", table).lua_context("installing live")
    }
}

/// `<table>.resource(name)`, refusing names the package doesn't have, and `<table>.resources`.
fn fill_resources(lua: &Lua, table: &Table, label: &'static str, kind: ResourceKind, resources: &PackageResources) -> Result<()> {
    let names = resources.names(kind);
    let tree = ResourceTree::of(&names).with_context(|| format!("assets/{}", kind.folder()))?;
    let resource = lua
        .create_function(move |_, name: String| {
            let name = ResourceName::parse(&name).map_err(|e| mlua::Error::runtime(format!("{label}.resource: {e:#}")))?;
            if !names.contains(&name) {
                return Err(mlua::Error::runtime(format!("{label}.resource: assets/{}/{} isn't in this package", kind.folder(), name.as_str())));
            }
            Ok(Handle(ResourceRef::Packaged(Resource { kind, name })))
        })
        .lua_context("creating resource")?;
    table.set("resource", resource).lua_context("filling a resource table")?;
    table.set("resources", tree_table(lua, &tree, kind, &format!("{label}.resources"))?).lua_context("filling a resource table")
}

/// The tree as read-only tables of handles, where a key that isn't there is an error rather than nil.
fn tree_table(lua: &Lua, tree: &ResourceTree, kind: ResourceKind, path: &str) -> Result<Table> {
    let table = lua.create_table().lua_context("creating resources")?;
    for (key, entry) in tree.entries() {
        match entry {
            TreeEntry::File(name) => table.set(key, Handle(ResourceRef::Packaged(Resource { kind, name: name.clone() }))),
            TreeEntry::Folder(inner) => table.set(key, tree_table(lua, inner, kind, &format!("{path}.{key}"))?),
        }
        .lua_context("filling resources")?;
    }
    let at = path.to_owned();
    let missing = lua
        .create_function(move |_, (_, key): (Value, Value)| -> mlua::Result<()> {
            Err(mlua::Error::runtime(format!("{at} has no {}", key.to_string().unwrap_or_else(|_| key.type_name().to_owned()))))
        })
        .lua_context("creating resources")?;
    let meta = lua.create_table().lua_context("creating resources")?;
    meta.set("__index", missing).lua_context("creating resources")?;
    table.set_metatable(Some(meta)).lua_context("creating resources")?;
    table.set_readonly(true);
    Ok(table)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::encode;

    fn files() -> PackageResources {
        let files = [(ResourceKind::Keyboard, "pet/idle.png"), (ResourceKind::Keyboard, "a.png"), (ResourceKind::Host, "limits.json")]
            .map(|(kind, name)| Resource { kind, name: ResourceName::parse(name).unwrap() })
            .to_vec();
        PackageResources { files, reader: Rc::new(|r: &Resource| Ok(format!("bytes of {}", r.entry()).into_bytes())) }
    }

    fn vm(own: ResourceKind, others: &[ResourceKind]) -> Vm {
        let vm = Vm::new().unwrap();
        let script = vm.lua().create_table().unwrap();
        vm.install_resources(&script, own, others, &files()).unwrap();
        vm.lua().globals().set("script", script).unwrap();
        vm.seal().unwrap();
        vm
    }

    #[test]
    fn a_handle_reads_its_own_file() {
        let vm = vm(ResourceKind::Host, &[ResourceKind::Keyboard]);
        let text: String = vm.load(r#"return script.resource("limits.json"):read()"#, "t").unwrap();
        assert_eq!(text, "bytes of assets/host/limits.json");
        let text: String = vm.load(r#"return script.resources.limits:read()"#, "t").unwrap();
        assert_eq!(text, "bytes of assets/host/limits.json");
        let shown: String = vm.load(r#"return tostring(keyboard.resources.pet.idle)"#, "t").unwrap();
        assert_eq!(shown, "assets/keyboard/pet/idle.png");
    }

    #[test]
    fn the_keyboard_has_no_host_table_and_names_are_checked() {
        let vm = vm(ResourceKind::Keyboard, &[]);
        assert!(vm.load::<Value>(r#"return host.resource("limits.json")"#, "t").is_err());
        assert!(vm.load::<Value>(r#"return script.resource("limits.json")"#, "t").is_err());
        assert!(vm.load::<Value>(r#"return script.resource("../secret")"#, "t").is_err());
        let missing = vm.load::<Value>(r#"return script.resource("pet/gone.png")"#, "t").unwrap_err();
        assert!(format!("{missing:#}").contains("isn't in this package"), "{missing:#}");
        let handle: AnyUserData = vm.load(r#"return script.resources.pet.idle"#, "t").unwrap();
        let ResourceRef::Packaged(resource) = resource_of(&handle).unwrap() else { panic!("a packaged resource") };
        assert_eq!(resource.entry(), "assets/keyboard/pet/idle.png");
    }

    #[test]
    fn the_tree_is_read_only_and_names_what_is_missing() {
        let vm = vm(ResourceKind::Keyboard, &[]);
        assert!(vm.load::<Value>(r#"script.resources.pet.idle = nil"#, "t").is_err());
        let missing = vm.load::<Value>(r#"return script.resources.pet.run"#, "t").unwrap_err();
        assert!(format!("{missing:#}").contains("script.resources.pet has no run"), "{missing:#}");
    }

    #[test]
    fn live_handles_name_one_word_and_can_only_be_drawn() {
        let vm = Vm::new().unwrap();
        vm.install_live_resources().unwrap();
        vm.seal().unwrap();
        let handle: AnyUserData = vm.load(r#"return live.resource("cover")"#, "t").unwrap();
        assert_eq!(resource_of(&handle).unwrap(), ResourceRef::Live(LiveName::parse("cover").unwrap()));
        assert!(vm.load::<Value>(r#"return live.resource("a/b")"#, "t").is_err());
        let read = vm.load::<Value>(r#"return live.resource("cover"):read()"#, "t").unwrap_err();
        assert!(format!("{read:#}").contains("can only be drawn"), "{read:#}");
    }

    #[test]
    fn handles_are_not_plain_data() {
        let vm = vm(ResourceKind::Keyboard, &[]);
        let sent: Value = vm.load(r#"return { icon = script.resources.a }"#, "t").unwrap();
        assert!(encode(sent).is_err());
    }
}
