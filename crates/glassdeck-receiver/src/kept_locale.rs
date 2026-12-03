//! The PC's regional settings, kept in the state folder, so scripts have them after a restart before the PC is back.

use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};

use glassdeck_luau::{Locale, set_locale};

pub struct KeptLocale {
    file: PathBuf,
}

impl KeptLocale {
    /// Scripts follow the kept settings from now on, if there are any.
    pub fn restore(state: &Path) -> Self {
        let file = state.join("locale");
        match fs::read_to_string(&file) {
            Ok(text) => match Locale::decode(&text) {
                Ok(locale) => set_locale(locale),
                Err(e) => eprintln!("error: {}: {e:#}", file.display()),
            },
            Err(e) if e.kind() == ErrorKind::NotFound => {}
            Err(e) => eprintln!("error: reading {}: {e}", file.display()),
        }
        Self { file }
    }

    /// What the PC said: scripts follow it now, and after a restart.
    pub fn keep(&self, locale: Locale) {
        if let Err(e) = fs::write(&self.file, locale.encode()) {
            eprintln!("error: keeping the locale in {}: {e}", self.file.display());
        }
        set_locale(locale);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use glassdeck_luau::{Temperature, current_locale};

    #[test]
    fn the_pcs_locale_is_there_after_a_restart() {
        let state = std::env::temp_dir().join(format!("glassdeck-kept-locale-{}", std::process::id()));
        fs::create_dir_all(&state).unwrap();
        let us = Locale { language: "en-US".into(), hour24: false, temperature: Temperature::Fahrenheit, decimal: ".".into() };
        KeptLocale::restore(&state).keep(us.clone());
        glassdeck_luau::set_locale(Locale::never_told());
        KeptLocale::restore(&state);
        assert_eq!(current_locale(), us);
        fs::remove_dir_all(state).unwrap();
    }
}
