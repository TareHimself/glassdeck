//! The layers' own scripts, on the widget thread: each runs while its layer is on. One that fails turns its
//! layer off until the layer is changed or taken off, and so does a host half that fails.

use std::collections::BTreeMap;
use std::hash::{BuildHasher, RandomState};
use std::path::Path;
use std::time::{Duration, Instant, SystemTime};

use fontdue::Font;
use glassdeck_key_layers::LayerId;
use glassdeck_layout::Variant;
use glassdeck_luau::{Print, ScriptError};
use glassdeck_package::PackageType;
use glassdeck_widget::{Installed, PackageScript};
use glassdeck_widget::layer_script::LayerScript;

use super::{installed, log_stop};
use super::key_sets::send;
use super::outside::Outside;
use crate::key_caps::{LayersNow, LayersWanted, ShownScripts};

#[derive(Default)]
pub struct Layers {
    /// None until the key layers say which there are
    wanted: Option<LayersWanted>,
    /// Every applied layer that has a script
    states: BTreeMap<LayerId, State>,
    /// What the scripts have made of the running layers
    now: LayersNow,
    /// What the key caps were last told
    told: LayersNow,
    runs: Runs,
}

/// Numbers the runs from a random one, so that a message from before the keyboard restarted fits none.
struct Runs(u32);

impl Default for Runs {
    fn default() -> Self {
        Self(RandomState::new().hash_one(()) as u32)
    }
}

impl Runs {
    fn next(&mut self) -> u32 {
        self.0 = self.0.wrapping_add(1);
        self.0
    }
}

struct Run {
    /// What the host half goes by
    number: u32,
    script: LayerScript,
}

#[derive(Default)]
enum State {
    #[default]
    Off,
    Running(Box<Run>),
    Stopped(Stopped),
}

/// Why a layer that should be on isn't.
enum Stopped {
    /// Its script, which has an error
    Failed(Box<LayerScript>),
    /// Its `host.luau`. `version` is when the package it ran from was written
    HostFailed { error: String, version: SystemTime },
    NotInstalled(String),
}

impl Stopped {
    fn error(&self) -> String {
        match self {
            Self::Failed(script) => script.error().map_or_else(|| "the script stopped".to_owned(), ScriptError::headline),
            Self::HostFailed { error, .. } => ScriptError::from_text(error).headline(),
            Self::NotInstalled(error) => error.clone(),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Stage {
    Off,
    Running,
    Stopped,
}

/// Every move there is. From Stopped, only a changed or removed layer leads back to Off.
const MOVES: [(Stage, Stage); 5] =
    [(Stage::Off, Stage::Running), (Stage::Off, Stage::Stopped), (Stage::Running, Stage::Off), (Stage::Running, Stage::Stopped), (Stage::Stopped, Stage::Off)];

impl State {
    fn stage(&self) -> Stage {
        match self {
            Self::Off => Stage::Off,
            Self::Running(_) => Stage::Running,
            Self::Stopped(_) => Stage::Stopped,
        }
    }

    /// Makes every move: `next` turns the state it's in into the one it goes to.
    fn change(&mut self, next: impl FnOnce(Self) -> Self) {
        let from = self.stage();
        *self = next(std::mem::take(self));
        let to = self.stage();
        debug_assert!(MOVES.contains(&(from, to)), "a layer can't go from {from:?} to {to:?}");
    }

    fn running(&mut self) -> Option<&mut Run> {
        if let Self::Running(run) = self { Some(run) } else { None }
    }

    fn script(&mut self) -> Option<&mut LayerScript> {
        match self {
            Self::Running(run) => Some(&mut run.script),
            Self::Stopped(Stopped::Failed(script)) => Some(script),
            Self::Off | Self::Stopped(Stopped::HostFailed { .. } | Stopped::NotInstalled(_)) => None,
        }
    }

    /// When the package it started or failed with was written.
    fn version(&self) -> Option<SystemTime> {
        match self {
            Self::Running(run) => Some(run.script.installed().modified),
            Self::Stopped(Stopped::Failed(script)) => Some(script.installed().modified),
            Self::Stopped(Stopped::HostFailed { version, .. }) => Some(*version),
            Self::Off | Self::Stopped(Stopped::NotInstalled(_)) => None,
        }
    }
}

impl Layers {
    /// Starts the scripts of the layers that came on, and stops those of the layers that went off or away.
    pub fn want(&mut self, wanted: LayersWanted, packages: &Path, outside: &dyn Outside) {
        self.stop_failed(outside);
        let gone: Vec<LayerId> = self.states.keys().filter(|layer| !wanted.on.contains_key(*layer)).cloned().collect();
        for layer in gone {
            self.turn_off(&layer, outside);
            self.states.remove(&layer);
        }
        for (layer, on) in &wanted.on {
            let running = matches!(self.states.entry(layer.clone()).or_default(), State::Running(_));
            if running && !on {
                self.turn_off(layer, outside);
            }
        }
        self.now.turn = wanted.turn;
        self.wanted = Some(wanted);
        self.start_wanted(packages, outside);
    }

    /// Starts the layers again whose package was installed or replaced since they started or failed.
    pub fn reload(&mut self, packages: &Path, outside: &dyn Outside) {
        self.stop_failed(outside);
        let changed = |(layer, state): &(&LayerId, &State)| !matches!(state, State::Off) && installed::modified(&layer.0, packages) != state.version();
        let changed: Vec<LayerId> = self.states.iter().filter(changed).map(|(layer, _)| layer.clone()).collect();
        for layer in &changed {
            self.turn_off(layer, outside);
        }
        if !changed.is_empty() {
            // The keys a script had are taken off first, so the ones it makes now are shown to it anew.
            self.tell(outside);
        }
        self.start_wanted(packages, outside);
    }

    fn start_wanted(&mut self, packages: &Path, outside: &dyn Outside) {
        let Some(wanted) = &self.wanted else { return };
        for (layer, _) in wanted.on.iter().filter(|(_, on)| **on) {
            let state = self.states.entry(layer.clone()).or_default();
            if matches!(state, State::Off) {
                let number = self.runs.next();
                state.change(|_| start(layer, number, wanted.keyboard, packages, outside));
            }
        }
    }

    fn turn_off(&mut self, layer: &LayerId, outside: &dyn Outside) {
        let Some(state) = self.states.get_mut(layer).filter(|state| !matches!(state, State::Off)) else { return };
        if let Some(script) = state.script() {
            log_stop(script, outside);
        }
        state.change(|state| {
            if let State::Running(run) = state {
                unload(layer, run.script, outside);
            }
            State::Off
        });
    }

    /// A message from the host half of a run, which may have ended since.
    pub fn message(&mut self, run: u32, message: u16, payload: &[u8]) {
        if let Some(running) = self.states.values_mut().filter_map(State::running).find(|running| running.number == run) {
            running.script.deliver_message(message, payload);
        }
    }

    /// The host half of a run failed, so its layer goes off. The host has logged why.
    pub fn host_failed(&mut self, run: u32, error: String, outside: &dyn Outside) {
        let Some((layer, state)) = self
            .states
            .iter_mut()
            .find(|(_, state)| matches!(state, State::Running(running) if running.number == run))
        else { return };
        state.change(|state| match state {
            State::Running(running) => {
                let version = running.script.installed().modified;
                unload(layer, running.script, outside);
                State::Stopped(Stopped::HostFailed { error, version })
            }
            other => other,
        });
    }

    /// The layers' own keys that show now.
    pub fn show(&mut self, shown: &ShownScripts, outside: &dyn Outside) {
        for (layer, script) in running(&mut self.states) {
            let dropped = script.show(shown.get(&layer.0).cloned().unwrap_or_default());
            outside.script_log(&layer.0).dropped_options(&dropped);
        }
    }

    pub fn press(&mut self, layer: &str, slot: usize, down: bool) {
        if let Some((_, script)) = running(&mut self.states).find(|(id, _)| id.0 == layer) {
            script.press(slot, down);
        }
    }

    pub fn tick(&mut self, now: Instant, frame_dt: Option<Duration>) {
        for (_, script) in running(&mut self.states) {
            script.tick(now, frame_dt);
        }
    }

    pub fn next_timer(&self) -> Option<Instant> {
        self.running().filter_map(LayerScript::next_timer).min()
    }

    pub fn wants_frame(&self) -> bool {
        self.running().any(LayerScript::wants_frame)
    }

    fn running(&self) -> impl Iterator<Item = &LayerScript> {
        self.states.values().filter_map(|state| if let State::Running(run) = state { Some(&run.script) } else { None })
    }

    pub fn scripts(&mut self) -> impl Iterator<Item = &mut dyn PackageScript> {
        self.states.values_mut().filter_map(State::script).map(|script| script as &mut dyn PackageScript)
    }

    /// Tells the key caps what the scripts did to their layers, then puts what their keys drew on the caps
    /// and sends what they pressed. A layer whose script failed since the last time goes off.
    pub fn publish(&mut self, font: &Font, outside: &dyn Outside) {
        let drawn: Vec<_> = running(&mut self.states).map(|(layer, script)| (layer.0.clone(), script.draw(font))).collect();
        self.stop_failed(outside);
        self.tell(outside);
        for (layer, keys) in drawn {
            for (key, picture) in keys {
                outside.key_drawn(&layer, &key, picture);
            }
        }
        send(running(&mut self.states).flat_map(|(_, script)| script.take_sends()).collect(), outside);
    }

    fn stop_failed(&mut self, outside: &dyn Outside) {
        for state in self.states.values_mut() {
            if let State::Running(run) = state
                && run.script.error().is_some()
            {
                send(run.script.take_sends(), outside);
                state.change(|state| match state {
                    State::Running(run) => State::Stopped(Stopped::Failed(Box::new(run.script))),
                    other => other,
                });
            }
        }
    }

    fn tell(&mut self, outside: &dyn Outside) {
        self.now.running.retain(|layer, _| matches!(self.states.get(layer), Some(State::Running(_))));
        for (layer, script) in running(&mut self.states) {
            if let Some(sub_layers) = script.take_sub_layers() {
                self.now.running.insert(layer.clone(), sub_layers);
            }
        }
        self.now.runs = self.states.iter().filter_map(|(layer, state)| if let State::Running(run) = state { Some((layer.clone(), run.number)) } else { None }).collect();
        self.now.stopped = self.states.iter().filter_map(|(layer, state)| if let State::Stopped(why) = state { Some((layer.clone(), why.error())) } else { None }).collect();
        if self.now != self.told {
            self.told = self.now.clone();
            outside.layers_now(self.now.clone());
        }
    }
}

fn running(states: &mut BTreeMap<LayerId, State>) -> impl Iterator<Item = (&LayerId, &mut LayerScript)> {
    states.iter_mut().filter_map(|(layer, state)| Some((layer, &mut state.running()?.script)))
}

fn unload(layer: &LayerId, script: LayerScript, outside: &dyn Outside) {
    let left = script.unload();
    if let Some(error) = left.error {
        outside.script_log(&layer.0).stopped(error.to_string());
    }
    send(left.sends, outside);
}

/// Running, or Stopped if it can't start.
fn start(layer: &LayerId, number: u32, keyboard: Variant, packages: &Path, outside: &dyn Outside) -> State {
    let installed = match installed::open(&layer.0, PackageType::Layer, packages) {
        Ok(installed) => installed,
        Err(e) => {
            let error = format!("{e:#}");
            outside.script_log(&layer.0).stopped(error.clone());
            return State::Stopped(Stopped::NotInstalled(error));
        }
    };
    let script = match outside.blocked_error(&installed.package) {
        Some(error) => LayerScript::blocked(installed, &error),
        None => start_logged(installed, keyboard, outside.script_log(&layer.0).printer()),
    };
    if script.error().is_some() { State::Stopped(Stopped::Failed(Box::new(script))) } else { State::Running(Box::new(Run { number, script })) }
}

fn start_logged(installed: Installed, keyboard: Variant, print: Print) -> LayerScript {
    let began = Instant::now();
    let script = LayerScript::start(installed, keyboard, print);
    if let Some(memory) = script.used_memory() {
        println!("{}: started in {:.2} ms, VM {} KB", script.installed().package.id(), began.elapsed().as_secs_f64() * 1000.0, memory / 1024);
    }
    script
}

#[cfg(test)]
mod tests;
