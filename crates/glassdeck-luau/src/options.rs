//! `config.luau`: what the user can set for a package, declared with calls like
//! `option("speed", field.range(0.08, 0, 0.5))` and `secret("token")`. It runs in a VM holding only `field`,
//! `color` and `current` (the values so far), first with no stored values to learn the defaults, then again
//! whenever a value changes. Every run must declare the same options; values only change what's shown.

use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet};
use std::rc::Rc;

use anyhow::{Context, Result, bail, ensure};
use glassdeck_platform::secrets::{Secret, SecretName, SecretStore};
use mlua::{AnyUserData, Function, Lua, MetaMethod, Table, UserData, UserDataMethods, Value, Variadic, Vector};

use crate::standard::Standard;
use crate::{LuaResultExt, Vm};

/// A value an option holds: what `host.luau` gets and what the desktop client stores.
#[derive(Clone, Debug, PartialEq)]
pub enum OptionValue {
    Color([f32; 4]),
    Number(f64),
    Bool(bool),
    Text(String),
}

/// What kind of option it is: its default, limits and control.
#[derive(Clone, Debug, PartialEq)]
pub enum Kind {
    Color { default: [f32; 4], alpha: bool },
    Range { default: f64, min: f64, max: f64, step: Option<f64>, unit: Option<String> },
    Number { default: f64, min: Option<f64>, max: Option<f64>, step: Option<f64>, unit: Option<String> },
    Toggle { default: bool },
    Text { default: String, placeholder: Option<String>, max_length: Option<u32> },
    Choice { default: String, values: Vec<String> },
}

/// An option's or section's key after its sections' keys, such as `motion.rings.speed`.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct OptionPath {
    text: String,
    key_at: usize,
}

impl OptionPath {
    /// `key`, inside `parent` or at the top.
    fn new(parent: Option<&OptionPath>, key: &str) -> Self {
        match parent {
            None => Self { text: key.to_owned(), key_at: 0 },
            Some(parent) => Self { text: format!("{}.{key}", parent.text), key_at: parent.text.len() + 1 },
        }
    }

    pub fn as_str(&self) -> &str {
        &self.text
    }

    /// Its own key, without its sections', such as `speed`.
    pub fn key(&self) -> &str {
        &self.text[self.key_at..]
    }
}

impl std::fmt::Display for OptionPath {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.text)
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct OptionItem {
    pub path: OptionPath,
    pub label: String,
    pub kind: Kind,
    pub visible: bool,
    pub hint: Option<String>,
}

/// An option only the package's `host.luau` reads, such as an API token. It has no default, and its
/// value is kept in the OS's secret store, never in the theme.
#[derive(Clone, Debug, PartialEq)]
pub struct SecretItem {
    pub path: OptionPath,
    pub label: String,
    pub visible: bool,
    pub hint: Option<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Item {
    Section { path: OptionPath, label: String, items: Vec<Item> },
    Option(OptionItem),
    Secret(SecretItem),
    Heading(String),
}

/// An option or a secret: what sits at a path.
#[derive(Clone, Copy)]
enum Leaf<'a> {
    Option(&'a OptionItem),
    Secret(&'a SecretItem),
}

impl Leaf<'_> {
    fn path(&self) -> &OptionPath {
        match self {
            Self::Option(option) => &option.path,
            Self::Secret(secret) => &secret.path,
        }
    }
}

/// One run's result: the panel to draw, in the order the script declared it.
#[derive(Clone, Debug, PartialEq)]
pub struct Panel {
    pub items: Vec<Item>,
}

/// Values by path.
pub type Values = BTreeMap<String, OptionValue>;

/// Secrets by path, for the package's `host.luau` and nothing else.
pub type Secrets = BTreeMap<String, Secret>;

/// Chosen values checked against a panel: what to use, and what was dropped and why.
#[derive(Clone, Debug, PartialEq)]
pub struct Resolved {
    pub values: Values,
    pub dropped: Vec<String>,
}

impl Kind {
    pub fn default_value(&self) -> OptionValue {
        match self {
            Self::Color { default, .. } => OptionValue::Color(*default),
            Self::Range { default, .. } | Self::Number { default, .. } => OptionValue::Number(*default),
            Self::Toggle { default } => OptionValue::Bool(*default),
            Self::Text { default, .. } | Self::Choice { default, .. } => OptionValue::Text(default.clone()),
        }
    }

    pub fn name(&self) -> &'static str {
        match self {
            Self::Color { .. } => "color",
            Self::Range { .. } => "range",
            Self::Number { .. } => "number",
            Self::Toggle { .. } => "toggle",
            Self::Text { .. } => "text",
            Self::Choice { .. } => "choice",
        }
    }

    /// Why `value` can't be this option's, or `None` if it can.
    pub fn refuses(&self, value: &OptionValue) -> Option<String> {
        match (self, value) {
            (Self::Color { .. }, OptionValue::Color(_)) | (Self::Toggle { .. }, OptionValue::Bool(_)) => None,
            (Self::Range { min, max, .. }, OptionValue::Number(n)) => {
                (!(min..=max).contains(&n)).then(|| format!("{n} must be between {min} and {max}"))
            }
            (Self::Number { min, max, .. }, OptionValue::Number(n)) => {
                let low = min.is_some_and(|min| *n < min);
                let high = max.is_some_and(|max| *n > max);
                (low || high).then(|| format!("{n} is outside its limits"))
            }
            (Self::Text { max_length, .. }, OptionValue::Text(t)) => {
                max_length.filter(|max| t.chars().count() > *max as usize).map(|max| format!("it's longer than {max} characters"))
            }
            (Self::Choice { values, .. }, OptionValue::Text(t)) => {
                (!values.contains(t)).then(|| format!("{t:?} isn't one of {}", values.join(", ")))
            }
            (kind, value) => Some(format!("a {} option can't hold {value:?}", kind.name())),
        }
    }
}

impl Kind {
    /// The value a script gave the option at `path`.
    fn read(&self, path: &str, value: Value) -> Result<OptionValue, String> {
        let given = type_name(&value);
        Ok(match (self, value) {
            (Self::Color { .. }, value) => {
                let color = crate::color::colour(&format!("the option {path}"), value)?;
                OptionValue::Color([color.x(), color.y(), color.z(), color.w()])
            }
            (Self::Range { .. } | Self::Number { .. }, Value::Number(n)) => OptionValue::Number(n),
            (Self::Range { .. } | Self::Number { .. }, Value::Integer(n)) => OptionValue::Number(n as f64),
            (Self::Toggle { .. }, Value::Boolean(on)) => OptionValue::Bool(on),
            (Self::Text { .. } | Self::Choice { .. }, Value::String(text)) => OptionValue::Text(text.to_str().map_err(|_| format!("the option {path} isn't UTF-8 text"))?.to_owned()),
            (kind, _) => return Err(format!("the option {path} can't hold a {given}: it's a {} option", kind.name())),
        })
    }
}

impl Item {
    /// Its key in the options table; a heading has none.
    fn key(&self) -> Option<&str> {
        match self {
            Self::Option(option) => Some(option.path.key()),
            Self::Secret(secret) => Some(secret.path.key()),
            Self::Section { path, .. } => Some(path.key()),
            Self::Heading(_) => None,
        }
    }
}

impl Panel {
    /// Every option and secret, in order, sections flattened.
    fn leaves(&self) -> Vec<Leaf<'_>> {
        fn walk<'a>(items: &'a [Item], out: &mut Vec<Leaf<'a>>) {
            for item in items {
                match item {
                    Item::Option(option) => out.push(Leaf::Option(option)),
                    Item::Secret(secret) => out.push(Leaf::Secret(secret)),
                    Item::Section { items, .. } => walk(items, out),
                    Item::Heading(_) => {}
                }
            }
        }
        let mut out = Vec::new();
        walk(&self.items, &mut out);
        out
    }

    /// Every option, in order, sections flattened. Secrets aren't options: see `secrets`.
    pub fn options(&self) -> Vec<&OptionItem> {
        self.leaves().into_iter().filter_map(|leaf| if let Leaf::Option(option) = leaf { Some(option) } else { None }).collect()
    }

    pub fn secrets(&self) -> Vec<&SecretItem> {
        self.leaves().into_iter().filter_map(|leaf| if let Leaf::Secret(secret) = leaf { Some(secret) } else { None }).collect()
    }

    pub fn is_secret(&self, path: &str) -> bool {
        self.secrets().iter().any(|secret| secret.path.as_str() == path)
    }

    /// Only `host.luau` can read a secret, so a secret in a package without one would go unread.
    pub fn check_secrets_have_a_host(&self, has_host: bool) -> Result<()> {
        let paths: Vec<&str> = self.secrets().into_iter().map(|secret| secret.path.as_str()).collect();
        if has_host || paths.is_empty() {
            return Ok(());
        }
        let plural = if paths.len() == 1 { "" } else { "s" };
        bail!("config.luau declares the secret{plural} {}, but only host.luau can read secrets, and this package has none", paths.join(", "))
    }

    pub fn defaults(&self) -> Values {
        self.options().into_iter().map(|o| (o.path.to_string(), o.kind.default_value())).collect()
    }

    /// Chosen values over the defaults; a value that no longer fits is dropped, with why.
    pub fn resolve(&self, chosen: &Values) -> Resolved {
        let options: BTreeMap<&str, &OptionItem> = self.options().into_iter().map(|o| (o.path.as_str(), o)).collect();
        let mut values = self.defaults();
        let mut dropped = Vec::new();
        for (path, value) in chosen {
            match options.get(path.as_str()) {
                None => dropped.push(self.why_gone(path)),
                Some(option) => match option.kind.refuses(value) {
                    Some(why) => dropped.push(format!("{path}: {why}")),
                    None => {
                        values.insert(path.clone(), value.clone());
                    }
                },
            }
        }
        Resolved { values, dropped }
    }

    /// Values as a theme stores them, by path, over the defaults; one that no longer fits is dropped, with why.
    pub fn resolve_stored<'a>(&self, stored: impl IntoIterator<Item = (&'a String, &'a serde_json::Value)>) -> Resolved {
        let options: BTreeMap<&str, &OptionItem> = self.options().into_iter().map(|o| (o.path.as_str(), o)).collect();
        let mut chosen = Values::new();
        let mut unread = Vec::new();
        for (path, json) in stored {
            match options.get(path.as_str()).map(|option| OptionValue::from_json(&option.kind, json)) {
                None => unread.push(self.why_gone(path)),
                Some(Err(e)) => unread.push(format!("{path}: {e:#}")),
                Some(Ok(value)) => {
                    chosen.insert(path.clone(), value);
                }
            }
        }
        let Resolved { values, dropped } = self.resolve(&chosen);
        Resolved { values, dropped: unread.into_iter().chain(dropped).collect() }
    }

    fn why_gone(&self, path: &str) -> String {
        if self.is_secret(path) { format!("{path}: it's a secret, which can't be in a theme") } else { format!("{path}: this option doesn't exist any more") }
    }

    /// Which options and secrets exist, and the options' kinds: what every run must keep the same.
    fn signature(&self) -> Vec<(OptionPath, &'static str)> {
        self.leaves()
            .into_iter()
            .map(|leaf| match leaf {
                Leaf::Option(option) => (option.path.clone(), option.kind.name()),
                Leaf::Secret(secret) => (secret.path.clone(), "secret"),
            })
            .collect()
    }
}

impl Panel {
    /// `options.d.luau`: `Options` (what `host.luau` gets), `Changed` (the same shape, as booleans),
    /// `Current` (what `config.luau` and `keyboard.luau` read: `Options` without its secrets) and `CurrentChanged`.
    pub fn definitions(&self) -> String {
        fn fields(items: &[Item], depth: usize, leaf: &dyn Fn(Leaf) -> Option<String>, out: &mut String) {
            let indent = "    ".repeat(depth);
            for item in items {
                let declared = match item {
                    Item::Option(option) => Some(Leaf::Option(option)),
                    Item::Secret(secret) => Some(Leaf::Secret(secret)),
                    Item::Section { .. } | Item::Heading(_) => None,
                };
                if let Some(declared) = declared
                    && let Some(kind) = leaf(declared)
                {
                    out.push_str(&format!("{indent}{}: {kind},\n", declared.path().key()));
                }
                match item {
                    Item::Section { path, items, .. } => {
                        out.push_str(&format!("{indent}{}: {{\n", path.key()));
                        fields(items, depth + 1, leaf, out);
                        out.push_str(&format!("{indent}}},\n"));
                    }
                    Item::Option(_) | Item::Secret(_) | Item::Heading(_) => {}
                }
            }
        }
        let option = |kind: &Kind| match kind {
            Kind::Color { .. } => "Color".to_owned(),
            Kind::Range { .. } | Kind::Number { .. } => "number".to_owned(),
            Kind::Toggle { .. } => "boolean".to_owned(),
            Kind::Text { .. } => "string".to_owned(),
            Kind::Choice { values, .. } => values.iter().map(|v| format!("{v:?}")).collect::<Vec<_>>().join(" | "),
        };
        let mut out = String::from("export type Options = {\n");
        fields(&self.items, 1, &|leaf| Some(match leaf {
            Leaf::Option(o) => option(&o.kind),
            Leaf::Secret(_) => "string?".to_owned(),
        }), &mut out);
        out.push_str("}\n\nexport type Changed = {\n");
        fields(&self.items, 1, &|_| Some("boolean".to_owned()), &mut out);
        out.push_str("}\n\nexport type Current = {\n");
        fields(&self.items, 1, &|leaf| match leaf {
            Leaf::Option(o) => Some(option(&o.kind)),
            Leaf::Secret(_) => None,
        }, &mut out);
        out.push_str("}\n\nexport type CurrentChanged = {\n");
        fields(&self.items, 1, &|leaf| match leaf {
            Leaf::Option(_) => Some("boolean".to_owned()),
            Leaf::Secret(_) => None,
        }, &mut out);
        out.push_str("}\n");
        out
    }

    /// The table type `keyboard.luau` reads this panel's values as, without secrets, such as
    /// `{ number: number, picture: boolean }`.
    pub fn current_type(&self) -> String {
        fn fields(items: &[Item], out: &mut Vec<String>) {
            for item in items {
                match item {
                    Item::Option(option) => out.push(format!("{}: {}", option.path.key(), lua_type(&option.kind))),
                    Item::Section { path, items, .. } => {
                        let mut inner = Vec::new();
                        fields(items, &mut inner);
                        out.push(format!("{}: {{ {} }}", path.key(), inner.join(", ")));
                    }
                    Item::Secret(_) | Item::Heading(_) => {}
                }
            }
        }
        let mut out = Vec::new();
        fields(&self.items, &mut out);
        format!("{{ {} }}", out.join(", "))
    }
}

fn lua_type(kind: &Kind) -> String {
    match kind {
        Kind::Color { .. } => "Color".to_owned(),
        Kind::Range { .. } | Kind::Number { .. } => "number".to_owned(),
        Kind::Toggle { .. } => "boolean".to_owned(),
        Kind::Text { .. } => "string".to_owned(),
        Kind::Choice { values, .. } => values.iter().map(|v| format!("{v:?}")).collect::<Vec<_>>().join(" | "),
    }
}

impl KeySetConfig {
    /// `key-set-actions.d.luau`: a `<Id>Key` for each action, which is the key it's on with its typed
    /// `options`, the handlers `script.actions.<id>` has, and `script` with them, which is a `script_type`.
    pub fn action_definitions(&self, script_type: &str) -> String {
        let actions: Vec<(&str, String)> = self.actions.iter().map(|action| (action.id.as_str(), action.panel.current_type())).collect();
        let mut out = String::new();
        for (id, options) in &actions {
            let name = key_type_name(id);
            out.push_str(&format!(
                "declare extern type {name} extends Key with\n    options: {options}\nend\n\n\
                 declare extern type {name}Handlers with\n    \
                 on_pressed: (callback: (key: {name}) -> ()) -> ()\n    \
                 on_released: (callback: (key: {name}) -> ()) -> ()\n    \
                 on_draw: (callback: (key: {name}, ui: Ui) -> ()) -> ()\nend\n\n"
            ));
        }
        out.push_str("declare extern type KeySetActions with\n");
        for (id, _) in &actions {
            out.push_str(&format!("    {id}: {}Handlers\n", key_type_name(id)));
        }
        out.push_str(&format!("end\n\ndeclare extern type KeySetScript extends {script_type} with\n    -- Each action config.luau declares.\n    actions: KeySetActions\nend\n\n-- This script, with its actions and its files.\ndeclare script: KeySetScript\n"));
        out
    }
}

/// `vol_down` is `VolDownKey`.
pub fn key_type_name(id: &str) -> String {
    let words: String = id.split('_').filter(|w| !w.is_empty()).map(|w| w[..1].to_ascii_uppercase() + &w[1..]).collect();
    format!("{words}Key")
}

pub struct OptionsScript {
    source: String,
}

impl OptionsScript {
    pub fn new(source: &str) -> Self {
        Self { source: source.to_owned() }
    }

    /// The run with no stored values: every default, and the set of options later runs must keep.
    pub fn first_pass(&self) -> Result<Panel> {
        execute(&self.source, &Values::new())
    }

    /// A run for `values` (already resolved), refused if it declares different options than `first`.
    pub fn run(&self, first: &Panel, values: &Values) -> Result<Panel> {
        let panel = execute(&self.source, values)?;
        let (expected, got) = (first.signature(), panel.signature());
        if expected != got {
            let missing: Vec<_> = expected.iter().filter(|e| !got.contains(e)).map(|e| e.0.as_str()).collect();
            let extra: Vec<_> = got.iter().filter(|g| !expected.contains(g)).map(|g| g.0.as_str()).collect();
            bail!(
                "config.luau declared different options for these values (missing: {}; new: {}); every run must declare the same options, and only visibility may change",
                list_or_none(&missing),
                list_or_none(&extra)
            );
        }
        Ok(panel)
    }
}

fn list_or_none(paths: &[&str]) -> String {
    if paths.is_empty() { "none".to_owned() } else { paths.join(", ") }
}

/// The label an option or section gets when the script doesn't name one: `drift_speed` reads "Drift speed".
pub fn label_from_key(key: &str) -> String {
    let spaced = key.replace('_', " ");
    let mut chars = spaced.chars();
    chars.next().map(|first| first.to_uppercase().chain(chars).collect()).unwrap_or_default()
}

fn check_key(key: &str) -> Result<()> {
    let mut chars = key.chars();
    let starts = chars.next().is_some_and(|c| c.is_ascii_lowercase() || c == '_');
    ensure!(
        starts && chars.all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_'),
        "{key:?} isn't a valid key. Use lowercase letters, digits and _, and don't start with a digit"
    );
    Ok(())
}

/// `#rgb`, `#rrggbb` or `#rrggbbaa`, as sRGB from 0 to 1.
pub fn parse_color(text: &str) -> Result<[f32; 4]> {
    glassdeck_messages::parse_color(text).map_err(anyhow::Error::msg)
}

/// `#rrggbbaa`, how colours are stored.
pub fn format_color(color: [f32; 4]) -> String {
    let byte = |c: f32| (c.clamp(0.0, 1.0) * 255.0).round() as u8;
    format!("#{:02x}{:02x}{:02x}{:02x}", byte(color[0]), byte(color[1]), byte(color[2]), byte(color[3]))
}

impl OptionValue {
    pub fn to_lua(&self, lua: &Lua) -> mlua::Result<Value> {
        Ok(match self {
            Self::Color([r, g, b, a]) => Value::Vector(Vector::new(*r, *g, *b, *a)),
            Self::Number(n) => Value::Number(*n),
            Self::Bool(b) => Value::Boolean(*b),
            Self::Text(t) => Value::String(lua.create_string(t)?),
        })
    }
}

impl OptionValue {
    /// A stored value, read back for its kind: colours as `"#rrggbbaa"`, the rest as JSON's own types.
    pub fn from_json(kind: &Kind, json: &serde_json::Value) -> Result<Self> {
        Ok(match (kind, json) {
            (Kind::Color { .. }, serde_json::Value::String(s)) => Self::Color(parse_color(s)?),
            (Kind::Range { .. } | Kind::Number { .. }, serde_json::Value::Number(n)) => {
                Self::Number(n.as_f64().context("this number can't be written as JSON")?)
            }
            (Kind::Toggle { .. }, serde_json::Value::Bool(b)) => Self::Bool(*b),
            (Kind::Text { .. } | Kind::Choice { .. }, serde_json::Value::String(s)) => Self::Text(s.clone()),
            (kind, json) => bail!("a {} option can't hold {json}", kind.name()),
        })
    }

    pub fn to_json(&self) -> serde_json::Value {
        match self {
            Self::Color(c) => serde_json::Value::String(format_color(*c)),
            Self::Number(n) => serde_json::json!(n),
            Self::Bool(b) => serde_json::Value::Bool(*b),
            Self::Text(t) => serde_json::Value::String(t.clone()),
        }
    }
}

/// `options` for `host.luau`: the values, nested by section like the panel. A secret that isn't in
/// `secrets` is `nil`; only the package's own `host.luau` is handed any.
pub fn options_table(lua: &Lua, panel: &Panel, values: &Values, secrets: &Secrets) -> Result<Table> {
    nested(lua, &panel.items, &|leaf| match leaf {
        Leaf::Option(option) => values.get(option.path.as_str()).cloned().unwrap_or_else(|| option.kind.default_value()).to_lua(lua),
        Leaf::Secret(secret) => match secrets.get(secret.path.as_str()) {
            Some(value) => Ok(Value::String(lua.create_string(value.expose())?)),
            None => Ok(Value::Nil),
        },
    })
}

/// A value's type as Luau calls it, whose numbers are all one type.
pub fn type_name(value: &Value) -> &'static str {
    match value {
        Value::Integer(_) => "number",
        value => value.type_name(),
    }
}

/// The values a script wrote for `panel`'s options, in a table shaped as `options_table` makes one. Those it
/// left out aren't in the result.
pub fn values_of_table(panel: &Panel, table: &Table) -> Result<Values, String> {
    let mut values = Values::new();
    read_table(&panel.items, table, "", &mut values)?;
    Ok(values)
}

fn read_table(items: &[Item], table: &Table, within: &str, values: &mut Values) -> Result<(), String> {
    for pair in table.pairs::<Value, Value>() {
        let (key, value) = pair.map_err(|e| e.to_string())?;
        let name = key.to_string().map_err(|e| e.to_string())?;
        let path = format!("{within}{name}");
        let declared = items.iter().find(|item| item.key() == Some(name.as_str()));
        match (declared, value) {
            (Some(Item::Option(option)), value) => {
                let read = option.kind.read(&path, value)?;
                if let Some(why) = option.kind.refuses(&read) {
                    return Err(format!("the option {path}: {why}"));
                }
                values.insert(path, read);
            }
            (Some(Item::Section { items, .. }), Value::Table(section)) => read_table(items, &section, &format!("{path}."), values)?,
            (Some(Item::Section { .. }), value) => return Err(format!("the options {path} must be a table, not a {}", type_name(&value))),
            _ => {
                let known: Vec<&str> = items.iter().filter_map(Item::key).collect();
                let known = if known.is_empty() { "none".to_owned() } else { known.join(", ") };
                return Err(format!("no option {path} (it has: {known})"));
            }
        }
    }
    Ok(())
}

/// The secrets `panel` declares that `store` holds for `package`, a qualified id.
pub fn read_secrets(store: &dyn SecretStore, package: &str, panel: &Panel) -> Result<Secrets> {
    let mut secrets = Secrets::new();
    for secret in panel.secrets() {
        let name = SecretName::new(package, secret.path.as_str())?;
        if let Some(value) = store.read(&name).with_context(|| format!("reading the secret {}", secret.path))? {
            secrets.insert(secret.path.to_string(), value);
        }
    }
    Ok(secrets)
}

/// The paths whose secret was set, replaced or removed between `before` and `now`.
pub fn changed_secrets(before: &Secrets, now: &Secrets) -> BTreeSet<String> {
    before.keys().chain(now.keys()).filter(|path| before.get(*path) != now.get(*path)).cloned().collect()
}

/// `changed` for `host.luau`: the same shape, each option or secret `true` if its path is in `changed`,
/// or every one `true` when `changed` is `None` (the first call).
pub fn changed_table(lua: &Lua, panel: &Panel, changed: Option<&BTreeSet<String>>) -> Result<Table> {
    nested(lua, &panel.items, &|leaf| Ok(Value::Boolean(changed.is_none_or(|c| c.contains(leaf.path().as_str())))))
}

/// `changed_table` without the secrets, for `keyboard.luau`.
pub fn current_changed_table(lua: &Lua, panel: &Panel, changed: Option<&BTreeSet<String>>) -> Result<Table> {
    nested(lua, &panel.items, &|leaf| match leaf {
        Leaf::Option(option) => Ok(Value::Boolean(changed.is_none_or(|c| c.contains(option.path.as_str())))),
        Leaf::Secret(_) => Ok(Value::Nil),
    })
}

fn nested(lua: &Lua, items: &[Item], leaf: &dyn Fn(Leaf) -> mlua::Result<Value>) -> Result<Table> {
    let table = lua.create_table().lua_context("creating options")?;
    for item in items {
        match item {
            Item::Option(option) => table.raw_set(option.path.key(), leaf(Leaf::Option(option)).lua_context("filling options")?).lua_context("filling options")?,
            Item::Secret(secret) => table.raw_set(secret.path.key(), leaf(Leaf::Secret(secret)).lua_context("filling options")?).lua_context("filling options")?,
            Item::Section { path, items, .. } => table.raw_set(path.key(), nested(lua, items, leaf)?).lua_context("filling options")?,
            Item::Heading(_) => {}
        }
    }
    Ok(table)
}

/// `any(section)`: whether any `true` sits anywhere in a section of `changed`.
pub fn any_function(lua: &Lua) -> Result<Function> {
    fn any(table: &Table) -> mlua::Result<bool> {
        for pair in table.pairs::<Value, Value>() {
            match pair?.1 {
                Value::Boolean(true) => return Ok(true),
                Value::Table(inner) if any(&inner)? => return Ok(true),
                _ => {}
            }
        }
        Ok(false)
    }
    lua.create_function(|_, section: Value| match section {
        Value::Table(table) => any(&table),
        Value::Boolean(b) => Ok(b),
        other => Err(mlua::Error::runtime(format!("any takes a section of changed, not a {}", other.type_name()))),
    })
    .lua_context("creating any")
}

/// The kind of an option, made by `field.color(...)`, `field.range(...)` and the rest.
#[derive(Clone)]
struct Field(Kind);

impl UserData for Field {
    fn add_methods<M: UserDataMethods<Self>>(methods: &mut M) {
        fn chain(
            name: &'static str,
            apply: fn(&mut Kind, Value) -> Result<(), String>,
        ) -> impl Fn(&Lua, (AnyUserData, Value)) -> mlua::Result<AnyUserData> {
            move |_, (field, value): (AnyUserData, Value)| {
                apply(&mut field.borrow_mut::<Field>()?.0, value).map_err(|why| mlua::Error::runtime(format!(":{name}: {why}")))?;
                Ok(field)
            }
        }
        methods.add_function(
            "step",
            chain("step", |kind, value| match kind {
                Kind::Range { step, .. } | Kind::Number { step, .. } => {
                    let n = positive(&value)?;
                    *step = Some(n);
                    Ok(())
                }
                other => Err(format!("doesn't apply to a {} option", other.name())),
            }),
        );
        methods.add_function(
            "unit",
            chain("unit", |kind, value| match kind {
                Kind::Range { unit, .. } | Kind::Number { unit, .. } => {
                    *unit = Some(text(&value)?);
                    Ok(())
                }
                other => Err(format!("doesn't apply to a {} option", other.name())),
            }),
        );
        methods.add_function(
            "min",
            chain("min", |kind, value| match kind {
                Kind::Number { min, .. } => {
                    *min = Some(number(&value)?);
                    Ok(())
                }
                other => Err(format!("doesn't apply to a {} option", other.name())),
            }),
        );
        methods.add_function(
            "max",
            chain("max", |kind, value| match kind {
                Kind::Number { max, .. } => {
                    *max = Some(number(&value)?);
                    Ok(())
                }
                other => Err(format!("doesn't apply to a {} option", other.name())),
            }),
        );
        methods.add_function(
            "placeholder",
            chain("placeholder", |kind, value| match kind {
                Kind::Text { placeholder, .. } => {
                    *placeholder = Some(text(&value)?);
                    Ok(())
                }
                other => Err(format!("doesn't apply to a {} option", other.name())),
            }),
        );
        methods.add_function(
            "max_length",
            chain("max_length", |kind, value| match kind {
                Kind::Text { max_length, .. } => {
                    let n = positive(&value)?;
                    if n.fract() != 0.0 {
                        return Err(format!("{n} isn't a whole number"));
                    }
                    *max_length = Some(n as u32);
                    Ok(())
                }
                other => Err(format!("doesn't apply to a {} option", other.name())),
            }),
        );
        methods.add_function(
            "alpha",
            chain("alpha", |kind, value| match kind {
                Kind::Color { alpha, .. } => match value {
                    Value::Boolean(b) => {
                        *alpha = b;
                        Ok(())
                    }
                    other => Err(format!("must be a boolean, not a {}", other.type_name())),
                },
                other => Err(format!("doesn't apply to a {} option", other.name())),
            }),
        );
    }
}

fn number(value: &Value) -> Result<f64, String> {
    match value {
        Value::Number(n) => Ok(*n),
        Value::Integer(n) => Ok(*n as f64),
        other => Err(format!("must be a number, not a {}", other.type_name())),
    }
}

fn positive(value: &Value) -> Result<f64, String> {
    let n = number(value)?;
    if n > 0.0 { Ok(n) } else { Err(format!("must be a number above 0, not {n}")) }
}

fn text(value: &Value) -> Result<String, String> {
    match value {
        Value::String(s) => s.to_str().map(|s| s.to_owned()).map_err(|e| e.to_string()),
        other => Err(format!("must be a string, not a {}", other.type_name())),
    }
}

/// What `option(...)` and `secret(...)` return, for `:visible(...)` and `:hint(...)`.
struct Handle {
    state: Rc<RefCell<State>>,
    declared: Declared,
}

#[derive(Clone, Copy)]
enum Declared {
    Option(usize),
    Secret(usize),
}

impl Handle {
    fn set(&self, visible: Option<bool>, hint: Option<String>) {
        let mut state = self.state.borrow_mut();
        let (shown, help) = match self.declared {
            Declared::Option(index) => {
                let option = &mut state.options[index];
                (&mut option.visible, &mut option.hint)
            }
            Declared::Secret(index) => {
                let secret = &mut state.secrets[index];
                (&mut secret.visible, &mut secret.hint)
            }
        };
        if let Some(visible) = visible {
            *shown = visible;
        }
        if hint.is_some() {
            *help = hint;
        }
    }
}

impl UserData for Handle {
    fn add_methods<M: UserDataMethods<Self>>(methods: &mut M) {
        methods.add_function("visible", |_, (handle, shown): (AnyUserData, bool)| {
            handle.borrow::<Handle>()?.set(Some(shown), None);
            Ok(handle)
        });
        methods.add_function("hint", |_, (handle, hint): (AnyUserData, String)| {
            handle.borrow::<Handle>()?.set(None, Some(hint));
            Ok(handle)
        });
    }
}

/// A section being built; options are indexes into `State::options`.
struct Frame {
    path: OptionPath,
    label: String,
    items: Vec<Built>,
}

enum Built {
    Section(Frame),
    Option(usize),
    Secret(usize),
    Heading(String),
}

#[derive(Default)]
struct State {
    top: Vec<Built>,
    /// Sections still open, innermost last
    sections: Vec<Frame>,
    options: Vec<OptionItem>,
    secrets: Vec<SecretItem>,
    paths: BTreeSet<OptionPath>,
}

impl State {
    fn parent(&self) -> Option<&OptionPath> {
        self.sections.last().map(|frame| &frame.path)
    }

    fn items(&mut self) -> &mut Vec<Built> {
        match self.sections.last_mut() {
            Some(frame) => &mut frame.items,
            None => &mut self.top,
        }
    }

    /// The path `key` gets in the section being built, refused if something already has it.
    fn claim(&mut self, key: &str) -> mlua::Result<OptionPath> {
        let path = OptionPath::new(self.parent(), key);
        if !self.paths.insert(path.clone()) {
            return Err(mlua::Error::runtime(format!("{path} is declared twice")));
        }
        Ok(path)
    }
}

/// The paths of the secrets declared so far, which `current` refuses by name.
type SecretPaths = Rc<RefCell<BTreeSet<String>>>;

fn execute(source: &str, values: &Values) -> Result<Panel> {
    Ok(run_config(source, values, None)?.0)
}

/// Runs `config.luau`. With `actions` (each one's values), it's a key set's, and `action(...)` declares them.
fn run_config(source: &str, values: &Values, actions: Option<&ActionValues>) -> Result<(Panel, Vec<ConfigAction>)> {
    let vm = Vm::with(Standard::Repeatable)?;
    let lua = vm.lua();
    install_fields(lua)?;
    lua.globals().set("color", crate::color::color_api(lua)?).lua_context("installing color")?;
    vm.seal()?;
    let set = Scope::new(lua, values.clone())?;
    lua.globals().set("current", &set.current).lua_context("injecting current")?;
    let scopes: Scopes = Rc::new(RefCell::new(vec![Rc::clone(&set)]));
    install_structure(lua, &scopes)?;
    let declared = Rc::new(RefCell::new(Vec::new()));
    if let Some(actions) = actions {
        install_action(lua, &scopes, actions, &declared)?;
    }
    vm.load::<()>(source, "config.luau")?;
    let panel = panel_of(set.state.take())?;
    Ok((panel, declared.take()))
}

fn panel_of(mut state: State) -> Result<Panel> {
    ensure!(state.sections.is_empty(), "a section didn't finish");
    for option in &state.options {
        check_kind(option).with_context(|| format!("option {}", option.path))?;
    }
    let top = std::mem::take(&mut state.top);
    Ok(Panel { items: finish(top, &state) })
}

/// What `option` and the rest fill: the options declared so far, the values chosen for them, `current` and
/// its sections' tables, and the secrets `current` refuses.
struct Scope {
    state: Rc<RefCell<State>>,
    values: Values,
    current: Table,
    sections: RefCell<BTreeMap<OptionPath, Table>>,
    secrets: SecretPaths,
}

/// The set's own scope, then an action's while its body runs.
type Scopes = Rc<RefCell<Vec<Rc<Scope>>>>;

impl Scope {
    fn new(lua: &Lua, values: Values) -> Result<Rc<Self>> {
        let secrets = SecretPaths::default();
        let current = guarded_table(lua, "", &secrets)?;
        Ok(Rc::new(Self { state: Rc::default(), values, current, sections: RefCell::default(), secrets }))
    }

    fn table(&self, section: Option<&OptionPath>) -> Table {
        match section {
            None => self.current.clone(),
            Some(path) => self.sections.borrow()[path].clone(),
        }
    }

    /// Runs `body` with this scope the innermost one, and takes it off again even if the body fails:
    /// a script can catch that with `pcall` and carry on.
    fn run(self: &Rc<Self>, lua: &Lua, scopes: &Scopes, body: &Function) -> mlua::Result<()> {
        let outer = innermost(scopes);
        scopes.borrow_mut().push(Rc::clone(self));
        lua.globals().set("current", &self.current)?;
        let ran = body.call::<()>(());
        scopes.borrow_mut().pop();
        lua.globals().set("current", &outer.current)?;
        ran
    }
}

fn innermost(scopes: &Scopes) -> Rc<Scope> {
    Rc::clone(scopes.borrow().last().expect("the set's own scope is never taken off"))
}

/// Each action's values, by its id.
pub type ActionValues = BTreeMap<String, Values>;

/// An action a key set's `config.luau` declares with `action(...)`, and the options each placed one has.
#[derive(Clone, Debug, PartialEq)]
pub struct ConfigAction {
    pub id: String,
    pub title: String,
    pub prevents_default: bool,
    pub panel: Panel,
}

/// A key set's `config.luau` run: the set's own options, and its actions.
#[derive(Clone, Debug, PartialEq)]
pub struct KeySetConfig {
    pub panel: Panel,
    pub actions: Vec<ConfigAction>,
}

impl KeySetConfig {
    pub fn action(&self, id: &str) -> Option<&ConfigAction> {
        self.actions.iter().find(|action| action.id == id)
    }

    /// A layer's: nothing sets options of the layer itself.
    pub fn check_for_layer(&self) -> Result<()> {
        if let Some(option) = self.panel.options().first() {
            bail!("the option {} is outside an action: a layer has no options of its own, so put it in an action or write the value in keyboard.luau", option.path);
        }
        Ok(())
    }
}

/// A key set's `config.luau`: options at the top are the set's, and `action(id, title, { prevents_default }, body)`
/// declares an action, whose body declares the options each placed copy of it has. Secrets are refused, as the
/// keys run on the keyboard.
pub struct KeySetScript {
    source: String,
}

impl KeySetScript {
    pub fn new(source: &str) -> Self {
        Self { source: source.to_owned() }
    }

    pub fn first_pass(&self) -> Result<KeySetConfig> {
        self.execute(&Values::new(), &ActionValues::new())
    }

    /// A run for the set's values and each action's (already resolved), refused if it declares different actions
    /// or options than `first`.
    pub fn run(&self, first: &KeySetConfig, values: &Values, actions: &ActionValues) -> Result<KeySetConfig> {
        let config = self.execute(values, actions)?;
        let ids = |c: &KeySetConfig| c.actions.iter().map(|k| k.id.clone()).collect::<Vec<_>>();
        ensure!(ids(first) == ids(&config), "config.luau declared different actions for these values; every run must declare the same actions");
        ensure!(first.panel.signature() == config.panel.signature(), "config.luau declared different set options for these values");
        for (before, now) in first.actions.iter().zip(&config.actions) {
            ensure!(before.panel.signature() == now.panel.signature(), "config.luau declared different options for the action {} for these values", now.id);
        }
        Ok(config)
    }

    fn execute(&self, values: &Values, actions: &ActionValues) -> Result<KeySetConfig> {
        let (panel, actions) = run_config(&self.source, values, Some(actions))?;
        let secret = panel.secrets().first().map(|s| s.path.to_string()).or_else(|| actions.iter().find_map(|k| k.panel.secrets().first().map(|s| format!("{}.{}", k.id, s.path))));
        if let Some(secret) = secret {
            bail!("secret {secret}: a package with actions can't have secrets, as its actions run on the keyboard");
        }
        Ok(KeySetConfig { panel, actions })
    }
}

fn finish(items: Vec<Built>, state: &State) -> Vec<Item> {
    items
        .into_iter()
        .map(|built| match built {
            Built::Option(index) => Item::Option(state.options[index].clone()),
            Built::Secret(index) => Item::Secret(state.secrets[index].clone()),
            Built::Heading(text) => Item::Heading(text),
            Built::Section(frame) => Item::Section { path: frame.path, label: frame.label, items: finish(frame.items, state) },
        })
        .collect()
}

fn check_kind(option: &OptionItem) -> Result<()> {
    match &option.kind {
        Kind::Range { default, min, max, .. } => {
            ensure!(min < max, "its max {max} must be above its min {min}");
            ensure!((min..=max).contains(&default), "its default {default} is outside {min} to {max}");
        }
        Kind::Number { default, min, max, .. } => {
            if let (Some(min), Some(max)) = (min, max) {
                ensure!(min <= max, "its max {max} can't be below its min {min}");
            }
            ensure!(option.kind.refuses(&option.kind.default_value()).is_none(), "its default {default} is outside its limits");
        }
        Kind::Choice { default, values } => {
            ensure!(!values.is_empty(), "it needs at least one value to choose from");
            let unique: BTreeSet<&String> = values.iter().collect();
            ensure!(unique.len() == values.len(), "a value is listed twice");
            ensure!(values.contains(default), "its default {default:?} isn't one of {}", values.join(", "));
        }
        Kind::Text { .. } => {
            ensure!(option.kind.refuses(&option.kind.default_value()).is_none(), "its default is longer than its max_length")
        }
        Kind::Color { .. } | Kind::Toggle { .. } => {}
    }
    Ok(())
}

/// `current` or one of its sections (`section` is its path, empty for `current` itself). A missing key
/// is an error naming the path, so a misspelt or later option, or a secret, is reported.
fn guarded_table(lua: &Lua, section: &str, secrets: &SecretPaths) -> Result<Table> {
    let table = lua.create_table().lua_context("creating current")?;
    let metatable = lua.create_table().lua_context("creating current")?;
    let section = section.to_owned();
    let secrets = Rc::clone(secrets);
    let missing = lua
        .create_function(move |_, (_, key): (Table, String)| -> mlua::Result<()> {
            let path = if section.is_empty() { key } else { format!("{section}.{key}") };
            if secrets.borrow().contains(&path) {
                return Err(mlua::Error::runtime(format!("current.{path} is a secret, and config.luau can't read secrets")));
            }
            Err(mlua::Error::runtime(format!("current.{path} isn't declared yet; options read only those declared above them")))
        })
        .lua_context("creating current")?;
    metatable.raw_set(MetaMethod::Index.name(), missing).lua_context("creating current")?;
    table.set_metatable(Some(metatable)).lua_context("creating current")?;
    Ok(table)
}

fn install_fields(lua: &Lua) -> Result<()> {
    let field = lua.create_table().lua_context("creating field")?;
    let functions: [(&str, Function); 6] = [
        (
            "color",
            lua.create_function(|_, value: Value| {
                let v = crate::color::colour("field.color", value).map_err(mlua::Error::runtime)?;
                Ok(Field(Kind::Color { default: [v.x(), v.y(), v.z(), v.w()], alpha: true }))
            })
            .lua_context("creating field.color")?,
        ),
        (
            "range",
            lua.create_function(|_, (default, min, max): (f64, f64, f64)| {
                Ok(Field(Kind::Range { default, min, max, step: None, unit: None }))
            })
            .lua_context("creating field.range")?,
        ),
        (
            "number",
            lua.create_function(|_, default: f64| Ok(Field(Kind::Number { default, min: None, max: None, step: None, unit: None })))
                .lua_context("creating field.number")?,
        ),
        ("toggle", lua.create_function(|_, default: bool| Ok(Field(Kind::Toggle { default }))).lua_context("creating field.toggle")?),
        (
            "text",
            lua.create_function(|_, default: String| Ok(Field(Kind::Text { default, placeholder: None, max_length: None })))
                .lua_context("creating field.text")?,
        ),
        (
            "choice",
            lua.create_function(|_, (default, values): (String, Vec<String>)| Ok(Field(Kind::Choice { default, values })))
                .lua_context("creating field.choice")?,
        ),
    ];
    for (name, function) in functions {
        field.set(name, function).lua_context("installing the option fields")?;
    }
    lua.globals().set("field", field).lua_context("installing field")?;
    Ok(())
}

fn runtime(e: anyhow::Error) -> mlua::Error {
    mlua::Error::runtime(format!("{e:#}"))
}

/// `option`, `secret`, `section` and `heading`, which record into the innermost scope and fill `current` as they go.
fn install_structure(lua: &Lua, scopes: &Scopes) -> Result<()> {
    let globals = lua.globals();

    let recording = Rc::clone(scopes);
    let option = lua
        .create_function(move |lua, (key, second, third): (String, Value, Option<Value>)| {
            check_key(&key).map_err(runtime)?;
            let (label, field) = match third {
                Some(field) => (text(&second).map_err(|why| mlua::Error::runtime(format!("option {key}: the label {why}")))?, field),
                None => (label_from_key(&key), second),
            };
            let Value::UserData(field) = field else {
                return Err(mlua::Error::runtime(format!("option {key} needs a field such as field.range(...) or field.color(...)")));
            };
            let kind = field
                .borrow::<Field>()
                .map_err(|_| mlua::Error::runtime(format!("option {key} needs a field such as field.range(...) or field.color(...)")))?
                .0
                .clone();
            let scope = innermost(&recording);
            let mut state = scope.state.borrow_mut();
            let table = scope.table(state.parent());
            let path = state.claim(&key)?;
            let value = scope.values.get(path.as_str()).cloned().unwrap_or_else(|| kind.default_value());
            table.raw_set(key, value.to_lua(lua)?)?;
            let index = state.options.len();
            state.options.push(OptionItem { path, label, kind, visible: true, hint: None });
            state.items().push(Built::Option(index));
            Ok(Handle { state: Rc::clone(&scope.state), declared: Declared::Option(index) })
        })
        .lua_context("creating option")?;
    globals.set("option", option).lua_context("installing option")?;

    let recording = Rc::clone(scopes);
    let secret = lua
        .create_function(move |_, (key, label, rest): (String, Option<Value>, Variadic<Value>)| {
            check_key(&key).map_err(runtime)?;
            if !rest.is_empty() {
                return Err(mlua::Error::runtime(format!("secret {key} takes a key and a label only: a secret has no default")));
            }
            let label = match label {
                Some(label) => text(&label).map_err(|why| mlua::Error::runtime(format!("secret {key}: the label {why}")))?,
                None => label_from_key(&key),
            };
            let scope = innermost(&recording);
            let mut state = scope.state.borrow_mut();
            let path = state.claim(&key)?;
            scope.secrets.borrow_mut().insert(path.to_string());
            let index = state.secrets.len();
            state.secrets.push(SecretItem { path, label, visible: true, hint: None });
            state.items().push(Built::Secret(index));
            Ok(Handle { state: Rc::clone(&scope.state), declared: Declared::Secret(index) })
        })
        .lua_context("creating secret")?;
    globals.set("secret", secret).lua_context("installing secret")?;

    let recording = Rc::clone(scopes);
    let section = lua
        .create_function(move |lua, (key, second, third): (String, Value, Option<Function>)| {
            check_key(&key).map_err(runtime)?;
            let (label, body) = match (third, second) {
                (Some(body), label) => (text(&label).map_err(|why| mlua::Error::runtime(format!("section {key}: the label {why}")))?, body),
                (None, Value::Function(body)) => (label_from_key(&key), body),
                (None, _) => return Err(mlua::Error::runtime(format!("section {key} needs a function holding its options"))),
            };
            let scope = innermost(&recording);
            let path = {
                let mut state = scope.state.borrow_mut();
                let outer = scope.table(state.parent());
                let path = state.claim(&key)?;
                let table = guarded_table(lua, path.as_str(), &scope.secrets).map_err(runtime)?;
                outer.raw_set(key, &table)?;
                scope.sections.borrow_mut().insert(path.clone(), table);
                state.sections.push(Frame { path: path.clone(), label, items: Vec::new() });
                path
            };
            body.call::<()>(())?;
            let mut state = scope.state.borrow_mut();
            let frame = state.sections.pop().expect("the section's frame");
            debug_assert_eq!(frame.path, path);
            state.items().push(Built::Section(frame));
            Ok(())
        })
        .lua_context("creating section")?;
    globals.set("section", section).lua_context("installing section")?;

    let recording = Rc::clone(scopes);
    let heading = lua
        .create_function(move |_, text: String| {
            innermost(&recording).state.borrow_mut().items().push(Built::Heading(text));
            Ok(())
        })
        .lua_context("creating heading")?;
    globals.set("heading", heading).lua_context("installing heading")?;
    Ok(())
}

/// `action(id, title, { prevents_default }, body)`, at the top of a key set's `config.luau`. Its body runs in a
/// scope of its own: its options and its `current` are that action's. `key`, its old name, says so.
fn install_action(lua: &Lua, scopes: &Scopes, values: &ActionValues, declared: &Rc<RefCell<Vec<ConfigAction>>>) -> Result<()> {
    let (scopes, values, declared) = (Rc::clone(scopes), values.clone(), Rc::clone(declared));
    let action = lua
        .create_function(move |lua, (id, title, flags, body): (String, String, Option<Table>, Option<Function>)| {
            check_key(&id).map_err(|e| mlua::Error::runtime(format!("action {id:?}: {e:#}")))?;
            if scopes.borrow().len() > 1 {
                return Err(mlua::Error::runtime(format!("action {id} is inside another action; actions are declared at the top of config.luau")));
            }
            if innermost(&scopes).state.borrow().parent().is_some() {
                return Err(mlua::Error::runtime(format!("action {id} is inside a section; actions are declared at the top of config.luau")));
            }
            if declared.borrow().iter().any(|a: &ConfigAction| a.id == id) {
                return Err(mlua::Error::runtime(format!("action {id} is declared twice")));
            }
            let prevents_default = match &flags {
                Some(flags) => flags.get::<Option<bool>>("prevents_default")?.unwrap_or(false),
                None => false,
            };
            let scope = Scope::new(lua, values.get(&id).cloned().unwrap_or_default()).map_err(runtime)?;
            if let Some(body) = body {
                scope.run(lua, &scopes, &body)?;
            }
            let panel = panel_of(scope.state.take()).map_err(|e| mlua::Error::runtime(format!("action {id}: {e:#}")))?;
            declared.borrow_mut().push(ConfigAction { id, title, prevents_default, panel });
            Ok(())
        })
        .lua_context("creating action")?;
    let old = lua
        .create_function(|_, _: mlua::MultiValue| -> mlua::Result<()> { Err(mlua::Error::runtime("key(...) is now action(...), with the same arguments")) })
        .lua_context("creating key")?;
    lua.globals().set("action", action).lua_context("installing action")?;
    lua.globals().set("key", old).lua_context("installing key")
}

#[cfg(test)]
mod tests {
    use super::*;

    const GRADIENT: &str = r##"
        section("colours", function()
            option("night", "Night sky", field.color(color.hex("#0f0a29")))
            option("palette", field.choice("dusk", { "dusk", "dawn", "custom" }))
            option("accent", field.color(color.hex("#d66b78"))):visible(current.colours.palette == "custom")
        end)
        heading("Movement")
        section("motion", function()
            option("drift_speed", field.range(0.08, 0, 0.5):step(0.01))
            section("rings", "Ring effects", function()
                option("on", field.toggle(true))
                option("speed", field.range(1, 0, 4)):visible(current.motion.rings.on):hint("How fast rings grow")
            end)
        end)
    "##;

    fn script() -> OptionsScript {
        OptionsScript::new(GRADIENT)
    }

    #[test]
    fn the_first_pass_records_the_panel_in_order_with_defaults() {
        let panel = script().first_pass().unwrap();
        let paths: Vec<&str> = panel.options().iter().map(|o| o.path.as_str()).collect();
        assert_eq!(
            paths,
            ["colours.night", "colours.palette", "colours.accent", "motion.drift_speed", "motion.rings.on", "motion.rings.speed"]
        );
        let options = panel.options();
        assert_eq!(options[0].label, "Night sky");
        assert_eq!(options[3].label, "Drift speed");
        assert!(!options[2].visible, "the accent shows only for the custom palette");
        assert!(options[5].visible);
        assert_eq!(options[5].hint.as_deref(), Some("How fast rings grow"));
        assert!(matches!(panel.items[1], Item::Heading(ref t) if t == "Movement"));
        let Item::Section { items, .. } = &panel.items[2] else { panic!("motion is a section") };
        assert!(matches!(&items[1], Item::Section { label, .. } if label == "Ring effects"));
        assert_eq!(panel.defaults()["motion.drift_speed"], OptionValue::Number(0.08));
    }

    #[test]
    fn a_rerun_with_values_changes_only_what_is_shown() {
        let script = script();
        let first = script.first_pass().unwrap();
        let chosen = Values::from([
            ("colours.palette".to_owned(), OptionValue::Text("custom".into())),
            ("motion.rings.on".to_owned(), OptionValue::Bool(false)),
        ]);
        let resolved = first.resolve(&chosen);
        assert!(resolved.dropped.is_empty());
        let panel = script.run(&first, &resolved.values).unwrap();
        let options = panel.options();
        assert!(options[2].visible && !options[5].visible);
    }

    #[test]
    fn a_run_that_declares_different_options_is_refused() {
        let script = OptionsScript::new(
            r#"option("mode", field.choice("a", { "a", "b" })) if current.mode == "b" then option("extra", field.toggle(true)) end"#,
        );
        let first = script.first_pass().unwrap();
        let values = first.resolve(&Values::from([("mode".to_owned(), OptionValue::Text("b".into()))])).values;
        let error = format!("{:#}", script.run(&first, &values).unwrap_err());
        assert!(error.contains("new: extra") && error.contains("only visibility may change"), "{error}");
    }

    #[test]
    fn values_that_no_longer_fit_are_dropped_with_why() {
        let first = script().first_pass().unwrap();
        let chosen = Values::from([
            ("motion.drift_speed".to_owned(), OptionValue::Number(9.0)),
            ("colours.palette".to_owned(), OptionValue::Text("noon".into())),
            ("gone".to_owned(), OptionValue::Bool(true)),
            ("colours.night".to_owned(), OptionValue::Number(1.0)),
        ]);
        let resolved = first.resolve(&chosen);
        assert_eq!(resolved.dropped.len(), 4, "{:?}", resolved.dropped);
        assert_eq!(resolved.values["motion.drift_speed"], OptionValue::Number(0.08));
    }

    #[test]
    fn mistakes_are_named() {
        let error = |source: &str| format!("{:#}", OptionsScript::new(source).first_pass().unwrap_err());
        assert!(error(r#"option("a", field.range(5, 0, 1))"#).contains("default 5 is outside 0 to 1"));
        assert!(error(r#"option("a", field.toggle(true):step(1))"#).contains(":step: doesn't apply to a toggle option"));
        assert!(error(r#"option("a", field.toggle(true)) option("a", field.toggle(false))"#).contains("a is declared twice"));
        assert!(error(r#"option("Bad", field.toggle(true))"#).contains("isn't a valid key"));
        assert!(error(r#"option("a", field.toggle(current.b))"#).contains("current.b isn't declared yet"));
        assert!(error(r#"option("c", field.choice("x", { "y" }))"#).contains("isn't one of y"));
        assert!(error(r#"option("c", field.color("red"))"#).contains("field.color: a colour must be a Color"));
        assert!(error(r#"option("c", color("red"))"#).contains("attempt to call a table value"));
        let clock = error("local t = os.clock()");
        assert!(clock.contains("attempt to index nil"), "the VM has no clock: {clock}");
        let random = error("local n = math.random()");
        assert!(random.contains("attempt to call a nil value"), "the VM has no randomness: {random}");
    }

    #[test]
    fn definitions_mirror_the_sections_with_exact_choices() {
        let definitions = script().first_pass().unwrap().definitions();
        assert!(definitions.contains("export type Options = {\n    colours: {\n        night: Color,\n        palette: \"dusk\" | \"dawn\" | \"custom\",\n        accent: Color,\n    },\n    motion: {\n        drift_speed: number,\n        rings: {\n            on: boolean,\n            speed: number,\n        },\n    },\n}\n"), "{definitions}");
        assert!(definitions.contains("export type Changed = {\n    colours: {\n        night: boolean,"), "{definitions}");
    }

    #[test]
    fn options_and_changed_nest_by_section_for_the_host() {
        let first = script().first_pass().unwrap();
        let values = first.resolve(&Values::from([("motion.rings.speed".to_owned(), OptionValue::Number(3.0))])).values;
        let lua = Lua::new();
        lua.globals().set("options", options_table(&lua, &first, &values, &Secrets::new()).unwrap()).unwrap();
        let changed = BTreeSet::from(["motion.rings.speed".to_owned()]);
        lua.globals().set("changed", changed_table(&lua, &first, Some(&changed)).unwrap()).unwrap();
        lua.globals().set("any", any_function(&lua).unwrap()).unwrap();
        let check: bool = lua
            .load("return options.motion.rings.speed == 3 and options.colours.palette == 'dusk' and changed.motion.rings.speed and not changed.colours.night and any(changed.motion) and not any(changed.colours)")
            .eval()
            .unwrap();
        assert!(check);
        let all = changed_table(&lua, &first, None).unwrap();
        lua.globals().set("all", all).unwrap();
        assert!(lua.load("return all.colours.night and all.motion.rings.on").eval::<bool>().unwrap());
    }

    const WEATHER: &str = r#"
        option("city", field.text("London"))
        section("account", function()
            secret("token", "API token"):hint("From your weather service")
            option("units", field.choice("metric", { "metric", "imperial" }))
        end)
    "#;

    #[test]
    fn a_secret_is_declared_with_its_label_and_has_no_value() {
        let panel = OptionsScript::new(WEATHER).first_pass().unwrap();
        let secrets = panel.secrets();
        assert_eq!(secrets.len(), 1);
        assert_eq!((secrets[0].path.as_str(), secrets[0].label.as_str()), ("account.token", "API token"));
        assert_eq!(secrets[0].hint.as_deref(), Some("From your weather service"));
        assert!(panel.options().iter().all(|o| o.path.as_str() != "account.token"));
        assert!(!panel.defaults().contains_key("account.token"));
        assert!(panel.is_secret("account.token") && !panel.is_secret("city"));
        let unlabelled = OptionsScript::new(r#"secret("api_key"):visible(false)"#).first_pass().unwrap();
        let secret = unlabelled.secrets()[0];
        assert_eq!((secret.label.as_str(), secret.visible), ("Api key", false));
    }

    #[test]
    fn options_luau_cant_read_a_secret_or_give_it_a_default() {
        let error = |source: &str| format!("{:#}", OptionsScript::new(source).first_pass().unwrap_err());
        let read = error(r#"section("a", function() secret("token") end) option("x", field.toggle(current.a.token ~= nil))"#);
        assert!(read.contains("current.a.token is a secret"), "{read}");
        assert!(error(r#"secret("token", "Token", "hunter2")"#).contains("a secret has no default"));
        assert!(error(r#"secret("token", field.text("hunter2"))"#).contains("secret token: the label must be a string"));
        assert!(error(r#"option("token", field.toggle(true)) secret("token")"#).contains("token is declared twice"));
    }

    #[test]
    fn secrets_need_a_host_luau() {
        let panel = OptionsScript::new(WEATHER).first_pass().unwrap();
        assert!(panel.check_secrets_have_a_host(true).is_ok());
        let error = panel.check_secrets_have_a_host(false).unwrap_err().to_string();
        assert!(error.contains("the secret account.token, but only host.luau can read secrets"), "{error}");
        assert!(script().first_pass().unwrap().check_secrets_have_a_host(false).is_ok());
    }

    #[test]
    fn every_run_must_declare_the_same_secrets() {
        let script = OptionsScript::new(r#"option("on", field.toggle(false)) if current.on then secret("token") end"#);
        let first = script.first_pass().unwrap();
        let values = first.resolve(&Values::from([("on".to_owned(), OptionValue::Bool(true))])).values;
        let error = format!("{:#}", script.run(&first, &values).unwrap_err());
        assert!(error.contains("new: token"), "{error}");
    }

    #[test]
    fn a_stored_value_at_a_secrets_path_is_dropped_without_showing_it() {
        let panel = OptionsScript::new(WEATHER).first_pass().unwrap();
        let resolved = panel.resolve(&Values::from([("account.token".to_owned(), OptionValue::Text("hunter2".into()))]));
        assert_eq!(resolved.dropped, ["account.token: it's a secret, which can't be in a theme"]);
        assert!(!resolved.values.contains_key("account.token"));
        let stored = serde_json::Map::from_iter([("account.token".to_owned(), serde_json::json!("hunter2"))]);
        assert_eq!(panel.resolve_stored(&stored), resolved);
    }

    #[test]
    fn host_luau_gets_a_secret_only_when_handed_one() {
        let panel = OptionsScript::new(WEATHER).first_pass().unwrap();
        let lua = Lua::new();
        let token = Secrets::from([("account.token".to_owned(), Secret::new("hunter2".into()).unwrap())]);
        lua.globals().set("with", options_table(&lua, &panel, &Values::new(), &token).unwrap()).unwrap();
        lua.globals().set("without", options_table(&lua, &panel, &Values::new(), &Secrets::new()).unwrap()).unwrap();
        let changed = BTreeSet::from(["account.token".to_owned()]);
        lua.globals().set("changed", changed_table(&lua, &panel, Some(&changed)).unwrap()).unwrap();
        lua.globals().set("any", any_function(&lua).unwrap()).unwrap();
        let check: bool = lua
            .load("return with.account.token == 'hunter2' and without.account.token == nil and without.account.units == 'metric' and changed.account.token and not changed.city and any(changed.account)")
            .eval()
            .unwrap();
        assert!(check);
    }

    #[test]
    fn only_the_declared_secrets_are_read_and_changes_are_found_by_path() {
        let panel = OptionsScript::new(WEATHER).first_pass().unwrap();
        let store = glassdeck_platform::secrets::MemorySecrets::default();
        let secret = |text: &str| Secret::new(text.into()).unwrap();
        let name = |path: &str| SecretName::new("widget.local.user.weather", path).unwrap();
        store.write(&name("account.token"), &secret("hunter2")).unwrap();
        store.write(&name("leftover"), &secret("old")).unwrap();
        let read = read_secrets(&store, "widget.local.user.weather", &panel).unwrap();
        assert_eq!(read, Secrets::from([("account.token".to_owned(), secret("hunter2"))]));

        let replaced = Secrets::from([("account.token".to_owned(), secret("swordfish"))]);
        assert_eq!(changed_secrets(&read, &read), BTreeSet::new());
        assert_eq!(changed_secrets(&read, &replaced), BTreeSet::from(["account.token".to_owned()]));
        assert_eq!(changed_secrets(&read, &Secrets::new()), BTreeSet::from(["account.token".to_owned()]));
    }

    #[test]
    fn secrets_are_optional_strings_for_the_host_and_missing_from_current() {
        let definitions = OptionsScript::new(WEATHER).first_pass().unwrap().definitions();
        assert!(definitions.contains("export type Options = {\n    city: string,\n    account: {\n        token: string?,\n        units: \"metric\" | \"imperial\",\n    },\n}\n"), "{definitions}");
        assert!(definitions.contains("export type Changed = {\n    city: boolean,\n    account: {\n        token: boolean,\n"), "{definitions}");
        assert!(definitions.contains("export type Current = {\n    city: string,\n    account: {\n        units: \"metric\" | \"imperial\",\n    },\n}\n"), "{definitions}");
    }

    #[test]
    fn stored_values_round_trip_through_json_for_their_kind() {
        let color = Kind::Color { default: [0.0; 4], alpha: true };
        let value = OptionValue::from_json(&color, &serde_json::json!("#0f0a29ff")).unwrap();
        assert_eq!(value.to_json(), serde_json::json!("#0f0a29ff"));
        assert!(OptionValue::from_json(&Kind::Toggle { default: true }, &serde_json::json!("yes")).is_err());
    }

    #[test]
    fn labels_and_colours_round_trip() {
        assert_eq!(label_from_key("drift_speed"), "Drift speed");
        assert_eq!(label_from_key("on"), "On");
        let color = parse_color("#0f0a29").unwrap();
        assert_eq!(format_color(color), "#0f0a29ff");
        for bad in ["#aéaaa", "#éa", "#+fffff", "#12345"] {
            assert!(parse_color(bad).is_err(), "{bad}");
        }
    }

    const OBS: &str = r##"
        option("accent", "Current scene outline", field.color(color.hex("#6aa8ff")))
        action("record", "Record", { prevents_default = true })
        action("mute", "Mute mic")
        action("scene", "Scene", { prevents_default = true }, function()
            option("number", "Scene", field.number(1):min(1):max(12))
            option("picture", "Show the scene's picture", field.toggle(true)):visible(current.number > 1)
        end)
    "##;

    #[test]
    fn a_key_set_declares_its_actions_with_their_own_options() {
        let config = KeySetScript::new(OBS).first_pass().unwrap();
        assert_eq!(config.panel.options().iter().map(|o| o.path.as_str()).collect::<Vec<_>>(), ["accent"]);
        let ids: Vec<_> = config.actions.iter().map(|k| (k.id.as_str(), k.title.as_str(), k.prevents_default)).collect();
        assert_eq!(ids, [("record", "Record", true), ("mute", "Mute mic", false), ("scene", "Scene", true)]);
        let scene = config.action("scene").unwrap();
        assert_eq!(scene.panel.options().iter().map(|o| o.path.as_str()).collect::<Vec<_>>(), ["number", "picture"]);
        assert!(!scene.panel.options()[1].visible, "current is the action's own values");
        assert!(config.action("mute").unwrap().panel.items.is_empty());
    }

    #[test]
    fn a_key_sets_rerun_reads_each_actions_values() {
        let script = KeySetScript::new(OBS);
        let first = script.first_pass().unwrap();
        let keys = ActionValues::from([("scene".to_owned(), Values::from([("number".to_owned(), OptionValue::Number(3.0))]))]);
        let config = script.run(&first, &Values::new(), &keys).unwrap();
        assert!(config.action("scene").unwrap().panel.options()[1].visible);
    }

    #[test]
    fn a_key_set_refuses_secrets_twice_declared_actions_and_actions_in_sections() {
        let refused = |source: &str| format!("{:#}", KeySetScript::new(source).first_pass().unwrap_err());
        assert!(refused("secret('token')").contains("can't have secrets"));
        assert!(refused("action('a', 'A', nil, function() secret('token') end)").contains("can't have secrets"));
        assert!(refused("action('a', 'A') action('a', 'A')").contains("declared twice"));
        assert!(refused("section('s', function() action('a', 'A') end)").contains("inside a section"));
        assert!(refused("action('vol-up', 'Up')").contains("isn't a valid key"));
        assert!(OptionsScript::new("action('a', 'A')").first_pass().is_err(), "only key sets have actions");
    }


    #[test]
    fn an_action_that_fails_under_pcall_leaves_the_sets_own_options_alone() {
        let source = r#"
            option("accent", field.toggle(true))
            pcall(function() action("a", "A", nil, function() option("lost", field.toggle(true)) error("x") end) end)
            option("after", field.toggle(current.accent))
            action("b", "B", nil, function() option("kept", field.toggle(true)) end)
        "#;
        let config = KeySetScript::new(source).first_pass().unwrap();
        let paths = |panel: &Panel| panel.options().iter().map(|o| o.path.to_string()).collect::<Vec<_>>();
        assert_eq!(paths(&config.panel), ["accent", "after"]);
        assert_eq!(config.actions.iter().map(|k| (k.id.as_str(), paths(&k.panel))).collect::<Vec<_>>(), [("b", vec!["kept".to_owned()])]);
    }

    #[test]
    fn an_action_inside_another_action_is_refused() {
        let error = KeySetScript::new(r#"action("a", "A", nil, function() action("b", "B") end)"#).first_pass().unwrap_err();
        assert!(format!("{error:#}").contains("action b is inside another action"), "{error:#}");
    }
}
