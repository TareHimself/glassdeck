use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::{Duration, Instant};

use anyhow::{Context as _, anyhow};
use futures_util::StreamExt;
use glassdeck_api::{ApiError, ApiFile, Event, ScriptLog, Status, StoppedLayer, Streams, Theme, ThemeApplied, ThemePush};
use serde::Serialize;
use specta::Type;
use tauri::AppHandle;
use tauri_specta::Event as _;
use tokio::io::AsyncReadExt;
use tokio::process::{Child, ChildStderr, Command};

use crate::logged::logged;

const RECONNECT_AFTER: Duration = Duration::from_secs(2);
/// Long enough not to keep starting a glassdeckd that fails as it starts.
const START_AGAIN_AFTER: Duration = Duration::from_secs(10);
const START_LIMIT: Duration = Duration::from_secs(20);
const START_CHECK_EVERY: Duration = Duration::from_millis(250);
#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

/// Why a call to glassdeckd didn't get an answer.
#[derive(Clone, Debug, Serialize, Type)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum GlassdeckdError {
    /// No readable `api.json`, or nothing answers at its port, so glassdeckd isn't running
    NotRunning,
    /// glassdeckd wasn't running, and starting it from beside the app didn't work
    WontStart,
    /// glassdeckd stopped answering partway, or took too long
    Unreachable,
    /// glassdeckd answered with a refusal
    Refused { error: ApiError },
    /// glassdeckd answered with something that isn't what the API promises
    BadAnswer,
}

/// What the frontend hears about the connection to glassdeckd and what it sends.
#[derive(Clone, Debug, Serialize, Type, tauri_specta::Event)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum GlassdeckdUpdate {
    Starting,
    Connected,
    Message { event: Box<Event> },
    Lost { error: GlassdeckdError },
}

struct Endpoint {
    base: String,
    token: String,
}

fn endpoint() -> Result<Endpoint, GlassdeckdError> {
    let path = glassdeck_api::api_file().map_err(|e| logged("finding glassdeckd's api.json", &e, GlassdeckdError::NotRunning))?;
    let file = std::fs::read_to_string(&path)
        .with_context(|| format!("reading {}", path.display()))
        .and_then(|text| serde_json::from_str::<ApiFile>(&text).with_context(|| format!("parsing {}", path.display())));
    // A missing api.json is how glassdeckd says it isn't running, so only a broken one is logged.
    let file = file.map_err(|e| match e.downcast_ref::<std::io::Error>().map(std::io::Error::kind) {
        Some(std::io::ErrorKind::NotFound) => GlassdeckdError::NotRunning,
        _ => logged("finding glassdeckd", &e, GlassdeckdError::NotRunning),
    })?;
    Ok(Endpoint { base: format!("http://127.0.0.1:{}", file.port), token: file.token })
}

/// A WHEP session watching a stream: the SDP answer for the page, and what ends it.
#[derive(Clone, Debug, Serialize, Type)]
pub struct Watching {
    pub stream: String,
    pub session: u32,
    pub answer: String,
}

pub struct Glassdeckd {
    http: reqwest::Client,
    log: PathBuf,
}

impl Glassdeckd {
    /// `log` is where glassdeckd writes once the app has started it.
    pub fn new(log: PathBuf) -> Self {
        Self { http: reqwest::Client::new(), log }
    }

    fn get(&self, route: &str) -> Result<reqwest::RequestBuilder, GlassdeckdError> {
        let at = endpoint()?;
        Ok(self.http.get(format!("{}{route}", at.base)).bearer_auth(at.token))
    }

    async fn fetch<T: serde::de::DeserializeOwned>(&self, route: &str) -> Result<T, GlassdeckdError> {
        let reply = send(self.get(route)?).await?;
        reply.json().await.map_err(|e| bad_answer(&format!("reading the answer from glassdeckd to {route}"), e.into()))
    }

    pub async fn status(&self) -> Result<Status, GlassdeckdError> {
        self.fetch("/status").await
    }

    pub async fn theme(&self) -> Result<Theme, GlassdeckdError> {
        self.fetch("/theme").await
    }

    pub async fn script_log(&self) -> Result<ScriptLog, GlassdeckdError> {
        self.fetch("/script-log").await
    }

    pub async fn streams(&self) -> Result<Streams, GlassdeckdError> {
        self.fetch("/streams").await
    }

    /// Hands glassdeckd a WebRTC offer to watch `name`'s stream (WHEP); the answer goes back to the page.
    pub async fn watch_stream(&self, name: &str, offer: String) -> Result<Watching, GlassdeckdError> {
        let at = endpoint()?;
        let offer = self.http.post(format!("{}/streams/{name}/whep", at.base)).bearer_auth(at.token).header(reqwest::header::CONTENT_TYPE, "application/sdp").body(offer);
        let reply = send(offer).await?;
        let doing = format!("watching the {name} stream");
        let bad = |e: anyhow::Error| bad_answer(&doing, e);
        let location = reply.headers().get(reqwest::header::LOCATION).and_then(|l| l.to_str().ok()).ok_or_else(|| bad(anyhow!("a WHEP answer without a Location")))?;
        let session = location
            .rsplit_once("/whep/")
            .and_then(|(_, id)| id.parse().ok())
            .ok_or_else(|| bad(anyhow!("a WHEP Location that isn't a session: {location}")))?;
        let answer = reply.text().await.map_err(|e| bad(e.into()))?;
        Ok(Watching { stream: name.to_owned(), session, answer })
    }

    pub async fn stop_watching(&self, stream: &str, session: u32) -> Result<(), GlassdeckdError> {
        let at = endpoint()?;
        send(self.http.delete(format!("{}/streams/{stream}/whep/{session}", at.base)).bearer_auth(at.token)).await?;
        Ok(())
    }

    /// What the stream's monitor shows now, as JPEG bytes.
    pub async fn stream_snapshot(&self, name: &str) -> Result<Vec<u8>, GlassdeckdError> {
        let reply = send(self.get(&format!("/streams/{name}/snapshot"))?).await?;
        Ok(reply.bytes().await.map_err(unreachable)?.to_vec())
    }

    /// Makes `push` the active theme: glassdeckd copies the packages it doesn't hold and sends them on.
    pub async fn put_theme(&self, push: &ThemePush) -> Result<ThemeApplied, GlassdeckdError> {
        let at = endpoint()?;
        let reply = send(self.http.put(format!("{}/theme", at.base)).bearer_auth(at.token).json(push)).await?;
        reply.json().await.map_err(|e| bad_answer("reading the answer from glassdeckd to a theme", e.into()))
    }

    /// Relays `/events` to the frontend for as long as the app runs, reconnecting after each loss and starting
    /// glassdeckd whenever it isn't running.
    pub async fn relay_events(&self, app: AppHandle) {
        loop {
            let wait = match self.follow_events(&app).await {
                GlassdeckdError::NotRunning => {
                    emit(&app, GlassdeckdUpdate::Starting);
                    match self.start().await {
                        Ok(()) => continue,
                        Err(why) => {
                            let error = logged("starting glassdeckd", &anyhow!(why), GlassdeckdError::WontStart);
                            emit(&app, GlassdeckdUpdate::Lost { error });
                            START_AGAIN_AFTER
                        }
                    }
                }
                error => {
                    emit(&app, GlassdeckdUpdate::Lost { error });
                    RECONNECT_AFTER
                }
            };
            tokio::time::sleep(wait).await;
        }
    }

    /// Starts glassdeckd from beside the app and waits until it answers. If one is already starting, the new
    /// one exits and the app waits for that one.
    async fn start(&self) -> Result<(), String> {
        let started = Instant::now();
        let mut child = Some(spawn_daemon()?);
        loop {
            if let Some(running) = &mut child
                && let Some(status) = running.try_wait().map_err(|e| format!("watching glassdeckd: {e}"))?
            {
                if status.code() != Some(glassdeck_api::ALREADY_RUNNING_EXIT_CODE.into()) {
                    return Err(why_it_stopped(status.code(), &read_all(running.stderr.take()).await, &self.log));
                }
                child = None;
            }
            if self.status().await.is_ok() {
                return Ok(());
            }
            if started.elapsed() > START_LIMIT {
                let limit = START_LIMIT.as_secs();
                return Err(match child {
                    Some(_) => format!("glassdeckd didn't answer within {limit} seconds. Its log is {}", self.log.display()),
                    None => format!("another glassdeckd is running, but it didn't answer within {limit} seconds"),
                });
            }
            tokio::time::sleep(START_CHECK_EVERY).await;
        }
    }

    async fn follow_events(&self, app: &AppHandle) -> GlassdeckdError {
        let reply = match self.get("/events") {
            Ok(request) => match send(request).await {
                Ok(reply) => reply,
                Err(e) => return e,
            },
            Err(e) => return e,
        };
        emit(app, GlassdeckdUpdate::Connected);
        let mut body = reply.bytes_stream();
        let mut pending = String::new();
        while let Some(chunk) = body.next().await {
            let chunk = match chunk {
                Ok(chunk) => chunk,
                Err(e) => return unreachable(e),
            };
            pending.push_str(&String::from_utf8_lossy(&chunk));
            let (frames, rest) = split_frames(&pending);
            pending = rest;
            for data in frames {
                match serde_json::from_str::<Box<Event>>(&data) {
                    Ok(event) => {
                        log_problems(&event);
                        emit(app, GlassdeckdUpdate::Message { event });
                    }
                    Err(e) => return bad_answer("reading glassdeckd's events", anyhow::Error::from(e).context("reading an event")),
                }
            }
        }
        logged("following glassdeckd's events", &anyhow!("glassdeckd closed the event stream"), GlassdeckdError::Unreachable)
    }
}

/// The window only says that there is a problem, so the log gets what it is.
pub(crate) fn log_problems(event: &Event) {
    let (theme_problem, stopped): (Option<&String>, &[StoppedLayer]) = match event {
        Event::Status { status } => (status.theme_problem.as_ref(), &status.stopped_layers),
        Event::StoppedLayers { layers } => (None, layers),
        _ => return,
    };
    if let Some(why) = theme_problem {
        logged("showing the theme that was applied last", &anyhow!("{why}"), ());
    }
    for StoppedLayer { layer, error } in stopped {
        logged(&format!("the script of {layer} stopped on the keyboard"), &anyhow!("{error}"), ());
    }
}

fn emit(app: &AppHandle, update: GlassdeckdUpdate) {
    if let Err(e) = update.emit(app) {
        eprintln!("emitting a glassdeckd update: {e}");
    }
}

/// Nothing answering at all means glassdeckd isn't running, which isn't worth logging.
fn unreachable(e: reqwest::Error) -> GlassdeckdError {
    if e.is_connect() {
        GlassdeckdError::NotRunning
    } else {
        logged("talking to glassdeckd", &e.into(), GlassdeckdError::Unreachable)
    }
}

fn bad_answer(doing: &str, why: anyhow::Error) -> GlassdeckdError {
    logged(doing, &why, GlassdeckdError::BadAnswer)
}

/// glassdeckd sits beside the app, in a zip and in a dev build's target folder alike. It writes to its log,
/// with no console, and goes on running after the app quits.
fn spawn_daemon() -> Result<Child, String> {
    let app = std::env::current_exe().map_err(|e| format!("finding the app: {e}"))?;
    let program = app.with_file_name(format!("glassdeckd{}", std::env::consts::EXE_SUFFIX));
    if !program.is_file() {
        return Err(format!("{} is missing from the app's folder", program.display()));
    }
    let mut command = Command::new(&program);
    command.args(["run", "--log"]).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::piped());
    #[cfg(windows)]
    command.creation_flags(CREATE_NO_WINDOW);
    command.spawn().map_err(|e| format!("starting {}: {e}", program.display()))
}

async fn read_all(stderr: Option<ChildStderr>) -> String {
    let mut said = String::new();
    if let Some(mut stderr) = stderr
        && let Err(e) = stderr.read_to_string(&mut said).await
    {
        said.push_str(&format!("(couldn't read its output: {e})"));
    }
    said
}

/// What glassdeckd said before it stopped, which is its reason when it fails as it starts.
fn why_it_stopped(code: Option<i32>, said: &str, log: &Path) -> String {
    let said = said.trim();
    if said.is_empty() {
        let code = code.map_or_else(|| "no exit code".to_owned(), |code| format!("exit code {code}"));
        format!("glassdeckd stopped while starting ({code}). Its log is {}", log.display())
    } else {
        said.strip_prefix("error: ").unwrap_or(said).to_owned()
    }
}

/// Sends `request`, taking any reply but a success as glassdeckd refusing it.
async fn send(request: reqwest::RequestBuilder) -> Result<reqwest::Response, GlassdeckdError> {
    let reply = request.send().await.map_err(unreachable)?;
    if !reply.status().is_success() {
        return Err(refusal(reply).await);
    }
    Ok(reply)
}

/// The window picks its own words by the code and the package, so the log gets glassdeckd's.
pub(crate) fn refused(error: ApiError) -> GlassdeckdError {
    logged("asking glassdeckd", &anyhow!("{}", error.error), GlassdeckdError::Refused { error })
}

async fn refusal(reply: reqwest::Response) -> GlassdeckdError {
    let status = reply.status();
    match reply.json::<ApiError>().await {
        Ok(error) => refused(error),
        Err(e) => bad_answer("reading the error from glassdeckd", anyhow::Error::from(e).context(format!("HTTP {status} without an ApiError body"))),
    }
}

/// Splits server-sent events text into each complete frame's data and the unfinished rest.
fn split_frames(text: &str) -> (Vec<String>, String) {
    let text = text.replace("\r\n", "\n");
    let Some(end) = text.rfind("\n\n") else {
        return (Vec::new(), text);
    };
    let frames = text[..end]
        .split("\n\n")
        .filter_map(|frame| {
            let data: Vec<&str> = frame
                .lines()
                .filter_map(|line| line.strip_prefix("data:"))
                .map(|value| value.strip_prefix(' ').unwrap_or(value))
                .collect();
            (!data.is_empty()).then(|| data.join("\n"))
        })
        .collect();
    (frames, text[end + 2..].to_owned())
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::{split_frames, why_it_stopped};

    #[test]
    fn complete_frames_come_out_and_the_rest_waits() {
        let (frames, rest) = split_frames("data: {\"a\":1}\n\n:\n\ndata: {\"b\"");
        assert_eq!(frames, vec!["{\"a\":1}".to_owned()]);
        assert_eq!(rest, "data: {\"b\"");
    }

    #[test]
    fn keep_alive_comments_and_crlf_are_ignored() {
        let (frames, rest) = split_frames(":\r\n\r\ndata:{\"c\":2}\r\n\r\n");
        assert_eq!(frames, vec!["{\"c\":2}".to_owned()]);
        assert_eq!(rest, "");
    }

    #[test]
    fn a_glassdeckd_that_fails_as_it_starts_is_quoted() {
        let log = Path::new("logs/glassdeckd.log");
        assert_eq!(why_it_stopped(Some(1), "error: reading config.json: expected `,`\n", log), "reading config.json: expected `,`");
        assert_eq!(why_it_stopped(Some(1), "  \n", log), "glassdeckd stopped while starting (exit code 1). Its log is logs/glassdeckd.log");
        assert_eq!(why_it_stopped(None, "", log), "glassdeckd stopped while starting (no exit code). Its log is logs/glassdeckd.log");
    }

    #[test]
    fn multi_line_data_is_joined() {
        let (frames, _) = split_frames("data: one\ndata: two\n\n");
        assert_eq!(frames, vec!["one\ntwo".to_owned()]);
    }
}
