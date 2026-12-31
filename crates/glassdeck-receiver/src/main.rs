#[cfg(any(target_os = "linux", test))]
#[cfg_attr(not(target_os = "linux"), allow(dead_code, reason = "only the keyboard uses it, but its tests run anywhere"))]
mod back_buffer;
mod blocked;
mod compose;
mod director;
mod effect_feed;
mod handover;
mod indicator;
mod key_effect;
mod kept_locale;
mod key_caps;
mod layers_running;
mod scanner_out;
mod key_presses;
mod keymap_file;
#[cfg(any(target_os = "linux", test))]
#[cfg_attr(not(target_os = "linux"), allow(dead_code, reason = "only the keyboard uses it, but its tests run anywhere"))]
mod kept_framebuffers;
mod local;
mod mailbox;
mod mp4;
#[cfg(any(target_os = "linux", test))]
#[cfg_attr(not(target_os = "linux"), allow(dead_code, reason = "only the keyboard uses it, but its tests run anywhere"))]
mod compressed;
mod overlay;
mod playout;
mod presentation;
mod put;
#[cfg(any(target_os = "linux", test))]
#[cfg_attr(not(target_os = "linux"), allow(dead_code, reason = "only the keyboard uses it, but its tests run anywhere"))]
mod request;
#[cfg(any(target_os = "linux", test))]
#[cfg_attr(not(target_os = "linux"), allow(dead_code, reason = "only the keyboard uses it, but its tests run anywhere"))]
mod scanout;
mod screen;
#[cfg(any(target_os = "linux", test))]
#[cfg_attr(not(target_os = "linux"), allow(dead_code, reason = "only the keyboard uses it, but its tests run anywhere"))]
mod screenshot;
mod script_log;
mod sessions;
mod stats;
mod update;
mod unfinished_start;
mod upstream;
#[cfg(any(target_os = "linux", test))]
mod usb_link;
mod whole_file;
mod widgets;

#[cfg(target_os = "linux")]
#[path = "linux/mod.rs"]
mod platform;
#[cfg(windows)]
#[path = "windows/mod.rs"]
mod platform;

use std::collections::BTreeSet;
use std::net::{SocketAddr, TcpListener};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Sender, SyncSender};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use anyhow::{Context, Result};
use clap::Parser;
use glassdeck_gpu::job::{KeyboardLayout, PanelRotation};
use glassdeck_luau::placement::{Placement, PlacedWidget};
use glassdeck_package::{Board, QualifiedId};
use glassdeck_proto::connection::{Connection, Reading};
use glassdeck_proto::{Action, Message, Mode, PACED_PLAYOUT_DELAY_US, PutFile, ScriptTarget, SessionState, StreamInfo, WidgetSlot, step, unix_micros};

use blocked::BlockedPackages;
use compose::compose_loop;
use director::{Director, SharedDirector, lock};
use effect_feed::EffectFeed;
use glassdeck_layout::{Layout, Variant};
use glassdeck_layout::keymap::Keymap;
use glassdeck_layout::usage::KeysByUsage;
use glassdeck_scanner_proto::key_states::ScannerKeyState;
use glassdeck_widget::caps::Labels;
use key_caps::KeyCaps;
use scanner_out::ScannerOut;
use key_effect::KeyEffectSlot;
use local::BackgroundKeys;
use key_presses::ReportStats;
use indicator::UploadProgress;
use mailbox::{Mailbox, Mailboxes, ShownFrame, Timing};
use platform::{Compositor, Decoder};
use playout::{PlayoutClock, steady_micros, wait_until};
use put::{Folders, QUEUED_PIECES};
use screen::Event;
use script_log::ScriptLog;
use sessions::Listener;
use layers_running::LayersRunning;
use upstream::Upstream;
use widgets::{Changes, Input};

const EFFECT_REPORT_EVERY: Duration = Duration::from_secs(10);

#[derive(Parser)]
#[command(about = "Stand-in for the keyboard: decode streams and show them with key labels")]
struct Cli {
    /// Where to listen for the Link over TCP
    #[arg(long, default_value = platform::DEFAULT_LISTEN, conflicts_with = "usb_function")]
    listen: SocketAddr,
    /// A FunctionFS mount for the receiver's own USB function, which carries the Link from the PC
    /// instead of TCP (the keyboard only)
    #[arg(long)]
    usb_function: Option<PathBuf>,
    /// The .ttf or .otf that labels, widgets and key effects draw with. Without it, the keyboard's
    /// Noto Sans JP Bold beside the receiver; the PC's preview has it built in.
    #[arg(long)]
    font: Option<PathBuf>,
    /// Show the stream without key labels
    #[arg(long)]
    no_labels: bool,
    /// How the panel is mounted; Flux's keyboard turns it 180 degrees
    #[arg(long, value_enum, default_value_t = PanelRotation::Upright)]
    panel_rotation: PanelRotation,
    /// The keyboard's own keymap document (Flux keeps it at /home/root/flux/config/keymap.json), so
    /// the labels follow remapped keys, also when it changes; without it, or if it can't be read,
    /// the built-in default
    #[arg(long)]
    keymap: Option<PathBuf>,
    /// The key scanner's serial link (/dev/ttyS3 on the keyboard), read for the keys held down;
    /// Shift relabels the keys with their shifted characters, Fn with the keymap's Fn layer
    #[arg(long)]
    scanner_uart: Option<PathBuf>,
    /// The keyboard's physical layout, which places the key labels
    #[arg(long, value_enum, default_value_t = KeyboardLayout::Ansi)]
    layout: KeyboardLayout,
    /// Installed packages (.board files): backgrounds and widgets
    #[arg(long, default_value = platform::DEFAULT_PACKAGES)]
    packages: PathBuf,
    /// Where the keyboard keeps its own state: the chosen background and the widget layout
    #[arg(long, default_value = platform::DEFAULT_STATE)]
    state: PathBuf,
}

fn main() {
    let status = match run() {
        Ok(()) => 0,
        Err(e) => {
            eprintln!("Error: {e:?}");
            1
        }
    };
    platform::exit_now(status)
}

/// Blocks every package the keyboard remembered: starts kept stopping with them on, and which did it isn't known.
fn block_remembered(state: &Path, packages: &Path, blocked: &BlockedPackages) {
    let remembered = [
        ("background", director::remembered_board(state).map(Vec::from_iter)),
        ("key effect", key_effect::remembered_board(state).map(Vec::from_iter)),
        ("widgets", widgets::remembered_boards(state)),
        ("key layers", key_caps::remembered_boards(state)),
    ];
    let mut boards = BTreeSet::new();
    for (what, files) in remembered {
        match files {
            Ok(files) => boards.extend(files),
            Err(e) => eprintln!("error: can't block the remembered {what}: {e:#}"),
        }
    }
    for file in boards {
        match Board::open(&packages.join(&file)) {
            Ok(board) => {
                blocked.stopped_starts(&board);
            }
            Err(e) => eprintln!("error: can't block {file}: {e:#}"),
        }
    }
}

fn run() -> Result<()> {
    let cli = Cli::parse();
    update::exit_when_replaced()?;
    platform::report_running_build();
    let (font, font_file) = match cli.font.clone() {
        Some(file) => (kept_for_good(load_font(&file)?), Some(file)),
        None => platform::default_font()?,
    };
    let variant = Variant::from(cli.layout);
    let keymap = keymap(cli.keymap.as_deref(), variant);
    let labels = (!cli.no_labels).then(|| Labels { font, variant, keymap: keymap.clone() });
    let compositor = Compositor::open(labels.clone(), cli.panel_rotation)?;
    let changes = Arc::new(Changes::new(compositor.doorbell()));
    let effect_feed = Arc::new(EffectFeed::new(compositor.doorbell()));
    let upstream = Upstream::start().context("starting to send to the host")?;
    let script_log = ScriptLog::start(Arc::clone(&upstream)).context("starting to send what scripts print")?;
    let blocked = Arc::new(BlockedPackages::open(&cli.state, Arc::clone(&upstream)));
    let layers = Arc::new(LayersRunning::new(Arc::clone(&upstream)));
    let last_starts = unfinished_start::begin(&cli.state);
    if last_starts == unfinished_start::LastStarts::KeptStopping {
        block_remembered(&cli.state, &cli.packages, &blocked);
    }
    let start = last_starts.start();
    let effects = Arc::new(KeyEffectSlot::start_saved(
        key_effect::Parts {
            registrar: compositor.effects_registrar(),
            feed: Arc::clone(&effect_feed),
            packages: cli.packages.clone(),
            state: cli.state.clone(),
            layout: variant,
            font: font_file,
            blocked: Arc::clone(&blocked),
            script_log: Arc::clone(&script_log),
        },
        start,
    ));
    let background_keys = Arc::new(BackgroundKeys::default());
    let scanner = Arc::new(ScannerOut::default());
    let (widgets, widget_inputs) = mpsc::channel();
    let caps = Arc::new(Mutex::new(KeyCaps::start(labels, keymap.clone(), Arc::clone(&changes), Arc::clone(&scanner), widgets.clone(), &cli.state, start)));
    if let Some(uart) = cli.scanner_uart.clone() {
        let keys = KeyFollower {
            caps: Arc::clone(&caps),
            keymap_file: cli.keymap.clone().map(|path| keymap_file::KeymapFile::new(path, variant, Instant::now())),
            keys: KeysByUsage::new(&keymap),
            layout: Layout::new(variant),
            effects: Arc::clone(&effects),
            effect_feed: Arc::clone(&effect_feed),
            background_keys: Arc::clone(&background_keys),
            down: BTreeSet::new(),
            effects_failed: false,
            background_failed: false,
            reports: ReportStats::default(),
            counted_since: Instant::now(),
        };
        platform::follow_scanner(uart, Arc::clone(&scanner), keys.into_report())?;
    }
    let folders = Folders { packages: cli.packages.clone() };
    let locale = kept_locale::KeptLocale::restore(&cli.state);
    let config = widgets::Config {
        packages: cli.packages.clone(),
        state: cli.state.clone(),
        start,
        font,
        drawing: compositor.widget_drawing(),
        blocked: Arc::clone(&blocked),
        caps: Arc::clone(&caps),
        scanner: Arc::clone(&scanner),
        script_log: Arc::clone(&script_log),
        layers: Arc::clone(&layers),
    };
    widgets::start(config, widget_inputs, Arc::clone(&changes), Arc::clone(&upstream))?;
    let over_usb = cli.usb_function.is_some();
    let listener = open_listener(&cli)?;

    let mailboxes = Arc::new(Mailboxes::new(compositor.doorbell()));
    let uploads = Arc::new(UploadProgress::new(compositor.doorbell()));
    let (on_screen, screen_owners) = mpsc::channel();
    let director = Director::start(
        director::Parts {
            packages: cli.packages,
            state: cli.state,
            blocked: Arc::clone(&blocked),
            registrar: compositor.registrar(),
            mailboxes: Arc::clone(&mailboxes),
            layout: variant,
            background_keys,
            upstream: Arc::clone(&upstream),
            script_log: Arc::clone(&script_log),
        },
        screen_owners,
        start,
    )?;
    let receiver = Receiver { mailboxes: Arc::clone(&mailboxes), director, widgets, folders, upstream, script_log, blocked, layers, effects, locale, caps };
    let progress = Arc::clone(&uploads);
    thread::Builder::new().name("receive".into()).spawn(move || accept_loop(&*listener, over_usb, &progress, &receiver))?;
    compose_loop(&mailboxes, &changes, &uploads, &effect_feed, &on_screen, compositor)
}

/// Where the host connects: over USB if there's a USB function for it, else over TCP.
fn open_listener(cli: &Cli) -> Result<Box<dyn Listener>> {
    if let Some(function) = &cli.usb_function {
        return Ok(Box::new(platform::start_usb_link(function)?));
    }
    let listener = TcpListener::bind(cli.listen).with_context(|| format!("listening on {}", cli.listen))?;
    println!("Waiting for the host on {}", cli.listen);
    Ok(Box::new(listener))
}

/// Follows the key scanner: relabels the keys while Shift or Fn is held, and sends key presses to the
/// key effects and the background. Nothing it hears is kept or logged.
struct KeyFollower {
    caps: Arc<Mutex<KeyCaps>>,
    keymap_file: Option<keymap_file::KeymapFile>,
    keys: KeysByUsage,
    layout: Layout,
    effects: Arc<KeyEffectSlot>,
    effect_feed: Arc<EffectFeed>,
    background_keys: Arc<BackgroundKeys>,
    down: BTreeSet<usize>,
    /// Said once, so a stopped effect renderer doesn't fill the log
    effects_failed: bool,
    background_failed: bool,
    /// How the key scanner has reported since `counted_since`
    reports: ReportStats,
    counted_since: Instant,
}

impl KeyFollower {
    fn into_report(mut self) -> impl FnMut(&ScannerKeyState) + Send + 'static {
        move |state| self.report(state)
    }

    /// The presses go out first: relabelling draws every key Shift or Fn changes, which a key effect
    /// shouldn't wait for.
    fn report(&mut self, state: &ScannerKeyState) {
        let report = key_presses::key_report(state, &self.keys, self.layout.keys.len());
        let changed = key_presses::changes(&self.down, &report.down, &self.layout.keys);
        self.count(&report, changed.len());
        self.down = report.down;
        let (feed, failed) = (&self.effect_feed, &mut self.effects_failed);
        self.effects.with_running(|effects| {
            for &change in &changed {
                if change.down {
                    feed.pressed(unix_micros());
                }
                if let Err(e) = effects.key(change)
                    && !std::mem::replace(failed, true)
                {
                    eprintln!("error: telling the key effects about a key: {e:#}");
                }
            }
        });
        for &change in &changed {
            if let Err(e) = self.background_keys.key(change)
                && !std::mem::replace(&mut self.background_failed, true)
            {
                eprintln!("error: telling the background about a key: {e:#}");
            }
        }
        let mut caps = self.caps.lock().expect("key caps poisoned");
        for change in &changed {
            caps.press(usize::from(change.key), change.down);
        }
        caps.follow(report.layer, report.shift);
        if let Some(keymap) = self.keymap_file.as_mut().and_then(|file| file.reread(Instant::now())) {
            self.keys = KeysByUsage::new(&keymap);
            caps.set_keymap(keymap);
        }
    }
}

impl KeyFollower {
    /// Every `EFFECT_REPORT_EVERY` that keys changed, says how the key scanner reported.
    fn count(&mut self, report: &key_presses::KeyReport, changed: usize) {
        self.reports.record(Instant::now(), report, changed);
        if self.counted_since.elapsed() < EFFECT_REPORT_EVERY {
            return;
        }
        let changed = self.reports.any_changes();
        let summary = self.reports.take_summary();
        if changed {
            println!("{summary}");
        }
        self.counted_since = Instant::now();
    }
}

#[cfg(windows)]
pub(crate) use glassdeck_widget::built_in_font;
pub(crate) use glassdeck_widget::load_font;

/// A font the receiver was started with, shared like the built-in one for as long as the receiver runs.
pub(crate) fn kept_for_good(font: fontdue::Font) -> &'static fontdue::Font {
    Box::leak(Box::new(font))
}

/// The keyboard's own keymap, or the built-in default when there's none or it can't be read; a
/// bad keymap must not leave the keys unlabelled, so it's reported and the default is used.
fn keymap(path: Option<&std::path::Path>, variant: Variant) -> Keymap {
    let Some(path) = path else { return Keymap::default_for(variant) };
    match keymap_file::read(path, variant) {
        Ok(keymap) => {
            println!("Key labels from {}", path.display());
            keymap
        }
        Err(e) => {
            eprintln!("error: reading the keymap {}: {e:#}; labelling keys from the built-in default", path.display());
            Keymap::default_for(variant)
        }
    }
}

/// What a connection's messages reach.
struct Receiver {
    mailboxes: Arc<Mailboxes>,
    director: SharedDirector,
    widgets: Sender<Input>,
    folders: Folders,
    upstream: Arc<Upstream>,
    script_log: Arc<ScriptLog>,
    blocked: Arc<BlockedPackages>,
    layers: Arc<LayersRunning>,
    effects: Arc<KeyEffectSlot>,
    locale: kept_locale::KeptLocale,
    caps: Arc<Mutex<KeyCaps>>,
}

/// The receiver is a server: one sender at a time, and a broken connection is reported, not fatal.
fn accept_loop(listener: &dyn Listener, over_usb: bool, uploads: &UploadProgress, receiver: &Receiver) {
    let Receiver { director, folders, upstream, script_log, blocked, layers, .. } = receiver;
    if let Err(e) = platform::init_decoder_thread() {
        eprintln!("error: starting the decoder: {e:#}");
        platform::exit_now(1);
    }
    let mut digests = put::Digests::default();
    loop {
        let result = listener.accept().and_then(|(session, from)| {
            println!("Sender connected from {from}");
            // Over TCP the keyboard only listens to itself, so that isn't the PC.
            if over_usb {
                platform::report_pc_connected();
            }
            upstream.connected(Arc::clone(&session));
            let (pieces, arriving) = mpsc::sync_channel(QUEUED_PIECES);
            let served = thread::scope(|scope| {
                thread::Builder::new()
                    .name("files".into())
                    .spawn_scoped(scope, || put::write_files(folders, arriving, upstream, uploads, director))?;
                upstream.send(&Message::Hello { version: glassdeck_proto::VERSION }).context("saying which Link this is")?;
                let inventory = Message::Inventory { packages: digests.inventory(folders)? };
                upstream.send(&inventory).context("telling the host what's installed")?;
                upstream.send(&blocked.message()).context("telling the host what's blocked")?;
                upstream.send(&layers.message()).context("telling the host how the layers' scripts are doing")?;
                script_log.set_host_listens(true);
                let served = serve(&*session, &pieces, receiver);
                drop(pieces);
                served
            });
            session.close();
            served
        });
        script_log.set_host_listens(false);
        upstream.disconnected();
        match result {
            Ok(()) => println!("Sender disconnected"),
            Err(e) => eprintln!("error: {e:#}"),
        }
        report(lock(director).sender_gone());
    }
}

/// Whether setting the clock has been reported, so a host that resends its time isn't logged every time.
static CLOCK_REPORTED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Sets the keyboard's clock to the host's; scripts follow the host's time and zone either way.
fn keep_host_time(unix_ms: u64, utc_offset_s: i32) {
    let set = platform::set_clock(unix_ms);
    let first = !CLOCK_REPORTED.swap(true, std::sync::atomic::Ordering::Relaxed);
    let time = match set {
        Ok(()) => {
            if first {
                println!("Clock set to the host's, UTC{utc_offset_s:+}s");
            }
            glassdeck_luau::HostTime { correction_s: 0, utc_offset_s }
        }
        Err(e) => {
            if first {
                eprintln!("error: {e:#}; scripts use the host's time anyway");
            }
            glassdeck_luau::HostTime::from_reading(unix_ms, utc_offset_s, std::time::SystemTime::now())
        }
    };
    glassdeck_luau::set_host_time(time);
}

struct Playback {
    info: StreamInfo,
    decoder: Decoder,
    clock: Option<PlayoutClock>,
    /// The stream's own feed, which takes over the screen at its first picture
    mailbox: Arc<Mailbox>,
}

/// What a connection is doing: nothing, or playing a stream.
enum Session {
    Idle,
    Streaming(Playback),
}

impl Session {
    fn state(&self) -> SessionState {
        match self {
            Self::Idle => SessionState::Idle,
            Self::Streaming(playback) => SessionState::Streaming(playback.info),
        }
    }
}

fn serve(connection: &dyn Connection, pieces: &SyncSender<PutFile>, receiver: &Receiver) -> Result<()> {
    let Receiver { mailboxes, director, widgets, folders, upstream, effects, blocked, locale, caps, .. } = receiver;
    let mut session = Session::Idle;

    while let Some(message) = Message::read_from(&mut Reading(connection))? {
        let received_us = unix_micros();
        let (next, action) = step(session.state(), &message)?;
        match action {
            Action::Begin(info) => {
                let mailbox = mailboxes.open();
                if info.background {
                    lock(director).host_pictures_began(Arc::clone(&mailbox));
                } else {
                    mailboxes.expect(mailbox.feed());
                    lock(director).handle(Event::StreamStarted)?;
                }
                let decoder = Decoder::new(&info)?;
                let what = if info.background { "the host's pictures of the background" } else { "a stream" };
                println!("Stream {}, {what}: {:?} {}x{} {:?} via {}", info.stream_id, info.codec, info.width, info.height, info.mode, decoder.name);
                session = Session::Streaming(Playback { info, decoder, clock: None, mailbox });
            }
            Action::Decode(frame) => {
                let Session::Streaming(playback) = &mut session else { unreachable!("step decodes only while streaming") };
                for picture in playback.decoder.decode(&frame.payload, frame.time_us)? {
                    let timing = match playback.info.mode {
                        Mode::Live { clock_offset_us } => Timing::Live {
                            capture_us: picture.time_us.saturating_add_signed(clock_offset_us),
                            received_us,
                            decoded_us: unix_micros(),
                        },
                        Mode::Paced => {
                            let clock =
                                *playback.clock.get_or_insert(PlayoutClock::start(picture.time_us, steady_micros(), PACED_PLAYOUT_DELAY_US));
                            Timing::Paced { late_us: wait_until(clock.due_us(picture.time_us)) }
                        }
                    };
                    playback.mailbox.put(ShownFrame { picture: platform::decoded(picture), timing });
                }
            }
            Action::End => {
                let Session::Streaming(ended) = std::mem::replace(&mut session, Session::Idle) else { unreachable!("step ends only a stream") };
                println!("Stream {} ended", ended.info.stream_id);
                match ended.info.background {
                    true => lock(director).host_pictures_ended()?,
                    false => lock(director).handle(Event::StreamEnded)?,
                }
            }
            Action::SelectBackground { name, runs_on } => report(lock(director).select(name, runs_on)),
            Action::SelectEffect(name) => report(effects.select(name)),
            Action::Blocked(packages) => {
                if blocked.heard(packages) {
                    report(lock(director).stop_blocked());
                    widgets.send(Input::BlockedChanged).context("the widget thread has stopped")?;
                }
            }
            Action::RemovePackages(names) => report(put::remove_packages(folders, names)),
            Action::SetWidgets(slots) => match placed_widgets(slots) {
                Ok(layout) => widgets.send(Input::SetWidgets(layout)).context("the widget thread has stopped")?,
                Err(e) => report(Err(e.context("the host's widget layout"))),
            },
            Action::BackgroundData(payload) => report(lock(director).background_data(payload.to_vec())),
            Action::EffectData(payload) => report(effects.effect_data(payload.to_vec())),
            Action::SetKeyLayers(payload) => report(caps.lock().expect("key caps poisoned").set_layers(payload).context("the host's key layers")),
            Action::WidgetData { instance, payload } => {
                widgets.send(Input::Data { instance, payload: payload.to_vec() }).context("the widget thread has stopped")?
            }
            Action::ScriptMessage { to: ScriptTarget::Background, kind, message, payload } => {
                report(lock(director).script_message(kind, message, payload.to_vec()));
            }
            Action::ScriptMessage { to: ScriptTarget::Effect, kind, message, payload } => report(effects.script_message(kind, message, payload.to_vec())),
            Action::ScriptMessage { to: ScriptTarget::Controller, kind, message, payload } => widgets
                .send(Input::ControllerMessage { kind, message, payload: payload.to_vec() })
                .context("the widget thread has stopped")?,
            Action::ScriptMessage { to: ScriptTarget::Layer(run), message, payload, .. } => widgets
                .send(Input::LayerMessage { run, message, payload: payload.to_vec() })
                .context("the widget thread has stopped")?,
            Action::LayerFailed { run, error } => {
                widgets.send(Input::LayerFailed { run, error: error.as_str().to_owned() }).context("the widget thread has stopped")?;
            }
            Action::ScriptMessage { to: ScriptTarget::Widget(instance), message, payload, .. } => widgets
                .send(Input::Message { instance, message, payload: payload.to_vec() })
                .context("the widget thread has stopped")?,
            Action::WidgetResource { instance, name, data } => widgets
                .send(Input::Resource { instance, name: name.to_owned(), data: data.to_vec() })
                .context("the widget thread has stopped")?,
            Action::HostTime { unix_ms, utc_offset_s } => keep_host_time(unix_ms, utc_offset_s),
            Action::HostLocale { language, hour24, fahrenheit, decimal } => locale.keep(glassdeck_luau::Locale {
                language: language.to_owned(),
                hour24,
                temperature: if fahrenheit { glassdeck_luau::Temperature::Fahrenheit } else { glassdeck_luau::Temperature::Celsius },
                decimal: decimal.to_owned(),
            }),
            Action::PutFile(put) => pieces.send(put.clone()).context("the file writer has stopped")?,
            Action::AnswerProbe { probe_sent_us } => {
                let reply = Message::ClockReply { probe_sent_us, received_us };
                upstream.send(&reply).context("answering a clock probe")?;
            }
        }
        debug_assert_eq!(session.state(), next, "the session moves as step says");
    }
    Ok(())
}

/// A layout from the Link, with each id checked; `widgets` checks sizes against what's installed.
fn placed_widgets(slots: &[WidgetSlot]) -> Result<Vec<PlacedWidget>> {
    slots
        .iter()
        .map(|slot| {
            let placement = Placement { x: slot.x.into(), y: slot.y.into(), w: slot.w.into(), h: slot.h.into() };
            Ok(PlacedWidget { package: QualifiedId::parse(&slot.package)?, placement })
        })
        .collect()
}

/// A failure that is logged, not fatal: the connection carries on.
pub(crate) fn report(result: Result<()>) {
    if let Err(e) = result {
        eprintln!("error: {e:#}");
    }
}
