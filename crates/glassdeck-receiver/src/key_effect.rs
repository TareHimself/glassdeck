//! Which key effect the effect renderer draws: the one the host chose, remembered across restarts.

use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use anyhow::{Context, Result, ensure};
use glassdeck_layout::Variant;
use glassdeck_package::{Board, PackageType, QualifiedId};
use glassdeck_proto::BUILT_IN_EFFECT;

use crate::effect_feed::EffectFeed;
use crate::platform::{KeyEffects, Registrar};

/// The file in the state folder that remembers the chosen effect
const SAVED_FILE: &str = "effect";
/// What the file says when the host chose no effect
const NONE: &str = "none";

/// A key effect as the host names it, checked so a package's file can't be anywhere else.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum EffectSelection {
    Off,
    BuiltIn,
    Package(QualifiedId),
}

impl EffectSelection {
    pub fn parse(name: Option<&str>) -> Result<Self> {
        Ok(match name {
            None => Self::Off,
            Some(BUILT_IN_EFFECT) => Self::BuiltIn,
            Some(name) => {
                let id = QualifiedId::parse(name)?;
                ensure!(id.package_type() == PackageType::Effect, "{name} is not a key effect");
                Self::Package(id)
            }
        })
    }

    fn saved_as(&self) -> &str {
        match self {
            Self::Off => NONE,
            Self::BuiltIn => BUILT_IN_EFFECT,
            Self::Package(id) => id.as_str(),
        }
    }

    fn read_saved(text: &str) -> Result<Self> {
        Self::parse(Some(text).filter(|text| *text != NONE))
    }

    /// What the renderer draws for it, with packages in `packages`; `None` draws nothing.
    fn choice(&self, packages: &Path, layout: Variant) -> Result<Option<KeyEffectChoice>> {
        Ok(match self {
            Self::Off => None,
            Self::BuiltIn => Some(KeyEffectChoice::BuiltIn),
            Self::Package(id) => {
                let board = packages.join(Board::file_name(id));
                ensure!(board.is_file(), "{id} is not in the packages folder {}", packages.display());
                Some(KeyEffectChoice::Scripted { board, layout })
            }
        })
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum KeyEffectChoice {
    BuiltIn,
    /// A key effect's `.board`; `layout` places its `script.keys`
    Scripted { board: PathBuf, layout: Variant },
}

impl KeyEffectChoice {
    #[cfg_attr(not(target_os = "linux"), allow(dead_code))]
    pub fn renderer_args(&self) -> Vec<String> {
        match self {
            Self::BuiltIn => vec!["--built-in-effect".into()],
            Self::Scripted { board, layout } => {
                let layout = match layout {
                    Variant::Ansi => "ansi",
                    Variant::Iso => "iso",
                };
                vec!["--effect".into(), board.display().to_string(), "--layout".into(), layout.into()]
            }
        }
    }
}

/// The running key effect, which key presses go to and the host can change.
pub struct KeyEffectSlot {
    running: Mutex<Option<KeyEffects>>,
    registrar: Registrar,
    feed: Arc<EffectFeed>,
    packages: PathBuf,
    state: PathBuf,
    layout: Variant,
}

impl KeyEffectSlot {
    /// Starts the effect the keyboard last chose: none if the host never chose one.
    pub fn start_saved(registrar: Registrar, feed: Arc<EffectFeed>, packages: &Path, state: &Path, layout: Variant) -> Self {
        let slot = Self { running: Mutex::new(None), registrar, feed, packages: packages.to_owned(), state: state.to_owned(), layout };
        if let Err(e) = read_saved(state).and_then(|saved| slot.run(&saved)) {
            eprintln!("error: starting the remembered key effect: {e:#}");
        }
        slot
    }

    /// The host chose `name`, or no effect: it's remembered, and drawn from now on.
    pub fn select(&self, name: Option<&str>) -> Result<()> {
        let selection = EffectSelection::parse(name)?;
        write_saved(&self.state, &selection)?;
        self.run(&selection)
    }

    fn run(&self, selection: &EffectSelection) -> Result<()> {
        let choice = selection.choice(&self.packages, self.layout)?;
        let mut running = self.lock();
        if let Some(old) = running.take() {
            old.stop();
        }
        self.feed.off();
        println!("Key effect selected: {}", selection.saved_as());
        let start = |choice: KeyEffectChoice| {
            KeyEffects::start(self.registrar.clone(), Arc::clone(&self.feed), &choice, |e| eprintln!("error: the key effects stopped: {e:#}"))
        };
        *running = choice.map(start).transpose()?;
        Ok(())
    }

    /// Hands the running effect to `act`, if there is one.
    pub fn with_running(&self, act: impl FnOnce(&KeyEffects)) {
        if let Some(effects) = self.lock().as_ref() {
            act(effects);
        }
    }

    fn lock(&self) -> MutexGuard<'_, Option<KeyEffects>> {
        self.running.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

fn read_saved(state: &Path) -> Result<EffectSelection> {
    match fs::read_to_string(state.join(SAVED_FILE)) {
        Ok(text) => EffectSelection::read_saved(text.trim()),
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(EffectSelection::Off),
        Err(e) => Err(e).context("reading the remembered key effect"),
    }
}

fn write_saved(state: &Path, selection: &EffectSelection) -> Result<()> {
    let staging = state.join(format!("{SAVED_FILE}.tmp"));
    fs::write(&staging, selection.saved_as()).context("remembering the key effect")?;
    fs::rename(&staging, state.join(SAVED_FILE)).context("remembering the key effect")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_selection_is_none_the_ring_or_an_effect_package() {
        assert_eq!(EffectSelection::parse(None).unwrap(), EffectSelection::Off);
        assert_eq!(EffectSelection::parse(Some(BUILT_IN_EFFECT)).unwrap(), EffectSelection::BuiltIn);
        let sparkle = EffectSelection::parse(Some("effect.local.user.sparkle")).unwrap();
        assert_eq!(sparkle.saved_as(), "effect.local.user.sparkle");
        assert!(EffectSelection::parse(Some("widget.local.user.clock")).is_err(), "only key effects");
        assert!(EffectSelection::parse(Some("../escape")).is_err());
        for selection in [EffectSelection::Off, EffectSelection::BuiltIn, sparkle] {
            assert_eq!(EffectSelection::read_saved(selection.saved_as()).unwrap(), selection);
        }
    }

    #[test]
    fn a_package_must_be_on_the_keyboard_to_be_drawn() {
        let packages = std::env::temp_dir().join(format!("glassdeck-effect-choice-{}", std::process::id()));
        fs::create_dir_all(&packages).unwrap();
        let sparkle = EffectSelection::parse(Some("effect.local.user.sparkle")).unwrap();
        assert!(sparkle.choice(&packages, Variant::Ansi).is_err());
        let EffectSelection::Package(id) = &sparkle else { unreachable!() };
        fs::write(packages.join(Board::file_name(id)), b"board").unwrap();
        let choice = sparkle.choice(&packages, Variant::Iso).unwrap().unwrap();
        let args = choice.renderer_args();
        assert_eq!((args[0].as_str(), &args[2..]), ("--effect", &["--layout".to_owned(), "iso".to_owned()][..]));
        assert_eq!(EffectSelection::Off.choice(&packages, Variant::Ansi).unwrap(), None);
        assert_eq!(KeyEffectChoice::BuiltIn.renderer_args(), ["--built-in-effect"]);
        fs::remove_dir_all(&packages).unwrap();
    }
}
