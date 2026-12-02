mod blocked;
mod director;
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
mod gpu_driver;
mod local;
mod mailbox;
mod mp4;
#[cfg(any(target_os = "linux", test))]
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
mod on_screen_test;
mod overlay;
mod playout;
mod presentation;
mod put;
#[cfg(any(target_os = "linux", test))]
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
mod request;
#[cfg(any(target_os = "linux", test))]
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
mod scanout;
mod screen;
#[cfg(any(target_os = "linux", test))]
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
mod screenshot;
mod sessions;
mod stats;
mod update;
mod upstream;
#[cfg(any(target_os = "linux", test))]
mod usb_link;
mod widgets;

#[cfg(target_os = "linux")]
#[path = "linux/mod.rs"]
mod platform;
#[cfg(windows)]
#[path = "windows/mod.rs"]
mod platform;

use std::collections::HashMap;
use std::net::{SocketAddr, TcpListener};
use std::path::PathBuf;
use std::sync::mpsc::{self, Sender, SyncSender};
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};

use anyhow::{Context, Result};
use clap::Parser;
use glassdeck_luau::placement::{Placement, PlacedWidget};
use glassdeck_package::QualifiedId;
use glassdeck_proto::connection::{Connection, Reading};
use glassdeck_proto::{Action, Message, Mode, PACED_PLAYOUT_DELAY_US, PutFile, ScriptTarget, SessionState, StreamInfo, WidgetSlot, step, unix_micros};

use blocked::BlockedPackages;
use director::{Director, SharedDirector, lock};
use gpu_driver::GpuDriver;
use glassdeck_layout::{PANEL_HEIGHT, PANEL_WIDTH, Variant};
use glassdeck_layout::keymap::Keymap;
use mailbox::{Mailbox, ShownFrame, Timing};
use overlay::{Labels, Overlay};
use platform::{Compositor, Decoder};
use playout::{PlayoutClock, steady_micros, wait_until};
use presentation::Outcome;
use put::{Folders, QUEUED_PIECES};
use screen::Event;
use sessions::Listener;
use stats::{FrameTimes, LatencyStats};
use upstream::Upstream;
use widgets::{Changes, Input};

const STATS_INTERVAL: Duration = Duration::from_secs(1);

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
    /// A .ttf or .otf to draw labels and widgets with, instead of the built-in Noto Sans JP Bold
    #[arg(long)]
    font: Option<PathBuf>,
    /// Show the stream without key labels
    #[arg(long)]
    no_labels: bool,
    /// How the panel is mounted; Flux's keyboard turns it 180 degrees
    #[arg(long, value_enum, default_value_t = PanelRotation::Upright)]
    panel_rotation: PanelRotation,
    /// Which driver draws on the keyboard's GPU
    #[arg(long, value_enum, default_value_t = platform::DEFAULT_GPU_DRIVER)]
    gpu_driver: GpuDriver,
    /// The keyboard's own keymap document (Flux keeps it at /home/root/flux/config/keymap.json), so
    /// the labels follow remapped keys; without it, or if it can't be read, the built-in default
    #[arg(long)]
    keymap: Option<PathBuf>,
    /// The key scanner's serial link (/dev/ttyS3 on the keyboard), read for the keys held down;
    /// Shift relabels the keys with their shifted characters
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

/// How the panel is mounted. Flux's keyboard has it upside down (its Weston config says
/// `transform=rotate-180`), so the display controller turns every plane.
#[derive(Clone, Copy, Debug, PartialEq, Eq, clap::ValueEnum)]
pub enum PanelRotation {
    #[value(name = "0")]
    Upright,
    #[value(name = "180")]
    Turned180,
}

#[derive(Clone, Copy, clap::ValueEnum)]
enum KeyboardLayout {
    Ansi,
    Iso,
}

impl From<KeyboardLayout> for Variant {
    fn from(layout: KeyboardLayout) -> Self {
        match layout {
            KeyboardLayout::Ansi => Variant::Ansi,
            KeyboardLayout::Iso => Variant::Iso,
        }
    }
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

fn run() -> Result<()> {
    let cli = Cli::parse();
    update::exit_when_replaced()?;
    platform::report_running_build();
    let font = load_font(cli.font.as_deref())?;
    let variant = Variant::from(cli.layout);
    let labels = (!cli.no_labels).then(|| Labels { font: font.clone(), variant, keymap: keymap(cli.keymap.as_deref(), variant) });
    let gpu_driver = platform::gpu_driver(cli.gpu_driver)?;
    let compositor = Compositor::open(labels.clone(), cli.panel_rotation, gpu_driver.in_use())?;
    if cli.panel_rotation == PanelRotation::Turned180 {
        platform::turn_decoded_video()?;
    }
    let changes = Arc::new(Changes::new(compositor.doorbell()));
    if let (Some(uart), Some(labels)) = (cli.scanner_uart.clone(), labels) {
        let changes = Arc::clone(&changes);
        platform::follow_scanner(uart, move |shift| {
            let labelled = overlay::shift_changes(&labels.keymap, labels.variant, shift);
            for change in Overlay::key_labels(&labels, &labelled, PANEL_WIDTH as usize, PANEL_HEIGHT as usize) {
                changes.put(change);
            }
        })?;
    }
    let folders = Folders { packages: cli.packages.clone() };
    let upstream = Upstream::start().context("starting to send to the host")?;
    let blocked = Arc::new(BlockedPackages::open(&cli.state, Arc::clone(&upstream)));
    let config = widgets::Config {
        packages: cli.packages.clone(),
        state: cli.state.clone(),
        font,
        drawing: compositor.widget_drawing(),
        blocked: Arc::clone(&blocked),
    };
    let widgets = widgets::start(config, Arc::clone(&changes), Arc::clone(&upstream))?;
    let listener: Box<dyn Listener> = match &cli.usb_function {
        Some(function) => Box::new(platform::start_usb_link(function)?),
        None => {
            let listener = TcpListener::bind(cli.listen).with_context(|| format!("listening on {}", cli.listen))?;
            println!("Waiting for the host on {}", cli.listen);
            Box::new(listener)
        }
    };

    let mailbox = Arc::new(Mailbox::new(compositor.doorbell()));
    let director = Director::start(cli.packages, cli.state, Arc::clone(&blocked), gpu_driver, compositor.registrar(), Arc::clone(&mailbox), Arc::clone(&upstream))?;
    let producer = Arc::clone(&mailbox);
    thread::Builder::new().name("receive".into()).spawn(move || accept_loop(&*listener, &producer, &director, &widgets, &folders, &upstream, &blocked))?;
    compose_loop(&mailbox, &changes, compositor)
}

pub(crate) use glassdeck_widget::load_font;

/// The keyboard's own keymap, or the built-in default when there's none or it can't be read; a
/// bad keymap must not leave the keys unlabelled, so it's reported and the default is used.
fn keymap(path: Option<&std::path::Path>, variant: Variant) -> Keymap {
    let Some(path) = path else { return Keymap::default_for(variant) };
    match std::fs::read_to_string(path).map_err(anyhow::Error::from).and_then(|text| Keymap::parse(&text, variant)) {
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

/// The receiver is a server: one sender at a time, and a broken connection is reported, not fatal.
fn accept_loop(
    listener: &dyn Listener,
    mailbox: &Mailbox,
    director: &SharedDirector,
    widgets: &Sender<Input>,
    folders: &Folders,
    upstream: &Upstream,
    blocked: &BlockedPackages,
) {
    if let Err(e) = platform::init_decoder_thread() {
        eprintln!("error: starting the decoder: {e:#}");
        platform::exit_now(1);
    }
    let mut digests = put::Digests::default();
    loop {
        let mut state = SessionState::Idle;
        let result = listener.accept().and_then(|(session, from)| {
            println!("Sender connected from {from}");
            upstream.connected(Arc::clone(&session));
            let (pieces, arriving) = mpsc::sync_channel(QUEUED_PIECES);
            let served = thread::scope(|scope| {
                thread::Builder::new()
                    .name("files".into())
                    .spawn_scoped(scope, || put::write_files(folders, arriving, upstream, widgets, director))?;
                let inventory = Message::Inventory { packages: digests.inventory(folders)? };
                upstream.send(&inventory).context("telling the host what's installed")?;
                upstream.send(&blocked.message()).context("telling the host what's blocked")?;
                let served = serve(&*session, mailbox, director, widgets, &pieces, upstream, folders, blocked, &mut state);
                drop(pieces);
                served
            });
            session.close();
            served
        });
        upstream.disconnected();
        match result {
            Ok(()) => println!("Sender disconnected"),
            Err(e) => eprintln!("error: {e:#}"),
        }
        if matches!(state, SessionState::Streaming(_)) {
            report(lock(director).handle(Event::StreamEnded));
        }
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
}

fn serve(
    session: &dyn Connection,
    mailbox: &Mailbox,
    director: &SharedDirector,
    widgets: &Sender<Input>,
    pieces: &SyncSender<PutFile>,
    upstream: &Upstream,
    folders: &Folders,
    blocked: &BlockedPackages,
    state: &mut SessionState,
) -> Result<()> {
    let mut playback: Option<Playback> = None;

    while let Some(message) = Message::read_from(&mut Reading(session))? {
        let received_us = unix_micros();
        let (next, action) = step(*state, &message)?;
        *state = next;
        match action {
            Action::Begin(info) => {
                lock(director).handle(Event::StreamStarted)?;
                let decoder = Decoder::new(&info)?;
                println!("Stream {}: {:?} {}x{} {:?} via {}", info.stream_id, info.codec, info.width, info.height, info.mode, decoder.name);
                playback = Some(Playback { info, decoder, clock: None });
            }
            Action::Decode(frame) => {
                let playback = playback.as_mut().expect("session is streaming");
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
                    mailbox.put(ShownFrame { picture: platform::decoded(picture)?, timing });
                }
            }
            Action::End => {
                println!("Stream ended");
                playback = None;
                lock(director).handle(Event::StreamEnded)?;
            }
            Action::SelectBackground(name) => report(lock(director).select(name)),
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
            Action::ModuleData { instance, payload } => {
                widgets.send(Input::Data { instance, payload: payload.to_vec() }).context("the widget thread has stopped")?
            }
            Action::ScriptMessage { to: ScriptTarget::Background, kind, message, payload } => {
                report(lock(director).script_message(kind, message, payload.to_vec()));
            }
            Action::ScriptMessage { to: ScriptTarget::Widget(instance), message, payload, .. } => widgets
                .send(Input::Message { instance, message, payload: payload.to_vec() })
                .context("the widget thread has stopped")?,
            Action::ModuleResource { instance, name, data } => widgets
                .send(Input::Resource { instance, name: name.to_owned(), data: data.to_vec() })
                .context("the widget thread has stopped")?,
            Action::HostTime { unix_ms, utc_offset_s } => keep_host_time(unix_ms, utc_offset_s),
            Action::PutFile(put) => pieces.send(put.clone()).context("the file writer has stopped")?,
            Action::AnswerProbe { probe_sent_us } => {
                let reply = Message::ClockReply { probe_sent_us, received_us };
                upstream.send(&reply).context("answering a clock probe")?;
            }
        }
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

fn compose_loop(mailbox: &Mailbox, changes: &Changes, mut compositor: Compositor) -> Result<()> {
    let mut stats = LatencyStats::default();
    let mut stats_since = Instant::now();
    let mut in_flight: HashMap<u64, Timing> = HashMap::new();
    let mut next_token = 0;

    while compositor.is_open() {
        let (frame, replaced) = mailbox.take();
        stats = stats.replaced(replaced);
        let changed = changes.take();
        let idle = frame.is_none() && changed.is_empty();
        if !changed.is_empty() {
            compositor.show_changes(changed)?;
        }
        if let Some(ShownFrame { picture, timing }) = frame {
            in_flight.insert(next_token, timing);
            compositor.submit(picture, next_token)?;
            next_token += 1;
        }
        for outcome in compositor.poll()? {
            stats = match outcome {
                Outcome::Presented { token, at_us } => match in_flight.remove(&token).context("presented an unknown picture")? {
                    Timing::Live { capture_us, received_us, decoded_us } => {
                        stats.record(FrameTimes { capture_us, received_us, decoded_us, displayed_us: at_us })
                    }
                    Timing::Paced { late_us } => stats.record_paced(late_us),
                },
                Outcome::Dropped { token } => {
                    in_flight.remove(&token);
                    stats.replaced(1)
                }
            };
        }
        if idle {
            compositor.wait(STATS_INTERVAL.saturating_sub(stats_since.elapsed()))?;
        }

        if stats_since.elapsed() >= STATS_INTERVAL {
            compositor.answer_screenshot();
            compositor.answer_on_screen_test()?;
            if let Some(summary) = stats.summary(stats_since.elapsed().as_secs_f64()) {
                println!("recv: {summary}");
                compositor.set_status(&summary);
            }
            stats = LatencyStats::default();
            stats_since = Instant::now();
        }
    }
    Ok(())
}
