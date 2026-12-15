//! The CLI's edits to the active theme: read it from glassdeckd, change one thing, and put it back.
//! Options run the package's own `options.luau` here, as the app does.

use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};
use std::collections::BTreeMap;

use glassdeck_api::{NO_STREAM, PushedPackage, ShowState, Theme, ThemeApplied, ThemePush};
use glassdeck_luau::options::{Item, Kind, OptionValue, OptionsScript, Panel, Values, read_values};
use glassdeck_package::{Board, Deck, QualifiedId};
use glassdeck_platform::secrets::{self, SecretName};
use serde_json::{Map, Value, json};

use crate::{board, client};

/// What `glassdeck bg gradient` means.
const BUILT_IN_NAME: &str = "gradient";
/// What `glassdeck effect ring` and `glassdeck effect none` mean.
const BUILT_IN_EFFECT_NAME: &str = "ring";
const NO_EFFECT: &str = "none";
const STREAM_PREFIX: &str = "stream:";

pub fn show_background() -> Result<()> {
    let theme: Theme = client::get("/theme")?;
    println!("Background: {}", theme.background.package);
    match &theme.stream {
        Some(stream) => println!("Stream: {stream}, shown whenever it's available"),
        None => println!("Stream: none"),
    }
    Ok(())
}

/// What `glassdeck bg <choice>` changes. The background and the stream are separate, so setting one
/// leaves the other as it is.
#[derive(Debug, PartialEq, Eq)]
enum Choice<'a> {
    Stream(&'a str),
    NoStream,
    /// `gradient`, a package id glassdeckd already holds, or a `.deck` file here (pushed with the theme)
    Background(&'a str),
}

impl<'a> Choice<'a> {
    fn parse(choice: &'a str) -> Self {
        match choice.strip_prefix(STREAM_PREFIX) {
            Some(NO_STREAM) => Self::NoStream,
            Some(stream) => Self::Stream(stream),
            None => Self::Background(choice),
        }
    }
}

pub fn set_background(choice: &str) -> Result<()> {
    let mut theme: Theme = client::get("/theme")?;
    let mut boards = Boards::new()?;
    match Choice::parse(choice) {
        Choice::Stream(stream) => theme.stream = Some(stream.to_owned()),
        Choice::NoStream => theme.stream = None,
        Choice::Background(background) => {
            let local = Path::new(background);
            let package = if Deck::is_file(local) {
                boards.build(local)?
            } else if background == BUILT_IN_NAME {
                QualifiedId::parse(glassdeck_proto::BUILT_IN_BACKGROUND)?
            } else {
                QualifiedId::parse(background)?
            };
            theme.background = glassdeck_api::ThemeBackground { package: package.to_string(), options: Map::new(), runs_on: glassdeck_api::RunsOn::Keyboard };
        }
    }
    let applied: ThemeApplied = client::put("/theme", &ThemePush { theme: theme.clone(), packages: boards.packages.clone(), layers: BTreeMap::new() })?;
    let state = match applied.stream {
        None => "",
        Some(ShowState::Shown) => " (covering the background)",
        Some(ShowState::WaitingForKeyboard) => " (waiting for the keyboard)",
        Some(ShowState::AfterUpload) => " (after the upload)",
        Some(ShowState::Starting) => " (starting)",
        Some(ShowState::Unavailable) => " (not there now; it shows when it is)",
    };
    println!("Background: {}", theme.background.package);
    println!("Stream: {}{state}", theme.stream.as_deref().unwrap_or(NO_STREAM));
    Ok(())
}

pub fn show_effect() -> Result<()> {
    let theme: Theme = client::get("/theme")?;
    println!("Key effect: {}", theme.effect.as_ref().map_or(NO_EFFECT, |effect| effect.package.as_str()));
    Ok(())
}

/// `glassdeck effect <choice>`: `ring`, `none`, a key effect's id glassdeckd already holds, or a `.deck`
/// file here (pushed with the theme).
pub fn set_effect(choice: &str) -> Result<()> {
    let mut theme: Theme = client::get("/theme")?;
    let mut boards = Boards::new()?;
    let local = Path::new(choice);
    let package = if Deck::is_file(local) {
        Some(boards.build(local)?)
    } else {
        match choice {
            NO_EFFECT => None,
            BUILT_IN_EFFECT_NAME => Some(QualifiedId::parse(glassdeck_proto::BUILT_IN_EFFECT)?),
            id => Some(QualifiedId::parse(id)?),
        }
    };
    theme.effect = package.map(|package| glassdeck_api::ThemeEffect { package: package.to_string(), options: Map::new() });
    let _: ThemeApplied = client::put("/theme", &ThemePush { theme: theme.clone(), packages: boards.packages.clone(), layers: BTreeMap::new() })?;
    println!("Key effect: {}", theme.effect.as_ref().map_or(NO_EFFECT, |effect| effect.package.as_str()));
    Ok(())
}

/// Decks to push, and the boards made from them. The boards are deleted once it's dropped.
struct Boards {
    folder: PathBuf,
    packages: BTreeMap<String, PushedPackage>,
}

impl Boards {
    fn new() -> Result<Self> {
        let folder = std::env::temp_dir().join(format!("glassdeck-boards-{}", std::process::id()));
        std::fs::create_dir(&folder).with_context(|| format!("creating {}", folder.display()))?;
        Ok(Self { folder, packages: BTreeMap::new() })
    }

    /// Makes `deck`'s board, and gives its id.
    fn build(&mut self, deck: &Path) -> Result<QualifiedId> {
        let opened = Deck::open(deck)?;
        let id = opened.id().clone();
        let path = self.folder.join(Board::file_name(&id));
        board::build(&opened, &path).with_context(|| format!("making {id}'s board"))?;
        self.packages.insert(id.to_string(), PushedPackage { deck: absolute(deck)?, board: absolute(&path)? });
        Ok(id)
    }
}

impl Drop for Boards {
    fn drop(&mut self) {
        if let Err(e) = std::fs::remove_dir_all(&self.folder) {
            eprintln!("error: couldn't remove {}: {e}", self.folder.display());
        }
    }
}

/// One theme entry's options: whose they are, the package's script, its first pass, and the stored values.
struct Owner {
    label: String,
    package: QualifiedId,
    script: OptionsScript,
    first: Panel,
    stored: Map<String, Value>,
}

fn owner(theme: &Theme, widget: Option<usize>) -> Result<Owner> {
    let (label, package, stored) = match widget {
        None => ("the background".to_owned(), &theme.background.package, &theme.background.options),
        Some(index) => {
            let entry = theme.widgets.get(index).with_context(|| format!("the theme has {} widgets, so there's no widget {index}", theme.widgets.len()))?;
            (format!("widget {index} ({})", entry.package), &entry.package, &entry.options)
        }
    };
    let id = QualifiedId::parse(package)?;
    if id.as_str() == glassdeck_proto::BUILT_IN_BACKGROUND {
        bail!("{label} is the built-in gradient, which has no options");
    }
    let path = glassdeck_api::active_packages()?.join(Deck::file_name(&id));
    let package = Deck::open(&path).with_context(|| format!("{label}'s package"))?;
    let source = package.options_script()?.with_context(|| format!("{label} has no options"))?;
    let script = OptionsScript::new(&source);
    let first = script.first_pass()?;
    Ok(Owner { label, package: id, script, first, stored: stored.clone() })
}

/// Whether each secret is set, by path, as `glassdeck options` shows it.
fn secret_states(owner: &Owner) -> BTreeMap<String, String> {
    let store = secrets::system();
    owner
        .first
        .secrets()
        .into_iter()
        .map(|secret| {
            let state = match SecretName::new(owner.package.as_str(), secret.path.as_str()).and_then(|name| store.read(&name)) {
                Ok(Some(_)) => "set".to_owned(),
                Ok(None) => "not set".to_owned(),
                Err(e) => format!("can't tell: {e:#}"),
            };
            (secret.path.to_string(), state)
        })
        .collect()
}

pub fn show_options(widget: Option<usize>) -> Result<()> {
    let theme: Theme = client::get("/theme")?;
    let owner = owner(&theme, widget)?;
    let resolved = owner.first.resolve(&read_values(&owner.label, &owner.first, owner.stored.iter()));
    let panel = owner.script.run(&owner.first, &resolved.values)?;
    println!("Options for {}", owner.label);
    print_items(&panel.items, &resolved.values, &secret_states(&owner), 1);
    for dropped in &resolved.dropped {
        println!("  (dropped a stored value: {dropped})");
    }
    Ok(())
}

/// Sets one option (or resets it, with `None`), checked against its kind and the script, then pushes the theme.
pub fn set_option(widget: Option<usize>, path: &str, typed: Option<&str>) -> Result<()> {
    let mut theme: Theme = client::get("/theme")?;
    let owner = owner(&theme, widget)?;
    if owner.first.is_secret(path) {
        bail!("{path} is a secret, so it's set in the app");
    }
    let option = owner.first.options().into_iter().find(|o| o.path.as_str() == path).with_context(|| format!("{} has no option {path}", owner.label))?;
    let value = typed.map(|text| parse_typed(&option.kind, text)).transpose().with_context(|| path.to_owned())?;
    if let Some(value) = &value
        && let Some(why) = option.kind.refuses(value)
    {
        bail!("{path}: {why}");
    }
    let mut stored = owner.stored.clone();
    match &value {
        Some(value) => stored.insert(path.to_owned(), value.to_json()),
        None => stored.remove(path),
    };
    let values = read_values(&owner.label, &owner.first, stored.iter());
    owner.script.run(&owner.first, &owner.first.resolve(&values).values)?;
    match widget {
        None => theme.background.options = stored,
        Some(index) => theme.widgets[index].options = stored,
    }
    client::put::<ThemeApplied>("/theme", &ThemePush { theme, packages: BTreeMap::new(), layers: BTreeMap::new() })?;
    let shown = value.unwrap_or_else(|| option.kind.default_value()).to_json();
    println!("{} {path} = {shown}", owner.label);
    Ok(())
}

/// A value as typed on the command line (`on`, `0.5`, `#ff8000`), read for the option's kind.
fn parse_typed(kind: &Kind, text: &str) -> Result<OptionValue> {
    let json = match kind {
        Kind::Range { .. } | Kind::Number { .. } => json!(text.parse::<f64>().with_context(|| format!("{text:?} isn't a number"))?),
        Kind::Toggle { .. } => match text {
            "true" | "on" | "yes" => json!(true),
            "false" | "off" | "no" => json!(false),
            _ => bail!("{text:?} isn't true or false"),
        },
        Kind::Color { .. } | Kind::Text { .. } | Kind::Choice { .. } => json!(text),
    };
    OptionValue::from_json(kind, &json)
}

/// The panel as the app would draw it: sections indented, hidden options marked, secrets only as set or not.
fn print_items(items: &[Item], values: &Values, secrets: &BTreeMap<String, String>, depth: usize) {
    let indent = "  ".repeat(depth);
    for item in items {
        match item {
            Item::Section { path, label, items } => {
                println!("{indent}{label} ({path})");
                print_items(items, values, secrets, depth + 1);
            }
            Item::Secret(secret) => {
                let state = secrets.get(secret.path.as_str()).map_or("not set", String::as_str);
                let hidden = if secret.visible { "" } else { "  [hidden]" };
                println!("{indent}{}: {state}  ({}, secret){hidden}", secret.label, secret.path);
            }
            Item::Heading(text) => println!("{indent}-- {text} --"),
            Item::Option(option) => {
                let limits = match &option.kind {
                    Kind::Range { min, max, .. } => format!("range {min} to {max}"),
                    Kind::Choice { values, .. } => format!("one of {}", values.join(", ")),
                    Kind::Color { .. } => "colour".to_owned(),
                    Kind::Number { .. } => "number".to_owned(),
                    Kind::Toggle { .. } => "toggle".to_owned(),
                    Kind::Text { .. } => "text".to_owned(),
                };
                let value = values.get(option.path.as_str()).cloned().unwrap_or_else(|| option.kind.default_value()).to_json();
                let hidden = if option.visible { "" } else { "  [hidden]" };
                println!("{indent}{}: {value}  ({}, {limits}){hidden}", option.label, option.path);
            }
        }
    }
}

pub fn show_theme() -> Result<()> {
    let theme: Theme = client::get("/theme")?;
    println!("{}", serde_json::to_string_pretty(&theme)?);
    Ok(())
}

/// Pushes a theme file, with every package it names that `library` holds as `<id>.deck`.
pub fn push_theme_file(file: &Path, library: &Path) -> Result<()> {
    let text = std::fs::read_to_string(file).with_context(|| format!("reading {}", file.display()))?;
    let theme: Theme = serde_json::from_str(&text).with_context(|| format!("parsing {}", file.display()))?;
    let effect = theme.effect.as_ref().map(|effect| &effect.package);
    let layers = library_layers(&theme, library)?;
    let key_sets = layer_key_sets(&layers)?;
    let ids = std::iter::once(&theme.background.package).chain(theme.widgets.iter().map(|w| &w.package)).chain(effect).chain(&key_sets).chain(&theme.stacks.controller);
    let mut boards = Boards::new()?;
    for id in ids {
        let id = QualifiedId::parse(id)?;
        let path = library.join(Deck::file_name(&id));
        if path.is_file() {
            let holds = boards.build(&path)?;
            anyhow::ensure!(holds == id, "{} holds {holds}, not {id}", path.display());
        }
    }
    let applied: ThemeApplied = client::put("/theme", &ThemePush { theme, packages: boards.packages.clone(), layers })?;
    println!("Pushed {}{}", file.display(), if applied.stream.is_some() { ", with its stream" } else { "" });
    Ok(())
}

/// The `.layer.json` of each layer the stacks use that `library` has; glassdeckd keeps the rest.
fn library_layers(theme: &Theme, library: &Path) -> Result<BTreeMap<String, String>> {
    let folder = library.join(glassdeck_key_layers::doc::LAYERS_FOLDER);
    let mut layers = BTreeMap::new();
    for entry in theme.stacks.base.iter().chain(&theme.stacks.fn_) {
        let path = folder.join(glassdeck_key_layers::doc::layer_file_name(&entry.layer)?);
        if path.is_file() {
            layers.insert(entry.layer.clone(), absolute(&path)?);
        }
    }
    Ok(layers)
}

/// The key set packages the layers use, built-in sets aside.
fn layer_key_sets(layers: &BTreeMap<String, String>) -> Result<Vec<String>> {
    let mut sets = std::collections::BTreeSet::new();
    for path in layers.values() {
        let text = std::fs::read_to_string(path).with_context(|| format!("reading {path}"))?;
        let layer: glassdeck_key_layers::doc::LayerFile = serde_json::from_str(&text).with_context(|| format!("parsing {path}"))?;
        sets.extend(layer.sets.into_keys().filter(|set| !glassdeck_key_layers::built_in::BuiltInKey::is_built_in_set(set)));
    }
    Ok(sets.into_iter().collect())
}

fn absolute(path: &Path) -> Result<String> {
    Ok(std::path::absolute(path).with_context(|| format!("finding {}", path.display()))?.to_string_lossy().into_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_choice_is_a_stream_no_stream_or_a_background() {
        assert_eq!(Choice::parse("stream:monitor-q27g4zd"), Choice::Stream("monitor-q27g4zd"));
        assert_eq!(Choice::parse("stream:none"), Choice::NoStream);
        assert_eq!(Choice::parse("gradient"), Choice::Background("gradient"));
        assert_eq!(Choice::parse("none"), Choice::Background("none"));
    }
}
