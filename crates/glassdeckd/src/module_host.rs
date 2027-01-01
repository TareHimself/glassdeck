//! The module host: runs the host side of the active theme's background, of each of its widgets and of the
//! layers the keyboard says are on,
//! and hands what each sends to the Link. A host side is a package's options (from `config.luau`)
//! and its `host.luau`; the keyboard half gets the options too, without the secrets. Picks up new
//! themes and package installs while running, and restarts only what changed, and what failed.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender};
use std::thread;
use std::time::{Instant, SystemTime};

use anyhow::{Context, Result};
use glassdeck_luau::messages::Sent;
use glassdeck_luau::options::{Secrets, changed_secrets, read_secrets};
use glassdeck_luau::PackageResources;
use glassdeck_luau::is_crash;
use glassdeck_package::{is_blank_script, API, Blocked, Deck, QualifiedId, Unpromised};
use glassdeck_platform::secrets::{self, SecretStore};
use glassdeck_api::{KeyboardLink, ScriptOutput};
use glassdeck_proto::{BlockedPackage, LineText, RunningLayer, ScriptTarget};
use glassdeck_proto::compositor::MAX_SCRIPT_PAYLOAD_LEN;

use glassdeck_host::{HostSide, Media, Services, Sources, Stores, Wake};
use crate::blocked::BlockedPackages;
use crate::known_secrets::KnownSecrets;
use crate::layer_hosts::{Followed, LayerHosts, LayerSide};
use crate::link::{Selected, Uplink};
use crate::restarts::Restarts;
use crate::script_log::ScriptLog;
use crate::theme::{self, ActiveTheme, Chosen};

const NOT_KEPT: &str = "(not shown, as this package's secrets can't be read to hide them)";

/// What the API tells the module host.
#[expect(clippy::large_enum_variant, reason = "only a few are ever waiting")]
pub enum HostCommand {
    /// A new active theme
    Theme(ActiveTheme),
    /// The active theme's background was selected on the keyboard again
    BackgroundSelected,
    /// What a keyboard script sent its host half
    Message(ScriptTarget, Sent),
    /// What the keyboard has blocked
    Blocked(Vec<BlockedPackage>),
    /// The layers whose scripts the keyboard runs
    Layers(Vec<RunningLayer>),
    /// What a keyboard script printed, or why it stopped
    ScriptLog(glassdeck_proto::ScriptLog),
    /// A `net` answer arrived for some host side
    Answered,
    /// The keyboard came or went, for every host side's `script.on_keyboard`
    Keyboard(bool),
    /// A different app came to the front of the PC, for every host side's `script.on_focused_app`
    FocusedApp(Option<String>),
}

/// Whether host scripts can reach the keyboard: only over a Link that's up and speaks our version.
pub fn keyboard_is_there(link: &KeyboardLink) -> bool {
    matches!(link, KeyboardLink::Connected)
}

/// The parts of glassdeckd the module host works with.
pub struct Parts {
    pub packages: PathBuf,
    /// Where each package's `store` is kept
    pub stores: PathBuf,
    pub theme: ActiveTheme,
    pub uplink: Arc<Uplink>,
    pub blocked: Arc<BlockedPackages>,
    pub script_log: Arc<ScriptLog>,
    pub media: Media,
}

/// `commands` is the sender of `inbox`, for `net` answers to wake the loop.
pub fn start(parts: Parts, commands: Sender<HostCommand>, inbox: Receiver<HostCommand>) -> Result<()> {
    let Parts { packages, stores, theme, uplink, blocked, script_log, media } = parts;
    let wake: Wake = Arc::new(move || drop(commands.send(HostCommand::Answered)));
    thread::Builder::new()
        .name("module host".into())
        .spawn(move || {
            let services = Services::new(media, Stores::kept_in(stores));
            let mut host = Host::new(packages, theme, uplink, blocked, services, Arc::from(secrets::system()), wake);
            host.script_log = script_log;
            host.run(&inbox);
        })?;
    Ok(())
}

struct Host {
    packages: PathBuf,
    theme: ActiveTheme,
    uplink: Arc<Uplink>,
    blocked: Arc<BlockedPackages>,
    /// Something was blocked since the last sync, so every copy of it has to stop.
    newly_blocked: bool,
    script_log: Arc<ScriptLog>,
    /// What was applied at the last sync, once there was one
    synced: Option<Synced>,
    known_secrets: KnownSecrets,
    services: Services,
    secrets: Arc<dyn SecretStore>,
    wake: Wake,
    selected: BTreeMap<Selected, Running>,
    widgets: BTreeMap<u16, Running>,
    layers: LayerHosts,
    /// Whether the keyboard is there, for host sides started later; it isn't until the Link says so.
    keyboard: bool,
    restarts: Restarts,
}

struct Synced {
    /// Before it looked at the packages, so what came later than this may not be in `versions`
    at: Instant,
    versions: Versions,
}

/// What's applied, each with when its copy here was made
type Versions = BTreeMap<QualifiedId, Option<SystemTime>>;

/// The layer's package, unless its `host.luau` is missing or empty.
fn with_a_host(installed: theme::Installed) -> Result<Option<(Rc<Deck>, Option<Unpromised>)>> {
    let package = installed.package;
    if package.host_script()?.is_none_or(|script| is_blank_script(&script)) {
        return Ok(None);
    }
    let unpromised = package.unpromised()?;
    Ok(Some((Rc::new(package), unpromised)))
}

/// What was applied, taken off, or given another version between `before` and `now`.
fn changed_versions(before: &Versions, now: &Versions) -> BTreeSet<QualifiedId> {
    before.keys().chain(now.keys()).filter(|id| before.get(*id) != now.get(*id)).cloned().collect()
}

/// A running host side, and what it was started from.
struct Running {
    entry: SideEntry,
    side: HostSide,
    /// Set if a crash blocks its package
    unpromised: Option<Unpromised>,
    /// What `host.luau` was last handed
    secrets: Secrets,
}

/// What's wanted in one place in the theme.
struct Wanted {
    entry: SideEntry,
    package: Rc<Deck>,
    unpromised: Option<Unpromised>,
}

/// What a host side runs from: its package as installed, and the user's chosen options.
#[derive(Clone, Debug, PartialEq)]
struct SideEntry {
    package: QualifiedId,
    modified: SystemTime,
    options: Chosen,
}

impl AsRef<SideEntry> for Running {
    fn as_ref(&self) -> &SideEntry {
        &self.entry
    }
}

impl AsRef<SideEntry> for Wanted {
    fn as_ref(&self) -> &SideEntry {
        &self.entry
    }
}

/// How one host side changes between what runs (`R`) and what's wanted (`W`).
#[derive(Debug, PartialEq)]
enum Change<R, W> {
    Start(W),
    /// Its package changed, so how the old one did says nothing about the new one
    Replace(R, W),
    /// Only chosen options changed: tell the running host side which
    Reapply(R, W, BTreeSet<String>),
    Stop(R),
    Keep(R),
}

impl<R, W> Change<R, W> {
    /// Whether the place starts again, so what an earlier host side sent there mustn't be sent again.
    fn starts_afresh(&self) -> bool {
        matches!(self, Self::Start(_) | Self::Replace(..) | Self::Stop(_))
    }
}

/// Compares a running host side with the one wanted; `None` when there's neither.
fn side_change<R: AsRef<SideEntry>, W: AsRef<SideEntry>>(running: Option<R>, wanted: Option<W>) -> Option<Change<R, W>> {
    Some(match (running, wanted) {
        (None, None) => return None,
        (Some(running), None) => Change::Stop(running),
        (None, Some(wanted)) => Change::Start(wanted),
        (Some(running), Some(wanted)) => {
            let (now, entry) = (running.as_ref(), wanted.as_ref());
            let replaced = (&now.package, now.modified) != (&entry.package, entry.modified);
            let changed = changed_options(&now.options, &entry.options);
            match (replaced, changed.is_empty()) {
                (true, _) => Change::Replace(running, wanted),
                (false, true) => Change::Keep(running),
                (false, false) => Change::Reapply(running, wanted, changed),
            }
        }
    })
}

fn changed_options(now: &Chosen, wanted: &Chosen) -> BTreeSet<String> {
    now.keys().chain(wanted.keys()).filter(|path| now.get(*path) != wanted.get(*path)).cloned().collect()
}

/// Each widget's change, by its place in the theme.
fn widget_changes<R: AsRef<SideEntry>, W: AsRef<SideEntry>>(mut running: BTreeMap<u16, R>, mut wanted: BTreeMap<u16, W>) -> Vec<(u16, Change<R, W>)> {
    let numbers: BTreeSet<u16> = running.keys().chain(wanted.keys()).copied().collect();
    numbers.into_iter().filter_map(|n| side_change(running.remove(&n), wanted.remove(&n)).map(|change| (n, change))).collect()
}


/// What a host side is called in glassdeckd's own output.
fn label(target: ScriptTarget, package: &QualifiedId) -> String {
    match target {
        ScriptTarget::Background => format!("background ({package})"),
        ScriptTarget::Widget(number) => format!("widget {number} ({package})"),
        ScriptTarget::Effect => format!("key effect ({package})"),
        ScriptTarget::Controller => format!("controller ({package})"),
        ScriptTarget::Layer(_) => package.to_string(),
    }
}

impl Host {
    fn new(packages: PathBuf, theme: ActiveTheme, uplink: Arc<Uplink>, blocked: Arc<BlockedPackages>, services: Services, secrets: Arc<dyn SecretStore>, wake: Wake) -> Self {
        Self {
            packages,
            theme,
            uplink,
            blocked,
            newly_blocked: false,
            script_log: Arc::default(),
            synced: None,
            known_secrets: KnownSecrets::default(),
            services,
            secrets,
            wake,
            selected: BTreeMap::new(),
            widgets: BTreeMap::new(),
            layers: LayerHosts::default(),
            keyboard: false,
            restarts: Restarts::default(),
        }
    }

    /// Packages only arrive with a new theme, so between commands only timers need it awake.
    fn run(mut self, commands: &Receiver<HostCommand>) {
        self.sync(Instant::now());
        loop {
            let now = Instant::now();
            self.start_failed_again(now);
            self.run_each(now, |side| side.run_timers(now));
            if std::mem::take(&mut self.newly_blocked) {
                self.sync(now);
            }
            self.flush();
            if let Err(e) = self.services.stores.write_settled(now) {
                eprintln!("error: saving a store: {e:#}");
            }
            let sides = self.widgets.values().chain(self.selected.values()).map(|r| &r.side);
            let wake = sides
                .filter_map(HostSide::next_timer)
                .chain(self.layers.next_timer())
                .chain(self.restarts.next_due())
                .chain(self.services.stores.next_write())
                .chain(self.newly_blocked.then_some(now))
                .min();
            let command = match wake {
                Some(at) => commands.recv_timeout(at.saturating_duration_since(Instant::now())),
                None => commands.recv().map_err(|_| RecvTimeoutError::Disconnected),
            };
            match command {
                Ok(command) => self.handle(command),
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => return,
            }
        }
    }

    fn handle(&mut self, command: HostCommand) {
        match command {
            HostCommand::Theme(theme) => {
                self.theme = theme;
                self.background_selected(Instant::now());
                self.follow_layers();
            }
            HostCommand::Layers(running) => self.layers_reported(running),
            HostCommand::BackgroundSelected => self.background_selected(Instant::now()),
            HostCommand::Message(from, sent) => self.deliver(from, &sent),
            HostCommand::Blocked(packages) => self.blocked_on_keyboard(&packages),
            HostCommand::ScriptLog(log) => self.keyboard_logged(log),
            HostCommand::Keyboard(connected) => {
                self.keyboard = connected;
                if !connected {
                    self.layers_reported(Vec::new());
                }
                self.run_each(Instant::now(), |side| side.set_keyboard(connected));
            }
            HostCommand::FocusedApp(app) => self.run_each(Instant::now(), |side| side.set_focused_app(app.as_deref())),
            HostCommand::Answered => self.run_each(Instant::now(), HostSide::run_answers),
        }
    }

    /// The log is about the versions that are applied, so the lines of the ones before go. What the keyboard
    /// said goes as it gets the new version, which is before the whole setup is applied. It doesn't while it's away.
    fn forget_old_lines(&mut self, now: Synced) {
        if let Some(before) = &self.synced {
            for package in changed_versions(&before.versions, &now.versions) {
                self.script_log.host_starts_over(package.as_str());
                let taken_off = !now.versions.contains_key(&package);
                let missed = !self.keyboard && before.versions.contains_key(&package) && !self.script_log.keyboard_started_over_after(package.as_str(), before.at);
                if taken_off || missed {
                    self.script_log.keyboard_starts_over(package.as_str(), Instant::now());
                }
            }
        }
        self.synced = Some(now);
    }

    fn layers_reported(&mut self, running: Vec<RunningLayer>) {
        self.layers.report(running);
        self.follow_layers();
    }

    /// Brings the running layers' host sides in line with the keyboard and the theme.
    fn follow_layers(&mut self) {
        let Followed { ended, to_start } = self.layers.follow(&self.theme.key_layers);
        for run in ended {
            self.uplink.forget_layer(run);
        }
        for RunningLayer { layer, run } in to_start {
            let side = self.start_layer(&layer, run);
            self.layers.started(run, side);
        }
    }

    /// None if it has no `host.luau` to run, or if that failed.
    fn start_layer(&mut self, layer: &str, run: u32) -> Option<LayerSide> {
        let installed = self.installed_layer(layer).inspect(|installed| self.forget_older_lines(installed));
        let (package, unpromised) = match installed.and_then(with_a_host) {
            Ok(found) => found?,
            Err(e) => {
                self.layer_failed(run, layer, None, &e);
                return None;
            }
        };
        match self.host_side(ScriptTarget::Layer(run), &package, &Chosen::new()) {
            Ok(started) => started.map(|(side, _)| LayerSide { package: package.id().clone(), side, unpromised }),
            Err(e) => {
                self.layer_failed(run, layer, unpromised.as_ref(), &e);
                None
            }
        }
    }

    fn installed_layer(&self, layer: &str) -> Result<theme::Installed> {
        let id = QualifiedId::parse(layer)?;
        theme::installed(&self.packages)?.remove(&id).with_context(|| format!("{id} isn't installed"))
    }

    /// A layer's new version starts when the keyboard says so. That can be after its setup is synced here, so the
    /// old one can have printed since, or before, and then that sync has nothing of it left to forget.
    fn forget_older_lines(&mut self, installed: &theme::Installed) {
        let id = installed.package.id();
        if self.layers.starts_another_version(id, installed.modified) {
            self.script_log.host_starts_over(id.as_str());
        }
        if let Some(synced) = &mut self.synced {
            synced.versions.insert(id.clone(), Some(installed.modified));
        }
    }

    /// A layer's `host.luau` stopped or couldn't start, so the keyboard turns the layer off.
    fn layer_failed(&mut self, run: u32, layer: &str, unpromised: Option<&Unpromised>, error: &anyhow::Error) {
        eprintln!("error: {layer}: {error:#}; its layer goes off until it's changed");
        self.script_log.add_from_host(layer, ScriptOutput::Error, format!("{error:#}"));
        self.block(unpromised, error);
        self.uplink.layer_failed(run, LineText::new(format!("{error:#}")));
    }

    /// Runs `step` on every host side. One that fails stops, and the others keep running.
    fn run_each(&mut self, now: Instant, step: impl Fn(&HostSide) -> Result<()>) {
        let mut failures = Vec::new();
        let mut keeps_running = |target, running: &Running| match step(&running.side) {
            Ok(()) => true,
            Err(e) => {
                failures.push((target, running.entry.package.clone(), running.side.label.clone(), running.unpromised.clone(), e));
                false
            }
        };
        self.widgets.retain(|&number, widget| keeps_running(ScriptTarget::Widget(number), widget));
        self.selected.retain(|selected, running| keeps_running(selected.target(), running));
        for (target, package, label, unpromised, error) in failures {
            self.log_error(&package, &error);
            self.failed(target, &label, unpromised.as_ref(), &error, now);
        }
        for (run, LayerSide { package, unpromised, .. }, error) in self.layers.run_each(step) {
            self.layer_failed(run, package.as_str(), unpromised.as_ref(), &error);
        }
    }

    /// A script failed, and its side keeps running.
    fn failed_but_runs(&mut self, package: &QualifiedId, label: &str, unpromised: Option<&Unpromised>, error: &anyhow::Error) {
        eprintln!("error: {label}: {error:#}");
        self.log_error(package, error);
        self.block(unpromised, error);
    }

    fn log_error(&self, package: &QualifiedId, error: &anyhow::Error) {
        self.script_log.add_from_host(package.as_str(), ScriptOutput::Error, format!("{error:#}"));
    }

    fn keyboard_logged(&mut self, log: glassdeck_proto::ScriptLog) {
        let package = log.from.clone();
        if let Err(e) = self.known_secrets.read(self.secrets.as_ref(), &package) {
            eprintln!("error: {e:#}; what its keyboard.luau printed isn't kept");
            return self.script_log.add_from_keyboard(log, |_| NOT_KEPT.to_owned());
        }
        self.script_log.add_from_keyboard(log, |text| self.known_secrets.hide(&package, text));
    }

    /// Something stopped, or couldn't start. It starts again later, unless that blocks it.
    fn failed(&mut self, target: ScriptTarget, label: &str, unpromised: Option<&Unpromised>, error: &anyhow::Error, now: Instant) {
        if self.block(unpromised, error) {
            eprintln!("error: {label}: {error:#}; it isn't run any more");
            self.restarts.forget(target);
        } else {
            eprintln!("error: {label}: {error:#}; it'll start again soon, and the others keep running");
            self.restarts.failed(target, now);
        }
    }

    /// Returns whether that error means its package is blocked.
    fn block(&mut self, unpromised: Option<&Unpromised>, error: &anyhow::Error) -> bool {
        let Some(package) = unpromised.filter(|_| is_crash(error)) else { return false };
        self.newly_blocked |= self.blocked.crashed(package, &format!("{error:#}"));
        true
    }

    /// Only counts for the exact packages held here, as the keyboard may remember older ones.
    fn blocked_on_keyboard(&mut self, packages: &[BlockedPackage]) {
        let held = match theme::installed(&self.packages) {
            Ok(held) => held,
            Err(e) => return eprintln!("error: what the keyboard has blocked: {e:#}"),
        };
        for wire in packages {
            let matching = Blocked::from_wire(wire).and_then(|blocked| {
                let held = held.get(&blocked.package).map(|held| held.package.unpromised()).transpose()?.flatten();
                Ok(held.filter(|held| held.deck == blocked.deck && blocked.crashed_on == API))
            });
            match matching {
                Ok(Some(package)) => self.newly_blocked |= self.blocked.crashed(&package, &wire.error),
                Ok(None) => {}
                Err(e) => eprintln!("error: {}, which the keyboard has blocked: {e:#}", wire.package),
            }
        }
    }

    /// Starts the failed host sides that are due.
    fn start_failed_again(&mut self, now: Instant) {
        let due = self.restarts.due(now);
        if due.is_empty() {
            return;
        }
        let synced = self.sync(now);
        // Anything still due would be due again at once.
        for target in self.restarts.due(now) {
            if synced {
                self.restarts.forget(target);
            } else {
                self.restarts.failed(target, now);
            }
        }
    }

    /// A message from a keyboard script, to its host half. If it fails, the side keeps running, unless
    /// that blocks it.
    fn deliver(&mut self, from: ScriptTarget, sent: &Sent) {
        let running = match from {
            ScriptTarget::Background => self.selected.get(&Selected::Background),
            ScriptTarget::Widget(number) => self.widgets.get(&number),
            ScriptTarget::Effect => self.selected.get(&Selected::Effect),
            ScriptTarget::Controller => self.selected.get(&Selected::Controller),
            // A layer's keyboard.luau can't send its host.luau anything.
            ScriptTarget::Layer(_) => None,
        };
        let Some(Running { side, unpromised, entry, .. }) = running else { return };
        if let Err(e) = side.deliver_message(sent.message, &sent.payload) {
            let (package, label, unpromised) = (entry.package.clone(), side.label.clone(), unpromised.clone());
            self.failed_but_runs(&package, &label, unpromised.as_ref(), &e);
        }
    }

    fn flush(&self) {
        for (run, sent) in self.layers.take_messages() {
            self.uplink.put_script_message(ScriptTarget::Layer(run), sent);
        }
        for (&number, widget) in &self.widgets {
            for sent in widget.side.take_messages() {
                self.uplink.put_script_message(ScriptTarget::Widget(number), sent);
            }
            if let Some(payload) = widget.side.take_options() {
                self.uplink.put_widget_data(number, payload);
            }
            for (name, data) in widget.side.take_live() {
                self.uplink.put_module_resource(number, name, data);
            }
        }
        for (&selected, Running { side, .. }) in &self.selected {
            if !side.take_live().is_empty() {
                eprintln!("error: {} can't use live resources", side.label);
            }
            match side.take_options() {
                Some(_) if selected == Selected::Controller => eprintln!("error: {} can't have options", side.label),
                Some(payload) => self.uplink.put_selected_data(selected, payload),
                None => {}
            }
            for sent in side.take_messages() {
                self.uplink.put_script_message(selected.target(), sent);
            }
        }
    }

    /// Syncs first, so an updated background isn't sent what its old host side said.
    fn background_selected(&mut self, now: Instant) {
        self.sync(now);
        self.uplink.resend_background();
    }

    /// Brings the running host sides in line with the theme and the installed packages. Reports
    /// whether it could read the packages; if not, nothing changes.
    fn sync(&mut self, now: Instant) -> bool {
        let started = Instant::now();
        let installed: HashMap<QualifiedId, (Rc<Deck>, SystemTime)> = match theme::installed(&self.packages) {
            Ok(installed) => installed.into_iter().map(|(id, found)| (id, (Rc::new(found.package), found.modified))).collect(),
            Err(e) => {
                eprintln!("error: module host: {e:#}");
                return false;
            }
        };
        let copied_at = |id: &QualifiedId| installed.get(id).map(|(_, modified)| *modified);
        let versions = self.theme.package_ids().into_iter().map(|id| (id.clone(), copied_at(&id))).collect();
        self.forget_old_lines(Synced { at: started, versions });
        let blocked = Arc::clone(&self.blocked);
        let wanted_for = |entry: &theme::Entry| -> Option<Wanted> {
            let (package, modified) = installed.get(&entry.package).filter(|(package, _)| package.runs_on_host())?;
            let unpromised = package.unpromised().inspect_err(|e| eprintln!("error: {}: {e:#}", entry.package)).ok()?;
            if unpromised.as_ref().is_some_and(|package| blocked.is_blocked(package)) {
                return None;
            }
            let side = SideEntry { package: entry.package.clone(), modified: *modified, options: entry.options.clone() };
            Some(Wanted { entry: side, package: Rc::clone(package), unpromised })
        };
        let selections = [
            (Selected::Background, wanted_for(&self.theme.background)),
            (Selected::Effect, self.theme.effect.as_ref().and_then(wanted_for)),
            (Selected::Controller, self.theme.controller.as_ref().and_then(wanted_for)),
        ];
        let mut wanted: BTreeMap<u16, Wanted> = BTreeMap::new();
        for (index, (_, entry)) in self.theme.widgets.iter().enumerate() {
            let number = u16::try_from(index).expect("themes hold at most u16::MAX widgets");
            if let Some(found) = wanted_for(entry) {
                wanted.insert(number, found);
            }
        }

        for (selected, wanted) in selections {
            let Some(change) = side_change(self.selected.remove(&selected), wanted) else { continue };
            if change.starts_afresh() {
                self.uplink.forget_selected(selected);
            }
            if let Some(running) = self.changed(selected.target(), change, now) {
                self.selected.insert(selected, running);
            }
        }
        for (number, change) in widget_changes(std::mem::take(&mut self.widgets), wanted) {
            if change.starts_afresh() {
                self.uplink.forget_module_instance(number);
            }
            if let Some(running) = self.changed(ScriptTarget::Widget(number), change, now) {
                self.widgets.insert(number, running);
            }
        }
        self.refresh_secrets();
        true
    }

    /// The secret store has no way to say it changed, so every sync, which every theme push brings,
    /// reads it again for the host sides that kept running.
    fn refresh_secrets(&mut self) {
        let mut widgets = std::mem::take(&mut self.widgets);
        for running in widgets.values_mut() {
            self.reapply(running, BTreeSet::new());
        }
        self.widgets = widgets;
        let mut selected = std::mem::take(&mut self.selected);
        for running in selected.values_mut() {
            self.reapply(running, BTreeSet::new());
        }
        self.selected = selected;
    }

    /// Tells a running host side which options and secrets changed, in one `script.on_options`.
    fn reapply(&mut self, running: &mut Running, mut changed: BTreeSet<String>) {
        let label = running.side.label.clone();
        let secrets = match read_secrets(self.secrets.as_ref(), running.entry.package.as_str(), running.side.first()) {
            Ok(secrets) => secrets,
            Err(e) => {
                eprintln!("error: {label}'s secrets: {e:#}; it keeps the ones it had");
                running.secrets.clone()
            }
        };
        self.known_secrets.add(running.entry.package.as_str(), secrets.values());
        changed.extend(changed_secrets(&running.secrets, &secrets));
        if changed.is_empty() {
            return;
        }
        let chosen = running.side.first().resolve_stored(&running.entry.options);
        log_dropped_options(&label, &chosen.dropped);
        if let Err(e) = running.side.apply_options(&chosen.values, &secrets, Some(&changed)) {
            self.failed_but_runs(&running.entry.package, &label, running.unpromised.as_ref(), &e);
        }
        running.secrets = secrets;
    }

    /// Carries out one change, and returns what then runs in that place.
    fn changed(&mut self, target: ScriptTarget, change: Change<Running, Wanted>, now: Instant) -> Option<Running> {
        match change {
            Change::Keep(running) => Some(running),
            Change::Stop(old) => {
                self.restarts.forget(target);
                drop(old);
                None
            }
            Change::Start(wanted) => self.start_side(target, wanted, now),
            Change::Replace(old, wanted) => {
                self.restarts.forget(target);
                drop(old);
                self.start_side(target, wanted, now)
            }
            Change::Reapply(mut running, wanted, changed) => {
                running.entry = wanted.entry;
                self.reapply(&mut running, changed);
                Some(running)
            }
        }
    }

    fn start_side(&mut self, target: ScriptTarget, wanted: Wanted, now: Instant) -> Option<Running> {
        let Wanted { entry, package, unpromised } = wanted;
        match self.host_side(target, &package, &entry.options) {
            Ok(side) => {
                self.restarts.started(target, now);
                side.map(|(side, secrets)| Running { entry, side, unpromised, secrets })
            }
            Err(e) => {
                self.log_error(&entry.package, &e);
                self.failed(target, &label(target, &entry.package), unpromised.as_ref(), &e, now);
                None
            }
        }
    }

    /// Starts the host half of `package` with the options `chosen`, and hands it its secrets. None if it has none.
    fn host_side(&mut self, target: ScriptTarget, package: &Rc<Deck>, chosen: &Chosen) -> Result<Option<(HostSide, Secrets)>> {
        let is_layer = matches!(target, ScriptTarget::Layer(_));
        let label = label(target, package.id());
        let (log, from, printing) = (Arc::clone(&self.script_log), package.id().clone(), label.clone());
        let sources = Sources {
            label: label.clone(),
            // A layer's config.luau declares actions, for the keyboard half.
            options: if is_layer { None } else { package.options_script()? },
            host: package.host_script()?,
            resources: Some(PackageResources::of(package)),
            live: !is_layer,
            message_limit: (!matches!(target, ScriptTarget::Widget(_))).then_some(MAX_SCRIPT_PAYLOAD_LEN),
            print: Rc::new(move |text: String| {
                println!("{printing}: {text}");
                log.add_from_host(from.as_str(), ScriptOutput::Print, text);
            }),
            messages: package.bridge_script()?,
            wake: Some(Arc::clone(&self.wake)),
            package: Some(package.id().clone()),
        };
        let started = HostSide::start(sources, &self.services);
        for store in self.services.stores.take_damaged() {
            eprintln!("error: {store}");
        }
        let Some(side) = started? else { return Ok(None) };
        let secrets = read_secrets(self.secrets.as_ref(), package.id().as_str(), side.first())?;
        self.known_secrets.add(package.id().as_str(), secrets.values());
        let chosen = side.first().resolve_stored(chosen);
        log_dropped_options(&label, &chosen.dropped);
        side.apply_options(&chosen.values, &secrets, None)?;
        side.set_keyboard(self.keyboard)?;
        println!("Module host: started {label}");
        Ok(Some((side, secrets)))
    }
}

impl Drop for Host {
    fn drop(&mut self) {
        if let Err(e) = self.services.stores.write_all() {
            eprintln!("error: saving a store: {e:#}");
        }
    }
}

/// `owner`: whose options they are.
fn log_dropped_options(owner: &str, dropped: &[String]) {
    for why in dropped {
        eprintln!("Options: {owner}: {why}; the default applies");
    }
}

#[cfg(test)]
mod layer_tests;

#[cfg(test)]
mod tests {
    use std::fs;
    use std::path::Path;
    use std::time::Duration;

    use super::*;

    #[test]
    fn host_scripts_reach_the_keyboard_only_over_a_link_that_speaks_our_version() {
        assert!(keyboard_is_there(&KeyboardLink::Connected));
        assert!(!keyboard_is_there(&KeyboardLink::Unreachable));
        assert!(!keyboard_is_there(&crate::link::incompatible(None)));
    }

    fn entry(package: &str, at: u64, options: serde_json::Value) -> SideEntry {
        SideEntry {
            package: QualifiedId::parse(package).unwrap(),
            modified: SystemTime::UNIX_EPOCH + Duration::from_secs(at),
            options: options.as_object().cloned().unwrap_or_default(),
        }
    }

    /// A host whose theme has widgets with these `host.luau`s, numbered as they are here
    pub(super) fn host(name: &str, scripts: &[(&str, &str)]) -> (Host, PathBuf) {
        host_for("0.3.0", name, scripts)
    }

    fn host_for(api: &str, name: &str, scripts: &[(&str, &str)]) -> (Host, PathBuf) {
        let folder = std::env::temp_dir().join(format!("glassdeckd-host-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&folder);
        let packages = folder.join("packages");
        fs::create_dir_all(&packages).unwrap();
        let widget = |&(id, script): &(&str, &str)| {
            let source = folder.join(id);
            fs::create_dir_all(&source).unwrap();
            let deck = format!(r#"{{ "format": 1, "api": "{api}", "id": "local.user.{id}", "title": "Test", "version": "1.0.0", "type": "widget", "details": {{ "format": 1, "size": {{ "w": 64, "h": 32 }} }} }}"#);
            fs::write(source.join("manifest.json"), deck).unwrap();
            fs::write(source.join("keyboard.luau"), "script.on_draw(function(ui) end)").unwrap();
            fs::write(source.join("host.luau"), script).unwrap();
            let package = glassdeck_package::pack_folder(&source, &packages.join(format!("widget.local.user.{id}.deck"))).unwrap();
            let placement = glassdeck_luau::placement::Placement { x: 0, y: 0, w: 64, h: 32 };
            (placement, theme::Entry { package: package.id().clone(), options: Chosen::default() })
        };
        let theme = ActiveTheme {
            background: theme::Entry { package: QualifiedId::parse("background.local.user.none").unwrap(), options: Chosen::default() },
            runs_on: glassdeck_proto::RunsOn::Keyboard,
            stream: None,
            widgets: scripts.iter().map(widget).collect(),
            effect: None,
            controller: None,
            key_layers: Default::default(),
        };
        let uplink = Uplink::new(|_| {});
        let blocked = BlockedPackages::open(folder.join("blocked.json"), |_| {});
        let secrets = Arc::new(glassdeck_platform::secrets::MemorySecrets::default());
        (Host::new(packages, theme, Arc::new(uplink), Arc::new(blocked), Services::new(Media::nothing(), Stores::in_memory()), secrets, Arc::new(|| {})), folder)
    }

    pub(super) fn logged(host: &Host) -> Vec<(String, Option<glassdeck_api::ScriptFile>, ScriptOutput, String)> {
        host.script_log.read().lines.into_iter().map(|line| (line.from, line.script, line.kind, line.text)).collect()
    }

    #[test]
    fn what_host_scripts_print_and_why_they_stop_goes_in_the_log_with_their_package() {
        use glassdeck_api::ScriptFile::Host;
        let printing = "print('ready', 3)\nscript.every(1, function() error('gone') end)";
        let (mut running, folder) = host("script-log", &[("prints", printing), ("broken", "error('never started')")]);
        let now = Instant::now();
        assert!(running.sync(now));
        let later = now + Duration::from_secs(2);
        running.run_each(later, |side| side.run_timers(later));
        let lines = logged(&running);
        assert_eq!(lines[0], ("widget.local.user.prints".into(), Some(Host), ScriptOutput::Print, "ready\t3".into()));
        let errors = [("widget.local.user.broken", "host.luau:1: never started"), ("widget.local.user.prints", "host.luau:2: gone")];
        for ((from, script, kind, text), (package, error)) in lines[1..].iter().zip(errors) {
            assert_eq!((from.as_str(), *script, *kind), (package, Some(Host), ScriptOutput::Error));
            assert!(text.contains(error), "{text}");
        }
        assert_eq!(lines.len(), 3, "{lines:?}");
        fs::remove_dir_all(folder).unwrap();
    }

    const IN_CHILD: &str = "GLASSDECKD_TEST_LOGS";

    /// What glassdeckd logs in the test called `name`, by running it again in a process of its own. `None` in
    /// that process, where the test does what is logged.
    fn log_of(name: &str) -> Option<String> {
        if std::env::var_os(IN_CHILD).is_some() {
            return None;
        }
        let run = std::process::Command::new(std::env::current_exe().unwrap()).args(["--exact", name, "--nocapture"]).env(IN_CHILD, "1").output().unwrap();
        let log = String::from_utf8(run.stderr).unwrap();
        assert!(run.status.success(), "{name}: {log}");
        Some(log)
    }

    #[test]
    fn stored_options_that_no_longer_fit_are_in_the_log() {
        let Some(log) = log_of("module_host::tests::stored_options_that_no_longer_fit_are_in_the_log") else {
            let (mut host, folder) = host("stale-options", &[]);
            pack_widget(&folder, &host.packages, "clock", &[("config.luau", "option('seconds', field.toggle(true))"), ("host.luau", "script.on_options(function() end)")]);
            let package = QualifiedId::parse("widget.local.user.clock").unwrap();
            let options = serde_json::json!({ "seconds": "sometimes", "colour": "red" }).as_object().cloned().unwrap();
            host.theme.widgets.push((glassdeck_luau::placement::Placement { x: 0, y: 0, w: 64, h: 32 }, theme::Entry { package, options }));
            assert!(host.sync(Instant::now()));
            fs::remove_dir_all(folder).unwrap();
            return;
        };
        for option in ["seconds", "colour"] {
            assert!(log.lines().any(|line| line.contains("widget.local.user.clock") && line.contains(option)), "no {option} in: {log}");
        }
    }

    #[test]
    fn a_store_that_cant_be_saved_is_in_the_log() {
        let Some(log) = log_of("module_host::tests::a_store_that_cant_be_saved_is_in_the_log") else {
            let (mut host, folder) = host("unsaved-store", &[("counter", "store.set('count', 1)")]);
            let not_a_folder = folder.join("stores");
            host.services.stores = Stores::kept_in(not_a_folder.clone());
            assert!(host.sync(Instant::now()));
            fs::write(&not_a_folder, "").unwrap();
            drop(host);
            fs::remove_dir_all(folder).unwrap();
            return;
        };
        assert!(log.contains("error: saving a store") && log.contains("widget.local.user.counter"), "{log}");
    }

    fn from_keyboard(package: &QualifiedId, kind: glassdeck_proto::ScriptLineKind, ago_ms: u32, text: &str) -> glassdeck_proto::ScriptLog {
        let line = glassdeck_proto::ScriptLine { kind, ago_ms, text: glassdeck_proto::LineText::new(text.into()) };
        glassdeck_proto::ScriptLog { from: package.to_string(), lines: vec![line], left_out: 0 }
    }

    #[test]
    fn the_log_has_nothing_of_a_package_from_before_its_new_version_or_after_its_taken_off() {
        use glassdeck_proto::ScriptLineKind::Print;
        let (mut host, folder) = host("script-log-versions", &[("other", "print('other')"), ("clock", "print('old')")]);
        let texts = |host: &Host| logged(host).into_iter().map(|(.., text)| text).collect::<Vec<_>>();
        let clock = QualifiedId::parse("widget.local.user.clock").unwrap();
        assert!(host.sync(Instant::now()));
        host.keyboard_logged(from_keyboard(&clock, Print, 0, "old, on the keyboard"));
        assert!(host.sync(Instant::now()));
        assert_eq!(texts(&host), ["other", "old", "old, on the keyboard"], "applying the same again keeps them");

        thread::sleep(Duration::from_millis(20));
        pack_widget(&folder, &host.packages, "clock", &[("host.luau", "print('new')")]);
        assert!(host.sync(Instant::now()));
        host.keyboard_logged(from_keyboard(&clock, Print, 60_000, "old, and late"));
        host.keyboard_logged(from_keyboard(&clock, Print, 0, "new, on the keyboard"));
        assert_eq!(texts(&host), ["other", "new", "new, on the keyboard"]);

        host.theme.widgets.pop();
        assert!(host.sync(Instant::now()));
        assert_eq!(texts(&host), ["other"]);
        fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn what_the_old_version_printed_while_the_keyboard_was_away_isnt_in_the_log() {
        use glassdeck_proto::ScriptLineKind::Print;
        let (mut host, folder) = host("script-log-away", &[("clock", "print('old')")]);
        let texts = |host: &Host| logged(host).into_iter().map(|(.., text)| text).collect::<Vec<_>>();
        let clock = QualifiedId::parse("widget.local.user.clock").unwrap();
        assert!(host.sync(Instant::now()));
        host.keyboard_logged(from_keyboard(&clock, Print, 0, "old, before it went"));
        thread::sleep(Duration::from_millis(20));
        pack_widget(&folder, &host.packages, "clock", &[("host.luau", "print('new')")]);
        assert!(host.sync(Instant::now()));
        assert_eq!(texts(&host), ["new"]);

        host.keyboard_logged(from_keyboard(&clock, Print, 0, "old, while away"));
        host.script_log.keyboard_starts_over(clock.as_str(), Instant::now());
        host.keyboard_logged(from_keyboard(&clock, Print, 0, "new, on the keyboard"));
        assert_eq!(texts(&host), ["new", "new, on the keyboard"]);
        fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn what_a_new_version_says_before_the_rest_is_applied_stays_in_the_log() {
        use glassdeck_proto::ScriptLineKind::{Error, Print};
        let (mut host, folder) = host("script-log-early", &[("clock", "print('old')")]);
        let clock = QualifiedId::parse("widget.local.user.clock").unwrap();
        assert!(host.sync(Instant::now()));
        host.keyboard_logged(from_keyboard(&clock, Print, 0, "old, on the keyboard"));
        thread::sleep(Duration::from_millis(20));
        pack_widget(&folder, &host.packages, "clock", &[("host.luau", "print('new')")]);
        host.script_log.keyboard_starts_over(clock.as_str(), Instant::now());
        host.keyboard_logged(from_keyboard(&clock, Error, 0, "why the new one stopped"));
        assert!(host.sync(Instant::now()));
        let texts: Vec<String> = logged(&host).into_iter().map(|(.., text)| text).collect();
        assert_eq!(texts, ["why the new one stopped", "new"]);
        fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn what_an_added_package_says_before_the_rest_is_applied_stays_in_the_log() {
        let (mut host, folder) = host("script-log-added", &[("clock", "")]);
        host.keyboard = true;
        let entry = host.theme.widgets.pop().unwrap();
        assert!(host.sync(Instant::now()));
        host.script_log.keyboard_starts_over(entry.1.package.as_str(), Instant::now());
        thread::sleep(Duration::from_millis(20));
        assert!(host.sync(Instant::now()), "such as for another package that failed and starts again");
        host.keyboard_logged(from_keyboard(&entry.1.package, glassdeck_proto::ScriptLineKind::Error, 0, "why it stopped"));
        host.theme.widgets.push(entry);
        assert!(host.sync(Instant::now()));
        assert_eq!(logged(&host).len(), 1);
        fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn what_the_keyboard_said_before_it_first_connected_is_in_the_log() {
        let (mut host, folder) = host("script-log-first", &[("clock", "")]);
        let clock = QualifiedId::parse("widget.local.user.clock").unwrap();
        thread::sleep(Duration::from_millis(100));
        assert!(host.sync(Instant::now()));
        host.keyboard_logged(from_keyboard(&clock, glassdeck_proto::ScriptLineKind::Error, 50, "why it stopped"));
        assert_eq!(logged(&host).len(), 1);
        fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn a_package_that_fails_without_a_script_is_in_the_log_with_no_script() {
        let (mut host, folder) = host("script-log-failure", &[]);
        let aurora = QualifiedId::parse("background.local.user.aurora").unwrap();
        host.keyboard_logged(from_keyboard(&aurora, glassdeck_proto::ScriptLineKind::Failure, 0, "no picture"));
        assert_eq!(logged(&host), [(aurora.to_string(), None, ScriptOutput::Error, "no picture".into())]);
        fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn every_way_a_host_script_fails_goes_in_the_log() {
        let (mut host, folder) = host("every-failure", &[]);
        let scripts = [
            ("start", "error('at its start')"),
            ("timer", "script.every(1, function() error('in a timer') end)"),
            ("options", "script.on_options(function() error('in its options') end)"),
            ("message", "bridge.on_poke(function() error('in a message') end)"),
        ];
        for (id, script) in scripts {
            let bridge = ("bridge.luau", "export type poke = HostEvent<boolean>");
            let package = pack_widget(&folder, &host.packages, id, &[("config.luau", r#"option("city", field.text("London"))"#), bridge, ("host.luau", script)]);
            let placement = glassdeck_luau::placement::Placement { x: 0, y: 0, w: 64, h: 32 };
            host.theme.widgets.push((placement, theme::Entry { package, options: Chosen::default() }));
        }
        let now = Instant::now();
        assert!(host.sync(now));
        host.deliver(ScriptTarget::Widget(3), &Sent { message: 0, kind: glassdeck_proto::ScriptKind::HostEvent, payload: vec![1] });
        host.run_each(now + Duration::from_secs(2), |side| side.run_timers(now + Duration::from_secs(2)));
        let lines = logged(&host);
        for (id, error) in [("start", "at its start"), ("timer", "in a timer"), ("options", "in its options"), ("message", "in a message")] {
            let said: Vec<&String> = lines.iter().filter(|(from, ..)| *from == format!("widget.local.user.{id}")).map(|(.., text)| text).collect();
            assert!(said.len() == 1 && said[0].contains(error), "{id}: {said:?}");
        }
        fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn a_secret_that_an_applied_script_prints_is_hidden_in_the_log() {
        let (mut host, folder) = host("script-log-secrets", &[]);
        let store = Arc::new(glassdeck_platform::secrets::MemorySecrets::default());
        host.secrets = store.clone();
        let script = "script.on_options(function(options) print('using ' .. options.token) error('refused ' .. options.token) end)";
        let package = pack_widget(&folder, &host.packages, "weather", &[("config.luau", TOKEN_OPTIONS), ("host.luau", script)]);
        let placement = glassdeck_luau::placement::Placement { x: 0, y: 0, w: 64, h: 32 };
        host.theme.widgets.push((placement, theme::Entry { package: package.clone(), options: Chosen::default() }));
        let name = glassdeck_platform::secrets::SecretName::new(package.as_str(), "token").unwrap();
        store.write(&name, &glassdeck_platform::secrets::Secret::new("hunter2".into()).unwrap()).unwrap();

        assert!(host.sync(Instant::now()));
        host.keyboard_logged(from_keyboard(&package, glassdeck_proto::ScriptLineKind::Print, 0, "the PC sent hunter2"));

        let texts: Vec<String> = logged(&host).into_iter().map(|(.., text)| text).collect();
        assert_eq!(texts[0], "using ***");
        assert!(texts[1].contains("refused ***"), "{texts:?}");
        assert_eq!(texts[2], "the PC sent ***", "a keyboard.luau can print what its host.luau sent it");
        fs::remove_dir_all(folder).unwrap();
    }

    /// Packs a widget with these files besides its manifest and an empty `keyboard.luau`.
    fn pack_widget(folder: &Path, packages: &Path, id: &str, files: &[(&str, &str)]) -> QualifiedId {
        let source = folder.join(id);
        fs::create_dir_all(&source).unwrap();
        let manifest = format!(
            r#"{{ "format": 1, "api": "{}", "id": "local.user.{id}", "title": "Test", "version": "1.0.0", "type": "widget", "details": {{ "format": 1, "size": {{ "w": 64, "h": 32 }} }} }}"#,
            glassdeck_package::API
        );
        fs::write(source.join("manifest.json"), manifest).unwrap();
        fs::write(source.join("keyboard.luau"), "script.on_draw(function(ui) end)").unwrap();
        for (name, text) in files {
            fs::write(source.join(name), text).unwrap();
        }
        glassdeck_package::pack_folder(&source, &packages.join(format!("widget.local.user.{id}.deck"))).unwrap().id().clone()
    }

    const TOKEN_OPTIONS: &str = r#"option("city", field.text("London")) secret("token")"#;
    const HEARS_TOKEN: &str = "local heard = {}\nscript.on_options(function(options, changed)\n  table.insert(heard, tostring(options.token) .. (changed.token and '!' or ''))\n  store.set('heard', table.concat(heard, ' '))\nend)";

    #[test]
    fn host_luau_gets_its_secret_at_start_and_hears_each_change_on_a_sync() {
        let (mut host, folder) = host("secrets", &[]);
        let store = Arc::new(glassdeck_platform::secrets::MemorySecrets::default());
        host.secrets = store.clone();
        let package = pack_widget(&folder, &host.packages, "weather", &[("config.luau", TOKEN_OPTIONS), ("host.luau", HEARS_TOKEN)]);
        let placement = glassdeck_luau::placement::Placement { x: 0, y: 0, w: 64, h: 32 };
        host.theme.widgets.push((placement, theme::Entry { package: package.clone(), options: Chosen::default() }));
        let name = glassdeck_platform::secrets::SecretName::new(package.as_str(), "token").unwrap();
        let set = |text: &str| store.write(&name, &glassdeck_platform::secrets::Secret::new(text.into()).unwrap()).unwrap();
        let heard = |host: &Host| host.services.stores.open(Some(&package)).unwrap().borrow().get("heard").cloned();
        let now = Instant::now();

        let vm = glassdeck_luau::Vm::new().unwrap();
        let keyboard_heard = |host: &Host| {
            host.flush();
            host.uplink.take_unsent_widget_options(0).map(|payload| {
                let mlua::Value::Table(sent) = glassdeck_luau::decode(vm.lua(), &payload).unwrap() else { panic!("a table") };
                let options: mlua::Table = sent.get("options").unwrap();
                assert!(options.get::<mlua::Value>("token").unwrap().is_nil(), "no secret goes to the keyboard");
                options.get::<String>("city").unwrap()
            })
        };

        set("first");
        assert!(host.sync(now));
        assert_eq!(heard(&host), Some(serde_json::json!("first!")));
        assert_eq!(keyboard_heard(&host).as_deref(), Some("London"), "keyboard.luau hears the options too");
        assert!(host.sync(now));
        assert_eq!(heard(&host), Some(serde_json::json!("first!")), "nothing changed");
        set("second");
        assert!(host.sync(now));
        assert_eq!(heard(&host), Some(serde_json::json!("first! second!")));
        assert_eq!(keyboard_heard(&host), None, "a new secret alone sends the keyboard nothing");
        store.delete(&name).unwrap();
        host.theme.widgets[0].1.options = serde_json::json!({ "city": "Paris" }).as_object().cloned().unwrap();
        assert!(host.sync(now));
        assert_eq!(heard(&host), Some(serde_json::json!("first! second! nil!")), "one call for the option and the secret");
        assert_eq!(keyboard_heard(&host).as_deref(), Some("Paris"));
        fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn a_pushed_theme_cant_hold_a_secrets_value() {
        let (mut host, folder) = host("secret-values", &[]);
        let package = pack_widget(&folder, &host.packages, "weather", &[("config.luau", TOKEN_OPTIONS), ("host.luau", HEARS_TOKEN)]);
        let placement = glassdeck_luau::placement::Placement { x: 0, y: 0, w: 64, h: 32 };
        let chosen = |json: serde_json::Value| json.as_object().cloned().unwrap();
        host.theme.widgets.push((placement, theme::Entry { package, options: chosen(serde_json::json!({ "city": "Paris" })) }));
        let installed = theme::installed(&host.packages).unwrap();
        assert!(theme::refuse_secret_values(&host.theme, &installed).is_ok());
        host.theme.widgets[0].1.options = chosen(serde_json::json!({ "token": "hunter2" }));
        let error = format!("{:#}", theme::refuse_secret_values(&host.theme, &installed).unwrap_err());
        assert!(error.contains("token is a secret") && !error.contains("hunter2"), "{error}");
        fs::remove_dir_all(folder).unwrap();
    }

    fn running(host: &Host) -> Vec<u16> {
        host.widgets.keys().copied().collect()
    }

    const FAILS_LATER: &str = "script.every(1, function() error('too slow') end)";
    const WORKS: &str = "script.every(1, function() end)";

    #[test]
    fn a_failed_host_side_starts_again_and_the_others_keep_running() {
        let (mut host, folder) = host("restart", &[("fails", FAILS_LATER), ("works", WORKS)]);
        let start = Instant::now();
        assert!(host.sync(start));
        assert_eq!(running(&host), [0, 1]);
        let mut now = start;
        for wait in [1, 2, 4] {
            // Later than any timer set since the last start
            now += Duration::from_secs(5);
            host.run_each(now, |side| side.run_timers(now));
            assert_eq!(running(&host), [1], "only the one that failed stops");
            host.start_failed_again(now + Duration::from_millis(wait * 1000 - 1));
            assert_eq!(running(&host), [1], "it waits first");
            now += Duration::from_secs(wait);
            host.start_failed_again(now);
            assert_eq!(running(&host), [0, 1], "it starts again");
        }
        fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn selecting_the_background_again_resends_what_its_host_side_sent_but_not_an_old_ones() {
        let (mut host, folder) = host("selected", &[("works", WORKS)]);
        let now = Instant::now();
        assert!(host.sync(now));
        let sent = Sent { message: 3, kind: glassdeck_proto::ScriptKind::KeyboardState, payload: vec![2] };
        host.uplink.put_selected_data(Selected::Background, vec![1]);
        host.uplink.put_script_message(ScriptTarget::Background, sent);
        assert_eq!(host.uplink.take_unsent(Selected::Background), (Some(vec![1]), vec![3]));
        assert_eq!(host.uplink.take_unsent(Selected::Background), (None, vec![]), "it was all sent");

        host.background_selected(now);
        assert_eq!(host.uplink.take_unsent(Selected::Background), (Some(vec![1]), vec![3]));

        host.selected.insert(Selected::Background, host.widgets.remove(&0).unwrap());
        host.background_selected(now);
        assert!(!host.selected.contains_key(&Selected::Background), "the theme's background has no host side");
        assert_eq!(host.uplink.take_unsent(Selected::Background), (None, vec![]), "the old one's aren't sent again");
        fs::remove_dir_all(folder).unwrap();
    }

    /// Both at the widget's place in the theme, and after it
    #[test]
    fn a_key_effects_host_side_runs_while_it_is_the_themes_and_its_messages_are_for_the_effect() {
        let (mut host, folder) = host("effect", &[]);
        let source = folder.join("glow");
        fs::create_dir_all(&source).unwrap();
        let manifest = format!(
            r#"{{ "format": 1, "api": "{}", "id": "local.user.glow", "title": "Glow", "version": "1.0.0", "type": "effect", "details": {{ "format": 1, "program": "script", "area": "key", "linger": 0.5 }} }}"#,
            glassdeck_package::API
        );
        let files = [
            ("manifest.json", manifest.as_str()),
            ("keyboard.luau", "script.on_draw_press(function(ui, press) end)"),
            ("bridge.luau", "export type level = KeyboardState<{ value: number }>\n"),
            ("host.luau", "keyboard.bridge.level({ value = 3 })"),
        ];
        for (name, text) in files {
            fs::write(source.join(name), text).unwrap();
        }
        let package = glassdeck_package::pack_folder(&source, &host.packages.join("effect.local.user.glow.deck")).unwrap();
        host.theme.effect = Some(theme::Entry { package: package.id().clone(), options: Chosen::default() });
        let now = Instant::now();
        assert!(host.sync(now));
        assert!(host.selected.contains_key(&Selected::Effect), "the effect's host side runs");
        host.flush();
        assert_eq!(host.uplink.take_unsent(Selected::Effect), (None, vec![0]), "its state goes to the effect");
        assert_eq!(host.uplink.take_unsent(Selected::Background), (None, vec![]));

        host.theme.effect = None;
        assert!(host.sync(now));
        assert!(!host.selected.contains_key(&Selected::Effect), "it stops with the effect");
        fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn a_controllers_host_side_reads_the_focused_app_and_its_messages_are_for_the_controller() {
        let (mut host, folder) = host("controller", &[]);
        let source = folder.join("keys");
        fs::create_dir_all(&source).unwrap();
        let manifest = format!(
            r#"{{ "format": 1, "api": "{}", "id": "local.user.keys", "title": "Keys", "version": "1.0.0", "type": "controller", "details": {{ "format": 1 }} }}"#,
            glassdeck_package::API
        );
        let files = [
            ("manifest.json", manifest.as_str()),
            ("keyboard.luau", "bridge.on_focus(function(app) end)"),
            ("bridge.luau", "export type focus = KeyboardState<string?>\n"),
            ("host.luau", "keyboard.bridge.focus(system.focused_app())"),
        ];
        for (name, text) in files {
            fs::write(source.join(name), text).unwrap();
        }
        let package = glassdeck_package::pack_folder(&source, &host.packages.join("controller.local.user.keys.deck")).unwrap();
        host.theme.controller = Some(theme::Entry { package: package.id().clone(), options: Chosen::default() });
        let now = Instant::now();
        assert!(host.sync(now));
        assert!(host.selected.contains_key(&Selected::Controller), "the controller's host side runs");
        host.flush();
        assert_eq!(host.uplink.take_unsent(Selected::Controller), (None, vec![0]), "its state goes to the controller");

        host.theme.controller = None;
        assert!(host.sync(now));
        assert!(!host.selected.contains_key(&Selected::Controller));
        fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn selecting_another_key_effect_forgets_what_the_old_ones_host_half_sent() {
        let uplink = Uplink::new(|_| {});
        let state = || Sent { message: 3, kind: glassdeck_proto::ScriptKind::KeyboardState, payload: vec![2] };
        uplink.select_effect(Some("effect.local.user.a".into()));
        uplink.put_selected_data(Selected::Effect, vec![1]);
        uplink.put_script_message(ScriptTarget::Effect, state());
        uplink.select_effect(Some("effect.local.user.a".into()));
        assert_eq!(uplink.take_unsent(Selected::Effect), (Some(vec![1]), vec![3]), "the same effect keeps them");

        uplink.put_selected_data(Selected::Effect, vec![1]);
        uplink.put_script_message(ScriptTarget::Effect, state());
        uplink.select_effect(Some("effect.local.user.b".into()));
        assert_eq!(uplink.take_unsent(Selected::Effect), (None, vec![]));
    }

    fn with_a_copy(host: &mut Host) {
        host.theme.widgets.push(host.theme.widgets[0].clone());
    }

    #[test]
    fn every_copy_of_a_widget_has_a_host_side() {
        let (mut host, folder) = host("copies", &[("works", WORKS)]);
        with_a_copy(&mut host);
        assert!(host.sync(Instant::now()));
        assert_eq!(running(&host), [0, 1]);
        fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn an_older_package_runs_until_it_crashes_and_then_none_of_its_copies_do() {
        let (mut host, folder) = host_for("0.1.0", "older", &[("fails", FAILS_LATER), ("works", WORKS)]);
        with_a_copy(&mut host);
        let now = Instant::now();
        assert!(host.sync(now));
        assert_eq!(running(&host), [0, 1, 2], "they're tried");
        let first_only = host.widgets[&0].side.label.clone();
        let later = now + Duration::from_secs(5);
        host.run_each(later, |side| if side.label == first_only { side.run_timers(later) } else { Ok(()) });
        assert_eq!((running(&host), host.newly_blocked), (vec![1, 2], true));
        assert!(host.sync(later));
        assert_eq!(running(&host), [1], "its copy stops, and the other package keeps running");
        assert_eq!(host.restarts.next_due(), None, "it doesn't start again");
        assert!(host.blocked.all()[0].error.contains("too slow"), "{:?}", host.blocked.all());

        let reopened = BlockedPackages::open(folder.join("blocked.json"), |_| {});
        assert_eq!(reopened.all(), host.blocked.all(), "it's still blocked after a restart");
        fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn an_older_package_that_takes_too_long_isnt_blocked() {
        let (mut host, folder) = host_for("0.1.0", "slow", &[("slow", "while true do end")]);
        assert!(host.sync(Instant::now()));
        assert!(host.blocked.all().is_empty() && host.restarts.next_due().is_some(), "it's tried again later");
        fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn a_crash_on_the_keyboard_only_blocks_the_package_held_here() {
        let (mut host, folder) = host_for("0.1.0", "keyboard", &[("works", WORKS)]);
        assert!(host.sync(Instant::now()));
        let crashed = host.widgets[&0].unpromised.clone().unwrap().crashed("keyboard.luau broke").to_wire();
        let edited = BlockedPackage { deck: "another".into(), ..crashed.clone() };
        let other_api = BlockedPackage { crashed_on: "0.1.9".into(), ..crashed.clone() };
        host.blocked_on_keyboard(&[edited, other_api]);
        assert!(host.blocked.all().is_empty() && !host.newly_blocked);
        host.blocked_on_keyboard(&[crashed]);
        assert_eq!((host.blocked.all()[0].error.as_str(), host.newly_blocked), ("keyboard.luau broke", true));
        assert!(host.sync(Instant::now()));
        assert!(running(&host).is_empty());
        fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn one_that_cant_start_is_tried_again_until_it_isnt_wanted() {
        let (mut host, folder) = host("start", &[("broken", "error('no')")]);
        let now = Instant::now();
        assert!(host.sync(now));
        assert!(running(&host).is_empty());
        host.start_failed_again(now + Duration::from_secs(1));
        assert_eq!(host.restarts.next_due(), Some(now + Duration::from_secs(3)));

        host.theme.widgets.clear();
        host.start_failed_again(now + Duration::from_secs(3));
        assert_eq!(host.restarts.next_due(), None);
        fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn restarts_wait_while_the_packages_cant_be_read() {
        let (mut host, folder) = host("unreadable", &[("fails", FAILS_LATER)]);
        let now = Instant::now();
        assert!(host.sync(now));
        let later = now + Duration::from_secs(5);
        host.run_each(later, |side| side.run_timers(later));
        let packages = std::mem::replace(&mut host.packages, folder.join("fails/host.luau"));
        let due = later + Duration::from_secs(1);
        host.start_failed_again(due);
        assert_eq!(host.restarts.next_due(), Some(due + Duration::from_secs(2)), "it must not be due again at once");

        host.packages = packages;
        host.start_failed_again(due + Duration::from_secs(2));
        assert_eq!(running(&host), [0]);
        fs::remove_dir_all(folder).unwrap();
    }

    impl AsRef<SideEntry> for SideEntry {
        fn as_ref(&self) -> &SideEntry {
            self
        }
    }

    #[test]
    fn only_what_changed_restarts_or_hears_about_it() {
        let clock = entry("widget.local.user.clock", 1, serde_json::json!({ "seconds": true }));
        let hours24 = entry("widget.local.user.clock", 1, serde_json::json!({ "seconds": false, "hours24": true }));
        let (cpu, new_cpu) = (entry("widget.local.user.cpu", 1, serde_json::json!({})), entry("widget.local.user.cpu", 2, serde_json::json!({})));
        let pomodoro = entry("widget.local.user.pomodoro", 1, serde_json::json!({}));
        let now_playing = entry("widget.local.user.now-playing", 1, serde_json::json!({}));
        let running = BTreeMap::from([(0, clock.clone()), (1, cpu.clone()), (2, pomodoro.clone())]);
        let wanted = BTreeMap::from([(0, hours24.clone()), (1, new_cpu.clone()), (3, now_playing.clone())]);
        assert_eq!(widget_changes(running.clone(), wanted), vec![
            (0, Change::Reapply(clock.clone(), hours24, BTreeSet::from(["hours24".to_owned(), "seconds".to_owned()]))),
            (1, Change::Replace(cpu, new_cpu)),
            (2, Change::Stop(pomodoro)),
            (3, Change::Start(now_playing)),
        ]);
        assert!(widget_changes(running.clone(), running).into_iter().all(|(_, change)| matches!(change, Change::Keep(_))));
        let swapped = entry("widget.local.user.cpu", 1, serde_json::json!({ "seconds": true }));
        assert_eq!(side_change(Some(clock.clone()), Some(swapped.clone())), Some(Change::Replace(clock.clone(), swapped)));
        assert_eq!(side_change(Some(clock.clone()), None::<SideEntry>), Some(Change::Stop(clock)));
        assert_eq!(side_change(None::<SideEntry>, None::<SideEntry>), None);
    }
}
