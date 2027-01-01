//! Updates Glassdeck on the keyboard, checks that the new build works, and goes back to the last one
//! that did. Going back is never automatic, as glassdeckd, the app or the library may need to as well.
//! Only the builds going back needs are kept.

use std::collections::BTreeMap;
use std::fs;
use std::io::{ErrorKind, Read};
use std::path::{Path, PathBuf};
use std::thread::sleep;
use std::time::{Duration, Instant};

use anyhow::{Context, Result, bail, ensure};
use flate2::read::MultiGzDecoder;
use glassdeck_package::keyboard_build::{Build, BuildId, RunState, Running, Versions};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::bridge::{self, Bridge, Package, Reported};
use crate::offer::{Change, Offer, offer};
use crate::{Note, Notes};

/// Its name on the keyboard, whatever it's saved as.
const PACKAGE_NAME: &str = "glassdeck-bootstrap.ipk";
const BUILD_PATH: &str = "data/usr/lib/glassdeck/build.json";
const AR_START: &[u8] = b"!<arch>\n";
const AR_HEADER: usize = 60;
const TAR_BLOCK: usize = 512;
const MAX_UNPACKED: u64 = 512 * 1024 * 1024;
const PACKAGE_EXTENSION: &str = "ipk";
const HISTORY: &str = "history.json";
/// The build that's running, and the one before it.
const KEPT: usize = 2;

/// What an update is doing. Nothing has changed until it's uploading.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stage {
    Checking,
    Uploading,
    Starting,
    StayingUp,
}

impl Stage {
    const MOVES: [(Self, Self); 4] = [
        (Self::Checking, Self::Uploading),
        (Self::Uploading, Self::Starting),
        (Self::Starting, Self::StayingUp),
        // Another build started, or this one's report has gone
        (Self::StayingUp, Self::Starting),
    ];

    fn can_become(self, next: Self) -> bool {
        Self::MOVES.contains(&(self, next))
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Event {
    Stage(Stage),
    Note(Note),
}

pub type Events<'a> = &'a mut dyn FnMut(Event);

/// Why an update stopped, and what it was doing.
#[derive(Debug)]
pub struct Failure {
    pub at: Stage,
    pub why: anyhow::Error,
}

impl Failure {
    pub fn nothing_changed(&self) -> bool {
        self.at == Stage::Checking
    }
}

struct Run<'a> {
    stage: Stage,
    on_event: Events<'a>,
}

impl<'a> Run<'a> {
    fn start(stage: Stage, on_event: Events<'a>) -> Self {
        on_event(Event::Stage(stage));
        Self { stage, on_event }
    }

    fn enter(&mut self, next: Stage) {
        if next == self.stage {
            return;
        }
        assert!(self.stage.can_become(next), "an update can't go from {:?} to {next:?}", self.stage);
        self.stage = next;
        (self.on_event)(Event::Stage(next));
    }

    fn said(&mut self, text: impl Into<String>) {
        (self.on_event)(Event::Note(Note::Said(text.into())));
    }

    fn ended(self, result: Result<()>) -> Result<(), Failure> {
        result.map_err(|why| Failure { at: self.stage, why })
    }
}

/// A glassdeck-bootstrap package whose contents match its build's ID.
pub struct Update {
    package: Package,
    bytes: Vec<u8>,
    build: Build,
}

impl Update {
    pub fn read(path: &Path) -> Result<Self> {
        let bytes = fs::read(path).with_context(|| format!("reading {}", path.display()))?;
        Self::new(bytes).with_context(|| format!("{} can't be used for an update", path.display()))
    }

    fn new(bytes: Vec<u8>) -> Result<Self> {
        let package = Package::new(PACKAGE_NAME.into(), bytes.clone())?;
        let mut files = package_files(&bytes)?;
        let build = files.remove(BUILD_PATH).context("it has no build.json; make it with device/build-packages.sh")?;
        let build: Build = serde_json::from_slice(&build).context("reading its build.json")?;
        let id = digest(&files)?;
        ensure!(id == build.id, "its build.json says {}, but its files are {id}", build.id);
        Ok(Self { package, bytes, build })
    }

    pub fn build(&self) -> &Build {
        &self.build
    }
}

/// Every file in an .ipk, under `control/` and `data/`.
fn package_files(ipk: &[u8]) -> Result<BTreeMap<String, Vec<u8>>> {
    let mut rest = ipk.strip_prefix(AR_START).context("it isn't a valid ar archive")?;
    let mut files = BTreeMap::new();
    while let Some((header, after)) = rest.split_at_checked(AR_HEADER) {
        let name = std::str::from_utf8(&header[..16])?.trim_end().trim_end_matches('/');
        let size: usize = std::str::from_utf8(&header[48..58])?.trim().parse().context("the size of a file in the ar archive isn't a number")?;
        let (member, after) = after.split_at_checked(size).with_context(|| format!("{name} is incomplete"))?;
        if let Some(folder) = name.strip_suffix(".tar.gz") {
            let mut tar = Vec::new();
            MultiGzDecoder::new(member).take(MAX_UNPACKED).read_to_end(&mut tar).with_context(|| format!("unpacking {name}"))?;
            for (path, data) in tar_files(&tar).with_context(|| format!("reading {name}"))? {
                files.insert(format!("{folder}/{path}"), data);
            }
        }
        rest = after.get(size % 2..).unwrap_or_default();
    }
    Ok(files)
}

/// The files in a tar that `device/build-ipk.py` made, which has only files and folders.
fn tar_files(mut tar: &[u8]) -> Result<Vec<(String, Vec<u8>)>> {
    let text = |field: &[u8]| -> Result<String> {
        let end = field.iter().position(|&b| b == 0).unwrap_or(field.len());
        Ok(std::str::from_utf8(&field[..end])?.to_owned())
    };
    let mut files = Vec::new();
    while let Some((header, after)) = tar.split_at_checked(TAR_BLOCK) {
        if header.iter().all(|&b| b == 0) {
            return Ok(files);
        }
        let (name, prefix) = (text(&header[..100])?, text(&header[345..500])?);
        let size = usize::from_str_radix(text(&header[124..136])?.trim(), 8).context("the size of a file in the tar isn't a number")?;
        let (data, _) = after.split_at_checked(size).with_context(|| format!("{name} is incomplete"))?;
        let path = if prefix.is_empty() { name } else { format!("{prefix}/{name}") };
        match header[156] {
            b'0' => files.push((path.strip_prefix("./").unwrap_or(&path).to_owned(), data.to_owned())),
            b'5' => {}
            other => bail!("{path} is tar type {other}, not a file or folder"),
        }
        tar = after.get(size.next_multiple_of(TAR_BLOCK)..).context("the tar is incomplete")?;
    }
    bail!("the end of the tar is missing")
}

/// The ID `device/build-ipk.py` gives these files.
fn digest(files: &BTreeMap<String, Vec<u8>>) -> Result<BuildId> {
    let mut sha = Sha256::new();
    for (name, data) in files {
        sha.update(format!("{name}\0{}\0", data.len()));
        sha.update(data);
    }
    let hex: String = sha.finalize().iter().map(|byte| format!("{byte:02x}")).collect();
    Ok(BuildId::parse(&hex[..BuildId::LEN])?)
}

/// A build that was installed but hasn't been confirmed.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Trying {
    pub build: BuildId,
    /// The run the keyboard last reported before the install. It doesn't count, even if it's this build.
    run_before: Option<String>,
}

impl Trying {
    fn is_up(&self, running: &Running) -> bool {
        running.state == RunState::Up && running.build.id == self.build && Some(&running.run) != self.run_before.as_ref()
    }
}

/// The last builds that worked, and the one that hasn't been confirmed.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct History {
    /// At most [`KEPT`]. The latest is last.
    pub worked: Vec<BuildId>,
    pub trying: Option<Trying>,
}

impl History {
    /// Before installing `id` over `running`, which worked if it's up. While another build is being
    /// tried, what's running may be one we were going back from.
    pub fn try_build(self, id: &BuildId, running: Option<&Running>) -> Self {
        let current = running.filter(|r| r.state == RunState::Up);
        let before = match current {
            Some(current) if self.trying.as_ref().is_none_or(|trying| trying.is_up(current)) => self.confirm(&current.build.id),
            _ => self,
        };
        Self { trying: Some(Trying { build: id.clone(), run_before: running.map(|r| r.run.clone()) }), ..before }
    }

    fn confirm(mut self, id: &BuildId) -> Self {
        self.worked.retain(|worked| worked != id);
        self.worked.push(id.clone());
        self.worked.drain(..self.worked.len().saturating_sub(KEPT));
        Self { worked: self.worked, trying: None }
    }

    fn needs(&self, id: &BuildId) -> bool {
        self.worked.contains(id) || self.trying.as_ref().is_some_and(|trying| trying.build == *id)
    }

    /// The build to go back to, and the history to save before installing it. If nothing is being tried,
    /// that's the one before what's running. Otherwise it's the last that worked, even after a try at
    /// going back was interrupted.
    fn go_back(mut self, running: Option<&Running>) -> Result<(BuildId, Self)> {
        let leaving_last = self.trying.is_none() && running.is_none_or(|running| self.worked.last() == Some(&running.build.id));
        if leaving_last {
            self.worked.pop();
        }
        let target = self.worked.last().cloned().context("there's no earlier build that worked to go back to")?;
        let trying = Trying { build: target.clone(), run_before: running.map(|r| r.run.clone()) };
        Ok((target, Self { worked: self.worked, trying: Some(trying) }))
    }
}

/// The packages going back needs, named by build, and the [`History`] of what was installed from this PC.
pub struct Store(PathBuf);

impl Store {
    pub fn new(folder: PathBuf) -> Self {
        Self(folder)
    }

    /// The one store every Glassdeck program on this PC shares.
    pub fn shared() -> Result<Self> {
        Ok(Self::new(glassdeck_paths::DataFolder::find()?.keyboard_updates()))
    }

    fn path(&self, id: &BuildId) -> PathBuf {
        self.0.join(format!("{id}.{PACKAGE_EXTENSION}"))
    }

    /// Saves `update`'s package unless this build already is, and says where.
    pub fn save(&self, update: &Update) -> Result<PathBuf> {
        let path = self.path(&update.build.id);
        match self.load(&update.build.id)? {
            Some(_) => {}
            None => glassdeck_paths::write_atomically(&path, &update.bytes)?,
        }
        Ok(path)
    }

    /// Whether there's a package for `id`. It's only checked when it's loaded.
    pub(crate) fn has(&self, id: &BuildId) -> Result<bool> {
        let path = self.path(id);
        path.try_exists().with_context(|| format!("looking for {}", path.display()))
    }

    /// The saved package for `id`, checked. `None` if it isn't saved.
    pub(crate) fn load(&self, id: &BuildId) -> Result<Option<Update>> {
        let path = self.path(id);
        if !self.has(id)? {
            return Ok(None);
        }
        let update = Update::read(&path)?;
        ensure!(update.build.id == *id, "{} contains build {}", path.display(), update.build);
        Ok(Some(update))
    }

    pub(crate) fn history(&self) -> Result<History> {
        let path = self.0.join(HISTORY);
        match fs::read(&path) {
            Ok(json) => serde_json::from_slice(&json).with_context(|| format!("reading {}", path.display())),
            Err(e) if e.kind() == ErrorKind::NotFound => Ok(History::default()),
            Err(e) => Err(e).with_context(|| format!("reading {}", path.display())),
        }
    }

    fn set_history(&self, history: &History) -> Result<()> {
        Ok(glassdeck_paths::write_atomically(&self.0.join(HISTORY), &serde_json::to_vec_pretty(history)?)?)
    }

    /// Deletes the packages `history` doesn't need. Anything that isn't named like one is left alone.
    fn delete_unneeded(&self, history: &History) -> Result<()> {
        for entry in fs::read_dir(&self.0).with_context(|| format!("listing {}", self.0.display()))? {
            let path = entry?.path();
            let named = path.extension().is_some_and(|e| e == PACKAGE_EXTENSION).then(|| path.file_stem()?.to_str()).flatten();
            let Some(id) = named.and_then(|name| BuildId::parse(name).ok()) else { continue };
            if !history.needs(&id) {
                fs::remove_file(&path).with_context(|| format!("deleting {}", path.display()))?;
            }
        }
        Ok(())
    }
}

/// The parts of a keyboard an update uses.
pub trait Keyboard {
    fn has_backup(&mut self) -> Result<bool>;
    fn running(&mut self) -> Result<Reported>;
    /// Whether `package` can be uploaded, without changing anything.
    fn check_upload(&mut self, package: &Package) -> Result<()>;
    fn upload(&mut self, package: &Package, notes: Notes) -> Result<()>;
}

/// The plugged-in keyboard's stock bridge. It's opened again after an error, as the receiver leaves
/// and rejoins USB when it restarts.
#[derive(Default)]
pub struct UsbKeyboard(Option<Bridge>);

impl UsbKeyboard {
    fn with<T>(&mut self, call: impl FnOnce(&mut Bridge) -> Result<T>) -> Result<T> {
        let mut bridge = match self.0.take() {
            Some(bridge) => bridge,
            None => Bridge::open()?,
        };
        let result = call(&mut bridge);
        if result.is_ok() {
            self.0 = Some(bridge);
        }
        result
    }
}

impl Keyboard for UsbKeyboard {
    fn has_backup(&mut self) -> Result<bool> {
        self.with(bridge::has_backup)
    }

    fn running(&mut self) -> Result<Reported> {
        self.with(bridge::running)
    }

    fn check_upload(&mut self, package: &Package) -> Result<()> {
        self.with(|bridge| bridge::check_upload(bridge, package))
    }

    fn upload(&mut self, package: &Package, notes: Notes) -> Result<()> {
        self.with(|bridge| bridge::upload(bridge, package, notes))
    }
}

/// How long to wait for a build to be confirmed, how long USB can be gone before that's a problem, and
/// how often to look.
#[derive(Clone, Copy)]
pub struct Waits {
    pub confirm: Duration,
    pub usb: Duration,
    pub poll: Duration,
}

impl Default for Waits {
    /// The install, the receiver's restart and its 60 s, with time for the bridge to be slow.
    fn default() -> Self {
        Self { confirm: Duration::from_secs(6 * 60), usb: Duration::from_secs(60), poll: Duration::from_secs(3) }
    }
}

/// What to do anyway, which is otherwise refused.
#[derive(Clone, Copy, Default)]
pub struct Allow {
    /// Update a keyboard whose current build isn't saved, so there's nothing to go back to.
    pub no_rollback: bool,
    /// Install a build whose versions are different, so more than the keyboard has to change.
    pub version_changes: bool,
}

/// Installs `new` and confirms it's running.
pub fn update(keyboard: &mut impl Keyboard, store: &Store, new: &Update, allow: Allow, waits: Waits, on_event: Events) -> Result<(), Failure> {
    let mut run = Run::start(Stage::Checking, on_event);
    let result = try_update(keyboard, store, new, allow, waits, &mut run);
    run.ended(result)
}

fn try_update(keyboard: &mut impl Keyboard, store: &Store, new: &Update, allow: Allow, waits: Waits, run: &mut Run) -> Result<()> {
    ensure!(
        new.build.versions == Versions::CURRENT,
        "this program is for {:?}, but the package is for {:?}; use ones built together",
        Versions::CURRENT,
        new.build.versions
    );
    check_backup(keyboard)?;
    let running = match keyboard.running()? {
        Reported::Running(running) => Some(running),
        Reported::Nothing => {
            run.said("the keyboard doesn't say which build it's running");
            None
        }
        Reported::Unreadable(why) => {
            run.said(format!("can't read which build the keyboard is running: {why}"));
            None
        }
    };
    let saved = match &running {
        Some(running) => store.load(&running.build.id)?.is_some(),
        None => false,
    };
    if !saved && !allow.no_rollback {
        match &running {
            Some(running) => bail!("build {} on the keyboard isn't saved; save its package with `glassdeck keyboard save`, or use --no-rollback", running.build),
            None => bail!("the build on the keyboard is unknown, so `rollback` can't go back to it. Keep its package, then use --no-rollback"),
        }
    }
    match &running {
        Some(running) => check_changes(&running.build.versions, &new.build.versions, "update", allow)?,
        None => run.said("its versions are unknown too, so check whether glassdeckd, the app or the library need updating too"),
    }
    if new.build.commit.ends_with("-changed") {
        run.said(format!("{} has changes that weren't committed", new.build));
    }
    let path = store.save(new)?;
    run.said(format!("build {} is saved as {}", new.build, path.display()));
    let history = store.history()?.try_build(&new.build.id, running.as_ref());
    install(keyboard, store, new, history, waits, run)
}

/// Makes the update the user `accepted`, unless it's not what's offered any more.
pub fn update_accepted(
    keyboard: &mut impl Keyboard,
    store: &Store,
    new: &Update,
    accepted: &Change,
    glassdeckd: Option<&Versions>,
    waits: Waits,
    on_event: Events,
) -> Result<(), Failure> {
    let mut run = Run::start(Stage::Checking, on_event);
    let still_offered = keyboard.running().and_then(|reported| {
        let now = offer(store, &new.build, &reported, glassdeckd)?;
        ensure!(now == Offer::Update(accepted.clone()), "the keyboard or the update changed after you chose to update");
        Ok(())
    });
    let result = still_offered.and_then(|()| try_update(keyboard, store, new, accepted.allows(), waits, &mut run));
    run.ended(result)
}

/// Installs the last build that worked before this one, and confirms it's running.
pub fn rollback(keyboard: &mut impl Keyboard, store: &Store, allow: Allow, waits: Waits, on_event: Events) -> Result<(), Failure> {
    let mut run = Run::start(Stage::Checking, on_event);
    let result = try_rollback(keyboard, store, allow, waits, &mut run);
    run.ended(result)
}

fn try_rollback(keyboard: &mut impl Keyboard, store: &Store, allow: Allow, waits: Waits, run: &mut Run) -> Result<()> {
    check_backup(keyboard)?;
    let running = match keyboard.running()? {
        Reported::Running(running) => Some(running),
        Reported::Nothing | Reported::Unreadable(_) => None,
    };
    let (target, history) = store.history()?.go_back(running.as_ref())?;
    let earlier = store.load(&target)?.with_context(|| format!("build {target} isn't saved any more"))?;
    check_changes(&Versions::CURRENT, &earlier.build.versions, "go back", allow)?;
    run.said(format!("going back to build {}", earlier.build));
    install(keyboard, store, &earlier, history, waits, run)
}

/// Carries on confirming the build being tried, without installing it again.
pub fn check_again(keyboard: &mut impl Keyboard, store: &Store, waits: Waits, on_event: Events) -> Result<(), Failure> {
    let mut run = Run::start(Stage::Starting, on_event);
    let result = try_check_again(keyboard, store, waits, &mut run);
    run.ended(result)
}

fn try_check_again(keyboard: &mut impl Keyboard, store: &Store, waits: Waits, run: &mut Run) -> Result<()> {
    let history = store.history()?;
    let trying = history.trying.as_ref().context("no update to check")?;
    let update = store.load(&trying.build)?.with_context(|| format!("build {} isn't saved any more", trying.build))?;
    finish(keyboard, store, &update.build, history, waits, run)
}

/// Installs the build being tried again, for an upload that never got there.
pub fn send_again(keyboard: &mut impl Keyboard, store: &Store, waits: Waits, on_event: Events) -> Result<(), Failure> {
    let mut run = Run::start(Stage::Checking, on_event);
    let result = try_send_again(keyboard, store, waits, &mut run);
    run.ended(result)
}

fn try_send_again(keyboard: &mut impl Keyboard, store: &Store, waits: Waits, run: &mut Run) -> Result<()> {
    let history = store.history()?;
    let trying = history.trying.as_ref().context("no update to send again")?;
    let update = store.load(&trying.build)?.with_context(|| format!("build {} isn't saved any more", trying.build))?;
    check_backup(keyboard)?;
    install(keyboard, store, &update, history, waits, run)
}

/// Records the build being tried as working, if the keyboard says it's up.
pub fn settle(store: &Store, reported: &Reported) -> Result<()> {
    let history = store.history()?;
    match (&history.trying, reported) {
        (Some(trying), Reported::Running(running)) if trying.is_up(running) => {
            let history = history.confirm(&running.build.id);
            store.set_history(&history)?;
            store.delete_unneeded(&history)
        }
        _ => Ok(()),
    }
}

/// The package refuses to install without one too, but only says so in a log.
fn check_backup(keyboard: &mut impl Keyboard) -> Result<()> {
    ensure!(keyboard.has_backup()?, "the keyboard has no finished backup of its own, so the package wouldn't install; run `glassdeck backup create` first");
    Ok(())
}

fn check_changes(from: &Versions, to: &Versions, what: &str, allow: Allow) -> Result<()> {
    let changes = from.changes(to);
    ensure!(
        changes.is_empty() || allow.version_changes,
        "more than the keyboard has to {what}:\n  {}\nGet those ready, then use --version-changes",
        changes.join("\n  ")
    );
    Ok(())
}

/// `history` already says that `update` is being tried, and is saved first: an interrupted upload can
/// still be installed.
fn install(
    keyboard: &mut impl Keyboard,
    store: &Store,
    update: &Update,
    history: History,
    waits: Waits,
    run: &mut Run,
) -> Result<()> {
    keyboard.check_upload(&update.package)?;
    store.set_history(&history)?;
    run.enter(Stage::Uploading);
    let uploaded = keyboard.upload(&update.package, &mut |note| (run.on_event)(Event::Note(note)));
    uploaded.context("the upload didn't finish, so the build may or may not be installed")?;
    run.enter(Stage::Starting);
    finish(keyboard, store, &update.build, history, waits, run)
}

fn finish(keyboard: &mut impl Keyboard, store: &Store, build: &Build, history: History, waits: Waits, run: &mut Run) -> Result<()> {
    run.said("This usually takes about 2 minutes. Leave the keyboard plugged in, and leave this running.");
    run.said("If this stops early, the keyboard can still finish installing. `glassdeck keyboard versions` says which build it has.");
    let run_before = history.trying.as_ref().and_then(|trying| trying.run_before.as_deref());
    let running = confirm(keyboard, build, run_before, waits, run).with_context(|| {
        let back = if history.worked.is_empty() {
            "There's nothing for `rollback` to go back to. To go back, use `glassdeck keyboard install` with the package you kept"
        } else {
            "To go back, use `glassdeck keyboard rollback`"
        };
        format!("Couldn't confirm build {}. Check the screen and `glassdeck keyboard logs` first. {back}", build)
    })?;
    let history = history.confirm(&build.id);
    store.set_history(&history)?;
    if let Err(e) = store.delete_unneeded(&history) {
        run.said(format!("Couldn't delete the builds that aren't needed any more: {e:#}"));
    }
    run.said(format!("Done: build {build} is running, and has been up for a minute."));
    if running.started_with != build.startup {
        run.said("One more step: its startup scripts are new, so unplug the keyboard and plug it back in to use them.");
    }
    Ok(())
}

#[derive(Debug, PartialEq, Eq)]
enum Progress {
    Waiting(Stage, String),
    Up,
}

/// How far `wanted` has got. A report from before the install doesn't count, even for the same build.
fn progress(wanted: &Build, run_before: Option<&str>, now: &Reported) -> Progress {
    let waiting = |text: String| Progress::Waiting(Stage::Starting, text);
    match now {
        Reported::Nothing => waiting("Waiting for the new build to start...".into()),
        Reported::Unreadable(why) => waiting(format!("Can't read which build the keyboard is running: {why}")),
        Reported::Running(now) if run_before == Some(&now.run) => waiting("Waiting for the new build to start...".into()),
        Reported::Running(now) if now.build != *wanted => waiting(format!("Build {} started instead of the new one. Still waiting...", now.build)),
        Reported::Running(Running { state: RunState::Starting, .. }) => {
            Progress::Waiting(Stage::StayingUp, "The new build has started. Checking that it stays up for a minute...".into())
        },
        Reported::Running(Running { state: RunState::Up, .. }) => Progress::Up,
    }
}

fn confirm(keyboard: &mut impl Keyboard, wanted: &Build, run_before: Option<&str>, waits: Waits, run: &mut Run) -> Result<Running> {
    let start = Instant::now();
    let mut last = String::new();
    let mut usb_gone = None;
    loop {
        // What to say, and why it isn't confirmed if this is the last look
        let (now, why) = match keyboard.running() {
            Ok(now) => {
                usb_gone = None;
                match (progress(wanted, run_before, &now), now) {
                    (Progress::Up, Reported::Running(running)) => {
                        run.enter(Stage::StayingUp);
                        return Ok(running);
                    }
                    (Progress::Up, _) => unreachable!("only a running build is up"),
                    (Progress::Waiting(stage, text), _) => {
                        run.enter(stage);
                        (text.clone(), text)
                    }
                }
            }
            Err(e) => {
                let why = format!("Can't reach the keyboard: {e:#}");
                let gone_for = usb_gone.get_or_insert_with(Instant::now).elapsed();
                let now = if gone_for < waits.usb {
                    "USB has disconnected, which is normal while Glassdeck restarts on the keyboard. Still waiting...".into()
                } else {
                    format!("USB still isn't back. {why}. Still trying...")
                };
                (now, why)
            }
        };
        if now != last {
            run.said(now.clone());
            last = now;
        }
        if start.elapsed() >= waits.confirm {
            bail!("couldn't confirm that build {wanted} is running within {} minutes. Result of the last check: {why}", waits.confirm.as_secs() / 60);
        }
        sleep(waits.poll);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::VecDeque;
    use std::io::Write;

    use flate2::Compression;
    use flate2::write::GzEncoder;

    const NOW: Waits = Waits { confirm: Duration::from_millis(50), usb: Duration::from_secs(60), poll: Duration::from_millis(1) };

    fn tar(files: &[(&str, &[u8])]) -> Vec<u8> {
        let mut tar = Vec::new();
        for (name, data) in files {
            let mut header = [0u8; TAR_BLOCK];
            header[..name.len()].copy_from_slice(name.as_bytes());
            header[124..135].copy_from_slice(format!("{:011o}", data.len()).as_bytes());
            header[156] = b'0';
            tar.extend(header);
            tar.extend(*data);
            tar.resize(tar.len().next_multiple_of(TAR_BLOCK), 0);
        }
        tar.resize(tar.len() + 2 * TAR_BLOCK, 0);
        tar
    }

    fn ipk(control: &[(&str, &[u8])], data: &[(&str, &[u8])]) -> Vec<u8> {
        let gz = |files| {
            let mut gz = GzEncoder::new(Vec::new(), Compression::default());
            gz.write_all(&tar(files)).unwrap();
            gz.finish().unwrap()
        };
        let mut ipk = AR_START.to_vec();
        for (name, member) in [("debian-binary", b"2.0\n".to_vec()), ("control.tar.gz", gz(control)), ("data.tar.gz", gz(data))] {
            ipk.extend(format!("{name:<16}{:<12}{:<6}{:<6}{:<8}{:<10}`\n", 0, 0, 0, 100644, member.len()).as_bytes());
            ipk.extend(&member);
            ipk.resize(ipk.len().next_multiple_of(2), 0);
        }
        ipk
    }

    fn id(text: &str) -> BuildId {
        BuildId::parse(&format!("{text:0>16}")).unwrap()
    }

    /// A package with `receiver` as its receiver.
    fn package(receiver: &str, versions: Versions) -> Update {
        let files = BTreeMap::from([
            ("control/control".to_owned(), b"Package: glassdeck-bootstrap\n".to_vec()),
            ("data/usr/lib/glassdeck/glassdeck-receiver".to_owned(), receiver.as_bytes().to_vec()),
        ]);
        let build = Build { id: digest(&files).unwrap(), commit: receiver.into(), startup: id("5"), versions };
        let build = serde_json::to_vec(&build).unwrap();
        let data: [(&str, &[u8]); 2] = [("./usr/lib/glassdeck/build.json", &build), ("./usr/lib/glassdeck/glassdeck-receiver", receiver.as_bytes())];
        Update::new(ipk(&[("./control", b"Package: glassdeck-bootstrap\n")], &data)).unwrap()
    }

    fn built(receiver: &str) -> Update {
        package(receiver, Versions::CURRENT)
    }

    fn report(update: &Update, run: &str, state: RunState) -> Running {
        Running { build: update.build.clone(), run: run.into(), state, started_with: update.build.startup.clone() }
    }

    /// A keyboard that says each of `says` in turn, then repeats the last. `None` is a USB error.
    struct Fake {
        backup: bool,
        says: VecDeque<Option<Reported>>,
        uploads: Vec<usize>,
        upload_fails: bool,
        full: bool,
    }

    impl Fake {
        fn saying(says: impl IntoIterator<Item = Option<Reported>>) -> Self {
            Self { backup: true, says: says.into_iter().collect(), uploads: Vec::new(), upload_fails: false, full: false }
        }
    }

    impl Keyboard for Fake {
        fn has_backup(&mut self) -> Result<bool> {
            Ok(self.backup)
        }

        fn running(&mut self) -> Result<Reported> {
            let said = if self.says.len() > 1 { self.says.pop_front() } else { self.says.front().cloned() };
            said.flatten().context("USB has gone")
        }

        fn check_upload(&mut self, _: &Package) -> Result<()> {
            ensure!(!self.full, "no room");
            Ok(())
        }

        fn upload(&mut self, package: &Package, _: Notes) -> Result<()> {
            self.uploads.push(package.len());
            ensure!(!self.upload_fails, "cut off");
            Ok(())
        }
    }

    struct Scratch(PathBuf);

    impl Scratch {
        fn new(name: &str) -> Self {
            let folder = std::env::temp_dir().join(format!("glassdeck-update-{name}-{}", std::process::id()));
            let _ = fs::remove_dir_all(&folder);
            Self(folder)
        }

        fn store(&self) -> Store {
            Store::new(self.0.clone())
        }
    }

    impl Drop for Scratch {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn text(why: &Failure) -> String {
        format!("{:#}", why.why)
    }

    fn trying(id: &BuildId, run_before: Option<&str>) -> Option<Trying> {
        Some(Trying { build: id.clone(), run_before: run_before.map(str::to_owned) })
    }

    fn says(running: &Running) -> Option<Reported> {
        Some(Reported::Running(running.clone()))
    }

    #[test]
    fn a_packages_files_have_to_match_its_id() {
        let good = built("one");
        assert_eq!(good.build.commit, "one");
        let build = serde_json::to_vec(&good.build).unwrap();
        let control: [(&str, &[u8]); 1] = [("./control", b"Package: glassdeck-bootstrap\n")];
        let other = ipk(&control, &[("./usr/lib/glassdeck/build.json", &build), ("./usr/lib/glassdeck/glassdeck-receiver", b"two")]);
        assert!(format!("{:#}", Update::new(other).err().unwrap()).contains("but its files are"));
        assert!(format!("{:#}", Update::new(ipk(&control, &[])).err().unwrap()).contains("no build.json"));
        let cut = &good.bytes[..good.bytes.len() - 40];
        assert!(Update::new(cut.to_vec()).is_err());
    }

    #[test]
    fn history_remembers_what_to_go_back_to() {
        let [a, b, c] = ["a", "b", "c"].map(id);
        let worked = |ids: &[&BuildId]| ids.iter().map(|id| (*id).clone()).collect::<Vec<_>>();
        let history = |ids: &[&BuildId], build: Option<&BuildId>| History { worked: worked(ids), trying: build.and_then(|id| trying(id, None)) };
        let after_run = |ids: &[&BuildId], build: &BuildId| History { worked: worked(ids), trying: trying(build, Some("1")) };
        let up = |id: &BuildId| Running { build: Build { id: id.clone(), ..built("x").build }, ..report(&built("x"), "1", RunState::Up) };

        assert_eq!(History::default().try_build(&b, Some(&up(&a))), after_run(&[&a], &b));
        assert_eq!(History::default().try_build(&b, None), history(&[], Some(&b)));
        let starting = Running { state: RunState::Starting, ..up(&a) };
        assert_eq!(History::default().try_build(&b, Some(&starting)), after_run(&[], &b));
        assert_eq!(history(&[&a], Some(&b)).confirm(&b), history(&[&a, &b], None));
        assert_eq!(history(&[&a, &b], Some(&a)).confirm(&a), history(&[&b, &a], None));
        assert_eq!(history(&[&a], Some(&b)).try_build(&c, Some(&up(&b))), after_run(&[&a, &b], &c), "it was up after all");
        assert_eq!(after_run(&[&a], &b).try_build(&c, Some(&up(&b))), after_run(&[&a], &c), "that run was before b was tried");
        assert_eq!(history(&[&a, &b], Some(&c)).confirm(&c), history(&[&b, &c], None), "only what going back needs");
        assert_eq!(history(&[&a], Some(&a)).try_build(&c, Some(&up(&b))), after_run(&[&a], &c), "b was being left");

        let back = |from: History, running: Option<&BuildId>| from.go_back(running.map(up).as_ref()).unwrap();
        let tried = (a.clone(), after_run(&[&a], &a));
        assert_eq!(back(history(&[&a], Some(&b)), Some(&a)), tried, "b crashed before it could say so");
        assert_eq!(back(history(&[&a], Some(&b)), Some(&b)), tried, "b never stayed up");
        assert_eq!(back(history(&[&a, &b], None), Some(&b)), tried, "b worked, but has a bug");
        assert_eq!(back(history(&[&a, &b], None), None), (a.clone(), history(&[&a], Some(&a))));
        assert_eq!(back(history(&[&a], Some(&a)), Some(&b)), tried, "going back was interrupted");
        assert_eq!(back(history(&[&a], None), Some(&c)), tried, "c was installed some other way");
        assert!(history(&[&a], None).go_back(Some(&up(&a))).is_err());
        assert!(History::default().go_back(None).is_err());
    }

    #[test]
    fn only_a_new_run_of_the_right_build_thats_up_counts() {
        let (old, new) = (built("old"), built("new"));
        let before = report(&new, "1", RunState::Up);
        let now = |running: Running| progress(&new.build, Some(&before.run), &Reported::Running(running));
        assert!(matches!(now(before.clone()), Progress::Waiting(Stage::Starting, _)), "the same build, from before");
        assert!(matches!(now(report(&old, "2", RunState::Up)), Progress::Waiting(Stage::Starting, text) if text.contains("started instead")));
        assert!(matches!(now(report(&new, "2", RunState::Starting)), Progress::Waiting(Stage::StayingUp, _)));
        assert_eq!(now(report(&new, "2", RunState::Up)), Progress::Up);
        for nothing in [Reported::Nothing, Reported::Unreadable("cut off".into())] {
            assert!(matches!(progress(&new.build, None, &nothing), Progress::Waiting(Stage::Starting, _)));
        }
    }

    #[test]
    fn an_update_is_confirmed_through_a_usb_restart_and_can_be_rolled_back() {
        let scratch = Scratch::new("whole");
        let store = scratch.store();
        let (old, new) = (built("old"), built("new"));
        store.save(&old).unwrap();
        let before = report(&old, "1", RunState::Up);
        let mut keyboard = Fake::saying([
            says(&before),
            says(&before),
            None,
            Some(Reported::Nothing),
            says(&report(&new, "2", RunState::Starting)),
            says(&report(&new, "3", RunState::Starting)),
            says(&report(&new, "3", RunState::Up)),
        ]);
        let mut events = Vec::new();
        update(&mut keyboard, &store, &new, Allow::default(), Waits { confirm: Duration::from_secs(5), ..NOW }, &mut |event| events.push(event)).unwrap();
        let stages: Vec<Stage> = events.iter().filter_map(|event| if let Event::Stage(stage) = event { Some(*stage) } else { None }).collect();
        assert_eq!(stages, [Stage::Checking, Stage::Uploading, Stage::Starting, Stage::StayingUp]);
        let lines: Vec<String> = events.iter().map(|event| format!("{event:?}")).collect();
        assert!(lines.iter().any(|l| l.contains("which is normal")) && lines.last().unwrap().contains("Done: build"), "{lines:?}");
        assert!(!lines.iter().any(|l| l.contains("Can't reach") || l.contains("USB has gone")), "a short restart isn't a problem: {lines:?}");
        assert_eq!(store.history().unwrap(), History { worked: vec![old.build.id.clone(), new.build.id.clone()], trying: None });

        let mut lines = Vec::new();
        let other_scripts = Running { started_with: id("7"), ..report(&old, "4", RunState::Up) };
        let mut keyboard = Fake::saying([says(&report(&new, "3", RunState::Up)), says(&other_scripts)]);
        rollback(&mut keyboard, &store, Allow::default(), NOW, &mut |event| lines.push(format!("{event:?}"))).unwrap();
        assert!(lines.last().unwrap().contains("plug it back in"), "{lines:?}");
        assert_eq!(keyboard.uploads, [old.bytes.len()]);
        assert_eq!(store.history().unwrap(), History { worked: vec![old.build.id.clone()], trying: None });
        assert!(store.load(&new.build.id).unwrap().is_none(), "the one it left isn't needed");
    }

    #[test]
    fn an_update_only_makes_the_moves_in_the_table() {
        use Stage::{Checking, StayingUp, Starting, Uploading};
        let stages = [Checking, Uploading, Starting, StayingUp];
        let allowed = [(Checking, Uploading), (Uploading, Starting), (Starting, StayingUp), (StayingUp, Starting)];
        for from in stages {
            for to in stages {
                assert_eq!(from.can_become(to), allowed.contains(&(from, to)), "{from:?} to {to:?}");
            }
            assert_eq!(Failure { at: from, why: anyhow::anyhow!("") }.nothing_changed(), from == Checking);
        }
    }

    #[test]
    fn only_the_builds_going_back_needs_are_kept_once_an_update_works() {
        let scratch = Scratch::new("kept");
        let store = scratch.store();
        let [one, two, three] = ["one", "two", "three"].map(built);
        for update in [&one, &two] {
            store.save(update).unwrap();
        }
        fs::write(scratch.0.join("notes.ipk"), "not a build").unwrap();
        fs::write(scratch.0.join(format!("{}.txt", one.build.id)), "not a package").unwrap();
        store.set_history(&History { worked: vec![one.build.id.clone(), two.build.id.clone()], trying: None }).unwrap();

        let before = report(&two, "2", RunState::Up);
        update(&mut Fake::saying([says(&before)]), &store, &three, Allow::default(), NOW, &mut |_| {}).unwrap_err();
        assert!([&one, &two, &three].iter().all(|u| store.load(&u.build.id).unwrap().is_some()), "nothing's deleted until it's confirmed");

        check_again(&mut Fake::saying([says(&report(&three, "3", RunState::Up))]), &store, NOW, &mut |_| {}).unwrap();
        let kept = [&one, &two, &three].map(|u| store.load(&u.build.id).unwrap().is_some());
        assert_eq!(kept, [false, true, true]);
        assert_eq!(store.history().unwrap().worked, [two.build.id.clone(), three.build.id.clone()]);
        assert!(scratch.0.join("notes.ipk").exists() && scratch.0.join(format!("{}.txt", one.build.id)).exists());
    }

    #[test]
    fn checking_again_doesnt_install_it_again_or_count_an_old_run() {
        let scratch = Scratch::new("again");
        let store = scratch.store();
        let (old, new) = (built("old"), built("new"));
        assert!(text(&check_again(&mut Fake::saying([None]), &store, NOW, &mut |_| {}).unwrap_err()).contains("no update"));
        store.save(&old).unwrap();
        store.save(&new).unwrap();
        let stale = report(&old, "1", RunState::Up);
        let going_back = History { worked: vec![old.build.id.clone()], trying: trying(&old.build.id, Some("1")) };
        store.set_history(&going_back).unwrap();

        let mut keyboard = Fake::saying([says(&stale)]);
        let failure = check_again(&mut keyboard, &store, NOW, &mut |_| {}).unwrap_err();
        assert!(failure.at == Stage::Starting && !failure.nothing_changed());
        for says_nothing_new in [Reported::Nothing, Reported::Running(stale), Reported::Running(report(&new, "2", RunState::Up)), Reported::Running(report(&old, "2", RunState::Starting))] {
            settle(&store, &says_nothing_new).unwrap();
            assert_eq!(store.history().unwrap(), going_back);
        }
        assert!(store.load(&new.build.id).unwrap().is_some() && keyboard.uploads.is_empty());

        settle(&store, &Reported::Running(report(&old, "2", RunState::Up))).unwrap();
        assert_eq!(store.history().unwrap(), History { worked: vec![old.build.id.clone()], trying: None });
        assert!(store.load(&new.build.id).unwrap().is_none());
    }

    #[test]
    fn an_accepted_update_only_starts_if_its_still_whats_offered() {
        let scratch = Scratch::new("accepted");
        let store = scratch.store();
        let (old, other, new) = (built("old"), built("other"), built("new"));
        store.save(&old).unwrap();
        let before = report(&old, "1", RunState::Up);
        let Offer::Update(accepted) = offer(&store, &new.build, &Reported::Running(before.clone()), None).unwrap() else { panic!("no update") };

        let mut changed = Fake::saying([says(&report(&other, "2", RunState::Up))]);
        let failure = update_accepted(&mut changed, &store, &new, &accepted, None, NOW, &mut |_| {}).unwrap_err();
        assert!(failure.nothing_changed() && text(&failure).contains("changed after you chose"), "{failure:?}");
        let mut full = Fake { full: true, ..Fake::saying([says(&before)]) };
        assert!(update_accepted(&mut full, &store, &new, &accepted, None, NOW, &mut |_| {}).unwrap_err().nothing_changed());
        assert!(changed.uploads.is_empty() && full.uploads.is_empty() && store.history().unwrap() == History::default());

        let mut cut_off = Fake { upload_fails: true, ..Fake::saying([says(&before)]) };
        let failure = update_accepted(&mut cut_off, &store, &new, &accepted, None, NOW, &mut |_| {}).unwrap_err();
        assert!(failure.at == Stage::Uploading && !failure.nothing_changed(), "it may still install");
        assert_eq!(offer(&store, &new.build, &Reported::Running(before.clone()), None).unwrap(), Offer::Unfinished { on_another_build: true });
        let tried = store.history().unwrap();

        let mut full = Fake { full: true, ..Fake::saying([says(&before)]) };
        assert!(send_again(&mut full, &store, NOW, &mut |_| {}).unwrap_err().nothing_changed());
        let mut arrives = Fake::saying([says(&before), says(&report(&new, "2", RunState::Up))]);
        send_again(&mut arrives, &store, NOW, &mut |_| {}).unwrap();
        assert_eq!(arrives.uploads.len(), 1);
        assert_eq!(store.history().unwrap(), tried.confirm(&new.build.id), "what worked before the first try is still what to go back to");
        assert!(text(&send_again(&mut arrives, &store, NOW, &mut |_| {}).unwrap_err()).contains("no update to send again"));
    }

    #[test]
    fn an_update_that_isnt_confirmed_can_be_rolled_back() {
        let scratch = Scratch::new("unconfirmed");
        let store = scratch.store();
        let (old, new) = (built("old"), built("new"));
        store.save(&old).unwrap();
        let before = report(&old, "1", RunState::Up);
        let mut crashes = Fake::saying([says(&before)]);
        let error = text(&update(&mut crashes, &store, &new, Allow::default(), NOW, &mut |_| {}).unwrap_err());
        assert!(error.contains("Couldn't confirm") && error.contains("use `glassdeck keyboard rollback`"), "{error}");

        let mut cut_off = Fake { upload_fails: true, ..Fake::saying([says(&before)]) };
        assert!(rollback(&mut cut_off, &store, Allow::default(), NOW, &mut |_| {}).is_err());
        let mut stays_down = Fake::saying([says(&before)]);
        let error = text(&rollback(&mut stays_down, &store, Allow::default(), NOW, &mut |_| {}).unwrap_err());
        assert!(error.contains(&format!("couldn't confirm that build {} is running", old.build)), "{error}");
        let mut works = Fake::saying([says(&before), says(&report(&old, "2", RunState::Up))]);
        rollback(&mut works, &store, Allow::default(), NOW, &mut |_| {}).unwrap();
        assert_eq!((works.uploads.len(), store.history().unwrap().worked), (1, vec![old.build.id.clone()]));
    }

    #[test]
    fn usb_staying_away_is_a_problem_and_the_first_update_doesnt_suggest_a_rollback() {
        let scratch = Scratch::new("usb");
        let mut keyboard = Fake::saying([Some(Reported::Nothing), None]);
        let mut lines = Vec::new();
        let waits = Waits { usb: Duration::from_millis(10), ..NOW };
        let allow = Allow { no_rollback: true, ..Allow::default() };
        let error = text(&update(&mut keyboard, &scratch.store(), &built("new"), allow, waits, &mut |event| lines.push(format!("{event:?}"))).unwrap_err());
        let said = |text: &str| lines.iter().position(|l| l.contains(text)).unwrap_or_else(|| panic!("{text}: {lines:?}"));
        assert!(said("which is normal") < said("USB still isn't back. Can't reach the keyboard: USB has gone"));
        assert!(error.contains("nothing for `rollback`") && error.contains("keyboard install") && error.contains("USB has gone"), "{error}");
    }

    #[test]
    fn nothing_is_uploaded_if_a_check_fails() {
        let scratch = Scratch::new("refused");
        let store = scratch.store();
        let (old, new) = (built("old"), built("new"));
        let mut other = Versions::CURRENT;
        other.link = glassdeck_package::keyboard_build::BuildLink::Older { major: 17, minor: 0 };
        let before = says(&report(&old, "1", RunState::Up));
        let refused = |store: &Store, says: Option<Reported>, new: &Update, backup: bool| {
            let mut keyboard = Fake { backup, ..Fake::saying([says]) };
            let error = text(&update(&mut keyboard, store, new, Allow::default(), NOW, &mut |_| {}).unwrap_err());
            assert!(keyboard.uploads.is_empty() && store.history().unwrap() == History::default(), "{error}");
            error
        };
        assert!(refused(&store, before.clone(), &new, false).contains("no finished backup"));
        assert!(refused(&store, before.clone(), &new, true).contains("isn't saved"));
        assert!(refused(&store, Some(Reported::Nothing), &new, true).contains("is unknown"));
        assert!(refused(&store, before, &package("new", other), true).contains("built together"));
        let older = package("older", other);
        store.save(&older).unwrap();
        assert!(refused(&store, says(&report(&older, "1", RunState::Up)), &new, true).contains("glassdeckd and the app"));

        let mut empty = Fake::saying([Some(Reported::Nothing)]);
        assert!(rollback(&mut empty, &store, Allow::default(), NOW, &mut |_| {}).is_err());
        store.set_history(&History { worked: vec![older.build.id.clone()], trying: trying(&new.build.id, None) }).unwrap();
        let error = text(&rollback(&mut empty, &store, Allow::default(), NOW, &mut |_| {}).unwrap_err());
        assert!(error.contains("has to go back") && empty.uploads.is_empty(), "{error}");
    }

    #[test]
    fn a_saved_package_is_checked_before_its_used() {
        let scratch = Scratch::new("saved");
        let store = scratch.store();
        let (one, two) = (built("one"), built("two"));
        let path = store.save(&one).unwrap();
        assert_eq!(store.save(&one).unwrap(), path);
        assert!(store.load(&two.build.id).unwrap().is_none());
        fs::write(&path, &two.bytes).unwrap();
        assert!(store.load(&one.build.id).is_err());
        assert!(store.save(&one).is_err(), "it doesn't replace one that's wrong");
    }
}
