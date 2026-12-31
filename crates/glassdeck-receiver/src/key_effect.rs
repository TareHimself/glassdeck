//! Which key effect the effect renderer draws: the one the host chose, remembered across restarts.

use std::collections::BTreeMap;
use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use anyhow::{Context, Result, bail, ensure};
use glassdeck_gpu::job::{Display, Job};
use glassdeck_layout::Variant;
use glassdeck_package::{Board, PackageType, QualifiedId};
use glassdeck_proto::{BUILT_IN_EFFECT, ScriptKind};

use crate::blocked::BlockedPackages;
use crate::effect_feed::EffectFeed;
use crate::platform::{KeyEffects, Registrar};
use crate::script_log::{PackageLog, ScriptLog};
use crate::unfinished_start::Start;
use crate::whole_file;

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

    /// Where its board is in the folder `packages`, unless it's built in.
    fn board(&self, packages: &Path) -> Option<PathBuf> {
        match self {
            Self::Off | Self::BuiltIn => None,
            Self::Package(id) => Some(packages.join(Board::file_name(id))),
        }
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
    #[cfg_attr(not(target_os = "linux"), allow(dead_code, reason = "only the keyboard starts key effects"))]
    /// `font`: the file a script effect draws text with.
    pub fn job(&self, display: Display, font: &Path) -> Job {
        match self {
            Self::BuiltIn => Job::BuiltInEffect { display },
            Self::Scripted { board, layout } => Job::Effect { board: board.clone(), layout: (*layout).into(), font: font.to_owned(), display },
        }
    }
}

/// The running key effect, which key presses go to and the host can change.
pub struct KeyEffectSlot {
    parts: Parts,
    slot: Mutex<Slot>,
}

/// The parts of the receiver the slot works with.
pub struct Parts {
    pub registrar: Registrar,
    pub feed: Arc<EffectFeed>,
    pub packages: PathBuf,
    pub state: PathBuf,
    pub layout: Variant,
    /// The file key effects draw text with
    pub font: Option<PathBuf>,
    pub blocked: Arc<BlockedPackages>,
    pub script_log: Arc<ScriptLog>,
}

/// The running effect, and what the selected effect's host half sent: its latest options, and the latest
/// of each state, handed to every renderer it starts.
#[derive(Default)]
struct Slot {
    running: Option<KeyEffects>,
    selected: Option<EffectSelection>,
    data: Option<Vec<u8>>,
    states: BTreeMap<u16, Vec<u8>>,
}

impl Slot {
    /// The renderer, while it's running. One that ended by itself, which reported why then, is let go,
    /// so what the host half sends after is kept for the next start instead of failing each time.
    fn live(&mut self) -> Option<&KeyEffects> {
        if self.running.as_ref().is_some_and(KeyEffects::has_ended)
            && let Some(ended) = self.running.take()
        {
            ended.stop();
        }
        self.running.as_ref()
    }
}

impl KeyEffectSlot {
    /// Starts the effect the keyboard last chose: none if the host never chose one.
    pub fn start_saved(parts: Parts, start: Start) -> Self {
        let slot = Self { parts, slot: Mutex::default() };
        if start == Start::Remembered
            && let Err(e) = read_saved(&slot.parts.state).and_then(|saved| slot.run(&saved))
        {
            eprintln!("error: starting the remembered key effect: {e:#}");
        }
        slot
    }

    /// The host chose `name`, or no effect: it's remembered, and drawn from now on.
    pub fn select(&self, name: Option<&str>) -> Result<()> {
        let selection = EffectSelection::parse(name)?;
        write_saved(&self.parts.state, &selection)?;
        self.run(&selection)
    }

    fn run(&self, selection: &EffectSelection) -> Result<()> {
        let log = self.parts.script_log.of_board(selection.saved_as(), selection.board(&self.parts.packages).as_deref());
        self.start_selected(selection, &log).inspect_err(|e| log.error(format!("{e:#}")))
    }

    fn start_selected(&self, selection: &EffectSelection, log: &PackageLog) -> Result<()> {
        let choice = selection.choice(&self.parts.packages, self.parts.layout)?;
        if let Some(KeyEffectChoice::Scripted { board, .. }) = &choice
            && let Some(error) = self.parts.blocked.error(&Board::open(board)?)
        {
            bail!("it isn't run, because it's blocked: {error}");
        }
        let mut slot = self.lock();
        if let Some(old) = slot.running.take() {
            old.stop();
        }
        self.parts.feed.off();
        if slot.selected.as_ref() != Some(selection) {
            (slot.data, slot.selected) = (None, Some(selection.clone()));
            slot.states.clear();
        }
        println!("Key effect selected: {}", selection.saved_as());
        slot.running = choice.map(|choice| self.start(&choice, &slot, log)).transpose()?;
        Ok(())
    }

    /// Starts the renderer for `choice`, and hands it what the effect's host half has sent.
    fn start(&self, choice: &KeyEffectChoice, slot: &Slot, log: &PackageLog) -> Result<KeyEffects> {
        let Parts { registrar, feed, font, .. } = &self.parts;
        let stopped = stopped_by_itself(Arc::clone(feed), log.clone());
        let effects = KeyEffects::start(registrar.clone(), Arc::clone(feed), choice, font.as_deref(), log.clone(), stopped)?;
        if let Some(payload) = &slot.data
            && let Err(e) = effects.deliver(payload)
        {
            eprintln!("error: handing the key effect its options: {e:#}");
        }
        for (message, payload) in &slot.states {
            if let Err(e) = effects.deliver_message(*message, payload) {
                eprintln!("error: handing the key effect message {message}: {e:#}");
            }
        }
        Ok(effects)
    }

    /// The effect's options from its host half: kept, and handed to the effect if it's running.
    pub fn effect_data(&self, payload: Vec<u8>) -> Result<()> {
        let mut slot = self.lock();
        let delivered = slot.live().map_or(Ok(()), |running| running.deliver(&payload));
        slot.data = Some(payload);
        delivered
    }

    /// A message from the effect's host half: handed to the effect if it's running, and a state kept for
    /// whenever it starts again.
    pub fn script_message(&self, kind: ScriptKind, message: u16, payload: Vec<u8>) -> Result<()> {
        let mut slot = self.lock();
        let delivered = slot.live().map_or(Ok(()), |running| running.deliver_message(message, &payload));
        if kind == ScriptKind::KeyboardState {
            slot.states.insert(message, payload);
        }
        delivered
    }

    /// Hands the running effect to `act`, if there is one.
    pub fn with_running(&self, act: impl FnOnce(&KeyEffects)) {
        if let Some(effects) = self.lock().running.as_ref() {
            act(effects);
        }
    }

    fn lock(&self) -> MutexGuard<'_, Slot> {
        self.slot.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// What happens when the effect's renderer ends by itself: its last frame comes off the screen, as
/// nothing will draw over it.
fn stopped_by_itself(feed: Arc<EffectFeed>, log: PackageLog) -> impl FnOnce(anyhow::Error) + Send + 'static {
    move |e| {
        eprintln!("error: the key effects stopped: {e:#}");
        log.error(format!("{e:#}"));
        feed.off();
    }
}

/// The remembered key effect's board file, if it's a package.
pub fn remembered_board(state: &Path) -> Result<Option<String>> {
    Ok(match read_saved(state)? {
        EffectSelection::Package(id) => Some(Board::file_name(&id)),
        EffectSelection::Off | EffectSelection::BuiltIn => None,
    })
}

fn read_saved(state: &Path) -> Result<EffectSelection> {
    match fs::read_to_string(state.join(SAVED_FILE)) {
        Ok(text) => EffectSelection::read_saved(text.trim()),
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(EffectSelection::Off),
        Err(e) => Err(e).context("reading the remembered key effect"),
    }
}

fn write_saved(state: &Path, selection: &EffectSelection) -> Result<()> {
    whole_file::write(&state.join(SAVED_FILE), selection.saved_as().as_bytes()).context("remembering the key effect")
}

#[cfg(test)]
mod tests {
    use glassdeck_gpu::job::{KeyboardLayout, PanelRotation};

    use super::*;
    use crate::effect_feed::{EffectFrame, EffectTiming};
    use crate::platform::Doorbell;

    #[test]
    fn an_effect_that_stops_by_itself_takes_its_last_frame_off_the_screen() {
        let feed = Arc::new(EffectFeed::new(Arc::new(Doorbell::new().unwrap())));
        let log = Arc::<ScriptLog>::default().of("effect.local.user.sparkle");
        stopped_by_itself(Arc::clone(&feed), log.clone())(anyhow::anyhow!("a fence didn't signal within 1s"));
        assert_eq!(log.waiting_lines(), ["effect.local.user.sparkle Error a fence didn't signal within 1s"]);
        assert!(matches!(feed.take(), Some((EffectFrame::Off, EffectTiming { pressed_us: None, .. }))));
    }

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
        let display = Display { compositor_fd: 3, panel_rotation: PanelRotation::Turned180 };
        let board = packages.join(Board::file_name(id));
        let font = Path::new("/usr/lib/glassdeck/NotoSansJP-Bold.otf");
        assert_eq!(choice.job(display, font), Job::Effect { board, layout: KeyboardLayout::Iso, font: font.to_owned(), display });
        assert_eq!(EffectSelection::Off.choice(&packages, Variant::Ansi).unwrap(), None);
        assert_eq!(KeyEffectChoice::BuiltIn.job(display, font), Job::BuiltInEffect { display });
        fs::remove_dir_all(&packages).unwrap();
    }
}
