//! The local API: HTTP on 127.0.0.1 at a random port, with the port and token written to `api.json`.
//! The routes and their types are in glassdeck-api. Handlers run glassdeckd's blocking work on
//! tokio's blocking pool; `/events` streams what changes as it happens.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::mpsc::Sender;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use anyhow::{Context, Result, anyhow, bail};
use axum::extract::{FromRequest, Request, State};
use axum::http::header::AUTHORIZATION;
use axum::middleware::{self, Next};
use axum::response::sse::{self, KeepAlive, Sse};
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use axum::{Json, Router};
use glassdeck_api::{
    AppliedTheme,
    API_FORMAT_VERSION, ApiFile, AppliedPackage, ErrorCode, Event, HostVersions, LinkStatus, ShowState, Status, StoppedLayer, StreamEntry, StreamMode, Streams, Theme,
    ThemeApplied, ThemePush,
};
use glassdeck_capture::monitors;
use glassdeck_proto::{FileTarget, LARGE_FILE_BYTES, RunsOn};
use glassdeck_package::keyboard_build::Versions;
use glassdeck_package::{Board, QualifiedId};
use tokio::sync::broadcast;
use tokio_stream::StreamExt;
use tokio_stream::wrappers::BroadcastStream;

use crate::active::ActivePackages;
use crate::blocked::{self, BlockedPackages};
use crate::error::{Failure, answer, conflict};
use crate::link::Uplink;
use crate::module_host::HostCommand;
use crate::script_log::ScriptLog;
use crate::runner::{Choice, Reached, Runner};
use crate::attached::{Attachments, Change};
use crate::streams::{self, HostCanvas, MonitorStream, Playing, Stream, StreamName, monitor_streams};
use crate::active::AppliedCopy;
use crate::theme::{self, ActiveTheme, Current};

/// How long starting a source may take before the client is told it's still starting (CEF is the slow one).
const START_WAIT: Duration = Duration::from_secs(30);
/// Longer than the runner gives a worker to stop before killing it.
const STOP_WAIT: Duration = Duration::from_secs(15);
/// A stream snapshot's width: the app's keyboard preview shows it at about this size
const SNAPSHOT_WIDTH: u32 = 960;
const SNAPSHOT_QUALITY: u8 = 80;
/// Events a slow `/events` client may fall behind by before it's sent the whole status again.
pub const EVENT_BACKLOG: usize = 64;
const API_THREADS: usize = 2;
const MAX_BLOCKING_THREADS: usize = 16;

pub struct Api {
    pub token: String,
    pub runner: Runner,
    pub uplink: Arc<Uplink>,
    pub keyboard: crate::config::KeyboardAddress,
    /// Copies of the active theme's packages, which host sides run from. Locked after `theme`.
    pub active: Mutex<ActivePackages>,
    /// Large uploads running now; the source stays paused until the last one is answered.
    pub large_uploads: Mutex<usize>,
    /// Where the active theme is kept across restarts
    pub theme_file: PathBuf,
    /// Held while a theme is applied, so two never interleave, but not while its stream starts or stops.
    /// An upload can still take a while, so nothing on an async thread may lock it.
    pub theme: Mutex<Current>,
    /// `theme`'s problem, for the status, which can't wait for a theme to be applied
    pub theme_problem: Mutex<Option<String>>,
    /// The copies last applied, which the status can't wait for either. `active` can have newer ones, if
    /// a push fails after it's taken them in.
    pub applied: Mutex<BTreeMap<QualifiedId, AppliedCopy>>,
    pub module_host: Sender<HostCommand>,
    pub blocked: Arc<BlockedPackages>,
    pub script_log: Arc<ScriptLog>,
    pub events: broadcast::Sender<Event>,
    pub feeds: Arc<crate::feeds::Feeds>,
    pub whep: Arc<crate::whep::Sessions>,
    pub attachments: Arc<Attachments>,
    /// Where programs attach streams, for `api.json`
    pub stream_port: u16,
}

pub fn stopped_layer(stopped: glassdeck_proto::StoppedLayer) -> StoppedLayer {
    StoppedLayer { layer: stopped.layer, error: stopped.error.into_string() }
}

/// Held for the length of a large upload.
struct UploadPause<'a> {
    api: &'a Api,
}

impl Drop for UploadPause<'_> {
    fn drop(&mut self) {
        let mut running = self.api.large_uploads.lock().expect("upload count poisoned");
        *running -= 1;
        if *running == 0
            && let Err(e) = self.api.runner.resume_after_upload()
        {
            eprintln!("error: resuming the source after an upload: {e:#}");
        }
    }
}

/// A JSON body, refused as a bad request when it doesn't parse.
#[derive(FromRequest)]
#[from_request(via(Json), rejection(Failure))]
struct Body<T>(T);

type Reply<T> = Result<Json<T>, Failure>;

impl Api {
    /// Serves forever on this thread.
    pub fn serve(self: Arc<Self>, api_file: &Path) -> Result<()> {
        tokio::runtime::Builder::new_multi_thread()
            .worker_threads(API_THREADS)
            .max_blocking_threads(MAX_BLOCKING_THREADS)
            .thread_name("api")
            .enable_io()
            .enable_time()
            .build()
            .context("starting the API's runtime")?
            .block_on(self.serve_on(api_file))
    }

    async fn serve_on(self: Arc<Self>, api_file: &Path) -> Result<()> {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.context("starting the local API")?;
        let port = listener.local_addr()?.port();
        if let Some(folder) = api_file.parent() {
            std::fs::create_dir_all(folder)?;
        }
        let file = ApiFile { format: API_FORMAT_VERSION, port, stream_port: self.stream_port, token: self.token.clone() };
        std::fs::write(api_file, serde_json::to_vec_pretty(&file)?).with_context(|| format!("writing {}", api_file.display()))?;
        println!("API: http://127.0.0.1:{port} (token in {})", api_file.display());
        axum::serve(listener, router(self)).await.context("serving the local API")
    }

    fn publish(&self, event: Event) {
        let _ = self.events.send(event);
    }

    fn status(&self) -> Status {
        Status {
            versions: host_versions(),
            link: LinkStatus { keyboard: self.keyboard.to_string(), connection: self.uplink.link() },
            stream: self.runner.status(),
            theme_problem: self.theme_problem.lock().expect("theme problem poisoned").clone(),
            blocked: self.blocked.all().iter().map(blocked::to_api).collect(),
            applied: self.applied_now(&self.applied.lock().expect("applied copies poisoned")),
            stopped_layers: self.uplink.stopped_layers().into_iter().map(stopped_layer).collect(),
        }
    }

    /// It's locked until they're sent, so older ones never follow newer ones.
    fn publish_applied(&self) {
        let applied = self.applied.lock().expect("applied copies poisoned");
        self.publish(Event::Applied { applied: self.applied_now(&applied) });
    }

    fn applied_now(&self, applied: &BTreeMap<QualifiedId, AppliedCopy>) -> AppliedTheme {
        let inventory = self.uplink.inventory();
        let packages = applied
            .iter()
            .map(|(id, copy)| AppliedPackage {
                package: id.to_string(),
                content_hash: copy.content_hash.clone(),
                on_keyboard: inventory.as_ref().map(|held| held.get(&Board::file_name(id)) == Some(&copy.board_digest)),
            })
            .collect();
        AppliedTheme { packages }
    }

    fn streams(&self) -> Result<Streams> {
        let shown = self.chosen_stream().filter(|_| self.runner.status().worker().is_some());
        let streams = self
            .all_streams()?
            .into_iter()
            .map(|s| StreamEntry {
                name: s.name().as_str().to_owned(),
                mode: StreamMode::Live,
                from: s.from().to_owned(),
                shown: shown.as_ref() == Some(s.name()),
            })
            .collect();
        Ok(Streams { streams })
    }

    fn last_theme(&self) -> Theme {
        self.theme.lock().expect("theme poisoned").theme().clone()
    }

    fn chosen_stream(&self) -> Option<StreamName> {
        self.theme.lock().expect("theme poisoned").active()?.stream.clone()
    }

    /// What glassdeckd kept from last time, applied at start-up without waiting: a stream starts once
    /// the keyboard connects, and the keyboard is brought up to date when it says what it holds.
    pub fn restore(&self) -> Result<()> {
        let guard = self.theme.lock().expect("theme poisoned");
        let active = match &*guard {
            Current::Shown { active, .. } => active,
            Current::Unusable { problem, .. } => {
                eprintln!("error: couldn't load the saved theme, so the keyboard stays as it is until a theme is applied: {problem}");
                return Ok(());
            }
        };
        let held = self.active.lock().expect("active packages poisoned");
        self.runner.set_background(host_canvas(active, &held)?)?;
        if let Some(name) = &active.stream {
            match self.find_stream(name)? {
                Some(stream) => {
                    self.runner.play(stream.playing())?;
                }
                None => println!("Theme: {name} isn't available"),
            }
        }
        println!("Theme: background {}, {} widgets", active.background.package, active.widgets.len());
        Ok(())
    }

    fn apply_theme(&self, push: ThemePush) -> Result<ThemeApplied> {
        let change = self.make_active(push);
        self.publish_applied();
        Ok(ThemeApplied { stream: self.wait_for_stream(change?)? })
    }

    /// Makes `push.theme` the active one: takes in the packages it brings, brings the keyboard up to
    /// date, and drops what the theme no longer uses, here and on the keyboard. What's applied only
    /// changes if that works, even if some packages were taken in.
    fn make_active(&self, push: ThemePush) -> Result<StreamChange> {
        let ThemePush { theme, packages } = push;
        let mut guard = self.theme.lock().expect("theme poisoned");
        let mut held = self.active.lock().expect("active packages poisoned");
        for (id, pushed) in &packages {
            let id = QualifiedId::parse(id).map_err(|e| crate::error::bad_request(format!("{e:#}")))?;
            held.take_in(&id, pushed)?;
        }
        let installed = theme::installed(held.folder())?;
        let active = ActiveTheme::check(&theme, &installed)?;
        theme::refuse_secret_values(&active, &installed)?;
        refuse_host_only_on_the_keyboard(&active, &held)?;
        let stream_before = guard.active().and_then(|before| before.stream.clone());
        self.sync_keyboard(&active, &held)?;
        self.runner.set_background(host_canvas(&active, &held)?)?;
        let found = match &active.stream {
            Some(name) => self.find_stream(name)?,
            None => None,
        };
        theme::save(&self.theme_file, &theme)?;
        if self.module_host.send(HostCommand::Theme(active.clone())).is_err() {
            eprintln!("error: the module host has stopped");
        }
        held.keep_only(&active.package_ids())?;
        let chosen = active.stream.clone();
        *guard = Current::Shown { theme: theme.clone(), active };
        *self.theme_problem.lock().expect("theme problem poisoned") = None;
        *self.applied.lock().expect("applied copies poisoned") = guard.applied(&held);
        let change = self.change_stream(stream_before.as_ref(), chosen, found)?;
        drop((held, guard));
        self.publish(Event::Theme { theme });
        Ok(change)
    }

    /// Run when the keyboard says what it holds: brings it up to the active theme, if there is one.
    pub fn keyboard_reported(&self) {
        let guard = self.theme.lock().expect("theme poisoned");
        let Some(active) = guard.active() else { return };
        let held = self.active.lock().expect("active packages poisoned");
        if let Err(e) = self.sync_keyboard(active, &held) {
            eprintln!("error: bringing the keyboard up to date: {e:#}");
        }
        self.publish_applied();
        if self.module_host.send(HostCommand::BackgroundSelected).is_err() {
            eprintln!("error: the module host has stopped");
        }
    }

    /// Uploads what the keyboard lacks for `active`, switches it over, then removes what it no longer
    /// needs. Without a connection, the choice waits for the next connect, which runs this again.
    fn sync_keyboard(&self, active: &ActiveTheme, held: &ActivePackages) -> Result<()> {
        let needed = active.package_ids();
        if let Some(inventory) = self.uplink.inventory() {
            for id in &needed {
                let (board, digest) = held.board(id).with_context(|| format!("glassdeckd has no copy of {id}"))?;
                let name = Board::file_name(id);
                if inventory.get(&name) != Some(&digest) {
                    self.upload(id, &board)?;
                    self.uplink.record_installed(name, digest);
                }
            }
        }
        self.uplink.select_background(active.background.package.to_string(), active.runs_on);
        self.uplink.set_widgets(active.slots());
        self.uplink.set_key_layers(serde_json::to_vec(&active.key_layers)?);
        self.uplink.select_effect(active.effect_name());
        if let Some(inventory) = self.uplink.inventory() {
            let wanted: std::collections::BTreeSet<String> = needed.iter().map(Board::file_name).collect();
            let unused: Vec<String> = inventory.into_keys().filter(|name| !wanted.contains(name)).collect();
            if !unused.is_empty() {
                println!("Keyboard: removing {}", unused.join(", "));
                self.uplink.remove_packages(unused);
            }
        }
        Ok(())
    }

    /// Sends one board, and waits for the keyboard to have it in place. It starts it at once, before the rest is applied.
    fn upload(&self, id: &QualifiedId, board: &Path) -> Result<()> {
        let target = FileTarget::Package(Board::file_name(id));
        let size = std::fs::metadata(board).with_context(|| format!("reading {}", board.display()))?.len();
        let _pause = (size >= LARGE_FILE_BYTES).then(|| self.pause_for_upload()).transpose()?;
        let sent = Instant::now();
        let answered = self.uplink.put_file(target.clone(), board)?;
        answered.recv().context("the Link stopped before the keyboard answered")??;
        self.script_log.keyboard_starts_over(id.as_str(), sent);
        println!("Keyboard: installed {target}");
        Ok(())
    }

    /// The keyboard falls back to its own background, and the transfer gets the whole Link.
    fn pause_for_upload(&self) -> Result<UploadPause<'_>> {
        let mut running = self.large_uploads.lock().expect("upload count poisoned");
        if *running == 0 {
            self.runner.pause_for_upload()?;
        }
        *running += 1;
        Ok(UploadPause { api: self })
    }

    /// What the stream's monitor shows now, as a JPEG at most `SNAPSHOT_WIDTH` wide: the app's preview of a
    /// stream before it's applied, when nothing is encoding it yet.
    fn stream_snapshot(&self, name: &str) -> Result<Vec<u8>> {
        let stream = match self.attached_stream(name)? {
            Stream::Monitor(stream) => stream,
            Stream::Attached { name, .. } => {
                let still = self.attachments.still(&name).ok_or_else(|| crate::error::not_found(format!("{name} hasn't sent a picture yet")))?;
                return Ok(still.to_vec());
            }
        };
        let found = monitors::find(&monitors::MonitorQuery::Index(stream.monitor.index))?;
        let (bgra, (width, height)) = glassdeck_capture::capture_still(found.monitor)?;
        let rgb: Vec<u8> = bgra.as_chunks::<4>().0.iter().flat_map(|p| [p[2], p[1], p[0]]).collect();
        let mut image = image::RgbImage::from_raw(width, height, rgb).context("the frame's data doesn't match its size")?;
        if width > SNAPSHOT_WIDTH {
            image = image::imageops::thumbnail(&image, SNAPSHOT_WIDTH, height * SNAPSHOT_WIDTH / width);
        }
        let mut jpeg = Vec::new();
        image::codecs::jpeg::JpegEncoder::new_with_quality(&mut jpeg, SNAPSHOT_QUALITY).encode_image(&image).context("encoding the snapshot")?;
        Ok(jpeg)
    }

    fn attached_stream(&self, name: &str) -> Result<Stream> {
        let name = StreamName::parse(name).map_err(|e| crate::error::bad_request(format!("{e:#}")))?;
        self.find_stream(&name)?.ok_or_else(|| crate::error::not_found(format!("no stream {name} is attached")))
    }

    fn find_stream(&self, name: &StreamName) -> Result<Option<Stream>> {
        Ok(self.all_streams()?.into_iter().find(|s| s.name() == name))
    }

    fn all_streams(&self) -> Result<Vec<Stream>> {
        Ok(streams::all(monitor_streams(&monitors::enumerate()?), self.attachments.list()))
    }

    /// Run as programs attach and detach streams. A stream the theme shows starts on arrival, so the
    /// keyboard plays its own background until then.
    pub fn streams_changed(&self, change: &Change) {
        if let Change::Attached(name) = change {
            let guard = self.theme.lock().expect("theme poisoned");
            if guard.active().and_then(|active| active.stream.as_ref()) == Some(name) && self.runner.idle() {
                self.play_arrived(name, Playing::Attached(name.clone()));
            }
        }
        self.publish_streams();
    }

    /// Run with the monitors that were there and the ones there now. A monitor's stream ends when it
    /// goes, and starts again if the theme still shows it. One that failed waits for its monitor to come back.
    pub fn monitors_checked(&self, before: &[MonitorStream], now: &[MonitorStream]) {
        {
            let guard = self.theme.lock().expect("theme poisoned");
            if let Some(name) = guard.active().and_then(|active| active.stream.as_ref())
                && let Some(monitor) = now.iter().find(|monitor| monitor.name == *name)
                && self.runner.idle()
                && (!self.runner.failed() || before.iter().all(|monitor| monitor.name != *name))
            {
                self.play_arrived(name, Playing::Source(monitor.request()));
            }
        }
        if !before.iter().map(|m| &m.name).eq(now.iter().map(|m| &m.name)) {
            self.publish_streams();
        }
    }

    /// Only with `theme` locked, so this can't start a stream the theme no longer shows.
    fn play_arrived(&self, name: &StreamName, playing: Playing) {
        println!("Theme: {name} is available; showing it");
        if let Err(e) = self.runner.play(playing) {
            eprintln!("error: showing {name}: {e:#}");
        }
    }

    fn publish_streams(&self) {
        match self.streams() {
            Ok(streams) => self.publish(Event::Streams { streams }),
            Err(e) => eprintln!("error: listing streams: {e:#}"),
        }
    }

    /// Starts or stops the stream as the theme needs, without waiting for it. Only with `theme` locked.
    fn change_stream(&self, before: Option<&StreamName>, now: Option<StreamName>, found: Option<Stream>) -> Result<StreamChange> {
        let same = before == now.as_ref();
        match (now, found) {
            (None, _) if before.is_none() => Ok(StreamChange::None),
            (None, _) => Ok(StreamChange::Stopping(self.runner.stop()?)),
            (Some(name), None) => {
                println!("Theme: {name} isn't available");
                if !same && before.is_some() {
                    self.runner.stop()?;
                }
                Ok(StreamChange::Unavailable)
            }
            (Some(name), Some(stream)) => {
                let playing = stream.playing();
                let choice = match self.runner.current().filter(|_| same) {
                    Some(current) => current,
                    None => self.runner.play(playing.clone())?,
                };
                Ok(StreamChange::Starting { name, playing, choice })
            }
        }
    }

    /// Waits until the stream shows, fails, or is still starting after `START_WAIT`. Only with nothing locked.
    fn wait_for_stream(&self, change: StreamChange) -> Result<Option<ShowState>> {
        match change {
            StreamChange::None => Ok(None),
            StreamChange::Unavailable => Ok(Some(ShowState::Unavailable)),
            StreamChange::Stopping(choice) => match self.runner.wait_until_stopped(choice, STOP_WAIT) {
                true => Ok(None),
                false => Err(conflict("the theme is applied, but its old stream is still stopping")),
            },
            StreamChange::Starting { name, playing, choice } => match self.runner.wait_until_reached(choice, &playing, START_WAIT) {
                None => Ok(Some(ShowState::Starting)),
                Some(Reached::Streaming) => Ok(Some(ShowState::Shown)),
                Some(Reached::WaitingForKeyboard) => Ok(Some(ShowState::WaitingForKeyboard)),
                Some(Reached::PausedForUpload) => Ok(Some(ShowState::AfterUpload)),
                Some(Reached::Ended(said)) => bail!("the theme is applied, but stream:{name} {said}"),
                Some(Reached::Replaced) => Err(conflict(format!("another theme replaced this one before stream:{name} was shown"))),
            },
        }
    }
}

/// Refuses a canvas set to run on the keyboard when its board has no Murrine code, as the keyboard
/// can't draw it.
fn refuse_host_only_on_the_keyboard(active: &ActiveTheme, held: &ActivePackages) -> Result<()> {
    let id = &active.background.package;
    let Some((board, _)) = held.board(id).filter(|_| active.runs_on == RunsOn::Keyboard) else { return Ok(()) };
    if glassdeck_package::Board::open(&board)?.host_only() {
        return Err(crate::error::broken_package(id.as_str(), format!("Murrine can't compile {id}, so only this device can draw it")));
    }
    Ok(())
}

/// The canvas the host draws for `active`, if the host draws it.
fn host_canvas(active: &ActiveTheme, held: &ActivePackages) -> Result<Option<HostCanvas>> {
    if active.runs_on == RunsOn::Keyboard {
        return Ok(None);
    }
    let id = &active.background.package;
    let (board, digest) = held.board(id).with_context(|| format!("glassdeckd has no copy of {id}"))?;
    Ok(Some(HostCanvas { board, digest }))
}

/// What a new theme did to the stream, for `PUT /theme` to wait for.
enum StreamChange {
    None,
    Unavailable,
    Stopping(Choice),
    Starting { name: StreamName, playing: Playing, choice: Choice },
}

fn router(api: Arc<Api>) -> Router {
    Router::new()
        .route("/status", get(status))
        .route("/streams", get(list_streams))
        .route("/streams/{name}/snapshot", get(stream_snapshot))
        .route("/streams/{name}/whep", axum::routing::post(whep_offer))
        .route("/streams/{name}/whep/{session}", axum::routing::delete(whep_end))
        .route("/theme", get(get_theme).put(put_theme))
        .route("/script-log", get(script_log))
        .route("/events", get(events))
        .fallback(|| async { answer(ErrorCode::NotFound, "route not found".to_owned()) })
        .method_not_allowed_fallback(|| async { answer(ErrorCode::MethodNotAllowed, "this route doesn't support that method".to_owned()) })
        .layer(middleware::from_fn_with_state(Arc::clone(&api), authorize))
        .with_state(api)
}

async fn authorize(State(api): State<Arc<Api>>, request: Request, next: Next) -> Response {
    let expected = format!("Bearer {}", api.token);
    match request.headers().get(AUTHORIZATION) {
        Some(given) if given.as_bytes() == expected.as_bytes() => next.run(request).await,
        _ => answer(ErrorCode::Unauthorized, "missing or wrong token; it's in api.json".to_owned()),
    }
}

/// Runs glassdeckd's blocking work for one request off the async threads.
async fn blocking<T: Send + 'static>(api: Arc<Api>, work: impl FnOnce(&Api) -> Result<T> + Send + 'static) -> Reply<T> {
    Ok(Json(off_async(move || work(&api)).await?))
}

/// Runs `work` on tokio's blocking pool. A panic in it fails the request like any other error.
async fn off_async<T: Send + 'static>(work: impl FnOnce() -> Result<T> + Send + 'static) -> Result<T, Failure> {
    match tokio::task::spawn_blocking(work).await {
        Ok(result) => Ok(result?),
        Err(e) => Err(anyhow!("the request's handler panicked: {e}").into()),
    }
}

fn host_versions() -> HostVersions {
    let Versions { link, board, canvas, murrine, api } = Versions::CURRENT;
    HostVersions { link: link.to_string(), board, canvas, murrine, api: api.to_string() }
}

async fn status(State(api): State<Arc<Api>>) -> Reply<Status> {
    blocking(api, |api| Ok(api.status())).await
}

async fn script_log(State(api): State<Arc<Api>>) -> Json<glassdeck_api::ScriptLog> {
    Json(api.script_log.read())
}

async fn list_streams(State(api): State<Arc<Api>>) -> Reply<Streams> {
    blocking(api, Api::streams).await
}

/// WHEP: the page's SDP offer in, the answer out, and the session's URL to DELETE when it's done.
async fn whep_offer(State(api): State<Arc<Api>>, axum::extract::Path(name): axum::extract::Path<String>, offer: String) -> Result<Response, Failure> {
    let offer = crate::whep::Offer::parse(&offer).map_err(|e| crate::error::bad_request(format!("{e:#}")))?;
    let (looked_up, named) = (Arc::clone(&api), name.clone());
    let stream = off_async(move || looked_up.attached_stream(&named)).await?;
    let feed = crate::whep::Feed::for_offer(&offer, stream.codec()).map_err(|e| crate::error::bad_request(format!("{e:#}")))?;
    let (session, answer) = match (stream, feed) {
        (Stream::Monitor(stream), feed) => {
            let request = match feed {
                crate::whep::Feed::Stream(_) => stream.request(),
                crate::whep::Feed::Preview => stream.preview_request(),
            };
            let feeds = Arc::clone(&api.feeds);
            api.whep.start(offer, feed, move || feeds.watch(request)).await?
        }
        (Stream::Attached { name, codec }, crate::whep::Feed::Preview) => {
            return Err(crate::error::bad_request(format!("this page can't play {codec:?}, which {name} uses")).into());
        }
        (Stream::Attached { name, .. }, feed) => {
            let attachments = Arc::clone(&api.attachments);
            api.whep.start(offer, feed, move || attachments.tap_viewer(&name)).await?
        }
    };
    let location = format!("/streams/{name}/whep/{session}");
    Ok((
        axum::http::StatusCode::CREATED,
        [(axum::http::header::CONTENT_TYPE, "application/sdp".to_owned()), (axum::http::header::LOCATION, location)],
        answer,
    )
        .into_response())
}

async fn whep_end(State(api): State<Arc<Api>>, axum::extract::Path((_name, session)): axum::extract::Path<(String, u64)>) -> Result<Response, Failure> {
    if !api.whep.end(session) {
        return Err(crate::error::not_found(format!("WHEP session {session} not found")).into());
    }
    Ok(axum::http::StatusCode::NO_CONTENT.into_response())
}

async fn stream_snapshot(State(api): State<Arc<Api>>, axum::extract::Path(name): axum::extract::Path<String>) -> Result<Response, Failure> {
    let jpeg = off_async(move || api.stream_snapshot(&name)).await?;
    Ok(([(axum::http::header::CONTENT_TYPE, "image/jpeg")], jpeg).into_response())
}

async fn get_theme(State(api): State<Arc<Api>>) -> Reply<Theme> {
    blocking(api, |api| Ok(api.last_theme())).await
}

async fn put_theme(State(api): State<Arc<Api>>, Body(push): Body<ThemePush>) -> Reply<ThemeApplied> {
    blocking(api, move |api| api.apply_theme(push)).await
}

/// The whole status first, then each change. A client that falls behind gets the whole status again.
async fn events(State(api): State<Arc<Api>>) -> impl IntoResponse {
    let changes = BroadcastStream::new(api.events.subscribe());
    let first = Event::Status { status: api.status() };
    let resync = Arc::clone(&api);
    let events = tokio_stream::once(first)
        .chain(changes.map(move |change| change.unwrap_or_else(|_lagged| Event::Status { status: resync.status() })))
        .map(|event| sse::Event::default().json_data(event).map_err(|e| anyhow!("encoding an event: {e}")));
    Sse::new(events).keep_alive(KeepAlive::default())
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::sync::mpsc::{self, Receiver};

    use glassdeck_api::{PushedPackage, ThemeWidget};
    use glassdeck_proto::{HeldPackage, Message};

    use super::*;
    use crate::feeds::Feeds;
    use crate::runner::{self, StatusBoard};

    struct Scratch(PathBuf);

    impl Drop for Scratch {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    /// With no keyboard. `kept` is in `theme.json`, and none of its packages are held.
    fn api(name: &str, kept: &Theme) -> (Scratch, Api, Receiver<HostCommand>) {
        let folder = std::env::temp_dir().join(format!("glassdeckd-api-{name}-{}", std::process::id()));
        let theme_file = folder.join("theme.json");
        theme::save(&theme_file, kept).unwrap();
        let active = ActivePackages::open(folder.join("active")).unwrap();
        let current = Current::restored(theme::load(&theme_file).unwrap(), &theme::packages(active.folder()).unwrap(), &active);

        let uplink = Arc::new(Uplink::new(|_| {}));
        let (events, inbox) = mpsc::channel();
        let (feeds, attachments) = (Feeds::new(String::new()), Attachments::new(String::new(), mpsc::channel().0));
        let parts = runner::Parts {
            uplink: Arc::clone(&uplink),
            token: String::new(),
            status: Arc::new(StatusBoard::new(|_| {})),
            feeds: Arc::clone(&feeds),
            attachments: Arc::clone(&attachments),
            canvas_frames: Arc::default(),
        };
        let runner = Runner::start(parts, events, inbox).unwrap();
        let (module_host, commands) = mpsc::channel();
        let api = Api {
            token: String::new(),
            runner,
            uplink,
            keyboard: crate::config::KeyboardAddress::Usb,
            active: Mutex::new(active),
            large_uploads: Mutex::new(0),
            theme_file,
            theme_problem: Mutex::new(current.problem().map(str::to_owned)),
            applied: Mutex::default(),
            theme: Mutex::new(current),
            module_host,
            blocked: Arc::new(BlockedPackages::open(folder.join("blocked.json"), |_| {})),
            script_log: Arc::default(),
            events: broadcast::channel(EVENT_BACKLOG).0,
            feeds,
            whep: Arc::default(),
            attachments,
            stream_port: 0,
        };
        (Scratch(folder), api, commands)
    }

    fn starting() -> Theme {
        Theme::starting(glassdeck_proto::BUILT_IN_BACKGROUND, glassdeck_proto::BUILT_IN_EFFECT)
    }

    #[test]
    #[expect(clippy::result_large_err, reason = "a send that fails hands back the whole answer")]
    fn the_status_doesnt_wait_for_a_theme_to_be_applied() {
        let (_scratch, api, _commands) = api("status", &starting());
        let api = Arc::new(api);
        let _applying = (api.theme.lock().unwrap(), api.active.lock().unwrap());
        let (answered, answer) = mpsc::channel();
        let asked = Arc::clone(&api);
        std::thread::spawn(move || answered.send(asked.status()));
        assert!(answer.recv_timeout(Duration::from_secs(5)).is_ok());
    }

    #[test]
    fn whats_applied_only_changes_when_a_push_works() {
        let (scratch, api, _commands) = api("applied", &starting());
        let id = "widget.local.user.clock";
        let board_name = Board::file_name(&QualifiedId::parse(id).unwrap());
        let clock = |name: &str, script: &str| {
            let pushed = crate::active::tests::widget(&scratch.0, name, script);
            (pushed, glassdeck_package::content_hash(&scratch.0.join(name)).unwrap())
        };
        let ((first, first_hash), (second, second_hash)) = (clock("first", "return 1"), clock("second", "return 2"));
        let placed = ThemeWidget { package: id.into(), x: 0, y: 0, w: 64, h: 32, options: Default::default() };
        let theme = Theme { widgets: vec![placed], ..starting() };
        let push = |pushed: &PushedPackage| api.apply_theme(ThemePush { theme: theme.clone(), packages: BTreeMap::from([(id.to_owned(), pushed.clone())]) });
        let keyboard_has = |pushed: &PushedPackage| {
            let digest = glassdeck_package::file_digest(Path::new(&pushed.board)).unwrap();
            api.uplink.answered(Message::Inventory { packages: vec![HeldPackage { name: board_name.clone(), digest }] });
        };
        let mut events = api.events.subscribe();
        let mut check = |hash: &str, on_keyboard: Option<bool>, why: &str| {
            let expected = vec![AppliedPackage { package: id.into(), content_hash: hash.into(), on_keyboard }];
            assert_eq!(api.status().applied.packages, expected, "{why}");
            let told = std::iter::from_fn(|| events.try_recv().ok()).filter_map(|event| match event {
                Event::Applied { applied } => Some(applied.packages),
                _ => None,
            });
            assert_eq!(told.last(), Some(expected), "{why}");
        };
        assert!(api.status().applied.packages.is_empty(), "the built-in background isn't listed");

        push(&first).unwrap();
        check(&first_hash, None, "the keyboard hasn't said what it has");
        keyboard_has(&first);
        api.keyboard_reported();
        check(&first_hash, Some(true), "the keyboard has it");

        assert!(push(&second).is_err(), "there's no connection to send it over");
        check(&first_hash, Some(true), "it's taken in, but isn't applied");
        keyboard_has(&second);
        api.keyboard_reported();
        check(&first_hash, Some(false), "the keyboard has another copy than the one that was applied");

        push(&second).unwrap();
        check(&second_hash, Some(true), "the same copy works this time");
        let held = ActivePackages::open(scratch.0.join("active")).unwrap();
        let restored = Current::restored(theme::load(&api.theme_file).unwrap(), &theme::packages(held.folder()).unwrap(), &held);
        assert_eq!(restored.applied(&held), *api.applied.lock().unwrap(), "after a restart");

        api.apply_theme(ThemePush { theme: starting(), packages: BTreeMap::new() }).unwrap();
        assert!(api.status().applied.packages.is_empty(), "it isn't used any more");
    }

    /// Applies a clock whose first version stopped, and says why the new one did before the keyboard's `answer`.
    fn log_after_an_upload(name: &str, answer: impl Fn(FileTarget) -> Message) -> Vec<String> {
        let (scratch, api, _commands) = api(name, &starting());
        let id = "widget.local.user.clock";
        let says = |text: &str| {
            let line = glassdeck_proto::ScriptLine { kind: glassdeck_proto::ScriptLineKind::Error, ago_ms: 0, text: glassdeck_proto::LineText::new(text.into()) };
            api.script_log.add_from_keyboard(glassdeck_proto::ScriptLog { from: id.into(), lines: vec![line], left_out: 0 }, |text| text.as_str().to_owned());
        };
        let pushed = crate::active::tests::widget(&scratch.0, "clock", "return 1");
        let placed = ThemeWidget { package: id.into(), x: 0, y: 0, w: 64, h: 32, options: Default::default() };
        let push = ThemePush { theme: Theme { widgets: vec![placed], ..starting() }, packages: BTreeMap::from([(id.to_owned(), pushed)]) };
        api.uplink.connect_for_test();
        api.uplink.answered(Message::Inventory { packages: Vec::new() });
        says("old");
        std::thread::scope(|scope| {
            let applying = scope.spawn(|| api.apply_theme(push));
            let target = api.uplink.send_upload_for_test();
            says("new");
            api.uplink.answered(answer(target));
            let _ = applying.join().unwrap();
        });
        api.script_log.read().lines.into_iter().map(|line| line.text).collect()
    }

    #[test]
    fn the_log_starts_over_for_a_package_once_the_keyboard_has_its_new_version() {
        assert_eq!(log_after_an_upload("log", |target| Message::PutDone { target }), ["new"]);
    }

    #[test]
    fn a_refusal_names_the_package_it_is_about() {
        let refusal = |error: anyhow::Error| {
            let refused = error.downcast::<crate::error::Refused>().unwrap();
            (refused.code, refused.package.unwrap())
        };
        let id = "widget.local.user.clock";
        let (scratch, api, _commands) = api("names", &starting());
        let pushed = crate::active::tests::widget(&scratch.0, "clock", "return 1");
        let placed = ThemeWidget { package: id.into(), x: 0, y: 0, w: 64, h: 32, options: Default::default() };
        let theme = Theme { widgets: vec![placed], ..starting() };
        let push = |deck: &str, board: &str| {
            let pair = glassdeck_api::PushedPackage { deck: deck.into(), board: board.into() };
            ThemePush { theme: theme.clone(), packages: BTreeMap::from([(id.to_owned(), pair)]) }
        };
        let mixed_up = api.apply_theme(push(&pushed.board, &pushed.board)).unwrap_err();
        assert_eq!(refusal(mixed_up), (ErrorCode::BrokenPackage, id.to_owned()));

        api.uplink.connect_for_test();
        api.uplink.answered(Message::Inventory { packages: Vec::new() });
        let refused = std::thread::scope(|scope| {
            let applying = scope.spawn(|| api.apply_theme(push(&pushed.deck, &pushed.board)));
            let target = api.uplink.send_upload_for_test();
            api.uplink.answered(Message::PutRefused { target, reason: "the disk is full".into() });
            applying.join().unwrap().unwrap_err()
        });
        assert_eq!(refusal(refused), (ErrorCode::KeyboardRefused, id.to_owned()));
    }

    #[test]
    fn a_new_version_that_the_keyboard_refuses_leaves_the_log_as_it_was() {
        assert_eq!(log_after_an_upload("log-refused", |target| Message::PutRefused { target, reason: "the disk is full".into() }), ["old", "new"]);
    }

    /// Attaches a stream that never sends a picture.
    fn attach(api: &Api, name: &str) -> (glassdeck_stream::Controls, glassdeck_stream::Sender) {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        let serving = Arc::clone(&api.attachments);
        std::thread::spawn(move || serving.serve(listener));
        glassdeck_stream::attach(address, "", name, glassdeck_stream::Mode::Live, glassdeck_stream::Codec::H264).unwrap()
    }

    #[test]
    #[expect(clippy::result_large_err, reason = "a send that fails hands back the whole answer")]
    fn a_stream_thats_starting_doesnt_hold_up_other_themes() {
        let (_scratch, api, _commands) = api("slow", &starting());
        let (mut controls, _sender) = attach(&api, "slow");
        let api = Arc::new(api);
        let push = |theme: Theme| {
            let (answered, answer) = mpsc::channel();
            let api = Arc::clone(&api);
            std::thread::spawn(move || answered.send(api.apply_theme(ThemePush { theme, packages: BTreeMap::new() })));
            answer
        };
        let streaming = Theme { stream: Some("slow".into()), ..starting() };
        let first = push(streaming.clone());
        assert_eq!(controls.recv().unwrap(), Some(glassdeck_stream::Control::Activate));

        let (read, reads) = mpsc::channel();
        let reading = Arc::clone(&api);
        std::thread::spawn(move || read.send(reading.last_theme()));
        assert_eq!(reads.recv_timeout(Duration::from_secs(5)).expect("reading the theme waited for the stream"), streaming);
        assert_eq!(push(starting()).recv_timeout(Duration::from_secs(5)).expect("another theme waited for the stream").unwrap().stream, None);
        assert!(first.recv_timeout(Duration::from_secs(5)).expect("it's still waiting for a replaced stream").is_err());
        assert_eq!(api.last_theme(), starting());
    }

    #[test]
    fn the_same_stream_isnt_started_again_while_its_starting() {
        let (_scratch, api, _commands) = api("same", &starting());
        let (mut controls, sender) = attach(&api, "same");
        let api = Arc::new(api);
        let push = || {
            let (answered, answer) = mpsc::channel();
            let api = Arc::clone(&api);
            let theme = Theme { stream: Some("same".into()), ..starting() };
            std::thread::spawn(move || answered.send(api.apply_theme(ThemePush { theme, packages: BTreeMap::new() })));
            answer
        };
        let first = push();
        assert_eq!(controls.recv().unwrap(), Some(glassdeck_stream::Control::Activate));
        let second = push();
        api.streams_changed(&Change::Attached(StreamName::parse("same").unwrap()));
        assert!(second.recv_timeout(Duration::from_millis(300)).is_err(), "it waits for the same start");
        assert_eq!(api.runner.status().worker(), Some(1));
        drop((controls, sender));
        for answer in [first, second] {
            let error = answer.recv_timeout(Duration::from_secs(5)).unwrap().unwrap_err().to_string();
            assert!(error.contains("the theme is applied") && error.contains("detached"), "{error}");
        }
        assert_eq!(api.last_theme().stream.as_deref(), Some("same"));
    }

    #[test]
    fn switching_to_a_stream_that_isnt_there_stops_the_old_one() {
        let (_scratch, api, _commands) = api("gone", &starting());
        let (mut controls, _sender) = attach(&api, "old");
        let (told, hear) = mpsc::channel();
        std::thread::spawn(move || while let Ok(Some(control)) = controls.recv() && told.send(control).is_ok() {});
        let heard = || hear.recv_timeout(Duration::from_secs(5));
        let api = Arc::new(api);
        let first = Arc::clone(&api);
        let old = Theme { stream: Some("old".into()), ..starting() };
        std::thread::spawn(move || first.apply_theme(ThemePush { theme: old, packages: BTreeMap::new() }));
        assert_eq!(heard(), Ok(glassdeck_stream::Control::Activate));
        let gone = Theme { stream: Some("gone".into()), ..starting() };
        let applied = api.apply_theme(ThemePush { theme: gone, packages: BTreeMap::new() }).unwrap();
        assert_eq!(applied.stream, Some(ShowState::Unavailable));
        assert_eq!(heard(), Ok(glassdeck_stream::Control::Deactivate), "the old stream is still playing");
    }

    #[test]
    fn a_monitors_stream_starts_when_its_back_but_a_failed_one_isnt_tried_over_and_over() {
        let kept = Theme { stream: Some("monitor-not-real".into()), ..starting() };
        let (_scratch, api, _commands) = api("monitor", &kept);
        let info = monitors::MonitorInfo { index: 99, name: "Not real".into(), width: 1920, height: 1080, refresh_hz: 60 };
        let there = monitor_streams(&[info]);
        // The test's own program isn't a source worker, so each one fails.
        let wait_for_failure = || {
            let deadline = std::time::Instant::now() + Duration::from_secs(20);
            while !api.runner.idle() {
                assert!(std::time::Instant::now() < deadline, "it's still running");
                std::thread::sleep(Duration::from_millis(5));
            }
            assert!(api.runner.failed());
        };
        api.monitors_checked(&[], &[]);
        assert!(api.runner.idle(), "it isn't there yet");
        api.monitors_checked(&there, &there);
        assert!(!api.runner.idle(), "it's there, and hasn't failed");
        wait_for_failure();
        api.monitors_checked(&there, &there);
        assert!(api.runner.idle(), "it failed, and its monitor has been there since");
        api.monitors_checked(&[], &there);
        assert!(!api.runner.idle(), "its monitor came back");
        wait_for_failure();
    }

    #[test]
    fn a_theme_that_cant_be_shown_is_kept_until_one_is_pushed() {
        let mut kept = starting();
        kept.background.package = "background.local.user.aurora".into();
        let (_scratch, api, commands) = api("kept", &kept);
        api.restore().unwrap();
        api.keyboard_reported();
        assert!(api.status().theme_problem.unwrap().contains("aurora"));
        assert_eq!((api.last_theme(), theme::load(&api.theme_file).unwrap()), (kept.clone(), kept.clone()));

        let push = |theme: &Theme| api.apply_theme(ThemePush { theme: theme.clone(), packages: BTreeMap::new() });
        assert!(push(&kept).is_err(), "its packages still aren't held");
        assert!(api.status().theme_problem.is_some());
        assert_eq!((api.last_theme(), theme::load(&api.theme_file).unwrap()), (kept.clone(), kept.clone()));
        assert!(commands.try_recv().is_err(), "none of it runs");

        push(&starting()).unwrap();
        assert_eq!(api.status().theme_problem, None);
        assert_eq!((api.last_theme(), theme::load(&api.theme_file).unwrap()), (starting(), starting()));
        assert!(matches!(commands.try_recv(), Ok(HostCommand::Theme(active)) if active == ActiveTheme::starting()));
        api.keyboard_reported();
        assert!(matches!(commands.try_recv(), Ok(HostCommand::BackgroundSelected)));
    }
}
