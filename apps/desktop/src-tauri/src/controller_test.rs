//! Runs a controller or a layer for an AI, with messages the AI gives, and says which key layers or
//! sub-layers it turns on.

mod layer;
mod names;

use std::collections::{BTreeMap, BTreeSet};
use std::rc::Rc;
use std::time::{Duration, Instant};

use anyhow::{Result, bail, ensure};
use glassdeck_luau::messages::read_messages;
use glassdeck_mcp::{ControllerStep, ControllerTest, ControllerTested, Filled, LogKind};
use glassdeck_package::{Deck, Kind, is_blank_script};
use glassdeck_widget::PackageScript;
use glassdeck_widget::controller::Controller;

use crate::check::Folders;
use crate::picture::host::RunningHost;
use crate::picture::log::Log;
use crate::picture::messages::{DueMessage, Schedule};
use crate::picture::{Outcome, Package, STEP, Studio, in_studio, internet_if};
use crate::projects::RunningApp;
use layer::TestedLayer;
use names::Names;

pub fn test_controller(asked: &ControllerTest, folders: &Folders, app: &dyn RunningApp) -> Result<ControllerTested> {
    let package = Package::find(&asked.target, &folders.library)?;
    ensure!(asked.host || !asked.internet, "only host.luau can use the internet, so ask for `host` too");
    let Outcome { made: steps, log, notes } = match package.kind {
        Kind::Controller(_) => {
            let Names { names, notes } = names::names(asked.layers.as_deref(), &folders.library, app)?;
            in_studio(folders, internet_if(asked.internet), |studio| {
                studio.notes.extend(notes);
                run_test(&package, asked, studio, |deck, studio| TestedController::start(&package, deck, names, studio))
            })?
        }
        Kind::Layer(_) => {
            ensure!(asked.layers.is_none(), "{} is a layer, and its script only reaches its own sub-layers. Leave `layers` out", package.id);
            in_studio(folders, internet_if(asked.internet), |studio| run_test(&package, asked, studio, |_, studio| TestedLayer::start(&package, studio)))?
        }
        _ => bail!("{} isn't a controller or a layer. `run` runs the scripts of other packages", package.id),
    };
    Ok(ControllerTested { steps, log, notes })
}

/// What a test sends messages to.
trait Tested {
    fn hear(&mut self, message: u16, payload: &[u8]) -> Result<()>;
    fn run(&mut self, now: Instant) -> Result<()>;
    fn host_stopped(&mut self) -> Result<()>;
    /// What is on now, if that changed since the last call
    fn take_change(&mut self) -> Option<Change>;
}

struct Change {
    on: Vec<String>,
    /// Only the dynamic sub-layers that got other keys
    filled: BTreeMap<String, Filled>,
}

struct TestedController {
    id: String,
    controller: Controller,
    stopped: bool,
    log: Log,
}

impl TestedController {
    fn start(package: &Package, deck: &Deck, names: BTreeSet<String>, studio: &Studio) -> Result<Self> {
        let id = package.id.to_string();
        let controller = Controller::start(package.installed(deck, studio.scratch)?, names, Some(studio.log.printer(&id)));
        Ok(Self { id, controller, stopped: false, log: studio.log.clone() })
    }
}

impl Tested for TestedController {
    fn hear(&mut self, message: u16, payload: &[u8]) -> Result<()> {
        self.controller.deliver_message(message, payload);
        Ok(())
    }

    fn run(&mut self, now: Instant) -> Result<()> {
        self.controller.tick(now);
        Ok(())
    }

    /// A controller goes on without its `host.luau`, as on the keyboard.
    fn host_stopped(&mut self) -> Result<()> {
        Ok(())
    }

    fn take_change(&mut self) -> Option<Change> {
        if !self.stopped && let Some(error) = self.controller.error() {
            self.log.add(&self.id, LogKind::Error, error.to_string());
            self.stopped = true;
        }
        self.controller.take_on().map(|on| Change { on: on.into_iter().collect(), filled: BTreeMap::new() })
    }
}

fn run_test<T: Tested>(package: &Package, asked: &ControllerTest, studio: &Studio, start: impl FnOnce(&Deck, &Studio) -> Result<T>) -> Result<Vec<ControllerStep>> {
    let deck = Rc::new(package.deck(studio.scratch)?);
    let bridge = read_messages(deck.bridge_script()?.as_deref()).map_err(|e| package.unbuildable(&e))?;
    let schedule = Schedule::of(&asked.messages, asked.seconds, &bridge)?;
    if asked.host && deck.host_script()?.is_none_or(|script| is_blank_script(&script)) {
        bail!("{} has no host.luau to run. Leave `host` out", package.id);
    }
    let tested = start(&deck, studio)?;
    let host = asked.host.then(|| RunningHost::start(&deck, studio));
    let message_names = bridge.0.iter().map(|message| message.name.clone()).collect();
    Test { tested, schedule, message_names, host, on: Vec::new(), steps: Vec::new() }.run()
}

struct Test<T> {
    tested: T,
    schedule: Schedule,
    /// The names of `bridge.luau`'s messages, by their number
    message_names: Vec<String>,
    /// None without one, or once it has stopped
    host: Option<RunningHost>,
    on: Vec<String>,
    steps: Vec<ControllerStep>,
}

impl<T: Tested> Test<T> {
    fn run(mut self) -> Result<Vec<ControllerStep>> {
        let first = self.tested.take_change();
        self.step(Duration::ZERO, None, first);
        let start = Instant::now();
        loop {
            let at = start.elapsed().min(self.schedule.run_for);
            while let Some(DueMessage { at, name, number, payload }) = self.schedule.next_due(at) {
                self.run_timers(start, at)?;
                self.hear(at, name, number, &payload)?;
            }
            self.run_host(at)?;
            self.run_timers(start, at)?;
            if at == self.schedule.run_for {
                return Ok(self.steps);
            }
            std::thread::sleep(STEP.min(self.schedule.run_for.saturating_sub(start.elapsed())));
        }
    }

    fn run_timers(&mut self, start: Instant, at: Duration) -> Result<()> {
        self.tested.run(start + at)?;
        self.step_if_changed(at);
        Ok(())
    }

    fn hear(&mut self, at: Duration, name: String, number: u16, payload: &[u8]) -> Result<()> {
        self.tested.hear(number, payload)?;
        let change = self.tested.take_change();
        self.step(at, Some(name), change);
        Ok(())
    }

    fn run_host(&mut self, at: Duration) -> Result<()> {
        let Some(host) = &mut self.host else { return Ok(()) };
        let sent = host.step();
        if host.has_stopped() {
            self.host = None;
            self.tested.host_stopped()?;
            self.step_if_changed(at);
        }
        for sent in sent {
            let name = self.message_names[usize::from(sent.message)].clone();
            self.hear(at, name, sent.message, &sent.payload)?;
        }
        Ok(())
    }

    fn step_if_changed(&mut self, at: Duration) {
        if let Some(change) = self.tested.take_change() {
            self.step(at, None, Some(change));
        }
    }

    fn step(&mut self, at: Duration, message: Option<String>, change: Option<Change>) {
        let at = (at.as_secs_f64() * 1000.0).round() / 1000.0;
        let filled = change.map(|Change { on, filled }| {
            self.on = on;
            filled
        });
        self.steps.push(ControllerStep { at, message, on: self.on.clone(), filled: filled.unwrap_or_default() });
    }
}
