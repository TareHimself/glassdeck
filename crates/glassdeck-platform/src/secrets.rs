//! Secrets a package's host script uses, such as API tokens. They're kept in the OS's own store,
//! never in a file Glassdeck writes, each named `Glassdeck/<package>/<option path>`. An OS without a
//! store here yet refuses them.

use std::collections::BTreeMap;
use std::fmt;
use std::sync::Mutex;

use crate::os;

type Result<T> = std::result::Result<T, SecretError>;

/// Why a secret couldn't be named, read or saved. It never holds the secret's value.
#[derive(Debug)]
pub enum SecretError {
    Empty,
    /// More bytes than the OS's store takes
    TooLong { bytes: usize, longest: usize },
    /// A package id or option path with characters a secret's name can't have
    Name { part: NamePart, text: String },
    /// Something other than Glassdeck saved bytes that aren't text as `secret`
    NotText { secret: String },
    /// The OS's store refused
    System { doing: &'static str, secret: String, error: Box<dyn std::error::Error + Send + Sync> },
    /// A thread panicked while it held the secrets
    Poisoned,
    /// This OS has no store here yet
    Unsupported,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NamePart {
    Package,
    OptionPath,
}

impl fmt::Display for SecretError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Empty => f.write_str("the secret is empty"),
            Self::TooLong { bytes, longest } => write!(f, "the secret is {bytes} bytes, and the longest allowed is {longest}"),
            Self::Name { part, text } => {
                let part = match part {
                    NamePart::Package => "package id",
                    NamePart::OptionPath => "option path",
                };
                write!(f, "{text:?} can't be a secret's {part}. Use only lowercase letters, digits, '.', '_' and '-'")
            }
            Self::NotText { secret } => write!(f, "{secret} isn't text"),
            Self::System { doing, secret, error } => write!(f, "couldn't {doing} {secret}: {error}"),
            Self::Poisoned => f.write_str("a thread panicked while it used the secrets"),
            Self::Unsupported => write!(f, "secrets aren't supported on {} yet", std::env::consts::OS),
        }
    }
}

impl std::error::Error for SecretError {}

/// Where a secret lives: its package's qualified id, such as `widget.local.user.weather`, and its
/// option's path, such as `token` or `account.token`.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct SecretName {
    package: String,
    path: String,
}

impl SecretName {
    pub fn new(package: &str, path: &str) -> Result<Self> {
        check_part(NamePart::Package, package)?;
        check_part(NamePart::OptionPath, path)?;
        Ok(Self { package: package.to_owned(), path: path.to_owned() })
    }

    pub fn package(&self) -> &str {
        &self.package
    }

    pub fn path(&self) -> &str {
        &self.path
    }

    /// What the OS's store calls it.
    pub fn target(&self) -> String {
        format!("{}{}", package_prefix(&self.package), self.path)
    }
}

/// The start of every target of a package's secrets.
pub(crate) fn package_prefix(package: &str) -> String {
    format!("Glassdeck/{package}/")
}

/// Keeps `/` and `*` out, so one package's prefix never matches another's secrets.
pub(crate) fn check_part(part: NamePart, text: &str) -> Result<()> {
    let allowed = |b: u8| b.is_ascii_lowercase() || b.is_ascii_digit() || matches!(b, b'.' | b'_' | b'-');
    if !text.is_empty() && text.bytes().all(allowed) { Ok(()) } else { Err(SecretError::Name { part, text: text.to_owned() }) }
}

/// A secret's value. It prints as `***`, so it can't reach a log or an error by accident.
#[derive(Clone, PartialEq, Eq)]
pub struct Secret(String);

impl Secret {
    pub fn new(value: String) -> Result<Self> {
        if value.is_empty() { Err(SecretError::Empty) } else { Ok(Self(value)) }
    }

    pub fn expose(&self) -> &str {
        &self.0
    }
}

impl fmt::Debug for Secret {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("***")
    }
}

impl fmt::Display for Secret {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("***")
    }
}

pub trait SecretStore: Send + Sync {
    fn read(&self, name: &SecretName) -> Result<Option<Secret>>;
    fn write(&self, name: &SecretName, secret: &Secret) -> Result<()>;
    /// Deleting a secret that isn't there does nothing.
    fn delete(&self, name: &SecretName) -> Result<()>;
    /// The option path of each secret a package has.
    fn paths(&self, package: &str) -> Result<Vec<String>>;
    /// Every secret of a package, for when it's removed.
    fn delete_package(&self, package: &str) -> Result<()>;

    fn read_package(&self, package: &str) -> Result<Vec<Secret>> {
        let read = |path: &String| self.read(&SecretName::new(package, path)?);
        self.paths(package)?.iter().filter_map(|path| read(path).transpose()).collect()
    }
}

/// This machine's store: Credential Manager on Windows.
pub fn system() -> Box<dyn SecretStore> {
    Box::new(os::secrets::Store)
}

/// Secrets kept only while the program runs, for tests and the app's mock mode.
#[derive(Default)]
pub struct MemorySecrets(Mutex<BTreeMap<SecretName, Secret>>);

impl MemorySecrets {
    fn with<T>(&self, f: impl FnOnce(&mut BTreeMap<SecretName, Secret>) -> T) -> Result<T> {
        let mut secrets = self.0.lock().map_err(|_| SecretError::Poisoned)?;
        Ok(f(&mut secrets))
    }
}

impl SecretStore for MemorySecrets {
    fn read(&self, name: &SecretName) -> Result<Option<Secret>> {
        self.with(|secrets| secrets.get(name).cloned())
    }

    fn write(&self, name: &SecretName, secret: &Secret) -> Result<()> {
        self.with(|secrets| {
            secrets.insert(name.clone(), secret.clone());
        })
    }

    fn delete(&self, name: &SecretName) -> Result<()> {
        self.with(|secrets| {
            secrets.remove(name);
        })
    }

    fn paths(&self, package: &str) -> Result<Vec<String>> {
        check_part(NamePart::Package, package)?;
        self.with(|secrets| secrets.keys().filter(|name| name.package == package).map(|name| name.path.clone()).collect())
    }

    fn delete_package(&self, package: &str) -> Result<()> {
        check_part(NamePart::Package, package)?;
        self.with(|secrets| secrets.retain(|name, _| name.package != package))
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// What every store must do, run against each one.
    pub(crate) fn behaves_like_a_store(store: &dyn SecretStore, package: &str) {
        let token = SecretName::new(package, "token").unwrap();
        let nested = SecretName::new(package, "account.token").unwrap();
        let other = SecretName::new(&format!("{package}-other"), "token").unwrap();
        let secret = |text: &str| Secret::new(text.to_owned()).unwrap();

        assert_eq!(store.read(&token).unwrap(), None);
        store.write(&token, &secret("first")).unwrap();
        store.write(&token, &secret("second")).unwrap();
        store.write(&nested, &secret("nested")).unwrap();
        store.write(&other, &secret("other")).unwrap();
        assert_eq!(store.read(&token).unwrap(), Some(secret("second")));
        let mut whole = store.read_package(package).unwrap();
        whole.sort_by_key(|secret| secret.expose().to_owned());
        assert_eq!(whole, [secret("nested"), secret("second")]);
        assert!(store.paths("widget.*").is_err());

        store.delete(&token).unwrap();
        store.delete(&token).unwrap();
        assert_eq!(store.read(&token).unwrap(), None);

        store.delete_package(package).unwrap();
        assert_eq!(store.read(&nested).unwrap(), None);
        assert_eq!(store.read(&other).unwrap(), Some(secret("other")), "another package whose id starts the same lost its secret");
        store.delete_package(&format!("{package}-other")).unwrap();
        assert_eq!(store.read(&other).unwrap(), None);
    }

    #[test]
    fn the_memory_store_behaves_like_a_store() {
        behaves_like_a_store(&MemorySecrets::default(), "widget.local.user.weather");
    }

    #[test]
    fn a_secret_never_prints_its_value() {
        let secret = Secret::new("hunter2".into()).unwrap();
        assert_eq!(format!("{secret} {secret:?} {:?}", Some(&secret)), "*** *** Some(***)");
    }

    #[test]
    fn names_that_could_reach_another_packages_secrets_are_refused() {
        for (package, path) in [("widget.a/b", "token"), ("widget.a.*", "token"), ("widget.a", "to/ken"), ("", "token"), ("widget.a", ""), ("Widget.a", "token")] {
            assert!(SecretName::new(package, path).is_err(), "{package:?} {path:?}");
        }
        assert_eq!(SecretName::new("widget.local.user.weather", "account.token").unwrap().target(), "Glassdeck/widget.local.user.weather/account.token");
        assert!(MemorySecrets::default().delete_package("widget.*").is_err());
        assert!(Secret::new(String::new()).is_err());
    }
}
