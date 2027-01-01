//! One package's script that draws keys, and the latest look of each. The keys it sends go nowhere.

use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::Instant;

use glassdeck_mcp::LogKind;
use glassdeck_widget::caps::Face;
use glassdeck_widget::key_set::KeySet;
use glassdeck_widget::keys::{Keys, KeysScript, ShownKey};
use glassdeck_widget::layer_script::LayerScript;
use glassdeck_widget::{Installed, PackageScript, built_in_font};

use super::STEP;
use super::log::Log;

/// A key set's script or a layer's own.
pub trait ShowsKeys {
    fn show_keys(&mut self, keys: Vec<ShownKey>);
}

impl ShowsKeys for KeySet {
    fn show_keys(&mut self, keys: Vec<ShownKey>) {
        self.show(keys);
    }
}

impl ShowsKeys for LayerScript {
    fn show_keys(&mut self, keys: Vec<ShownKey>) {
        self.show(keys);
    }
}

pub struct RunningKeys<R> {
    pub id: String,
    pub script: KeysScript<R>,
    shown: Vec<ShownKey>,
    looks: BTreeMap<usize, Face>,
    last_frame: Option<Instant>,
    stopped: bool,
    log: Log,
}

impl RunningKeys<glassdeck_widget::key_set::RunningSet> {
    pub fn set(installed: Installed, log: &Log) -> Self {
        let print = log.printer(installed.package.id().as_str());
        Self::of(KeySet::start(installed, Some(print)), log)
    }
}

impl<R: AsRef<Keys> + AsMut<Keys>> RunningKeys<R>
where
    KeysScript<R>: ShowsKeys,
{
    pub fn of(script: KeysScript<R>, log: &Log) -> Self {
        let id = script.installed().package.id().to_string();
        let mut running = Self { id, script, shown: Vec::new(), looks: BTreeMap::new(), last_frame: None, stopped: false, log: log.clone() };
        running.note_error();
        running
    }

    pub fn show(&mut self, keys: Vec<ShownKey>) {
        for gone in self.shown.iter().filter(|shown| !keys.iter().any(|key| shown.goes_on_as(key))) {
            self.looks.remove(&gone.slot);
        }
        self.script.show_keys(keys.clone());
        self.shown = keys;
        self.note_error();
    }

    pub fn press(&mut self, slot: usize, down: bool) {
        self.script.press(slot, down);
        self.note_error();
    }

    /// Runs its timers and frames.
    pub fn tick(&mut self, now: Instant) {
        let since_last = self.script.wants_frame().then(|| self.last_frame.map_or(STEP, |at| now - at));
        self.last_frame = since_last.map(|_| now);
        self.script.tick(now, since_last);
        self.note_error();
    }

    pub fn draw(&mut self) {
        let drawn = self.script.draw(built_in_font());
        self.looks.extend(drawn.into_iter().map(|(shown, look)| (shown.slot, Face::Picture(Arc::new(look)))));
        drop(self.script.take_sends());
        self.note_error();
    }

    /// Called after everything that runs the script, because the package can be gone before the next step.
    pub fn note_error(&mut self) {
        if !self.stopped && let Some(error) = self.script.error() {
            self.log.add(&self.id, LogKind::Error, error.to_string());
            self.looks.clear();
            self.stopped = true;
        }
    }

    pub fn has_stopped(&self) -> bool {
        self.stopped
    }

    pub fn look(&self, slot: usize) -> Face {
        self.looks.get(&slot).cloned().unwrap_or(Face::Empty)
    }
}
