//! A package's options panel, from its `config.luau` and the values chosen so far, as the app draws it.

use glassdeck_api::{OptionKind, OptionView, PanelItem, SecretView};
use glassdeck_luau::options::{Item, Kind, KeySetScript, ActionValues, OptionsScript, Panel, Values, format_color};
use serde::Serialize;
use specta::Type;

use crate::logged::logged;
use crate::script_errors::ScriptError;
use crate::script_log;

#[derive(Clone, Debug, Serialize, Type)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum OptionsPanel {
    Ready { items: Vec<PanelItem> },
    /// `config.luau` didn't run. Only its editor shows the error.
    Failed { error: ScriptError },
}

impl OptionsPanel {
    pub fn failed(error: &anyhow::Error) -> Self {
        logged("reading a package's options", error, Self::Failed { error: ScriptError::of(error) })
    }
}

fn kind_of(kind: &Kind) -> OptionKind {
    match kind.clone() {
        Kind::Color { default, alpha } => OptionKind::Color { default: format_color(default), alpha },
        Kind::Range { default, min, max, step, unit } => OptionKind::Range { default, min, max, step, unit },
        Kind::Number { default, min, max, step, unit } => OptionKind::Number { default, min, max, step, unit },
        Kind::Toggle { default } => OptionKind::Toggle { default },
        Kind::Text { default, placeholder, max_length } => OptionKind::Text { default, placeholder, max_length },
        Kind::Choice { default, values } => OptionKind::Choice { default, values },
    }
}

fn items_of(items: &[Item], values: &Values, set: &IsSet) -> anyhow::Result<Vec<PanelItem>> {
    items
        .iter()
        .map(|item| {
            Ok(match item {
            Item::Section { path, label, items } => PanelItem::Section { path: path.to_string(), label: label.clone(), items: items_of(items, values, set)? },
            Item::Secret(secret) => PanelItem::Secret(SecretView {
                path: secret.path.to_string(),
                label: secret.label.clone(),
                set: set(secret.path.as_str())?,
                visible: secret.visible,
                hint: secret.hint.clone(),
            }),
            Item::Heading(text) => PanelItem::Heading { text: text.clone() },
            Item::Option(option) => PanelItem::Option(OptionView {
                path: option.path.to_string(),
                label: option.label.clone(),
                kind: kind_of(&option.kind),
                value: values.get(option.path.as_str()).cloned().unwrap_or_else(|| option.kind.default_value()).to_json(),
                visible: option.visible,
                hint: option.hint.clone(),
            }),
            })
        })
        .collect()
}

/// The chosen values that still fit, over the defaults. The log says which don't.
fn fitting(panel: &Panel, chosen: &serde_json::Map<String, serde_json::Value>) -> Values {
    let resolved = panel.resolve_stored(chosen);
    script_log::dropped_options("the options panel", &resolved.dropped);
    resolved.values
}

/// Whether a secret, by path, has a value.
pub type IsSet = dyn Fn(&str) -> anyhow::Result<bool>;

fn panel(source: &str, chosen: &serde_json::Map<String, serde_json::Value>, set: &IsSet) -> anyhow::Result<Vec<PanelItem>> {
    let script = OptionsScript::new(source);
    let first: Panel = script.first_pass()?;
    let values = fitting(&first, chosen);
    let shown = script.run(&first, &values)?;
    items_of(&shown.items, &values, set)
}

pub fn options_panel(source: &str, chosen: &serde_json::Map<String, serde_json::Value>, set: &IsSet) -> OptionsPanel {
    match panel(source, chosen, set) {
        Ok(items) => OptionsPanel::Ready { items },
        Err(e) => OptionsPanel::failed(&e),
    }
}

/// A key set's options in one layer: the set's own, and one placed key's.
#[derive(Clone, Debug, Serialize, Type)]
pub struct KeySetOptions {
    pub set: OptionsPanel,
    /// Empty when no key was asked for
    pub key: OptionsPanel,
}

type Chosen = serde_json::Map<String, serde_json::Value>;

/// From the set's `config.luau`, its options with `set_chosen` and, for `key`, that key's with `key_chosen`.
pub fn key_set_options(source: &str, set_chosen: &Chosen, key: Option<&str>, key_chosen: &Chosen) -> KeySetOptions {
    let failed = |e: anyhow::Error| {
        let panel = OptionsPanel::failed(&e);
        KeySetOptions { set: panel.clone(), key: panel }
    };
    let no_secrets: &IsSet = &|_| Ok(false);
    let shown = || -> anyhow::Result<KeySetOptions> {
        let script = KeySetScript::new(source);
        let first = script.first_pass()?;
        let set_values = fitting(&first.panel, set_chosen);
        let mut keys = ActionValues::new();
        if let Some(key) = key {
            let panel = &first.action(key).ok_or_else(|| anyhow::anyhow!("the set declares no action {key}"))?.panel;
            keys.insert(key.to_owned(), fitting(panel, key_chosen));
        }
        let config = script.run(&first, &set_values, &keys)?;
        let key_items = match key.and_then(|key| config.action(key).map(|k| (k, &keys[key]))) {
            Some((declared, values)) => items_of(&declared.panel.items, values, no_secrets)?,
            None => Vec::new(),
        };
        Ok(KeySetOptions { set: OptionsPanel::Ready { items: items_of(&config.panel.items, &set_values, no_secrets)? }, key: OptionsPanel::Ready { items: key_items } })
    };
    shown().unwrap_or_else(failed)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_key_sets_options_show_for_the_set_and_one_key() {
        let source = r#"option("accent", field.text("blue")) action("scene", "Scene", nil, function() option("number", field.number(1)) end) action("record", "Record")"#;
        let chosen = serde_json::json!({ "number": 4 });
        let shown = key_set_options(source, &Chosen::new(), Some("scene"), chosen.as_object().unwrap());
        let (OptionsPanel::Ready { items: set }, OptionsPanel::Ready { items: key }) = (&shown.set, &shown.key) else { panic!("didn't run: {shown:?}") };
        let ([PanelItem::Option(accent)], [PanelItem::Option(number)]) = (set.as_slice(), key.as_slice()) else { panic!("one option each") };
        assert_eq!((accent.value.clone(), number.value.clone()), (serde_json::json!("blue"), serde_json::json!(4.0)));
        let record = key_set_options(source, &Chosen::new(), Some("record"), &Chosen::new());
        assert!(matches!(record.key, OptionsPanel::Ready { ref items } if items.is_empty()));
        assert!(matches!(key_set_options(source, &Chosen::new(), Some("gone"), &Chosen::new()).set, OptionsPanel::Failed { .. }));
    }

    #[test]
    fn chosen_values_show_and_bad_scripts_say_why() {
        let source = r#"option("seconds", "Show seconds", field.toggle(false))"#;
        let chosen = serde_json::json!({ "seconds": true });
        let OptionsPanel::Ready { items } = options_panel(source, chosen.as_object().unwrap(), &|_| Ok(false)) else { panic!("didn't run") };
        let [PanelItem::Option(view)] = items.as_slice() else { panic!("one option") };
        assert_eq!((view.label.as_str(), &view.value), ("Show seconds", &serde_json::json!(true)));
        assert!(matches!(options_panel("option(", &serde_json::Map::new(), &|_| Ok(false)), OptionsPanel::Failed { .. }));
    }

    #[test]
    fn a_secret_shows_only_whether_its_set() {
        let source = r#"secret("token", "API token") secret("spare")"#;
        let OptionsPanel::Ready { items } = options_panel(source, &serde_json::Map::new(), &|path| Ok(path == "token")) else { panic!("didn't run") };
        let [PanelItem::Secret(token), PanelItem::Secret(spare)] = items.as_slice() else { panic!("two secrets: {items:?}") };
        assert_eq!((token.label.as_str(), token.set, spare.label.as_str(), spare.set), ("API token", true, "Spare", false));
        let unreadable = options_panel(source, &serde_json::Map::new(), &|_| anyhow::bail!("Credential Manager is locked"));
        let OptionsPanel::Failed { error } = unreadable else { panic!("a store it can't read fails the panel: {unreadable:?}") };
        assert!(error.message.contains("Credential Manager is locked"), "{error:?}");
    }
}
