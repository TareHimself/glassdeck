//! The rest of the receiver, as the scripts' thread reaches it. Everything a widget, key set or
//! controller script does outside its own thread goes through `Outside`, so the scripts can run
//! somewhere that has none of the receiver's own rights.

use std::collections::BTreeSet;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use glassdeck_key_layers::SetId;
use glassdeck_layout::usage::SendUsage;
use glassdeck_luau::placement::PlacedWidget;
use glassdeck_package::{Board, Unpromised};
use glassdeck_proto::ScriptTarget;
use glassdeck_scanner_proto::serial::{SendKey, SentKey};
use glassdeck_widget::keys::{KeySend, ShownKey};
use resvg::tiny_skia::Pixmap;

use super::{Change, Changes, write_layout};
use crate::blocked::BlockedPackages;
use crate::key_caps::{KeyCaps, LayersNow};
use crate::layers_running::LayersRunning;
use crate::scanner_out::ScannerOut;
use crate::script_log::{PackageLog, ScriptLog};
use crate::upstream::Upstream;

pub trait Outside {
    /// A widget's new look on the key layer, or its layer taken down.
    fn put(&self, change: Change);
    /// A message from a script to its host half.
    fn script_message(&self, from: ScriptTarget, message: u16, payload: Vec<u8>);
    /// Where a package's scripts print, and why they stopped goes.
    fn script_log(&self, package: &str) -> PackageLog;
    /// Why `package` isn't run, if it's blocked.
    fn blocked_error(&self, package: &Board) -> Option<String>;
    /// Blocks a package that crashed. Returns whether it wasn't blocked already.
    fn crashed(&self, package: &Unpromised, error: &str) -> bool;
    /// What a key drew, for its cap. `package` is whose script drew it.
    fn key_drawn(&self, package: &str, key: &ShownKey, picture: Pixmap);
    /// The Controlled layers the controller has on.
    fn controlled(&self, on: BTreeSet<String>);
    /// The shown key sets whose script isn't running.
    fn key_sets_stopped(&self, sets: BTreeSet<SetId>);
    /// How the layers' own scripts are doing.
    fn layers_now(&self, now: LayersNow);
    /// A key a script asked the PC to get.
    fn send_key(&self, send: KeySend);
    /// The host's new widget layout, to run again after a restart.
    fn remember_layout(&self, layout: &[PlacedWidget]);
}

/// The receiver itself, for scripts that run in its own process.
pub struct ReceiverSide {
    pub changes: Arc<Changes>,
    pub upstream: Arc<Upstream>,
    pub blocked: Arc<BlockedPackages>,
    pub caps: Arc<Mutex<KeyCaps>>,
    pub scanner: Arc<ScannerOut>,
    pub script_log: Arc<ScriptLog>,
    pub layers: Arc<LayersRunning>,
    pub state: PathBuf,
}

impl Outside for ReceiverSide {
    fn put(&self, change: Change) {
        self.changes.put(change);
    }

    fn script_message(&self, from: ScriptTarget, message: u16, payload: Vec<u8>) {
        self.upstream.script_message(from, message, payload);
    }

    fn script_log(&self, package: &str) -> PackageLog {
        self.script_log.of(package)
    }

    fn blocked_error(&self, package: &Board) -> Option<String> {
        self.blocked.error(package)
    }

    fn crashed(&self, package: &Unpromised, error: &str) -> bool {
        self.blocked.crashed(package, error)
    }

    fn key_drawn(&self, package: &str, key: &ShownKey, picture: Pixmap) {
        self.caps.lock().expect("key caps poisoned").scripted_drawn(package, key, picture);
    }

    fn controlled(&self, on: BTreeSet<String>) {
        self.caps.lock().expect("key caps poisoned").set_controlled(on);
    }

    fn key_sets_stopped(&self, sets: BTreeSet<SetId>) {
        self.caps.lock().expect("key caps poisoned").set_stopped(sets);
    }

    fn layers_now(&self, now: LayersNow) {
        self.layers.tell(&now.runs, &now.stopped);
        self.caps.lock().expect("key caps poisoned").set_layers_now(now);
    }

    fn send_key(&self, KeySend { usage, down }: KeySend) {
        let key = match usage {
            SendUsage::Key(key) => SentKey::Keyboard(key),
            SendUsage::Consumer(usage) => SentKey::Consumer(usage),
        };
        if let Err(e) = self.scanner.send(SendKey { key, down }) {
            eprintln!("error: {e:#}");
        }
    }

    fn remember_layout(&self, layout: &[PlacedWidget]) {
        if let Err(e) = write_layout(&self.state, layout) {
            eprintln!("error: saving the widget layout: {e:#}");
        }
    }
}

#[cfg(test)]
impl ReceiverSide {
    /// With nothing blocked and no host, keeping its state in `folder`.
    pub fn for_tests(changes: Arc<Changes>, caps: Arc<Mutex<KeyCaps>>, scanner: Arc<ScannerOut>, folder: &std::path::Path) -> Self {
        let upstream: Arc<Upstream> = Arc::default();
        let blocked = Arc::new(BlockedPackages::open(folder, Arc::clone(&upstream)));
        let layers = Arc::new(LayersRunning::new(Arc::clone(&upstream)));
        Self { changes, upstream, layers, blocked, caps, scanner, script_log: Arc::default(), state: folder.to_owned() }
    }
}
