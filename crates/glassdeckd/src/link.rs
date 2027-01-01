//! The Link's calls. Each keeps its own kind of data's rules, such as a widget's newest value replacing
//! its unsent one. One thread owns the session with the keyboard, reconnects when it ends, and sends
//! control messages first, then the stream, then widget data and files in the gaps.

mod feed;

use std::collections::{BTreeMap, VecDeque};
use std::fmt;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::thread;
use std::time::{Duration, Instant};

use std::fs::File;
use std::io::Read;
use std::path::Path;
use std::sync::mpsc;

use anyhow::{Context, Result, anyhow, bail};
use glassdeck_api::KeyboardLink;
use glassdeck_capture::link::{IncompatibleReceiver, Link, Throttled, connect_tcp};
use glassdeck_luau::messages::Sent;
use glassdeck_platform::preferences::{Locale, Temperature};
use glassdeck_proto::connection::Connection;
use glassdeck_proto::{BlockedPackage, CanvasFrame, FileTarget, LineText, ScriptKind, Message, Mode, PutFile, RunsOn, RunningLayer, ScriptLog, ScriptTarget, StoppedLayer, StreamInfo, VERSION, WidgetSlot};

pub use feed::LinkFeed;

use crate::config::KeyboardAddress;
use crate::error::keyboard_refused;
use crate::system::time_of_day;
use crate::usb_link;

/// Realistic USB 2.0 bulk throughput, what the TCP stand-in is throttled to by default.
pub const USB2_PRACTICAL_BYTES_PER_SEC: u64 = 35_000_000;
/// Stream messages waiting for the Link before the source is made to wait.
const QUEUED_STREAM_MESSAGES: usize = 4;
/// For a monitor's stream, which skips frames instead of waiting. Enough for the clock check as it starts.
const QUEUED_MONITOR_MESSAGES: usize = 16;
/// Small enough that a piece never holds up the next video frame for long.
const PIECE_BYTES: u64 = 256 * 1024;
/// How often the keyboard is asked whether it's still there. USB doesn't say when it ends a session.
const CHECK_EVERY: Duration = Duration::from_secs(5);
const CHECK_ANSWER: Duration = Duration::from_secs(10);
const FIRST_BACKOFF: Duration = Duration::from_secs(1);
/// Windows may still be setting up the keyboard's USB function when it says it's plugged in.
const PLUGGED_IN_BACKOFF: Duration = Duration::from_millis(250);
const MAX_BACKOFF: Duration = Duration::from_secs(10);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LinkState {
    Disconnected { retry_at: Instant, backoff: Duration },
    Connecting { backoff: Duration },
    Connected,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LinkEvent {
    RetryDue,
    PluggedIn,
    Connected,
    ConnectFailed,
    Lost,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LinkEffect {
    /// Re-send the background selection and every widget's latest value, and tell the source runner
    Resend,
    /// Drop queued messages and refuse the stream until the Link is back
    DropQueued,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BadMove(LinkState, LinkEvent);

impl fmt::Display for BadMove {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "the Link can't go from {:?} on {:?}", self.0, self.1)
    }
}

impl std::error::Error for BadMove {}

/// Every move between Link states goes through here; the test walks the full table.
pub fn step(state: LinkState, event: LinkEvent, now: Instant) -> Result<(LinkState, Vec<LinkEffect>), BadMove> {
    use LinkState::{Connected, Connecting, Disconnected};
    Ok(match (state, event) {
        (Disconnected { backoff, .. }, LinkEvent::RetryDue) => (Connecting { backoff }, vec![]),
        (Disconnected { .. }, LinkEvent::PluggedIn) => (Connecting { backoff: PLUGGED_IN_BACKOFF }, vec![]),
        (Connecting { .. }, LinkEvent::Connected) => (Connected, vec![LinkEffect::Resend]),
        (Connecting { backoff }, LinkEvent::ConnectFailed) => {
            (Disconnected { retry_at: now + backoff, backoff: (backoff * 2).min(MAX_BACKOFF) }, vec![])
        }
        (Connected, LinkEvent::Lost) => {
            (Disconnected { retry_at: now + FIRST_BACKOFF, backoff: FIRST_BACKOFF * 2 }, vec![LinkEffect::DropQueued])
        }
        _ => return Err(BadMove(state, event)),
    })
}

/// The stream was refused because the keyboard isn't connected.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LinkDown;

impl fmt::Display for LinkDown {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "the keyboard isn't connected")
    }
}

impl std::error::Error for LinkDown {}

/// The connection a stream started on. A later connection never saw the stream's StreamStart, so the
/// stream's messages are refused there as if the Link were down.
#[derive(Debug, Default)]
pub struct StreamSession(Option<u64>);

/// What waits for the Link. Everyone else hands messages to it; only the Link thread sends.
pub struct Uplink {
    queues: Mutex<Queues>,
    changed: Condvar,
    /// Told of everything the rest of glassdeckd follows
    on_heard: Box<dyn Fn(Heard) + Send + Sync>,
}

/// What the Link hears that the rest of glassdeckd follows.
#[derive(Debug, PartialEq)]
pub enum Heard {
    /// Whether glassdeckd can talk to the keyboard changed
    Link(KeyboardLink),
    /// The keyboard said what it holds, after each connect
    Inventory,
    /// A message a keyboard script sent its host half
    ScriptMessage(ScriptTarget, Sent),
    /// What the keyboard has blocked, on connect and when that changes
    Blocked(Vec<BlockedPackage>),
    /// What the keyboard's scripts printed
    ScriptLog(ScriptLog),
    /// A frame of the canvas the host draws, from its script on the keyboard
    CanvasFrame(CanvasFrame),
    /// The layers whose scripts run, and those whose script failed, on connect and when that changes
    Layers { running: Vec<RunningLayer>, stopped: Vec<StoppedLayer> },
}

/// Each key's latest value, kept after it's sent so a reconnect brings the keyboard up to date. A new
/// value replaces one that hasn't been sent yet, and one the keyboard already has isn't sent again.
struct LatestWins<K> {
    kept: BTreeMap<K, Kept>,
}

struct Kept {
    value: Vec<u8>,
    unsent: bool,
}

impl<K> Default for LatestWins<K> {
    fn default() -> Self {
        Self { kept: BTreeMap::new() }
    }
}

impl<K: Ord + Clone> LatestWins<K> {
    fn put(&mut self, key: K, value: Vec<u8>) {
        if self.kept.get(&key).is_some_and(|kept| kept.value == value) {
            return;
        }
        self.kept.insert(key, Kept { value, unsent: true });
    }

    /// The first unsent value by key, which then counts as sent.
    fn take_next(&mut self) -> Option<(K, Vec<u8>)> {
        let (key, kept) = self.kept.iter_mut().find(|(_, kept)| kept.unsent)?;
        kept.unsent = false;
        Some((key.clone(), kept.value.clone()))
    }

    fn resend_all(&mut self) {
        self.resend_where(|_| true);
    }

    fn resend_where(&mut self, resend: impl Fn(&K) -> bool) {
        for (key, kept) in &mut self.kept {
            kept.unsent |= resend(key);
        }
    }

    fn forget_where(&mut self, forget: impl Fn(&K) -> bool) {
        self.kept.retain(|key, _| !forget(key));
    }

    /// Takes every unsent value whose key passes `which`, in key order.
    #[cfg(test)]
    fn take_unsent_where(&mut self, which: impl Fn(&K) -> bool) -> Vec<(K, Vec<u8>)> {
        self.kept.iter_mut().filter(|(key, kept)| kept.unsent && which(key)).map(|(key, kept)| {
            kept.unsent = false;
            (key.clone(), kept.value.clone())
        }).collect()
    }
}

/// The scripts a theme picks one each of. The background's and key effect's host halves' data goes to
/// the keyboard in messages of its own; a controller has none.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Selected {
    Background,
    Effect,
    Controller,
}

impl Selected {
    pub fn target(self) -> ScriptTarget {
        match self {
            Selected::Background => ScriptTarget::Background,
            Selected::Effect => ScriptTarget::Effect,
            Selected::Controller => ScriptTarget::Controller,
        }
    }
}

/// What the keyboard is told about the key effect.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
enum EffectChoice {
    /// No theme has chosen one yet, so the keyboard keeps its own.
    #[default]
    Unchosen,
    NoEffect,
    Effect(String),
}

impl EffectChoice {
    fn of(name: Option<String>) -> Self {
        match name {
            Some(name) => Self::Effect(name),
            None => Self::NoEffect,
        }
    }

    fn message(&self) -> Option<Message> {
        match self {
            Self::Unchosen => None,
            Self::NoEffect => Some(Message::SelectEffect { name: None }),
            Self::Effect(name) => Some(Message::SelectEffect { name: Some(name.clone()) }),
        }
    }
}

#[derive(Default)]
struct Queues {
    link: KeyboardLink,
    /// Counts connections, for `StreamSession`
    connection: u64,
    control: VecDeque<Message>,
    stream: VecDeque<Message>,
    /// Each widget's latest data from its host half
    widget_data: LatestWins<u16>,
    /// Each widget's latest live resources by name. Empty means removed.
    resources: LatestWins<(u16, String)>,
    /// The blocked packages, kept like `background` for a reconnect
    blocked: Vec<BlockedPackage>,
    /// The background's name and where it's drawn, once a theme has chosen one, kept for a reconnect
    background: Option<(String, RunsOn)>,
    /// The widget layout, kept like `background` for a reconnect
    widgets: Option<Vec<WidgetSlot>>,
    /// The key layers as `SetKeyLayers` carries them, kept like `background` for a reconnect
    key_layers: Option<Vec<u8>>,
    /// The PC's regional settings, once glassdeckd has read them, kept like `background` for a reconnect
    locale: Option<Message>,
    /// Kept like `background` for a reconnect
    effect: EffectChoice,
    /// What the keyboard holds, by file name, as it said on connecting and as uploads and removals since changed it
    inventory: Option<BTreeMap<String, u64>>,
    stopped_layers: Vec<StoppedLayer>,
    /// The selected background's and key effect's latest data from their host halves
    selected_data: LatestWins<Selected>,
    /// Each script's latest value of each `KeyboardState`
    script_states: LatestWins<(ScriptTarget, u16)>,
    /// `KeyboardEvent`s in the order sent; dropped while the Link is down, since an event is only news once.
    script_events: VecDeque<(ScriptTarget, u16, Vec<u8>)>,
    uploads: VecDeque<Upload>,
    /// Fully sent files, oldest first, which is the order the keyboard answers them in.
    awaiting: VecDeque<Waiter>,
}

impl Queues {
    fn connected(&self) -> bool {
        self.link == KeyboardLink::Connected
    }

    /// Whether `stream` may send now, which pins it to this connection if it hasn't sent yet.
    fn admit(&self, stream: &mut StreamSession) -> Result<(), LinkDown> {
        if !self.connected() {
            return Err(LinkDown);
        }
        match *stream.0.get_or_insert(self.connection) == self.connection {
            true => Ok(()),
            false => Err(LinkDown),
        }
    }

    fn forget_script(&mut self, to: ScriptTarget) {
        self.script_states.forget_where(|(owner, _)| *owner == to);
        self.script_events.retain(|(owner, _, _)| *owner != to);
    }

    fn forget_selected(&mut self, selected: Selected) {
        self.selected_data.forget_where(|data| *data == selected);
        self.forget_script(selected.target());
    }

    /// Control first, then the stream, then widget data, then file pieces, so each only uses the gaps
    /// the ones before it leave.
    fn take_next(&mut self) -> Option<Outgoing> {
        if let Some(message) = self.control.pop_front() {
            return Some(Outgoing::Control(message));
        }
        if let Some(message) = self.stream.pop_front() {
            return Some(Outgoing::Stream(message));
        }
        if let Some((selected, payload)) = self.selected_data.take_next() {
            return Some(Outgoing::SelectedData(selected, payload));
        }
        if let Some((instance, payload)) = self.widget_data.take_next() {
            return Some(Outgoing::WidgetData { instance, payload });
        }
        if let Some(((instance, name), data)) = self.resources.take_next() {
            return Some(Outgoing::WidgetResource { instance, name, data });
        }
        if let Some((to, message, payload)) = self.script_events.pop_front() {
            return Some(Outgoing::ScriptMessage { to, sent: Sent { message, kind: ScriptKind::KeyboardEvent, payload } });
        }
        if let Some(((to, message), payload)) = self.script_states.take_next() {
            return Some(Outgoing::ScriptMessage { to, sent: Sent { message, kind: ScriptKind::KeyboardState, payload } });
        }
        self.uploads.pop_front().map(Outgoing::Put)
    }
}

enum Next {
    Send(Outgoing),
    /// There was nothing to send in time.
    Quiet,
    /// The session can't be read any more.
    Ended,
}

enum Outgoing {
    Control(Message),
    Stream(Message),
    WidgetData { instance: u16, payload: Vec<u8> },
    WidgetResource { instance: u16, name: String, data: Vec<u8> },
    SelectedData(Selected, Vec<u8>),
    ScriptMessage { to: ScriptTarget, sent: Sent },
    Put(Upload),
}

/// The room in the Link's queue for a monitor's stream.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Room {
    Empty,
    Some,
    Full,
}

/// Whoever asked for an upload, waiting for how it went.
struct Waiter {
    target: FileTarget,
    answer: mpsc::Sender<Result<()>>,
}

impl Waiter {
    /// They may have stopped waiting, which is fine.
    fn finish(self, result: Result<()>) {
        let _ = self.answer.send(result);
    }
}

/// A file on its way to the keyboard, sent a piece at a time in the gaps the stream and widgets leave.
pub struct Upload {
    file: File,
    total: u64,
    sent: u64,
    waiter: Waiter,
}

impl Upload {
    fn next_piece(&mut self) -> Result<PutFile> {
        let len = (self.total - self.sent).min(PIECE_BYTES);
        let mut data = vec![0; len as usize];
        self.file.read_exact(&mut data).with_context(|| format!("reading {}", self.waiter.target))?;
        let piece = PutFile { target: self.waiter.target.clone(), offset: self.sent, total: self.total, data };
        self.sent += len;
        Ok(piece)
    }
}

impl Uplink {
    pub fn new(on_heard: impl Fn(Heard) + Send + Sync + 'static) -> Self {
        Self { queues: Mutex::new(Queues::default()), changed: Condvar::new(), on_heard: Box::new(on_heard) }
    }

    /// The layers that are off because their script failed; none until the keyboard says, after each connect.
    pub fn stopped_layers(&self) -> Vec<StoppedLayer> {
        self.lock().stopped_layers.clone()
    }

    /// What the keyboard holds, by file name and digest; `None` until it has said, after each connect.
    pub fn inventory(&self) -> Option<BTreeMap<String, u64>> {
        self.lock().inventory.clone()
    }

    /// The keyboard installed `name`, whose digest is `digest`.
    pub fn record_installed(&self, name: String, digest: u64) {
        if let Some(inventory) = self.lock().inventory.as_mut() {
            inventory.insert(name, digest);
        }
    }

    /// Asks the keyboard to delete packages, and stops counting them as held.
    pub fn remove_packages(&self, names: Vec<String>) {
        let mut queues = self.lock();
        if let Some(inventory) = queues.inventory.as_mut() {
            for name in &names {
                inventory.remove(name);
            }
        }
        if queues.connected() {
            queues.control.push_back(Message::RemovePackages { names });
        }
        self.changed.notify_all();
    }

    pub fn link(&self) -> KeyboardLink {
        self.lock().link.clone()
    }

    /// Why the last connection attempt failed; reports whether that changed anything.
    fn report_not_connected(&self, link: KeyboardLink) -> bool {
        let mut queues = self.lock();
        if queues.connected() || queues.link == link {
            return false;
        }
        queues.link = link.clone();
        drop(queues);
        (self.on_heard)(Heard::Link(link));
        true
    }

    /// The packages the keyboard doesn't run; sent now if connected, and on every reconnect before
    /// anything that could run one.
    pub fn set_blocked(&self, packages: Vec<BlockedPackage>) {
        let mut queues = self.lock();
        if queues.connected() {
            queues.control.push_back(Message::Blocked { packages: packages.clone() });
        }
        queues.blocked = packages;
        self.changed.notify_all();
    }

    pub fn select_background(&self, name: String, runs_on: RunsOn) {
        let mut queues = self.lock();
        if queues.connected() {
            queues.control.push_back(Message::SelectBackground { name: name.clone(), runs_on });
        }
        if queues.background.as_ref().is_none_or(|(background, _)| *background != name) {
            queues.forget_selected(Selected::Background);
        }
        queues.background = Some((name, runs_on));
        self.changed.notify_all();
    }

    /// The key effect the keyboard shows, or none; sent now if connected, and again on every reconnect.
    pub fn select_effect(&self, name: Option<String>) {
        let choice = EffectChoice::of(name);
        let mut queues = self.lock();
        if queues.connected() {
            queues.control.extend(choice.message());
        }
        if queues.effect != choice {
            queues.forget_selected(Selected::Effect);
        }
        queues.effect = choice;
        self.changed.notify_all();
    }

    /// The widgets the keyboard runs, in order; sent now if connected, and again on every reconnect.
    pub fn set_widgets(&self, widgets: Vec<WidgetSlot>) {
        let mut queues = self.lock();
        if queues.connected() {
            queues.control.push_back(Message::SetWidgets { widgets: widgets.clone() });
        }
        queues.widgets = Some(widgets);
        self.changed.notify_all();
    }

    /// The key layers the keyboard shows; sent now if connected, and again on every reconnect.
    pub fn set_key_layers(&self, payload: Vec<u8>) {
        let mut queues = self.lock();
        if queues.connected() {
            queues.control.push_back(Message::SetKeyLayers { payload: payload.clone() });
        }
        queues.key_layers = Some(payload);
        self.changed.notify_all();
    }

    /// Latest value wins: a widget's new data replaces anything of its not yet sent.
    pub fn put_widget_data(&self, instance: u16, payload: Vec<u8>) {
        self.lock().widget_data.put(instance, payload);
        self.changed.notify_all();
    }

    /// Latest wins per widget and name: a resource replaces anything of the same name not yet sent.
    /// Empty `data` removes it on the keyboard.
    pub fn put_module_resource(&self, instance: u16, name: String, data: Vec<u8>) {
        self.lock().resources.put((instance, name), data);
        self.changed.notify_all();
    }

    /// Latest wins: what the selected background's or key effect's host half sent, after the choice itself.
    pub fn put_selected_data(&self, selected: Selected, payload: Vec<u8>) {
        self.lock().selected_data.put(selected, payload);
        self.changed.notify_all();
    }

    /// For a background or key effect whose host side stopped or restarted.
    pub fn forget_selected(&self, selected: Selected) {
        self.lock().forget_selected(selected);
    }

    /// A host script's message for its keyboard half: a state replaces its unsent value and comes back
    /// after a reconnect, an event goes once, in order, and only while connected.
    pub fn put_script_message(&self, to: ScriptTarget, sent: Sent) {
        let mut queues = self.lock();
        match sent.kind {
            ScriptKind::KeyboardState => queues.script_states.put((to, sent.message), sent.payload),
            ScriptKind::KeyboardEvent if queues.connected() => queues.script_events.push_back((to, sent.message, sent.payload)),
            ScriptKind::KeyboardEvent => {}
            ScriptKind::HostEvent => unreachable!("a host script only sends to its keyboard half"),
        }
        self.changed.notify_all();
    }

    /// For a widget that stopped or restarted, so what its old host side sent isn't sent again.
    pub fn forget_module_instance(&self, instance: u16) {
        let mut queues = self.lock();
        queues.widget_data.forget_where(|owner| *owner == instance);
        queues.resources.forget_where(|(owner, _)| *owner == instance);
        queues.forget_script(ScriptTarget::Widget(instance));
    }

    /// For a layer that went off, so what its host half sent isn't sent any more.
    pub fn forget_layer(&self, run: u32) {
        self.lock().forget_script(ScriptTarget::Layer(run));
    }

    /// The host half of a layer's run failed. With no keyboard connected, the run is over anyway.
    pub fn layer_failed(&self, run: u32, error: LineText) {
        let mut queues = self.lock();
        queues.forget_script(ScriptTarget::Layer(run));
        if queues.connected() {
            queues.control.push_back(Message::LayerFailed { run, error });
            self.changed.notify_all();
        }
    }

    /// The keyboard forgets its background's data and states each time one is selected, even the same one.
    pub fn resend_background(&self) {
        let mut queues = self.lock();
        queues.selected_data.resend_where(|selected| *selected == Selected::Background);
        queues.script_states.resend_where(|(to, _)| *to == ScriptTarget::Background);
        self.changed.notify_all();
    }

    /// Takes the background's or key effect's unsent data, and the numbers of its unsent states.
    #[cfg(test)]
    pub fn take_unsent(&self, selected: Selected) -> (Option<Vec<u8>>, Vec<u16>) {
        let mut queues = self.lock();
        let data = queues.selected_data.take_unsent_where(|data| *data == selected).pop().map(|(_, data)| data);
        let states = queues.script_states.take_unsent_where(|(to, _)| *to == selected.target()).into_iter().map(|((_, message), _)| message).collect();
        (data, states)
    }

    /// Takes a widget's unsent options for its `keyboard.luau`.
    #[cfg(test)]
    pub fn take_unsent_widget_options(&self, instance: u16) -> Option<Vec<u8>> {
        self.lock().widget_data.take_unsent_where(|owner| *owner == instance).pop().map(|(_, data)| data)
    }

    /// Queues one message of the running stream, waiting while the queue is full.
    pub fn push_stream(&self, message: Message, stream: &mut StreamSession) -> Result<(), LinkDown> {
        let mut queues = self.lock();
        loop {
            queues.admit(stream)?;
            if queues.stream.len() < QUEUED_STREAM_MESSAGES {
                queues.stream.push_back(message);
                self.changed.notify_all();
                return Ok(());
            }
            queues = self.changed.wait(queues).expect("uplink poisoned");
        }
    }

    /// How far behind the Link is, for a stream that skips frames instead of waiting.
    fn stream_room(&self, stream: &mut StreamSession) -> Result<Room, LinkDown> {
        let queues = self.lock();
        queues.admit(stream)?;
        match queues.stream.len() {
            0 => Ok(Room::Empty),
            QUEUED_MONITOR_MESSAGES.. => Ok(Room::Full),
            _ => Ok(Room::Some),
        }
    }

    /// Queues one message of the running stream without waiting, however full the queue is.
    fn push_stream_now(&self, message: Message, stream: &mut StreamSession) -> Result<(), LinkDown> {
        let mut queues = self.lock();
        queues.admit(stream)?;
        queues.stream.push_back(message);
        self.changed.notify_all();
        Ok(())
    }

    /// Takes everything that waits to be sent, except files.
    #[cfg(test)]
    pub fn take_waiting(&self) -> Vec<Message> {
        let mut queues = self.lock();
        std::iter::from_fn(|| queues.take_next()).filter_map(|outgoing| match outgoing {
            Outgoing::Control(message) | Outgoing::Stream(message) => Some(message),
            Outgoing::ScriptMessage { to, sent } => Some(Message::ScriptMessage { to, kind: sent.kind, message: sent.message, payload: sent.payload }),
            Outgoing::WidgetData { .. } | Outgoing::WidgetResource { .. } | Outgoing::SelectedData(..) | Outgoing::Put(_) => None,
        }).collect()
    }

    #[cfg(test)]
    pub fn connect_for_test(&self) {
        self.apply(LinkEffect::Resend);
    }

    /// Waits for the next upload and sends all of it. The keyboard's answer is still to come.
    #[cfg(test)]
    pub fn send_upload_for_test(&self) -> FileTarget {
        loop {
            let Outgoing::Put(mut upload) = self.next_outgoing() else { continue };
            let target = upload.waiter.target.clone();
            while !upload.next_piece().unwrap().completes() {}
            self.sending_piece(upload, true);
            return target;
        }
    }

    #[cfg(test)]
    fn take_stream_for_test(&self) -> Vec<Message> {
        self.lock().stream.drain(..).collect()
    }

    /// Queues `path` for the keyboard to install as `target`; the receiver gets the keyboard's answer.
    pub fn put_file(&self, target: FileTarget, path: &Path) -> Result<mpsc::Receiver<Result<()>>> {
        let file = File::open(path).with_context(|| format!("opening {}", path.display()))?;
        let total = file.metadata()?.len();
        let (answer, answered) = mpsc::channel();
        let mut queues = self.lock();
        if !queues.connected() {
            return Err(LinkDown.into());
        }
        queues.uploads.push_back(Upload { file, total, sent: 0, waiter: Waiter { target, answer } });
        self.changed.notify_all();
        Ok(answered)
    }

    /// Puts a partly sent upload back at the front, or, after its last piece, waits for the answer.
    /// Called before the piece goes out, so the answer can't arrive first.
    fn sending_piece(&self, upload: Upload, last: bool) {
        let mut queues = self.lock();
        match (queues.connected(), last) {
            (false, _) => upload.waiter.finish(Err(LinkDown.into())),
            (true, false) => queues.uploads.push_front(upload),
            (true, true) => queues.awaiting.push_back(upload.waiter),
        }
    }

    /// The keyboard's answer to the oldest fully sent file, from the Link's reader thread.
    pub fn answered(&self, message: Message) {
        if let Message::Inventory { packages } = message {
            self.lock().inventory = Some(packages.into_iter().map(|p| (p.name, p.digest)).collect());
            return (self.on_heard)(Heard::Inventory);
        }
        if let Message::Blocked { packages } = message {
            return (self.on_heard)(Heard::Blocked(packages));
        }
        if let Message::ScriptLog(log) = message {
            return (self.on_heard)(Heard::ScriptLog(log));
        }
        if let Message::CanvasFrame(frame) = message {
            return (self.on_heard)(Heard::CanvasFrame(frame));
        }
        if let Message::LayersRunning { running, stopped } = message {
            self.lock().stopped_layers.clone_from(&stopped);
            return (self.on_heard)(Heard::Layers { running, stopped });
        }
        if let Message::ScriptMessage { to, kind, message, payload } = message {
            return match kind {
                ScriptKind::HostEvent => (self.on_heard)(Heard::ScriptMessage(to, Sent { message, kind, payload })),
                ScriptKind::KeyboardState | ScriptKind::KeyboardEvent => eprintln!("Link: the keyboard sent {kind:?} {message}, which only glassdeckd can send"),
            };
        }
        let waiter = self.lock().awaiting.pop_front();
        let (target, result) = match message {
            Message::PutDone { target } => (target, Ok(())),
            Message::PutRefused { target, reason } => {
                let FileTarget::Package(file) = &target;
                let package = file.strip_suffix(".board").unwrap_or(file);
                let refusal = keyboard_refused(package, format!("the keyboard couldn't install {target}: {reason}"));
                (target, Err(refusal))
            }
            other => {
                eprintln!("Link: the keyboard sent {other:?} without a request for it");
                return;
            }
        };
        match waiter {
            Some(waiter) if waiter.target == target => waiter.finish(result),
            Some(waiter) => {
                eprintln!("Link: the keyboard answered for {target} while {} was waiting", waiter.target);
                waiter.finish(Err(anyhow!("the keyboard answered for {target} instead")));
            }
            None => eprintln!("Link: the keyboard answered for {target}, but nothing was waiting for it"),
        }
    }

    fn lock(&self) -> MutexGuard<'_, Queues> {
        self.queues.lock().expect("uplink poisoned")
    }

    /// Waits until `until` for the next thing to send.
    fn wait_for_outgoing(&self, ended: &AtomicBool, until: Instant) -> Next {
        let mut queues = self.lock();
        while !ended.load(Ordering::Acquire) {
            let streams = queues.stream.len();
            if let Some(outgoing) = queues.take_next() {
                if queues.stream.len() < streams {
                    self.changed.notify_all();
                }
                return Next::Send(outgoing);
            }
            let left = until.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return Next::Quiet;
            }
            queues = self.changed.wait_timeout(queues, left).expect("uplink poisoned").0;
        }
        Next::Ended
    }

    #[cfg(test)]
    fn next_outgoing(&self) -> Outgoing {
        match self.wait_for_outgoing(&AtomicBool::new(false), Instant::now() + Duration::from_secs(60)) {
            Next::Send(outgoing) => outgoing,
            Next::Quiet | Next::Ended => panic!("there was nothing to send"),
        }
    }

    /// Wakes the Link thread, whose session can't be read any more. It's set with the queues locked, so
    /// a thread about to wait can't miss it.
    fn session_ended(&self, ended: &AtomicBool) {
        let queues = self.lock();
        ended.store(true, Ordering::Release);
        drop(queues);
        self.changed.notify_all();
    }

    /// The PC's regional settings: sent now if the keyboard is connected, and on every connect after.
    pub fn send_locale(&self, locale: &Locale) {
        let mut queues = self.lock();
        let message = locale_message(locale);
        queues.locale = Some(message.clone());
        if queues.link == KeyboardLink::Connected {
            queues.control.push_back(message);
            self.changed.notify_all();
        }
    }

    /// Tells a connected keyboard the host's time again, after the host's offset from UTC changed.
    pub fn resend_host_time(&self) {
        let mut queues = self.lock();
        if queues.link == KeyboardLink::Connected {
            queues.control.push_back(host_time_now());
            self.changed.notify_all();
        }
    }

    fn apply(&self, effect: LinkEffect) {
        let mut queues = self.lock();
        let was = queues.link.clone();
        match effect {
            LinkEffect::Resend => {
                queues.link = KeyboardLink::Connected;
                queues.connection += 1;
                queues.widget_data.resend_all();
                queues.resources.resend_all();
                queues.script_states.resend_all();
                queues.selected_data.resend_all();
                queues.control.push_back(host_time_now());
                let locale = queues.locale.clone();
                queues.control.extend(locale);
                if !queues.blocked.is_empty() {
                    let packages = queues.blocked.clone();
                    queues.control.push_back(Message::Blocked { packages });
                }
                if let Some((name, runs_on)) = queues.background.clone() {
                    queues.control.push_back(Message::SelectBackground { name, runs_on });
                }
                if let Some(widgets) = queues.widgets.clone() {
                    queues.control.push_back(Message::SetWidgets { widgets });
                }
                if let Some(payload) = queues.key_layers.clone() {
                    queues.control.push_back(Message::SetKeyLayers { payload });
                }
                let effect = queues.effect.message();
                queues.control.extend(effect);
            }
            LinkEffect::DropQueued => {
                queues.link = KeyboardLink::Unreachable;
                queues.inventory = None;
                queues.stopped_layers.clear();
                queues.control.clear();
                queues.stream.clear();
                queues.script_events.clear();
                let uploads: Vec<Waiter> = queues.uploads.drain(..).map(|upload| upload.waiter).collect();
                for waiter in uploads.into_iter().chain(queues.awaiting.drain(..)) {
                    waiter.finish(Err(LinkDown.into()));
                }
            }
        }
        self.changed.notify_all();
        let link = queues.link.clone();
        drop(queues);
        if link != was {
            (self.on_heard)(Heard::Link(link));
        }
    }
}

/// The keyboard's Link can't be used. A keyboard that can't say its version is from before versions were sent.
pub fn incompatible(keyboard: Option<glassdeck_proto::LinkVersion>) -> KeyboardLink {
    let behind = match keyboard {
        Some(keyboard) if keyboard.newer_release_than(&VERSION) => glassdeck_api::Behind::Glassdeck,
        Some(keyboard) if !VERSION.newer_release_than(&keyboard) => glassdeck_api::Behind::Unknown,
        _ => glassdeck_api::Behind::Keyboard,
    };
    KeyboardLink::Incompatible { keyboard: keyboard.map(|version| version.to_string()), host: VERSION.to_string(), behind }
}

fn locale_message(locale: &Locale) -> Message {
    Message::HostLocale {
        language: locale.language.clone(),
        hour24: locale.hour24,
        fahrenheit: locale.temperature == Temperature::Fahrenheit,
        decimal: locale.decimal.clone(),
    }
}

/// The host's wall clock and offset from UTC, for a keyboard with no clock of its own.
pub fn host_time_now() -> Message {
    let now = chrono::Local::now();
    Message::HostTime { unix_ms: u64::try_from(now.timestamp_millis()).unwrap_or(0), utc_offset_s: now.offset().local_minus_utc() }
}

/// The host's offset from UTC now, to notice daylight saving or a new time zone.
pub fn utc_offset_now() -> i32 {
    chrono::Local::now().offset().local_minus_utc()
}

/// One session with the keyboard.
struct Session {
    link: Link,
    ended: Arc<AtomicBool>,
    /// The keyboard refuses a check during a stream.
    streaming: bool,
    checked: Instant,
    check_every: Duration,
    check_answer: Duration,
}

fn connect(to: KeyboardAddress, link_bytes_per_sec: Option<u64>) -> Result<Arc<dyn Connection>> {
    let connection = match to {
        KeyboardAddress::Network(address) => connect_tcp(address)?,
        KeyboardAddress::Usb => usb_link::connect()?,
    };
    Ok(match link_bytes_per_sec {
        Some(rate) => Arc::new(Throttled::new(connection, rate)),
        None => connection,
    })
}

impl Session {
    fn start(uplink: &Arc<Uplink>, connection: Arc<dyn Connection>) -> Result<Self> {
        let ended = Arc::new(AtomicBool::new(false));
        let on_message = {
            let uplink = Arc::clone(uplink);
            move |answer| uplink.answered(answer)
        };
        let on_end = {
            let (uplink, ended) = (Arc::clone(uplink), Arc::clone(&ended));
            move |read: Result<()>| {
                if let Err(e) = read {
                    eprintln!("Link: {e:#}; closing the connection");
                }
                uplink.session_ended(&ended);
            }
        };
        let link = Link::open(connection, on_message, on_end)?;
        Ok(Self { link, ended, streaming: false, checked: Instant::now(), check_every: CHECK_EVERY, check_answer: CHECK_ANSWER })
    }

    /// Sends the most urgent thing once there's room for it, and checks that the keyboard still answers,
    /// however busy or quiet the Link is. Waiting for room also notices a stuck send.
    fn send_next(&mut self, uplink: &Uplink) -> Result<()> {
        self.link.wait_for_room()?;
        if !self.streaming && self.checked.elapsed() >= self.check_every {
            self.link.check(self.check_answer).context("checking the connection to the keyboard")?;
            self.checked = Instant::now();
        }
        match uplink.wait_for_outgoing(&self.ended, Instant::now() + self.check_every) {
            Next::Send(outgoing) => {
                match &outgoing {
                    Outgoing::Stream(Message::StreamStart(_)) => self.streaming = true,
                    Outgoing::Stream(Message::StreamEnd { .. }) => self.streaming = false,
                    _ => {}
                }
                send(&self.link, uplink, outgoing)
            }
            Next::Quiet => Ok(()),
            Next::Ended => bail!("the keyboard's session has ended"),
        }
    }
}

/// Waits until `retry_at`, or until the keyboard is plugged in. Being plugged in during the last try
/// counts too.
fn wait_to_retry(plugs: Option<&mpsc::Receiver<()>>, retry_at: Instant) -> LinkEvent {
    let left = || retry_at.saturating_duration_since(Instant::now());
    match plugs.map(|plugs| plugs.recv_timeout(left())) {
        Some(Ok(())) => LinkEvent::PluggedIn,
        Some(Err(mpsc::RecvTimeoutError::Timeout)) => LinkEvent::RetryDue,
        // Nothing is watching, and a channel that's closed doesn't wait.
        Some(Err(mpsc::RecvTimeoutError::Disconnected)) | None => {
            thread::sleep(left());
            LinkEvent::RetryDue
        }
    }
}

/// The Link thread: runs for the life of glassdeckd.
pub fn run(uplink: &Arc<Uplink>, to: KeyboardAddress, link_bytes_per_sec: Option<u64>) {
    let plugs = match to {
        KeyboardAddress::Network(_) => None,
        KeyboardAddress::Usb => usb_link::watch_for_keyboard()
            .inspect_err(|e| eprintln!("error: {e:#}; it can take up to {} s to find the keyboard after it's plugged in", MAX_BACKOFF.as_secs()))
            .ok(),
    };
    let mut state = LinkState::Disconnected { retry_at: Instant::now(), backoff: FIRST_BACKOFF };
    let mut session: Option<Session> = None;
    let mut last_failure: Option<String> = None;
    loop {
        let event = match state {
            LinkState::Disconnected { retry_at, .. } => wait_to_retry(plugs.as_ref(), retry_at),
            LinkState::Connecting { .. } => match connect(to, link_bytes_per_sec).and_then(|c| Session::start(uplink, c)) {
                Ok(started) => {
                    println!("{} Link: connected to {to}", time_of_day());
                    session = Some(started);
                    last_failure = None;
                    LinkEvent::Connected
                }
                Err(e) => {
                    let why = match e.downcast_ref::<IncompatibleReceiver>() {
                        Some(receiver) => incompatible(receiver.version),
                        None => KeyboardLink::Unreachable,
                    };
                    let failure = format!("{e:#}");
                    let reported = uplink.report_not_connected(why);
                    if reported || last_failure.as_ref() != Some(&failure) {
                        eprintln!("{} Link: couldn't connect to the keyboard ({failure}); retrying", time_of_day());
                    }
                    last_failure = Some(failure);
                    LinkEvent::ConnectFailed
                }
            },
            LinkState::Connected => {
                match session.as_mut().expect("a connected Link has a session").send_next(uplink) {
                    Ok(()) => continue,
                    Err(e) => {
                        eprintln!("{} Link: lost the keyboard ({e:#}); reconnecting", time_of_day());
                        session = None;
                        LinkEvent::Lost
                    }
                }
            }
        };
        let (next, effects) = step(state, event, Instant::now()).expect("the Link thread only makes listed moves");
        state = next;
        for effect in effects {
            uplink.apply(effect);
        }
    }
}

fn send(link: &Link, uplink: &Uplink, outgoing: Outgoing) -> Result<()> {
    let message = match outgoing {
        Outgoing::Control(message) => message,
        Outgoing::WidgetData { instance, payload } => Message::WidgetData { instance, payload },
        Outgoing::SelectedData(Selected::Background, payload) => Message::BackgroundData { payload },
        Outgoing::SelectedData(Selected::Effect, payload) => Message::EffectData { payload },
        Outgoing::SelectedData(Selected::Controller, _) => unreachable!("the module host sends no controller data"),
        Outgoing::ScriptMessage { to, sent: Sent { message, kind, payload } } => Message::ScriptMessage { to, kind, message, payload },
        Outgoing::WidgetResource { instance, name, data } => Message::WidgetResource { instance, name, data },
        Outgoing::Stream(Message::StreamStart(info @ StreamInfo { mode: Mode::Live { .. }, .. })) => {
            let sample = link.sync_clock()?;
            println!(
                "Link: keyboard clock is {:+.1} ms from ours (probe round trip {:.1} ms)",
                sample.offset_us() as f64 / 1000.0,
                sample.round_trip_us() as f64 / 1000.0
            );
            Message::StreamStart(StreamInfo { mode: Mode::Live { clock_offset_us: sample.offset_us() }, ..info })
        }
        Outgoing::Stream(message) => message,
        Outgoing::Put(upload) => return put_piece(link, uplink, upload),
    };
    link.send(&message)
}

/// Sends the upload's next piece. A failed send loses the Link, which fails the upload with it.
fn put_piece(link: &Link, uplink: &Uplink, mut upload: Upload) -> Result<()> {
    let piece = match upload.next_piece() {
        Ok(piece) => piece,
        Err(e) => {
            upload.waiter.finish(Err(e));
            return Ok(());
        }
    };
    uplink.sending_piece(upload, piece.completes());
    link.send(&Message::PutFile(piece))
}

#[cfg(test)]
mod tests {
    use super::LinkEffect::{DropQueued, Resend};
    use super::LinkEvent::{ConnectFailed, Connected as Up, Lost, PluggedIn, RetryDue};
    use super::LinkState::{Connected, Connecting, Disconnected};
    use super::*;

    #[test]
    fn says_which_side_is_behind_only_when_releases_tell() {
        let behind = |release: [u16; 3]| match incompatible(Some(glassdeck_proto::LinkVersion { release, wire: VERSION.wire ^ 1 })) {
            KeyboardLink::Incompatible { behind, .. } => behind,
            other => panic!("{other:?}"),
        };
        assert_eq!(behind([VERSION.release[0] + 1, 0, 0]), glassdeck_api::Behind::Glassdeck);
        assert_eq!(behind(VERSION.release), glassdeck_api::Behind::Unknown);
        assert_eq!(behind([0, 0, 0]), glassdeck_api::Behind::Keyboard);
        assert!(matches!(incompatible(None), KeyboardLink::Incompatible { behind: glassdeck_api::Behind::Keyboard, .. }));
    }

    #[test]
    fn walks_the_whole_transition_table() {
        let now = Instant::now();
        let second = Duration::from_secs(1);
        let states = [Disconnected { retry_at: now, backoff: second }, Connecting { backoff: second * 8 }, Connected];
        let events = [RetryDue, PluggedIn, Up, ConnectFailed, Lost];
        for state in states {
            for event in events {
                let expected = match (state, event) {
                    (Disconnected { .. }, RetryDue) => Ok((Connecting { backoff: second }, vec![])),
                    (Disconnected { .. }, PluggedIn) => Ok((Connecting { backoff: PLUGGED_IN_BACKOFF }, vec![])),
                    (Connecting { .. }, Up) => Ok((Connected, vec![Resend])),
                    (Connecting { .. }, ConnectFailed) => Ok((Disconnected { retry_at: now + second * 8, backoff: MAX_BACKOFF }, vec![])),
                    (Connected, Lost) => Ok((Disconnected { retry_at: now + FIRST_BACKOFF, backoff: FIRST_BACKOFF * 2 }, vec![DropQueued])),
                    _ => Err(BadMove(state, event)),
                };
                assert_eq!(step(state, event, now), expected, "from {state:?} on {event:?}");
            }
        }
    }

    #[test]
    fn once_its_plugged_in_the_waits_start_again_from_250_ms() {
        let now = Instant::now();
        let mut state = step(Disconnected { retry_at: now + MAX_BACKOFF, backoff: MAX_BACKOFF }, PluggedIn, now).unwrap().0;
        let mut waits = Vec::new();
        for _ in 0..7 {
            state = step(state, ConnectFailed, now).unwrap().0;
            let Disconnected { retry_at, .. } = state else { panic!("it should be waiting, not {state:?}") };
            waits.push((retry_at - now).as_millis());
            state = step(state, RetryDue, now).unwrap().0;
        }
        assert_eq!(waits, [250, 500, 1000, 2000, 4000, 8000, 10_000]);
    }

    /// What ended the wait, and how long it took. Fails the test after 5 s.
    fn wait_in_time(plugs: Option<mpsc::Receiver<()>>, wait: Duration) -> (LinkEvent, Duration) {
        let (done, finished) = mpsc::channel();
        thread::spawn(move || {
            let started = Instant::now();
            let event = wait_to_retry(plugs.as_ref(), started + wait);
            done.send((event, started.elapsed())).unwrap();
        });
        finished.recv_timeout(Duration::from_secs(5)).expect("it kept waiting")
    }

    #[test]
    fn being_plugged_in_ends_the_wait_even_if_it_was_during_the_last_try() {
        let minute = Duration::from_secs(60);
        let (plugged_in, plugs) = mpsc::sync_channel(1);
        plugged_in.send(()).unwrap();
        assert_eq!(wait_in_time(Some(plugs), minute).0, PluggedIn);

        let (plugged_in, plugs) = mpsc::sync_channel(1);
        thread::spawn(move || {
            thread::sleep(Duration::from_millis(50));
            plugged_in.send(()).unwrap();
            thread::sleep(minute);
        });
        assert_eq!(wait_in_time(Some(plugs), minute).0, PluggedIn);
    }

    #[test]
    fn it_waits_the_whole_time_with_nothing_plugged_in_and_with_nothing_watching() {
        let wait = Duration::from_millis(200);
        let (_watching, plugs) = mpsc::sync_channel(1);
        let (stopped, stopped_plugs) = mpsc::sync_channel(1);
        drop(stopped);
        for plugs in [Some(plugs), Some(stopped_plugs), None] {
            let (event, took) = wait_in_time(plugs, wait);
            assert_eq!(event, RetryDue);
            assert!(took >= wait, "it only waited {took:?}");
        }
    }

    #[test]
    fn the_keyboard_learns_the_locale_after_the_time_and_again_when_it_changes() {
        let uplink = Uplink::new(|_| {});
        let us = Locale { language: "en-US".into(), hour24: false, temperature: Temperature::Fahrenheit, decimal: ".".into() };
        uplink.send_locale(&us);
        uplink.apply(Resend);
        assert!(matches!(uplink.next_outgoing(), Outgoing::Control(Message::HostTime { .. })));
        assert!(matches!(uplink.next_outgoing(), Outgoing::Control(Message::HostLocale { ref language, hour24: false, fahrenheit: true, .. }) if language == "en-US"));
        uplink.send_locale(&Locale { language: "de-DE".into(), hour24: true, temperature: Temperature::Celsius, decimal: ",".into() });
        assert!(matches!(uplink.next_outgoing(), Outgoing::Control(Message::HostLocale { ref decimal, .. }) if decimal == ","));
    }

    #[test]
    fn widgets_wait_behind_the_stream_and_control_goes_first() {
        let uplink = Uplink::new(|_| {});
        uplink.apply(Resend);
        uplink.put_widget_data(0, vec![1]);
        uplink.push_stream(Message::StreamEnd { stream_id: 7 }, &mut StreamSession::default()).unwrap();
        uplink.select_background("a.b".into(), RunsOn::Keyboard);
        assert!(matches!(uplink.next_outgoing(), Outgoing::Control(Message::HostTime { .. })), "the keyboard learns the time first");
        assert!(matches!(uplink.next_outgoing(), Outgoing::Control(Message::SelectBackground { .. })));
        assert!(matches!(uplink.next_outgoing(), Outgoing::Stream(Message::StreamEnd { stream_id: 7 })));
        assert!(matches!(uplink.next_outgoing(), Outgoing::WidgetData { instance: 0, .. }));
    }

    #[test]
    fn files_go_after_widgets_and_fail_when_the_link_drops() {
        let path = std::env::temp_dir().join(format!("glassdeckd-upload-{}", std::process::id()));
        std::fs::write(&path, [7u8; 10]).unwrap();
        let uplink = Uplink::new(|_| {});
        assert!(uplink.put_file(FileTarget::Package("a.b.board".into()), &path).is_err());
        reconnect(&uplink);
        let first = uplink.put_file(FileTarget::Package("a.b.board".into()), &path).unwrap();
        let second = uplink.put_file(FileTarget::Package("a.b.board".into()), &path).unwrap();
        uplink.put_widget_data(0, vec![1]);
        assert!(matches!(uplink.next_outgoing(), Outgoing::WidgetData { .. }));
        let Outgoing::Put(mut upload) = uplink.next_outgoing() else { panic!("expected the first upload") };
        let piece = upload.next_piece().unwrap();
        assert_eq!((piece.offset, piece.total, piece.data.len(), piece.completes()), (0, 10, 10, true));
        uplink.sending_piece(upload, true);
        uplink.answered(Message::PutDone { target: FileTarget::Package("a.b.board".into()) });
        assert!(first.recv().unwrap().is_ok());
        uplink.apply(DropQueued);
        assert!(second.recv().unwrap().is_err());
        std::fs::remove_file(&path).unwrap();
    }

    #[test]
    fn resources_go_after_widget_data_latest_wins_and_come_back_after_a_reconnect() {
        let uplink = Uplink::new(|_| {});
        reconnect(&uplink);
        uplink.put_module_resource(2, "cover".into(), vec![1]);
        uplink.put_module_resource(2, "cover".into(), vec![2]);
        uplink.put_widget_data(2, vec![9]);
        assert!(matches!(uplink.next_outgoing(), Outgoing::WidgetData { instance: 2, .. }));
        assert!(
            matches!(uplink.next_outgoing(), Outgoing::WidgetResource { instance: 2, ref name, ref data } if name == "cover" && *data == vec![2])
        );
        uplink.apply(DropQueued);
        reconnect(&uplink);
        assert!(matches!(uplink.next_outgoing(), Outgoing::WidgetData { instance: 2, .. }));
        assert!(matches!(uplink.next_outgoing(), Outgoing::WidgetResource { instance: 2, .. }));
    }

    /// A reconnect, past the host's time it always sends first.
    fn reconnect(uplink: &Uplink) {
        uplink.apply(Resend);
        assert!(matches!(uplink.next_outgoing(), Outgoing::Control(Message::HostTime { .. })));
    }

    fn is_script(outgoing: Outgoing, to: ScriptTarget, message: u16, p: &[u8]) -> bool {
        matches!(outgoing, Outgoing::ScriptMessage { to: t, sent: Sent { message: m, ref payload, .. } } if t == to && m == message && payload == p)
    }

    #[test]
    fn script_states_keep_their_latest_and_come_back_but_events_go_once() {
        let uplink = Uplink::new(|_| {});
        let state = |payload| Sent { message: 0, kind: ScriptKind::KeyboardState, payload };
        let event = |payload| Sent { message: 1, kind: ScriptKind::KeyboardEvent, payload };
        uplink.put_script_message(ScriptTarget::Widget(1), event(vec![9]));
        reconnect(&uplink);
        uplink.put_script_message(ScriptTarget::Widget(1), state(vec![1]));
        uplink.put_script_message(ScriptTarget::Widget(1), state(vec![2]));
        uplink.put_script_message(ScriptTarget::Background, event(vec![3]));
        uplink.put_script_message(ScriptTarget::Background, event(vec![4]));
        assert!(is_script(uplink.next_outgoing(), ScriptTarget::Background, 1, &[3]));
        assert!(is_script(uplink.next_outgoing(), ScriptTarget::Background, 1, &[4]));
        assert!(is_script(uplink.next_outgoing(), ScriptTarget::Widget(1), 0, &[2]));
        uplink.put_script_message(ScriptTarget::Widget(1), event(vec![5]));
        uplink.apply(DropQueued);
        reconnect(&uplink);
        assert!(is_script(uplink.next_outgoing(), ScriptTarget::Widget(1), 0, &[2]));
        uplink.put_script_message(ScriptTarget::Widget(1), state(vec![6]));
        uplink.forget_module_instance(1);
        uplink.put_widget_data(0, vec![1]);
        assert!(matches!(uplink.next_outgoing(), Outgoing::WidgetData { instance: 0, .. }));
    }

    #[test]
    fn what_the_keyboard_scripts_send_goes_to_the_module_host() {
        let (heard, hear) = mpsc::channel();
        let uplink = Uplink::new(move |said| heard.send(said).unwrap());
        uplink.answered(Message::ScriptMessage { to: ScriptTarget::Widget(2), kind: ScriptKind::HostEvent, message: 4, payload: vec![7] });
        uplink.answered(Message::ScriptMessage { to: ScriptTarget::Widget(2), kind: ScriptKind::KeyboardEvent, message: 5, payload: vec![] });
        assert_eq!(hear.try_iter().collect::<Vec<_>>(), [Heard::ScriptMessage(ScriptTarget::Widget(2), Sent { message: 4, kind: ScriptKind::HostEvent, payload: vec![7] })]);
    }

    #[test]
    fn what_the_keyboards_scripts_printed_is_handed_on() {
        let (heard, logs) = mpsc::channel();
        let uplink = Uplink::new(move |said| heard.send(said).unwrap());
        let log = ScriptLog { from: "widget.a.b.c".into(), lines: Vec::new(), left_out: 2 };
        uplink.answered(Message::ScriptLog(log.clone()));
        assert_eq!(logs.try_recv(), Ok(Heard::ScriptLog(log)));
    }

    #[test]
    fn the_layers_that_stopped_are_known_while_the_keyboard_is_connected() {
        let (heard, hear) = mpsc::channel();
        let uplink = Uplink::new(move |said| heard.send(said).unwrap());
        reconnect(&uplink);
        let stopped = vec![StoppedLayer { layer: "layer.a.b.c".into(), error: glassdeck_proto::LineText::new("no".into()) }];
        let running = vec![RunningLayer { layer: "layer.a.b.d".into(), run: 4 }];
        uplink.answered(Message::LayersRunning { running: running.clone(), stopped: stopped.clone() });
        assert_eq!((uplink.stopped_layers(), hear.try_iter().last()), (stopped.clone(), Some(Heard::Layers { running, stopped })));
        uplink.apply(DropQueued);
        assert_eq!(uplink.stopped_layers(), []);
    }

    #[test]
    fn the_keyboard_hears_whats_blocked_before_anything_that_could_run_it() {
        let uplink = Uplink::new(|_| {});
        let text = String::new;
        let blocked = vec![BlockedPackage { package: "widget.a.b.c".into(), deck: text(), made_for: text(), crashed_on: text(), error: text() }];
        uplink.select_background("a.b".into(), RunsOn::Keyboard);
        uplink.set_widgets(Vec::new());
        uplink.set_blocked(blocked.clone());
        reconnect(&uplink);
        assert!(matches!(uplink.next_outgoing(), Outgoing::Control(Message::Blocked { packages }) if packages == blocked));
        assert!(matches!(uplink.next_outgoing(), Outgoing::Control(Message::SelectBackground { .. })));
        assert!(matches!(uplink.next_outgoing(), Outgoing::Control(Message::SetWidgets { .. })));
        uplink.set_blocked(Vec::new());
        assert!(matches!(uplink.next_outgoing(), Outgoing::Control(Message::Blocked { .. })));
    }

    #[test]
    fn an_idle_link_hears_its_session_end_and_sends_nothing_more_on_it() {
        let uplink = Arc::new(Uplink::new(|_| {}));
        let (ended, (done, finished)) = (Arc::new(AtomicBool::new(false)), mpsc::channel());
        let waiting = (Arc::clone(&uplink), Arc::clone(&ended));
        let later = Instant::now() + Duration::from_secs(60);
        thread::spawn(move || done.send(matches!(waiting.0.wait_for_outgoing(&waiting.1, later), Next::Ended)));
        thread::sleep(Duration::from_millis(50));
        uplink.session_ended(&ended);
        assert!(finished.recv_timeout(Duration::from_secs(5)).expect("it kept waiting"));
        uplink.put_widget_data(1, vec![1]);
        assert!(matches!(uplink.wait_for_outgoing(&ended, later), Next::Ended));
        assert!(matches!(uplink.next_outgoing(), Outgoing::WidgetData { instance: 1, .. }), "it's kept for the next session");
    }

    /// A session with a keyboard that says what it holds, answers the first `answers` probes, and reads
    /// and ignores the rest, as one does after ending its session. Also gives back what it was sent.
    fn session(uplink: &Arc<Uplink>, answers: usize) -> (Session, mpsc::Receiver<Message>) {
        use std::io::Write;

        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let connection = connect_tcp(listener.local_addr().unwrap()).unwrap();
        let (heard, hears) = mpsc::channel();
        thread::spawn(move || {
            let (mut socket, _) = listener.accept().unwrap();
            socket.write_all(&Message::Hello { version: VERSION }.encode()).unwrap();
            socket.write_all(&Message::Inventory { packages: Vec::new() }.encode()).unwrap();
            let mut left = answers;
            while let Ok(Some(message)) = Message::read_from(&mut socket) {
                if let Message::ClockProbe { sent_us } = message
                    && left > 0
                {
                    left -= 1;
                    socket.write_all(&Message::ClockReply { probe_sent_us: sent_us, received_us: 1 }.encode()).unwrap();
                }
                let _ = heard.send(message);
            }
        });
        let session = Session::start(uplink, connection).unwrap();
        (Session { check_every: Duration::from_millis(50), check_answer: Duration::from_millis(200), ..session }, hears)
    }

    /// Sends until the session fails, and returns why. It fails the test if that takes too long.
    fn until_it_fails(uplink: &Arc<Uplink>, mut session: Session) -> String {
        let (done, finished) = mpsc::channel();
        let uplink = Arc::clone(uplink);
        thread::spawn(move || {
            let error = loop {
                if let Err(e) = session.send_next(&uplink) {
                    break e;
                }
            };
            done.send(format!("{error:#}")).unwrap();
        });
        finished.recv_timeout(Duration::from_secs(5)).expect("it never noticed")
    }

    fn probes(heard: &mpsc::Receiver<Message>) -> usize {
        heard.try_iter().filter(|message| matches!(message, Message::ClockProbe { .. })).count()
    }

    #[test]
    fn a_quiet_link_notices_a_keyboard_thats_ended_its_session_and_its_upload_fails() {
        let path = std::env::temp_dir().join(format!("glassdeckd-quiet-upload-{}", std::process::id()));
        std::fs::write(&path, [7u8; 10]).unwrap();
        let uplink = Arc::new(Uplink::new(|_| {}));
        let (session, heard) = session(&uplink, 2);
        uplink.apply(Resend);
        let answer = uplink.put_file(FileTarget::Package("a.b.board".into()), &path).unwrap();
        std::fs::remove_file(&path).unwrap();
        let error = until_it_fails(&uplink, session);
        assert!(error.contains("didn't answer"), "{error}");
        assert_eq!(probes(&heard), 3);
        uplink.apply(DropQueued);
        answer.recv_timeout(Duration::from_secs(5)).expect("Apply would wait forever").unwrap_err();
    }

    #[test]
    fn a_busy_link_notices_too() {
        let uplink = Arc::new(Uplink::new(|_| {}));
        let (session, _heard) = session(&uplink, 1);
        uplink.apply(Resend);
        let (busy, stop) = (Arc::clone(&uplink), Arc::new(AtomicBool::new(false)));
        let stopped = Arc::clone(&stop);
        let sending = thread::spawn(move || {
            while !stopped.load(Ordering::Acquire) {
                busy.put_widget_data(1, vec![1]);
                thread::sleep(Duration::from_millis(1));
            }
        });
        let error = until_it_fails(&uplink, session);
        stop.store(true, Ordering::Release);
        sending.join().unwrap();
        assert!(error.contains("didn't answer"), "{error}");
    }

    #[test]
    fn the_keyboard_is_never_probed_during_a_stream_except_to_start_it() {
        let uplink = Arc::new(Uplink::new(|_| {}));
        let (mut session, heard) = session(&uplink, 0);
        uplink.apply(Resend);
        let info = StreamInfo { stream_id: 1, codec: glassdeck_proto::Codec::Hevc, mode: Mode::Paced, width: 1920, height: 1080, background: false };
        let mut stream = StreamSession::default();
        uplink.push_stream(Message::StreamStart(info), &mut stream).unwrap();
        for _ in 0..6 {
            session.send_next(&uplink).unwrap();
        }
        assert!(session.checked.elapsed() > 3 * session.check_every, "it was quiet for long enough to check");
        assert_eq!(probes(&heard), 0);

        uplink.push_stream(Message::StreamEnd { stream_id: 1 }, &mut stream).unwrap();
        session.send_next(&uplink).unwrap();
        assert!(session.send_next(&uplink).is_err(), "it's checked once the stream ends");
        assert_eq!(probes(&heard), 1);
    }

    #[test]
    fn each_keys_newest_value_goes_once_until_its_sent_again() {
        let mut values = LatestWins::default();
        values.put(2, vec![1]);
        values.put(1, vec![1]);
        values.put(2, vec![2]);
        assert_eq!(values.take_next(), Some((1, vec![1])));
        assert_eq!(values.take_next(), Some((2, vec![2])));
        assert_eq!(values.take_next(), None);
        values.resend_all();
        values.forget_where(|key| *key == 1);
        assert_eq!(values.take_next(), Some((2, vec![2])));
        assert_eq!(values.take_next(), None);
    }

    #[test]
    fn a_value_the_keyboard_already_has_isnt_sent_again() {
        let mut values = LatestWins::default();
        values.put(1, vec![7]);
        assert_eq!(values.take_next(), Some((1, vec![7])));
        values.put(1, vec![7]);
        assert_eq!(values.take_next(), None);
        values.put(1, vec![8]);
        values.put(1, vec![7]);
        assert_eq!(values.take_next(), Some((1, vec![7])), "a change that was undone before it went still goes");
        values.resend_all();
        assert_eq!(values.take_next(), Some((1, vec![7])), "a reconnect still gets everything");
    }

    #[test]
    fn a_widgets_newest_value_replaces_its_unsent_one() {
        let uplink = Uplink::new(|_| {});
        uplink.apply(Resend);
        uplink.put_widget_data(3, vec![1]);
        uplink.put_widget_data(3, vec![2]);
        assert!(matches!(uplink.next_outgoing(), Outgoing::Control(Message::HostTime { .. })));
        assert!(matches!(uplink.next_outgoing(), Outgoing::WidgetData { instance: 3, payload } if payload == vec![2]));
    }

    #[test]
    fn reconnecting_resends_where_the_background_is_drawn() {
        let uplink = Uplink::new(|_| {});
        uplink.select_background("a.b".into(), RunsOn::Host);
        uplink.apply(Resend);
        assert!(matches!(uplink.next_outgoing(), Outgoing::Control(Message::HostTime { .. })));
        assert!(matches!(uplink.next_outgoing(), Outgoing::Control(Message::SelectBackground { ref name, runs_on: RunsOn::Host }) if name == "a.b"));
    }

    #[test]
    fn canvas_frames_go_to_whatever_draws_them() {
        let (heard, frames) = mpsc::channel();
        let uplink = Uplink::new(move |said| heard.send(said).unwrap());
        let frame = CanvasFrame { seconds: 2.0, delta: 0.5, index: 4, inputs: vec![] };
        uplink.answered(Message::CanvasFrame(frame.clone()));
        assert_eq!(frames.try_recv(), Ok(Heard::CanvasFrame(frame)));
    }

    #[test]
    fn a_stream_from_before_a_reconnect_is_refused_on_the_next_connection() {
        let uplink = Uplink::new(|_| {});
        uplink.apply(Resend);
        let info = StreamInfo { stream_id: 1, codec: glassdeck_proto::Codec::Hevc, mode: Mode::Live { clock_offset_us: 0 }, width: 960, height: 540, background: true };
        let mut before = StreamSession::default();
        uplink.push_stream(Message::StreamStart(info), &mut before).unwrap();
        uplink.apply(DropQueued);
        uplink.apply(Resend);
        let end = Message::StreamEnd { stream_id: 1 };
        assert_eq!(uplink.push_stream(end.clone(), &mut before), Err(LinkDown), "the keyboard never saw it start");
        let mut after = StreamSession::default();
        uplink.push_stream(Message::StreamStart(info), &mut after).unwrap();
        uplink.push_stream(end, &mut after).unwrap();
    }

    #[test]
    fn reconnecting_resends_every_widget_and_the_selection() {
        let uplink = Uplink::new(|_| {});
        uplink.select_background("a.b".into(), RunsOn::Keyboard);
        uplink.put_widget_data(1, vec![9]);
        uplink.apply(Resend);
        assert!(matches!(uplink.next_outgoing(), Outgoing::Control(Message::HostTime { .. })));
        assert!(matches!(uplink.next_outgoing(), Outgoing::Control(Message::SelectBackground { .. })));
        assert!(matches!(uplink.next_outgoing(), Outgoing::WidgetData { instance: 1, .. }));
        uplink.apply(DropQueued);
        assert_eq!(uplink.push_stream(Message::StreamEnd { stream_id: 1 }, &mut StreamSession::default()), Err(LinkDown));
        uplink.apply(Resend);
        assert!(matches!(uplink.next_outgoing(), Outgoing::Control(Message::HostTime { .. })));
        assert!(matches!(uplink.next_outgoing(), Outgoing::Control(Message::SelectBackground { .. })));
        assert!(matches!(uplink.next_outgoing(), Outgoing::WidgetData { instance: 1, .. }));
    }
}
