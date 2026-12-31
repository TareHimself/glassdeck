//! Every secret this run of glassdeckd has seen, so a line from the keyboard shows none of them. A
//! `keyboard.luau` never gets secrets, but its `host.luau` can send it one.

use std::collections::{BTreeSet, HashMap};

use anyhow::{Context, Result};
use glassdeck_platform::secrets::{Secret, SecretStore};
use glassdeck_proto::{CUT, LineText};

const HIDDEN: &str = "***";

/// Values by package id. One that was replaced stays, as a line printed before that can arrive after it.
#[derive(Default)]
pub struct KnownSecrets(HashMap<String, BTreeSet<String>>);

impl KnownSecrets {
    pub fn add<'a>(&mut self, package: &str, secrets: impl IntoIterator<Item = &'a Secret>) {
        self.0.entry(package.to_owned()).or_default().extend(secrets.into_iter().map(|secret| secret.expose().to_owned()));
    }

    /// Adds what the user has stored for `package`, whose `host.luau` may not run now.
    pub fn read(&mut self, store: &dyn SecretStore, package: &str) -> Result<()> {
        let stored = store.read_package(package).with_context(|| format!("reading the secrets of {package}"))?;
        self.add(package, &stored);
        Ok(())
    }

    pub fn hide(&self, package: &str, line: &LineText) -> String {
        let mut secrets: Vec<&str> = self.0.get(package).into_iter().flatten().map(String::as_str).collect();
        secrets.sort_by_key(|secret| std::cmp::Reverse(secret.len()));
        let text = secrets.iter().fold(line.as_str().to_owned(), |text, secret| text.replace(secret, HIDDEN));
        let Some(before_cut) = text.strip_suffix(CUT).filter(|_| line.may_be_cut()) else { return text };
        match secrets.iter().filter_map(|secret| started_at_end(before_cut, secret)).max() {
            Some(started) => format!("{}{HIDDEN}{CUT}", &before_cut[..before_cut.len() - started]),
            None => text,
        }
    }
}

/// How much of `secret` the text ends with, for one that a cut went through.
fn started_at_end(text: &str, secret: &str) -> Option<usize> {
    secret.char_indices().map(|(at, _)| at).skip(1).filter(|&at| text.ends_with(&secret[..at])).max()
}

#[cfg(test)]
mod tests {
    use glassdeck_platform::secrets::{MemorySecrets, SecretName};

    use super::*;

    const WEATHER: &str = "widget.local.user.weather";

    fn secret(value: &str) -> Secret {
        Secret::new(value.to_owned()).unwrap()
    }

    fn hidden(known: &KnownSecrets, text: &str) -> String {
        known.hide(WEATHER, &LineText::new(text.to_owned()))
    }

    #[test]
    fn a_stored_secret_is_hidden_though_nothing_was_handed_it_yet_and_a_replaced_one_stays_hidden() {
        let (store, mut known) = (MemorySecrets::default(), KnownSecrets::default());
        let token = SecretName::new(WEATHER, "token").unwrap();
        for value in ["first", "second"] {
            store.write(&token, &secret(value)).unwrap();
            known.read(&store, WEATHER).unwrap();
        }
        assert_eq!(hidden(&known, "first, then second"), "***, then ***");
        assert_eq!(known.hide("widget.local.user.clock", &LineText::new("second".into())), "second");
    }

    #[test]
    fn a_secret_inside_another_leaves_nothing_of_the_longer_one() {
        let mut known = KnownSecrets::default();
        known.add(WEATHER, [&secret("abc"), &secret("abcdef")]);
        assert_eq!(hidden(&known, "abcdef abc"), "*** ***");
    }

    #[test]
    fn a_line_that_ends_in_dots_itself_keeps_its_end() {
        let mut known = KnownSecrets::default();
        known.add(WEATHER, [&secret("g-token"), &secret("ing"), &secret("hunter2")]);
        for text in ["loading...", "h...", "wait...", "...", &format!("{}g...", "x".repeat(900))] {
            assert_eq!(hidden(&known, text), text.replace("ing", "***"));
        }
    }

    #[test]
    fn no_part_of_a_secret_is_left_wherever_the_line_is_cut() {
        let mut known = KnownSecrets::default();
        known.add(WEATHER, [&secret("hunter2")]);
        for before in 985..1000 {
            let shown = hidden(&known, &format!("{}hunter2 and more after it", "x".repeat(before)));
            assert!(!shown.contains('h'), "{before}: {}", &shown[980..]);
            assert!(shown.starts_with(&"x".repeat(before.min(997))), "{before}");
        }
    }
}
