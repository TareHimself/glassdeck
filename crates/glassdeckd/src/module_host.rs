//! The module host: runs the host side of the active theme's background and of each of its widgets,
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

use anyhow::Result;
use glassdeck_luau::messages::Sent;
use glassdeck_luau::options::{Secrets, changed_secrets, read_secrets, read_values};
use glassdeck_luau::PackageResources;
use glassdeck_luau::is_crash;
use glassdeck_package::{API, Blocked, Deck, QualifiedId, Unpromised};
use glassdeck_platform::secrets::{self, SecretStore};
use glassdeck_api::KeyboardLink;
use glassdeck_proto::{BlockedPackage, ScriptTarget};
use glassdeck_proto::compositor::MAX_SCRIPT_PAYLOAD_LEN;

use glassdeck_host::{HostSide, Media, Services, Sources, Stores, Wake};
use crate::blocked::BlockedPackages;
use crate::link::{Selected, Uplink};
use crate::restarts::Restarts;
use crate::theme::{self, ActiveTheme, Chosen};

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
    pub media: Media,
}

/// `commands` is the sender of `inbox`, for `net` answers to wake the loop.
pub fn start(parts: Parts, commands: Sender<HostCommand>, inbox: Receiver<HostCommand>) -> Result<()> {
    let Parts { packages, stores, theme, uplink, blocked, media } = parts;
    let wake: Wake = Arc::new(move || drop(commands.send(HostCommand::Answered)));
    thread::Builder::new()
        .name("module host".into())
        .spawn(move || Host::new(packages, theme, uplink, blocked, Services::new(media, Stores::kept_in(stores)), Arc::from(secrets::system()), wake).run(&inbox))?;
    Ok(())
}

struct Host {
    packages: PathBuf,
    theme: ActiveTheme,
    uplink: Arc<Uplink>,
    blocked: Arc<BlockedPackages>,
    /// Something was blocked since the last sync, so every copy of it has to stop.
    newly_blocked: bool,
    services: Services,
    secrets: Arc<dyn SecretStore>,
    wake: Wake,
    selected: BTreeMap<Selected, Running>,
    widgets: BTreeMap<u16, Running>,
    /// Whether the keyboard is there, for host sides started later; it isn't until the Link says so.
    keyboard: bool,
    restarts: Restarts,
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


impl Host {
    fn new(packages: PathBuf, theme: ActiveTheme, uplink: Arc<Uplink>, blocked: Arc<BlockedPackages>, services: Services, secrets: Arc<dyn SecretStore>, wake: Wake) -> Self {
        Self {
            packages,
            theme,
            uplink,
            blocked,
            newly_blocked: false,
            services,
            secrets,
            wake,
            selected: BTreeMap::new(),
            widgets: BTreeMap::new(),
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
                .chain(self.restarts.next_due())
                .chain(self.services.stores.next_write())
                .chain(self.newly_blocked.then_some(now))
                .min();
            let command = match wake {
                Some(at) => commands.recv_timeout(at.saturating_duration_since(Instant::now())),
                None => commands.recv().map_err(|_| RecvTimeoutError::Disconnected),
            };
            match command {
                Ok(HostCommand::Theme(theme)) => {
                    self.theme = theme;
                    self.background_selected(Instant::now());
                }
                Ok(HostCommand::BackgroundSelected) => self.background_selected(Instant::now()),
                Ok(HostCommand::Message(from, sent)) => self.deliver(from, &sent),
                Ok(HostCommand::Blocked(packages)) => self.blocked_on_keyboard(&packages),
                Ok(HostCommand::Keyboard(connected)) => {
                    self.keyboard = connected;
                    self.run_each(Instant::now(), |side| side.set_keyboard(connected));
                }
                Ok(HostCommand::FocusedApp(app)) => self.run_each(Instant::now(), |side| side.set_focused_app(app.as_deref())),
                Ok(HostCommand::Answered) => self.run_each(Instant::now(), HostSide::run_answers),
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => return,
            }
        }
    }

    /// Runs `step` on every host side. One that fails stops, and the others keep running.
    fn run_each(&mut self, now: Instant, step: impl Fn(&HostSide) -> Result<()>) {
        let mut failures = Vec::new();
        let mut keeps_running = |target, running: &Running| match step(&running.side) {
            Ok(()) => true,
            Err(e) => {
                failures.push((target, running.side.label.clone(), running.unpromised.clone(), e));
                false
            }
        };
        self.widgets.retain(|&number, widget| keeps_running(ScriptTarget::Widget(number), widget));
        self.selected.retain(|selected, running| keeps_running(selected.target(), running));
        for (target, label, unpromised, error) in failures {
            self.failed(target, &label, unpromised.as_ref(), &error, now);
        }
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
        };
        let Some(Running { side, unpromised, .. }) = running else { return };
        if let Err(e) = side.deliver_message(sent.message, &sent.payload) {
            eprintln!("error: {}: {e:#}", side.label);
            let unpromised = unpromised.clone();
            self.block(unpromised.as_ref(), &e);
        }
    }

    fn flush(&self) {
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
        let installed: HashMap<QualifiedId, (Rc<Deck>, SystemTime)> = match theme::installed(&self.packages) {
            Ok(installed) => installed.into_iter().map(|(id, found)| (id, (Rc::new(found.package), found.modified))).collect(),
            Err(e) => {
                eprintln!("error: module host: {e:#}");
                return false;
            }
        };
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
        changed.extend(changed_secrets(&running.secrets, &secrets));
        if changed.is_empty() {
            return;
        }
        let chosen = read_values(&label, running.side.first(), running.entry.options.iter());
        if let Err(e) = running.side.apply_options(&chosen, &secrets, Some(&changed)) {
            eprintln!("error: {label}'s options: {e:#}");
            self.block(running.unpromised.as_ref(), &e);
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
        let label = match target {
            ScriptTarget::Background => format!("background ({})", entry.package),
            ScriptTarget::Widget(number) => format!("widget {number} ({})", entry.package),
            ScriptTarget::Effect => format!("key effect ({})", entry.package),
            ScriptTarget::Controller => format!("controller ({})", entry.package),
        };
        let started = (|| -> Result<Option<(HostSide, Secrets)>> {
            let (resources, message_limit) = match target {
                ScriptTarget::Background | ScriptTarget::Effect | ScriptTarget::Controller => (Some(PackageResources::of(&package)), Some(MAX_SCRIPT_PAYLOAD_LEN)),
                ScriptTarget::Widget(_) => (Some(PackageResources::of(&package)), None),
            };
            let sources = Sources {
                label: label.clone(),
                options: package.options_script()?,
                host: package.host_script()?,
                resources,
                message_limit,
                print: None,
                messages: package.bridge_script()?,
                wake: Some(Arc::clone(&self.wake)),
                package: Some(entry.package.clone()),
            };
            let Some(side) = HostSide::start(sources, &self.services)? else { return Ok(None) };
            let secrets = read_secrets(self.secrets.as_ref(), entry.package.as_str(), side.first())?;
            side.apply_options(&read_values(&label, side.first(), entry.options.iter()), &secrets, None)?;
            side.set_keyboard(self.keyboard)?;
            Ok(Some((side, secrets)))
        })();
        match started {
            Ok(side) => {
                println!("Module host: started {label}");
                self.restarts.started(target, now);
                side.map(|(side, secrets)| Running { entry, side, unpromised, secrets })
            }
            Err(e) => {
                self.failed(target, &label, unpromised.as_ref(), &e, now);
                None
            }
        }
    }
}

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
    fn host(name: &str, scripts: &[(&str, &str)]) -> (Host, PathBuf) {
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
        let uplink = Uplink::new(|_| {}, || {}, |_, _| {}, |_| {}, |_| {});
        let blocked = BlockedPackages::open(folder.join("blocked.json"), |_| {});
        let secrets = Arc::new(glassdeck_platform::secrets::MemorySecrets::default());
        (Host::new(packages, theme, Arc::new(uplink), Arc::new(blocked), Services::new(Media::nothing(), Stores::in_memory()), secrets, Arc::new(|| {})), folder)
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
        let uplink = Uplink::new(|_| {}, || {}, |_, _| {}, |_| {}, |_| {});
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
