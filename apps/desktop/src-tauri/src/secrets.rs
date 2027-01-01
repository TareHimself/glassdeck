//! Secrets typed into the app wait here until Apply stores them, and previews read them over the stored ones.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::sync::{Mutex, MutexGuard};

use anyhow::{Context, Result};
use glassdeck_luau::options::{Panel, Secrets, read_secrets};
use glassdeck_platform::secrets::{Secret, SecretError, SecretName, SecretStore};
use serde::Serialize;
use specta::Type;

use crate::library::{LibraryError, refused};

/// Why a secret can't be kept. It never has the secret's value.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum SecretProblem {
    Empty,
    TooLong { bytes: u32, longest: u32 },
    /// The option's path has characters that a secret's name can't have
    Name { option: String },
    /// The system's store didn't take it; the log says why
    NotSaved { option: String },
}

impl SecretProblem {
    fn of(error: &SecretError, option: &str) -> Self {
        let bytes = |n: usize| u32::try_from(n).unwrap_or(u32::MAX);
        match error {
            SecretError::Empty => Self::Empty,
            SecretError::TooLong { bytes: length, longest } => Self::TooLong { bytes: bytes(*length), longest: bytes(*longest) },
            SecretError::Name { .. } => Self::Name { option: option.to_owned() },
            SecretError::NotText { .. } | SecretError::System { .. } | SecretError::Poisoned | SecretError::Unsupported => Self::NotSaved { option: option.to_owned() },
        }
    }
}

impl fmt::Display for SecretProblem {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Empty => f.write_str("the secret is empty"),
            Self::TooLong { bytes, longest } => write!(f, "the secret is {bytes} bytes, and the longest allowed is {longest}"),
            Self::Name { option } => write!(f, "{option:?} isn't a valid name for a secret. Use only lowercase letters, digits, '.', '_' and '-'"),
            Self::NotSaved { option } => write!(f, "couldn't save the secret {option}"),
        }
    }
}

/// What the screen hears about `error`, which goes to the log.
pub fn secret_refused(error: SecretError, option: &str) -> LibraryError {
    let problem = SecretProblem::of(&error, option);
    refused(anyhow::Error::from(error).context(format!("the secret {option}")), LibraryError::InvalidSecret { problem })
}

pub struct ChosenSecrets {
    store: Box<dyn SecretStore>,
    waiting: Mutex<BTreeMap<SecretName, Secret>>,
}

impl ChosenSecrets {
    pub fn new(store: Box<dyn SecretStore>) -> Self {
        Self { store, waiting: Mutex::default() }
    }

    fn waiting(&self) -> MutexGuard<'_, BTreeMap<SecretName, Secret>> {
        self.waiting.lock().expect("no thread panics while holding the chosen secrets")
    }

    pub fn choose(&self, name: SecretName, secret: Secret) {
        self.waiting().insert(name, secret);
    }

    pub fn is_set(&self, name: &SecretName) -> Result<bool> {
        if self.waiting().contains_key(name) {
            return Ok(true);
        }
        Ok(self.store.read(name).with_context(|| format!("reading the secret {}", name.path()))?.is_some())
    }

    /// What `host.luau` gets in a preview: each secret `panel` declares, as chosen, else as stored.
    pub fn for_host(&self, package: &str, panel: &Panel) -> Result<Secrets> {
        let mut secrets = read_secrets(self.store.as_ref(), package, panel)?;
        for (name, secret) in self.waiting().iter() {
            if name.package() == package && panel.is_secret(name.path()) {
                secrets.insert(name.path().to_owned(), secret.clone());
            }
        }
        Ok(secrets)
    }

    /// The packages with a secret that Apply hasn't stored yet.
    pub fn waiting_packages(&self) -> BTreeSet<String> {
        self.waiting().keys().map(|name| name.package().to_owned()).collect()
    }

    /// Stores every chosen secret; one that fails to store stays chosen, with the rest after it.
    pub fn store_chosen(&self) -> Result<(), LibraryError> {
        let mut waiting = self.waiting();
        while let Some((name, secret)) = waiting.pop_first() {
            if let Err(e) = self.store.write(&name, &secret) {
                waiting.insert(name.clone(), secret);
                return Err(secret_refused(e, name.path()));
            }
        }
        Ok(())
    }

    /// The package left the library: its secrets go, chosen and stored.
    pub fn forget(&self, package: &str) -> Result<()> {
        self.waiting().retain(|name, _| name.package() != package);
        self.store.delete_package(package).context("deleting its secrets")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use glassdeck_luau::options::OptionsScript;
    use glassdeck_platform::secrets::MemorySecrets;

    use crate::logged::child::log_of;

    const WEATHER: &str = "widget.local.user.weather";

    fn name(path: &str) -> SecretName {
        SecretName::new(WEATHER, path).unwrap()
    }

    fn secret(value: &str) -> Secret {
        Secret::new(value.into()).unwrap()
    }

    fn panel() -> Panel {
        OptionsScript::new(r#"option("city", "City", field.text("London")) secret("token", "API token") secret("backup", "Backup token")"#)
            .first_pass()
            .unwrap()
    }

    #[test]
    fn a_refused_secret_is_in_no_message_and_not_in_the_log() {
        const VALUE: &str = "hunter2";
        let Some(log) = log_of("secrets::tests::a_refused_secret_is_in_no_message_and_not_in_the_log") else {
            let chosen = ChosenSecrets::new(glassdeck_platform::secrets::system());
            chosen.choose(name("token"), secret(&VALUE.repeat(1000)));
            let error = chosen.store_chosen().unwrap_err();
            let heard = format!("{error} {}", serde_json::to_string(&error).unwrap());
            assert!(heard.contains("7000"), "{heard}");
            assert!(!heard.contains(VALUE), "{heard}");
            return;
        };
        assert!(log.contains("the secret token") && log.contains("7000"), "{log}");
        assert!(!log.contains(VALUE), "{log}");
    }

    #[test]
    fn a_chosen_secret_shows_over_the_stored_one_until_apply_stores_it() {
        let store = MemorySecrets::default();
        store.write(&name("token"), &secret("old")).unwrap();
        let secrets = ChosenSecrets::new(Box::new(store));
        assert!(!secrets.is_set(&name("backup")).unwrap());
        assert_eq!(secrets.for_host(WEATHER, &panel()).unwrap()["token"].expose(), "old");

        secrets.choose(name("token"), secret("new"));
        secrets.choose(name("backup"), secret("spare"));
        assert!(secrets.is_set(&name("backup")).unwrap());
        let shown = secrets.for_host(WEATHER, &panel()).unwrap();
        assert_eq!((shown["token"].expose(), shown["backup"].expose()), ("new", "spare"));
        assert!(secrets.for_host("widget.local.user.other", &panel()).unwrap().is_empty(), "another package's secrets are its own");
        assert_eq!(secrets.waiting_packages(), BTreeSet::from([WEATHER.to_owned()]));

        secrets.store_chosen().unwrap();
        assert!(secrets.waiting_packages().is_empty());
        assert_eq!(secrets.store.read(&name("token")).unwrap().unwrap().expose(), "new");
        assert_eq!(secrets.for_host(WEATHER, &panel()).unwrap()["backup"].expose(), "spare");
    }

    #[test]
    fn forgetting_a_package_drops_its_chosen_and_stored_secrets() {
        let store = MemorySecrets::default();
        store.write(&name("token"), &secret("stored")).unwrap();
        let secrets = ChosenSecrets::new(Box::new(store));
        secrets.choose(name("backup"), secret("chosen"));
        secrets.forget(WEATHER).unwrap();
        assert!(secrets.waiting_packages().is_empty());
        assert!(secrets.for_host(WEATHER, &panel()).unwrap().is_empty());
    }
}
