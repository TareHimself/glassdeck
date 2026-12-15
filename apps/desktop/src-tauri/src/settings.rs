//! The app's settings, kept in `settings.json` in its own folder.

use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard, PoisonError};

use anyhow::{Context, Result};
use glassdeck_paths::write_atomically;
use serde::{Deserialize, Serialize};
use specta::Type;

use crate::logged::logged;

const FILE: &str = "settings.json";

/// What closing the window does.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum OnClose {
    #[default]
    Tray,
    Quit,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, Type)]
pub struct AppSettings {
    pub on_close: OnClose,
}

/// The file, which may be from a version with fewer settings, or more.
#[derive(Default, Deserialize)]
#[serde(default)]
struct Saved {
    on_close: OnClose,
}

impl From<Saved> for AppSettings {
    fn from(Saved { on_close }: Saved) -> Self {
        Self { on_close }
    }
}

/// Why they couldn't be read or saved.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Type)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum SettingsError {
    Unreadable,
    NotSaved,
}

pub struct Settings {
    file: PathBuf,
    current: Mutex<Result<AppSettings, SettingsError>>,
}

impl Settings {
    /// `folder` is the app's own.
    pub fn open(folder: &Path) -> Self {
        let file = folder.join(FILE);
        let current = Mutex::new(read(&file).map_err(|e| logged("reading the settings", &e, SettingsError::Unreadable)));
        Self { file, current }
    }

    pub fn get(&self) -> Result<AppSettings, SettingsError> {
        self.lock().clone()
    }

    /// If they can't be read, it's the tray, as that loses nothing.
    pub fn on_close(&self) -> OnClose {
        self.get().map_or(OnClose::Tray, |settings| settings.on_close)
    }

    /// Replaces whatever was there, even if it couldn't be read. If they can't be saved, nothing changes.
    pub fn save(&self, settings: AppSettings) -> Result<(), SettingsError> {
        let mut current = self.lock();
        write(&self.file, &settings).map_err(|e| logged("saving the settings", &e, SettingsError::NotSaved))?;
        *current = Ok(settings);
        Ok(())
    }

    fn lock(&self) -> MutexGuard<'_, Result<AppSettings, SettingsError>> {
        self.current.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

fn read(file: &Path) -> Result<AppSettings> {
    match fs::read(file) {
        Ok(text) => serde_json::from_slice::<Saved>(&text).map(Into::into).with_context(|| format!("reading the settings in {}", file.display())),
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(AppSettings::default()),
        Err(e) => Err(e).with_context(|| format!("reading {}", file.display())),
    }
}

fn write(file: &Path, settings: &AppSettings) -> Result<()> {
    write_atomically(file, &serde_json::to_vec_pretty(settings)?)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Scratch(PathBuf);

    impl Scratch {
        fn new(name: &str) -> Self {
            let folder = std::env::temp_dir().join(format!("glassdeck-settings-{name}-{}", std::process::id()));
            let _ = fs::remove_dir_all(&folder);
            Self(folder)
        }
    }

    impl Drop for Scratch {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    const QUIT: AppSettings = AppSettings { on_close: OnClose::Quit };

    #[test]
    fn it_stays_in_the_tray_until_quit_is_chosen_and_remembers_that() {
        let scratch = Scratch::new("kept");
        let settings = Settings::open(&scratch.0);
        assert_eq!((settings.get(), settings.on_close()), (Ok(AppSettings::default()), OnClose::Tray));
        settings.save(QUIT).unwrap();
        assert_eq!((settings.get(), settings.on_close()), (Ok(QUIT), OnClose::Quit));
        assert_eq!(Settings::open(&scratch.0).get(), Ok(QUIT), "after a restart");
        assert_eq!(fs::read_dir(&scratch.0).unwrap().count(), 1, "only settings.json is left");
    }

    #[test]
    fn settings_from_another_version_still_open() {
        let scratch = Scratch::new("versions");
        fs::create_dir_all(&scratch.0).unwrap();
        for (text, expected) in [("{}", AppSettings::default()), (r#"{ "on_close": "quit", "newer": true }"#, QUIT)] {
            fs::write(scratch.0.join(FILE), text).unwrap();
            assert_eq!(Settings::open(&scratch.0).get(), Ok(expected), "{text}");
        }
    }

    #[test]
    fn unreadable_settings_say_so_and_keep_the_app_in_the_tray_until_theyre_replaced() {
        let scratch = Scratch::new("unreadable");
        fs::create_dir_all(&scratch.0).unwrap();
        for text in ["{", r#"{ "on_close": "explode" }"#] {
            fs::write(scratch.0.join(FILE), text).unwrap();
            let settings = Settings::open(&scratch.0);
            assert_eq!(settings.get(), Err(SettingsError::Unreadable), "{text}");
            assert_eq!(settings.on_close(), OnClose::Tray);
            settings.save(QUIT).unwrap();
            assert_eq!((settings.get(), Settings::open(&scratch.0).get()), (Ok(QUIT), Ok(QUIT)));
        }
    }

    #[test]
    fn nothing_changes_if_they_cant_be_saved() {
        let scratch = Scratch::new("unsaved");
        let settings = Settings::open(&scratch.0);
        fs::create_dir_all(scratch.0.join(FILE).join("in the way")).unwrap();
        assert!(settings.save(QUIT).is_err());
        assert_eq!((settings.get(), settings.on_close()), (Ok(AppSettings::default()), OnClose::Tray));
    }
}
