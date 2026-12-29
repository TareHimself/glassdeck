//! Runs a controller for an AI, with messages the AI gives, and says which key layers it turns on.

mod asked;

use std::collections::BTreeSet;
use std::rc::Rc;
use std::time::{Duration, Instant};

use anyhow::{Result, bail, ensure};
use glassdeck_host::{HostSide, Services};
use glassdeck_luau::messages::read_messages;
use glassdeck_mcp::{ControllerStep, ControllerTest, ControllerTested, LogKind};
use glassdeck_package::Kind;
use glassdeck_proto::compositor::MAX_SCRIPT_PAYLOAD_LEN;
use glassdeck_widget::PackageScript;
use glassdeck_widget::controller::Controller;

use crate::check::Folders;
use crate::host_half::{HostStart, host_does, run_host, start_host};
use crate::picture::log::Log;
use crate::picture::request::Package;
use crate::picture::{Outcome, STEP, Studio, in_studio, internet_if};
use crate::projects::RunningApp;
use asked::{DueMessage, Names, Schedule};

pub fn test_controller(asked: &ControllerTest, folders: &Folders, app: &dyn RunningApp) -> Result<ControllerTested> {
    let package = Package::find(&asked.target, &folders.library)?;
    ensure!(matches!(package.kind, Kind::Controller(_)), "{} isn't a controller. `run` runs the scripts of other packages", package.id);
    ensure!(asked.host || !asked.internet, "only host.luau can use the internet, so ask for `host` too");
    let Names { names, notes } = asked::names(asked.layers.as_deref(), &folders.library, app)?;
    let Outcome { made: steps, log, notes } = in_studio(folders, internet_if(asked.internet), |studio| {
        studio.notes.extend(notes);
        Test::start(&package, names, asked, studio)?.run(studio)
    })?;
    Ok(ControllerTested { steps, log, notes })
}

struct Test {
    id: String,
    controller: Controller,
    schedule: Schedule,
    /// The names of `bridge.luau`'s messages, by their number
    message_names: Vec<String>,
    host: Option<Host>,
    on: BTreeSet<String>,
    steps: Vec<ControllerStep>,
    stopped: bool,
    log: Log,
}

/// The controller's own `host.luau`, and the app in front that it last heard of.
struct Host {
    side: Option<HostSide>,
    focused_app: Option<String>,
}

impl Test {
    fn start(package: &Package, names: BTreeSet<String>, asked: &ControllerTest, studio: &Studio) -> Result<Self> {
        let (id, log) = (package.id.to_string(), studio.log.clone());
        let deck = Rc::new(package.deck(studio.scratch)?);
        let bridge = read_messages(deck.bridge_script()?.as_deref()).map_err(|e| package.unbuildable(&e))?;
        let schedule = Schedule::of(&asked.messages, asked.seconds, &bridge)?;
        let installed = package.installed(&deck, studio.scratch)?;
        let host = if asked.host {
            if deck.host_script()?.is_none() {
                bail!("{id} has no host.luau to run. Leave `host` out");
            }
            let services = Services::silent(studio.internet);
            let options = serde_json::Map::new();
            let start = HostStart { services: &services, message_limit: Some(MAX_SCRIPT_PAYLOAD_LEN), print: log.printer(&id), wake: None, options: &options };
            let side = start_host(&deck, start).unwrap_or_else(|e| {
                log.error(&id, &e.context("host.luau didn't start"));
                None
            });
            Some(Host { side, focused_app: glassdeck_platform::focused_app()? })
        } else {
            None
        };
        let controller = Controller::start(installed, names, Some(log.printer(&id)));
        let message_names = bridge.0.iter().map(|message| message.name.clone()).collect();
        Ok(Self { id, controller, schedule, message_names, host, on: BTreeSet::new(), steps: Vec::new(), stopped: false, log })
    }

    fn run(mut self, studio: &mut Studio) -> Result<Vec<ControllerStep>> {
        self.follow();
        self.step(Duration::ZERO, None);
        let start = Instant::now();
        loop {
            let at = start.elapsed().min(self.schedule.run_for);
            while let Some(DueMessage { at, name, number, payload }) = self.schedule.next_due(at) {
                self.run_timers(start, at);
                self.hear(at, name, number, &payload);
            }
            self.run_host(at, studio);
            self.run_timers(start, at);
            if at == self.schedule.run_for {
                return Ok(self.steps);
            }
            std::thread::sleep(STEP.min(self.schedule.run_for.saturating_sub(start.elapsed())));
        }
    }

    fn run_timers(&mut self, start: Instant, at: Duration) {
        self.controller.tick(start + at);
        if self.follow() {
            self.step(at, None);
        }
    }

    fn hear(&mut self, at: Duration, name: String, number: u16, payload: &[u8]) {
        self.controller.deliver_message(number, payload);
        self.follow();
        self.step(at, Some(name));
    }

    /// Gives the controller what `host.luau` sent it.
    fn run_host(&mut self, at: Duration, studio: &mut Studio) {
        let Some(host) = &mut self.host else { return };
        let (id, log) = (&self.id, &self.log);
        let failed = |text| log.add(id, LogKind::Error, text);
        match glassdeck_platform::focused_app() {
            Ok(app) if app != host.focused_app => {
                host_does(&mut host.side, &failed, |side| side.set_focused_app(app.as_deref()));
                host.focused_app = app;
            }
            Ok(_) => {}
            Err(e) => studio.note_once(format!("the test missed a change of the app in front: {e:#}")),
        }
        run_host(&mut host.side, &failed);
        for sent in host.side.as_ref().map(HostSide::take_messages).unwrap_or_default() {
            let name = self.message_names[usize::from(sent.message)].clone();
            self.hear(at, name, sent.message, &sent.payload);
        }
    }

    /// Follows which layers are on, and says whether that changed.
    fn follow(&mut self) -> bool {
        if !self.stopped && let Some(error) = self.controller.error() {
            self.log.add(&self.id, LogKind::Error, error.to_owned());
            self.stopped = true;
        }
        let Some(on) = self.controller.take_on() else { return false };
        self.on = on;
        true
    }

    fn step(&mut self, at: Duration, message: Option<String>) {
        let at = (at.as_secs_f64() * 1000.0).round() / 1000.0;
        self.steps.push(ControllerStep { at, message, on: self.on.iter().cloned().collect() });
    }
}
