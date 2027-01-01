//! glassdeckd: the one program that talks to the keyboard. It owns the Link, runs sources (each in a
//! worker process) and the widgets' PC halves, sends streams to WebRTC viewers, and takes requests
//! from the CLI over a local API.

mod active;
mod attached;
mod blocked;
mod api;
mod config;
mod error;
mod feeds;
mod host_canvas;
mod known_secrets;
mod layer_hosts;
mod link;
mod module_host;
mod restarts;
mod runner;
mod script_log;
mod streams;
mod system;
mod theme;
mod usb_link;
mod whep;
mod worker;

use std::net::SocketAddr;
use std::process::ExitCode;
use std::sync::{Arc, Mutex, mpsc};
use std::thread;

use anyhow::{Context, Result};
use clap::{Parser, Subcommand};

use blocked::BlockedPackages;
use script_log::ScriptLog;
use glassdeck_package::Blocked;
use active::ActivePackages;
use api::Api;
use config::{KeyboardAddress, Paths};
use link::{Heard, Uplink};
use module_host::HostCommand;
use glassdeck_api::{Event, KeyboardLink};
use runner::{Runner, RunnerEvent, StatusBoard};
use tokio::sync::broadcast;
use worker::CanvasFrames;

#[derive(Parser)]
#[command(about = "Glassdeck's host: owns the Link to the keyboard, runs sources and widgets' host halves")]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Run glassdeckd
    Run {
        /// `usb` (the default), or the keyboard's network address, overriding config.json
        #[arg(long)]
        keyboard: Option<KeyboardAddress>,
        /// Write output to the log file and close this console, as when started at login
        #[arg(long)]
        log: bool,
    },
    /// Start glassdeckd at login for this user
    Install,
    /// Stop starting glassdeckd at login
    Uninstall,
    /// A source worker, started by glassdeckd itself
    #[command(hide = true)]
    Source {
        #[arg(long)]
        uplink: SocketAddr,
    },
}

fn main() -> ExitCode {
    let result = match Cli::parse().command {
        Command::Run { keyboard, log } => run(keyboard, log),
        Command::Install => system::install(),
        Command::Uninstall => system::uninstall(),
        Command::Source { uplink } => worker::run(uplink),
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("error: {e:#}");
            if e.is::<system::AlreadyRunning>() { ExitCode::from(glassdeck_api::ALREADY_RUNNING_EXIT_CODE) } else { ExitCode::FAILURE }
        }
    }
}

/// How often glassdeckd looks at its offset from UTC and the user's regional settings, to pass a change on.
const SETTINGS_CHECK: std::time::Duration = std::time::Duration::from_secs(60);

/// Passes changes on to the keyboard: the host's time when its offset from UTC changes (daylight saving,
/// or a new time zone), and the regional settings, which glassdeckd's own host scripts follow too.
fn follow_time_zone_and_locale(uplink: &Uplink) {
    let mut offset = link::utc_offset_now();
    let mut locale = glassdeck_platform::preferences::locale().ok();
    loop {
        thread::sleep(SETTINGS_CHECK);
        let now = link::utc_offset_now();
        if now != offset {
            offset = now;
            uplink.resend_host_time();
        }
        match glassdeck_platform::preferences::locale() {
            Ok(read) if locale.as_ref() != Some(&read) => {
                glassdeck_luau::set_locale(read.clone());
                uplink.send_locale(&read);
                locale = Some(read);
            }
            Ok(_) => {}
            Err(e) => eprintln!("error: {e:#}"),
        }
    }
}

const MONITOR_CHECK: std::time::Duration = std::time::Duration::from_secs(2);

/// Starts the theme's monitor stream again when it can. Checked rather than heard from Windows, as a
/// quick unplug can end the stream without the list of monitors looking any different.
fn follow_monitors(api: &api::Api) {
    let mut before = None;
    let mut failing = false;
    loop {
        match glassdeck_capture::monitors::enumerate() {
            Ok(monitors) => {
                let now = streams::monitor_streams(&monitors);
                api.monitors_checked(before.as_deref().unwrap_or(&now), &now);
                before = Some(now);
                failing = false;
            }
            Err(e) => {
                if !failing {
                    eprintln!("error: listing monitors, trying again every {} s: {e:#}", MONITOR_CHECK.as_secs());
                }
                failing = true;
            }
        }
        thread::sleep(MONITOR_CHECK);
    }
}

/// Tells host scripts which app is in front.
fn follow_focused_app(module_host: mpsc::Sender<HostCommand>) {
    let heard = move |app: Result<Option<String>>| match app {
        // Only fails once the module host is gone, at shutdown.
        Ok(app) => drop(module_host.send(HostCommand::FocusedApp(app))),
        Err(e) => eprintln!("error: reading which app is in front: {e:#}"),
    };
    if let Err(e) = glassdeck_platform::watch_focused_app(Box::new(heard)) {
        eprintln!("error: watching which app is in front: {e:#}; host scripts won't get it");
    }
}

/// The uplink, telling the rest of glassdeckd what it hears: `clients` and the runner of the connection,
/// `sync` of each report of what the keyboard holds, and host scripts of what's theirs.
fn new_uplink(
    runner: mpsc::Sender<RunnerEvent>,
    clients: broadcast::Sender<Event>,
    sync: mpsc::Sender<()>,
    module_host: mpsc::Sender<HostCommand>,
    canvas_frames: Arc<CanvasFrames>,
) -> Uplink {
    Uplink::new(move |heard| {
        // Whoever listens only goes away as glassdeckd stops.
        match heard {
            Heard::Link(connection) => {
                if connection == KeyboardLink::Connected {
                    let _ = runner.send(RunnerEvent::LinkUp);
                }
                let _ = module_host.send(HostCommand::Keyboard(module_host::keyboard_is_there(&connection)));
                let _ = clients.send(Event::Link { connection });
            }
            Heard::Inventory => {
                let _ = sync.send(());
            }
            Heard::ScriptMessage(from, sent) => {
                let _ = module_host.send(HostCommand::Message(from, sent));
            }
            Heard::Blocked(packages) => {
                let _ = module_host.send(HostCommand::Blocked(packages));
            }
            Heard::CanvasFrame(frame) => canvas_frames.deliver(frame),
            Heard::ScriptLog(log) => {
                let _ = module_host.send(HostCommand::ScriptLog(log));
            }
            Heard::Layers { running, stopped } => {
                let _ = module_host.send(HostCommand::Layers(running));
                let _ = clients.send(Event::StoppedLayers { layers: stopped.into_iter().map(api::stopped_layer).collect() });
            }
        }
    })
}

/// Hands on the PC's regional settings and time, now and whenever they change.
fn follow_settings(uplink: Arc<Uplink>) -> Result<()> {
    match glassdeck_platform::preferences::locale() {
        Ok(locale) => {
            uplink.send_locale(&locale);
            glassdeck_luau::set_locale(locale);
        }
        Err(e) => eprintln!("error: {e:#}; host scripts and the keyboard use the default locale"),
    }
    thread::Builder::new().name("host settings".into()).spawn(move || follow_time_zone_and_locale(&uplink))?;
    Ok(())
}

fn run(keyboard: Option<KeyboardAddress>, log: bool) -> Result<()> {
    let paths = Paths::for_user()?;
    let _instance = system::single_instance(&paths.api)?;
    // Before the console goes to the log, so a bad config.json is reported where glassdeckd was started.
    let config = config::load(&paths, keyboard)?;
    if log {
        glassdeck_platform::log::to_file(&paths.log)?;
    }
    println!("glassdeckd: keyboard at {}, theme {}", config.keyboard, paths.theme.display());

    let token = new_token()?;
    let (published, _) = broadcast::channel(api::EVENT_BACKLOG);
    let (events, inbox) = mpsc::channel();
    let (reported, keyboard_reports) = mpsc::channel::<()>();
    let (module_host, module_host_inbox) = mpsc::channel();
    follow_focused_app(module_host.clone());
    let canvas_frames = Arc::new(CanvasFrames::default());
    let uplink = Arc::new(new_uplink(events.clone(), published.clone(), reported, module_host.clone(), Arc::clone(&canvas_frames)));
    let (tell_keyboard, tell_clients) = (Arc::clone(&uplink), published.clone());
    let blocked = Arc::new(BlockedPackages::open(paths.blocked.clone(), move |all| {
        tell_keyboard.set_blocked(all.iter().map(Blocked::to_wire).collect());
        let _ = tell_clients.send(Event::Blocked { packages: all.iter().map(blocked::to_api).collect() });
    }));
    uplink.set_blocked(blocked.all().iter().map(Blocked::to_wire).collect());
    let stream_changed = published.clone();
    let status = Arc::new(StatusBoard::new(move |status| {
        let _ = stream_changed.send(Event::Stream { status: status.clone() });
    }));
    let feeds = feeds::Feeds::new(token.clone());
    let (stream_changes, streams_changed) = mpsc::channel();
    let attachments = attached::Attachments::new(token.clone(), stream_changes);
    let stream_listener = std::net::TcpListener::bind("127.0.0.1:0").context("listening for attached streams")?;
    let stream_port = stream_listener.local_addr()?.port();
    let serving = Arc::clone(&attachments);
    thread::Builder::new().name("attached streams".into()).spawn(move || serving.serve(stream_listener))?;
    let runner = Runner::start(
        runner::Parts {
            uplink: Arc::clone(&uplink),
            token: token.clone(),
            status,
            feeds: Arc::clone(&feeds),
            attachments: Arc::clone(&attachments),
            canvas_frames,
        },
        events,
        inbox,
    )?;
    let linked = Arc::clone(&uplink);
    let (keyboard, rate) = (config.keyboard, config.link_bytes_per_sec);
    thread::Builder::new().name("link".into()).spawn(move || link::run(&linked, keyboard, rate))?;
    follow_settings(Arc::clone(&uplink))?;
    let held = ActivePackages::open(paths.active.clone())?;
    let current = theme::Current::restored(theme::load(&paths.theme)?, &theme::packages(&paths.active)?, &held);
    let running = current.active().cloned().unwrap_or_else(theme::ActiveTheme::starting);
    let script_log = Arc::new(ScriptLog::default());
    module_host::start(
        module_host::Parts {
            packages: paths.active.clone(),
            stores: paths.stores.clone(),
            theme: running,
            uplink: Arc::clone(&uplink),
            blocked: Arc::clone(&blocked),
            script_log: Arc::clone(&script_log),
            media: glassdeck_host::Media::watched(),
        },
        module_host.clone(),
        module_host_inbox,
    )?;
    let api = Arc::new(Api {
        token,
        runner,
        uplink,
        keyboard: config.keyboard,
        theme_problem: Mutex::new(current.problem().map(str::to_owned)),
        applied: Mutex::new(current.applied(&held)),
        active: Mutex::new(held),
        large_uploads: Mutex::new(0),
        theme_file: paths.theme.clone(),
        theme: Mutex::new(current),
        module_host,
        blocked,
        script_log,
        events: published,
        feeds,
        whep: Arc::default(),
        attachments,
        stream_port,
    });
    if let Err(e) = api.restore() {
        eprintln!("error: restoring the theme: {e:#}; the keyboard keeps showing its own");
    }
    start_followers(&api, streams_changed, keyboard_reports)?;
    api.serve(&paths.api)
}

/// Keeps `api` up to date with attached streams, monitors and what the keyboard says it holds.
fn start_followers(api: &Arc<Api>, streams_changed: mpsc::Receiver<attached::Change>, keyboard_reports: mpsc::Receiver<()>) -> Result<()> {
    let watching = Arc::clone(api);
    thread::Builder::new().name("stream changes".into()).spawn(move || {
        for change in streams_changed {
            watching.streams_changed(&change);
        }
    })?;
    let monitored = Arc::clone(api);
    thread::Builder::new().name("monitors".into()).spawn(move || follow_monitors(&monitored))?;
    let syncing = Arc::clone(api);
    thread::Builder::new().name("keyboard sync".into()).spawn(move || {
        for () in keyboard_reports {
            syncing.keyboard_reported();
        }
    })?;
    Ok(())
}

fn new_token() -> Result<String> {
    let mut bytes = [0u8; 24];
    getrandom::fill(&mut bytes).map_err(|e| anyhow::anyhow!("generating the API token: {e}"))?;
    Ok(bytes.iter().map(|b| format!("{b:02x}")).collect())
}
