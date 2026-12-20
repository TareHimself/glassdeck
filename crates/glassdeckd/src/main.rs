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
mod link;
mod module_host;
mod restarts;
mod runner;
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
use glassdeck_package::Blocked;
use active::ActivePackages;
use api::Api;
use config::{KeyboardAddress, Paths};
use link::Uplink;
use glassdeck_api::{Event, KeyboardLink};
use runner::{Runner, RunnerEvent, StatusBoard};
use tokio::sync::broadcast;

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
        #[arg(long)]
        token: String,
    },
}

fn main() -> ExitCode {
    let result = match Cli::parse().command {
        Command::Run { keyboard, log } => run(keyboard, log),
        Command::Install => system::install(),
        Command::Uninstall => system::uninstall(),
        Command::Source { uplink, token } => worker::run(uplink, &token),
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
                    eprintln!("error: listing monitors, which is tried again every {} s: {e:#}", MONITOR_CHECK.as_secs());
                }
                failing = true;
            }
        }
        thread::sleep(MONITOR_CHECK);
    }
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
    let (link_up, link_changed) = (events.clone(), published.clone());
    let (reported, keyboard_reports) = mpsc::channel::<()>();
    let (module_host, module_host_inbox) = mpsc::channel();
    let heard = module_host.clone();
    let keyboard_news = module_host.clone();
    let keyboard_blocked = module_host.clone();
    let focus_news = module_host.clone();
    if let Err(e) = glassdeck_platform::watch_focused_app(Box::new(move |app| drop(focus_news.send(module_host::HostCommand::FocusedApp(app))))) {
        eprintln!("error: host scripts won't hear which app is in front: {e:#}");
    }
    let canvas_frames = Arc::new(worker::CanvasFrames::default());
    let drawing = Arc::clone(&canvas_frames);
    let uplink = Arc::new(Uplink::new(
        move |connection| {
            if connection == KeyboardLink::Connected {
                let _ = link_up.send(RunnerEvent::LinkUp);
            }
            let _ = keyboard_news.send(module_host::HostCommand::Keyboard(module_host::keyboard_is_there(&connection)));
            let _ = link_changed.send(Event::Link { connection });
        },
        move || {
            let _ = reported.send(());
        },
        move |from, sent| {
            let _ = heard.send(module_host::HostCommand::Message(from, sent));
        },
        move |packages| {
            let _ = keyboard_blocked.send(module_host::HostCommand::Blocked(packages));
        },
        move |frame| drawing.deliver(frame),
    ));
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
    let runner = Runner::start(Arc::clone(&uplink), token.clone(), events, inbox, status, Arc::clone(&feeds), Arc::clone(&attachments), canvas_frames)?;
    let linked = Arc::clone(&uplink);
    let (keyboard, rate) = (config.keyboard, config.link_bytes_per_sec);
    thread::Builder::new().name("link".into()).spawn(move || link::run(&linked, keyboard, rate))?;
    let timed = Arc::clone(&uplink);
    match glassdeck_platform::preferences::locale() {
        Ok(locale) => {
            timed.send_locale(&locale);
            glassdeck_luau::set_locale(locale);
        }
        Err(e) => eprintln!("error: {e:#}; host scripts and the keyboard use the default locale"),
    }
    thread::Builder::new().name("host settings".into()).spawn(move || follow_time_zone_and_locale(&timed))?;
    let held = ActivePackages::open(paths.active.clone())?;
    let current = theme::Current::restored(theme::load(&paths.theme)?, &theme::packages(&paths.active)?, &held, &theme::load_layers(&paths.key_layers)?);
    let running = current.active().cloned().unwrap_or_else(theme::ActiveTheme::starting);
    module_host::start(paths.active.clone(), paths.stores.clone(), running, Arc::clone(&uplink), Arc::clone(&blocked), glassdeck_host::Media::watched(), module_host.clone(), module_host_inbox)?;
    let api = Arc::new(Api {
        token,
        runner,
        uplink,
        keyboard: config.keyboard,
        theme_problem: Mutex::new(current.problem().map(str::to_owned)),
        applied: Mutex::new(current.copies(&held)),
        active: Mutex::new(held),
        large_uploads: Mutex::new(0),
        theme_file: paths.theme.clone(),
        key_layers_file: paths.key_layers.clone(),
        theme: Mutex::new(current),
        module_host,
        blocked,
        events: published,
        feeds,
        whep: Arc::default(),
        attachments,
        stream_port,
    });
    if let Err(e) = api.restore() {
        eprintln!("error: restoring the theme: {e:#}; the keyboard keeps its own");
    }
    let watching = Arc::clone(&api);
    thread::Builder::new().name("stream changes".into()).spawn(move || {
        for change in streams_changed {
            watching.streams_changed(&change);
        }
    })?;
    let monitored = Arc::clone(&api);
    thread::Builder::new().name("monitors".into()).spawn(move || follow_monitors(&monitored))?;
    let syncing = Arc::clone(&api);
    thread::Builder::new().name("keyboard sync".into()).spawn(move || {
        for () in keyboard_reports {
            syncing.keyboard_reported();
        }
    })?;
    api.serve(&paths.api)
}

fn new_token() -> Result<String> {
    let mut bytes = [0u8; 24];
    getrandom::fill(&mut bytes).map_err(|e| anyhow::anyhow!("generating the API token: {e}"))?;
    Ok(bytes.iter().map(|b| format!("{b:02x}")).collect())
}
