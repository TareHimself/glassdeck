//! A widget's options panel, from its `options.luau` and the values chosen so far, as the app draws it.

use glassdeck_api::{OptionKind, OptionView, PanelItem, SecretView};
use glassdeck_luau::options::{Item, Kind, OptionsScript, Panel, Values, format_color, read_values};
use serde::Serialize;
use specta::Type;

#[derive(Clone, Debug, Serialize, Type)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum OptionsPanel {
    Ready { items: Vec<PanelItem> },
    /// `options.luau` didn't run; the message says why, for showing as it is
    Failed { reason: String },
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

/// Whether a secret, by path, has a value.
pub type IsSet = dyn Fn(&str) -> anyhow::Result<bool>;

fn panel(source: &str, chosen: &serde_json::Map<String, serde_json::Value>, set: &IsSet) -> anyhow::Result<Vec<PanelItem>> {
    let script = OptionsScript::new(source);
    let first: Panel = script.first_pass()?;
    let values = first.resolve(&read_values("editor", &first, chosen.iter())).values;
    let shown = script.run(&first, &values)?;
    items_of(&shown.items, &values, set)
}

pub fn options_panel(source: &str, chosen: &serde_json::Map<String, serde_json::Value>, set: &IsSet) -> OptionsPanel {
    match panel(source, chosen, set) {
        Ok(items) => OptionsPanel::Ready { items },
        Err(e) => OptionsPanel::Failed { reason: format!("{e:#}") },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
        let OptionsPanel::Failed { reason } = unreadable else { panic!("a store it can't read fails the panel: {unreadable:?}") };
        assert!(reason.contains("Credential Manager is locked"), "{reason}");
    }
}
