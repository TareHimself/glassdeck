//! The local API: HTTP on 127.0.0.1 at a random port, with the port and token written to `api.json`.
//! The routes and their types are in glassdeck-api. Handlers run glassdeckd's blocking work on
//! tokio's blocking pool; `/events` streams what changes as it happens.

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
    API_FORMAT_VERSION, ApiFile, ErrorCode, Event, LinkStatus, ShowState, Status, StreamEntry, StreamMode, StreamState, Streams, Theme,
    ThemeApplied, ThemePush,
};
use glassdeck_capture::monitors;
use glassdeck_proto::{FileTarget, LARGE_FILE_BYTES};
use tokio::sync::broadcast;
use tokio_stream::StreamExt;
use tokio_stream::wrappers::BroadcastStream;

use crate::active::ActivePackages;
use crate::error::{Failure, answer, conflict};
use crate::link::Uplink;
use crate::module_host::HostCommand;
use crate::runner::{Runner, RunnerEvent};
use crate::attached::{Attachments, Change};
use crate::streams::{self, Playing, Stream, StreamName, monitor_streams};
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
    /// Held while a theme is applied, so two never interleave. That can take a while, so nothing on an
    /// async thread may lock it.
    pub theme: Mutex<Current>,
    /// `theme`'s problem, for the status, which can't wait for a theme to be applied
    pub theme_problem: Mutex<Option<String>>,
    pub module_host: Sender<HostCommand>,
    pub events: broadcast::Sender<Event>,
    pub feeds: Arc<crate::feeds::Feeds>,
    pub whep: Arc<crate::whep::Sessions>,
    pub attachments: Arc<Attachments>,
    /// Where programs attach streams, for `api.json`
    pub stream_port: u16,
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
            && let Err(e) = self.api.runner.send(RunnerEvent::ResumeAfterUpload)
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
            link: LinkStatus { keyboard: self.keyboard.to_string(), connection: self.uplink.link() },
            stream: self.runner.status(),
            theme_problem: self.theme_problem.lock().expect("theme problem poisoned").clone(),
        }
    }

    fn streams(&self) -> Result<Streams> {
        let shown = self.chosen_stream().filter(|_| self.runner.status().worker.is_some());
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
                eprintln!("error: the kept theme can't be shown, so the keyboard is left as it is until one is pushed: {problem}");
                return Ok(());
            }
        };
        if let Some(name) = &active.stream {
            match self.find_stream(name)? {
                Some(stream) => self.runner.send(RunnerEvent::Start(stream.playing()))?,
                None => println!("Theme: {name} isn't there now"),
            }
        }
        println!("Theme: background {}, {} widgets", active.background.package, active.widgets.len());
        Ok(())
    }

    /// Makes `push.theme` the active one: takes in the packages it brings, brings the keyboard up to
    /// date, and drops what the theme no longer uses, here and on the keyboard.
    fn apply_theme(&self, push: ThemePush) -> Result<ThemeApplied> {
        let ThemePush { theme, packages } = push;
        let mut guard = self.theme.lock().expect("theme poisoned");
        let mut held = self.active.lock().expect("active packages poisoned");
        for (id, pushed) in &packages {
            held.take_in(id, pushed)?;
        }
        let active = ActiveTheme::check(&theme, &theme::installed(held.folder())?)?;
        let stream_before = guard.active().and_then(|before| before.stream.clone());
        self.sync_keyboard(&active, &held)?;
        let stream = match &active.stream {
            Some(name) if stream_before.as_ref() != Some(name) || self.runner.status().worker.is_none() => Some(self.show(name)?),
            Some(_) => Some(ShowState::Shown),
            None if stream_before.is_some() => {
                self.stop_stream()?;
                None
            }
            None => None,
        };
        theme::save(&self.theme_file, &theme)?;
        if self.module_host.send(HostCommand::Theme(active.clone())).is_err() {
            eprintln!("error: the module host has stopped");
        }
        held.keep_only(&active.package_ids())?;
        *guard = Current::Shown { theme: theme.clone(), active };
        *self.theme_problem.lock().expect("theme problem poisoned") = None;
        drop((held, guard));
        self.publish(Event::Theme { theme });
        Ok(ThemeApplied { stream })
    }

    /// Run when the keyboard says what it holds: brings it up to the active theme, if there is one.
    pub fn keyboard_reported(&self) {
        let guard = self.theme.lock().expect("theme poisoned");
        let Some(active) = guard.active() else { return };
        let held = self.active.lock().expect("active packages poisoned");
        if let Err(e) = self.sync_keyboard(active, &held) {
            eprintln!("error: bringing the keyboard up to date: {e:#}");
        }
        if self.module_host.send(HostCommand::BackgroundSelected).is_err() {
            eprintln!("error: the module host has stopped");
        }
    }

    /// Uploads what the keyboard lacks for `active`, switches it over, then removes what it no longer
    /// needs. Without a connection, the choice waits for the next connect, which runs this again.
    fn sync_keyboard(&self, active: &ActiveTheme, held: &ActivePackages) -> Result<()> {
        let needed: Vec<String> = active.package_ids().into_iter().collect();
        if let Some(inventory) = self.uplink.inventory() {
            for id in &needed {
                let id = glassdeck_package::QualifiedId::parse(id)?;
                let (board, digest) = held.board(&id).with_context(|| format!("glassdeckd holds no copy of {id}"))?;
                let name = glassdeck_package::Board::file_name(&id);
                if inventory.get(&name) != Some(&digest) {
                    self.upload(&name, &board)?;
                    self.uplink.record_installed(name, digest);
                }
            }
        }
        self.uplink.select_background(active.background.package.to_string());
        self.uplink.set_widgets(active.slots());
        if let Some(inventory) = self.uplink.inventory() {
            let wanted: std::collections::BTreeSet<String> =
                needed.iter().map(|id| format!("{id}.{}", glassdeck_package::Board::EXTENSION)).collect();
            let unused: Vec<String> = inventory.into_keys().filter(|name| !wanted.contains(name)).collect();
            if !unused.is_empty() {
                println!("Keyboard: removing {}", unused.join(", "));
                self.uplink.remove_packages(unused);
            }
        }
        Ok(())
    }

    /// Sends one board, and waits for the keyboard to have it in place.
    fn upload(&self, name: &str, board: &Path) -> Result<()> {
        let target = FileTarget::Package(name.to_owned());
        let size = std::fs::metadata(board).with_context(|| format!("reading {}", board.display()))?.len();
        let _pause = (size >= LARGE_FILE_BYTES).then(|| self.pause_for_upload()).transpose()?;
        let answered = self.uplink.put_file(target.clone(), board)?;
        answered.recv().context("the Link stopped before the keyboard answered")??;
        println!("Keyboard: installed {target}");
        Ok(())
    }

    /// The keyboard falls back to its own background, and the transfer gets the whole Link.
    fn pause_for_upload(&self) -> Result<UploadPause<'_>> {
        let mut running = self.large_uploads.lock().expect("upload count poisoned");
        if *running == 0 {
            self.runner.send(RunnerEvent::PauseForUpload)?;
        }
        *running += 1;
        Ok(UploadPause { api: self })
    }

    /// `None` when no monitor has that stream's name now.
    /// What the stream's monitor shows now, as a JPEG at most `SNAPSHOT_WIDTH` wide: the app's preview of a
    /// stream before it's applied, when nothing is encoding it yet.
    fn stream_snapshot(&self, name: &str) -> Result<Vec<u8>> {
        let stream = match self.attached_stream(name)? {
            Stream::Monitor(stream) => stream,
            Stream::Attached { name, .. } => {
                let still = self.attachments.still(&name).ok_or_else(|| crate::error::not_found(format!("{name} has sent no still yet")))?;
                return Ok(still.to_vec());
            }
        };
        let found = monitors::find(&monitors::MonitorQuery::Index(stream.monitor.index))?;
        let (bgra, (width, height)) = glassdeck_capture::capture_still(found.monitor)?;
        let rgb: Vec<u8> = bgra.as_chunks::<4>().0.iter().flat_map(|p| [p[2], p[1], p[0]]).collect();
        let mut image = image::RgbImage::from_raw(width, height, rgb).context("the frame isn't its size")?;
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
            if self.chosen_stream().as_ref() == Some(name) && self.runner.status().state == StreamState::Idle {
                println!("Theme: {name} is here; showing it");
                if let Err(e) = self.runner.send(RunnerEvent::Start(Playing::Attached(name.clone()))) {
                    eprintln!("error: showing {name}: {e:#}");
                }
            }
        }
        match self.streams() {
            Ok(streams) => self.publish(Event::Streams { streams }),
            Err(e) => eprintln!("error: listing streams: {e:#}"),
        }
    }

    fn stop_stream(&self) -> Result<()> {
        self.runner.send(RunnerEvent::Stop)?;
        let deadline = Instant::now() + STOP_WAIT;
        match self.runner.status.wait_for(deadline, |now| (now.state == StreamState::Idle).then_some(())) {
            Some(()) => Ok(()),
            None => Err(conflict("the stream is still stopping")),
        }
    }

    /// Starts the stream and waits until it shows, fails, or is still starting after `START_WAIT`.
    fn show(&self, name: &StreamName) -> Result<ShowState> {
        let Some(stream) = self.find_stream(name)? else {
            println!("Theme: {name} isn't there now");
            return Ok(ShowState::Unavailable);
        };
        let before = self.runner.status();
        self.runner.send(RunnerEvent::Start(stream.playing()))?;
        let reached = self.runner.status.wait_for(Instant::now() + START_WAIT, |now| {
            if *now == before {
                return None;
            }
            let new_worker = now.worker.is_some() && now.worker != before.worker;
            if new_worker && now.streaming {
                return Some(Ok(ShowState::Shown));
            }
            if let Some(ended) = &now.last_ended
                && now.last_ended != before.last_ended
                && Some(ended.worker) != before.worker
            {
                return Some(Err(ended.said.clone()));
            }
            match now.state {
                StreamState::WaitingForKeyboard => Some(Ok(ShowState::WaitingForKeyboard)),
                StreamState::PausedForUpload => Some(Ok(ShowState::AfterUpload)),
                StreamState::Idle | StreamState::Running => None,
            }
        });
        match reached {
            Some(Ok(state)) => Ok(state),
            Some(Err(said)) => bail!("stream:{name} {said}"),
            None => Ok(ShowState::Starting),
        }
    }
}

fn router(api: Arc<Api>) -> Router {
    Router::new()
        .route("/status", get(status))
        .route("/streams", get(list_streams))
        .route("/streams/{name}/snapshot", get(stream_snapshot))
        .route("/streams/{name}/whep", axum::routing::post(whep_offer))
        .route("/streams/{name}/whep/{session}", axum::routing::delete(whep_end))
        .route("/theme", get(get_theme).put(put_theme))
        .route("/events", get(events))
        .fallback(|| async { answer(ErrorCode::NotFound, "no such route".to_owned()) })
        .method_not_allowed_fallback(|| async { answer(ErrorCode::MethodNotAllowed, "that route doesn't take this method".to_owned()) })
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
    match tokio::task::spawn_blocking(move || work(&api)).await {
        Ok(result) => Ok(Json(result?)),
        Err(e) => Err(anyhow!("the request's handler panicked: {e}").into()),
    }
}

async fn status(State(api): State<Arc<Api>>) -> Reply<Status> {
    blocking(api, |api| Ok(api.status())).await
}

async fn list_streams(State(api): State<Arc<Api>>) -> Reply<Streams> {
    blocking(api, Api::streams).await
}

/// WHEP: the page's SDP offer in, the answer out, and the session's URL to DELETE when it's done.
async fn whep_offer(State(api): State<Arc<Api>>, axum::extract::Path(name): axum::extract::Path<String>, offer: String) -> Result<Response, Failure> {
    let offer = crate::whep::Offer::parse(&offer).map_err(|e| crate::error::bad_request(format!("{e:#}")))?;
    let looked_up = Arc::clone(&api);
    let named = name.clone();
    let stream = match tokio::task::spawn_blocking(move || looked_up.attached_stream(&named)).await {
        Ok(result) => result?,
        Err(e) => return Err(anyhow!("the request's handler panicked: {e}").into()),
    };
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
            return Err(crate::error::bad_request(format!("{name} is {codec:?}, which this page can't play")).into());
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
        return Err(crate::error::not_found(format!("no WHEP session {session}")).into());
    }
    Ok(axum::http::StatusCode::NO_CONTENT.into_response())
}

async fn stream_snapshot(State(api): State<Arc<Api>>, axum::extract::Path(name): axum::extract::Path<String>) -> Result<Response, Failure> {
    let jpeg = match tokio::task::spawn_blocking(move || api.stream_snapshot(&name)).await {
        Ok(result) => result?,
        Err(e) => return Err(anyhow!("the request's handler panicked: {e}").into()),
    };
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
    use std::collections::BTreeMap;
    use std::fs;
    use std::sync::mpsc::{self, Receiver};

    use super::*;
    use crate::feeds::Feeds;
    use crate::runner::StatusBoard;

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

        let uplink = Arc::new(Uplink::new(|_| {}, || {}, |_, _| {}));
        let (events, inbox) = mpsc::channel();
        let (feeds, attachments) = (Feeds::new(String::new()), Attachments::new(String::new(), mpsc::channel().0));
        let status = Arc::new(StatusBoard::new(|_| {}));
        let runner = Runner::start(Arc::clone(&uplink), String::new(), events, inbox, status, Arc::clone(&feeds), Arc::clone(&attachments)).unwrap();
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
            theme: Mutex::new(current),
            module_host,
            events: broadcast::channel(EVENT_BACKLOG).0,
            feeds,
            whep: Arc::default(),
            attachments,
            stream_port: 0,
        };
        (Scratch(folder), api, commands)
    }

    fn starting() -> Theme {
        Theme::starting(glassdeck_proto::BUILT_IN_BACKGROUND)
    }

    #[test]
    fn the_status_doesnt_wait_for_a_theme_to_be_applied() {
        let (_scratch, api, _commands) = api("status", &starting());
        let api = Arc::new(api);
        let _applying = api.theme.lock().unwrap();
        let (answered, answer) = mpsc::channel();
        let asked = Arc::clone(&api);
        std::thread::spawn(move || answered.send(asked.status()));
        assert!(answer.recv_timeout(Duration::from_secs(5)).is_ok());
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
