//! `net`: HTTP for `host.luau`, and `net.websocket` (see `websocket`). A request runs on a
//! thread of its own; the callback that made it waits (see `glassdeck_luau::waiting`) until the answer
//! is handed back on the script's thread by `Net::deliver`.

use std::cell::{Cell, RefCell};
use std::collections::{BTreeMap, HashMap};
use std::fmt;
use std::rc::Rc;
use std::sync::Arc;
use std::sync::mpsc::{self, Receiver, Sender};
use std::thread;
use std::time::{Duration, Instant};

use anyhow::{Context, Result, anyhow, bail, ensure};
use glassdeck_luau::{LuaResultExt, Print};
use glassdeck_luau::waiting::{WaitId, Waits};
use mlua::{Function, Lua, Table, Value};
use url::Url;

/// Whether a script's requests go out.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Internet {
    On,
    /// Each one fails and says so
    Off,
}

/// What a script is told while it's off
pub const INTERNET_OFF: &str = "the internet is off";

/// Tells whoever runs the host side that an answer is waiting for `HostSide::run_answers`.
pub type Wake = Arc<dyn Fn() + Send + Sync>;

const MAX_IN_FLIGHT: usize = 4;
const MAX_RESPONSE_BYTES: u64 = 4 * 1024 * 1024;
const MAX_REQUEST_BYTES: usize = 1024 * 1024;
const DEFAULT_TIMEOUT: Duration = Duration::from_secs(10);
const MAX_TIMEOUT: Duration = Duration::from_secs(30);
const MAX_REDIRECTS: usize = 10;
/// The only headers a redirect takes to another site. Any other could be a password or an API key.
const PLAIN_HEADERS: [&str; 4] = ["accept", "accept-language", "content-type", "user-agent"];

/// `net.get`, `net.request` and `net.all`, on `start` (Rust) and `wait` (the scheduler's).
const NET_GLUE: &str = r#"
local start, wait, websocket = ...
local net = {}
net.websocket = websocket
function net.get(url) return wait({ start(url) })[1] end
function net.request(request) return wait({ start(request) })[1] end
function net.all(requests)
    local ids = {}
    for i, request in requests do
        ids[i] = start(request)
    end
    return wait(ids)
end
return net
"#;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Method {
    Get,
    Post,
    Put,
    Patch,
    Delete,
}

impl Method {
    const ALL: [Method; 5] = [Method::Get, Method::Post, Method::Put, Method::Patch, Method::Delete];

    fn as_str(self) -> &'static str {
        match self {
            Method::Get => "GET",
            Method::Post => "POST",
            Method::Put => "PUT",
            Method::Patch => "PATCH",
            Method::Delete => "DELETE",
        }
    }

    fn parse(text: &str) -> Result<Self> {
        Self::ALL.into_iter().find(|method| method.as_str() == text).ok_or_else(|| anyhow!("the method must be GET, POST, PUT, PATCH or DELETE, not {text}"))
    }

    fn takes_body(self) -> bool {
        !matches!(self, Method::Get | Method::Delete)
    }
}

impl fmt::Display for Method {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// A request as checked at the call.
#[derive(Clone, Debug, PartialEq)]
struct Request {
    method: Method,
    url: Url,
    headers: Vec<(String, String)>,
    body: Option<Vec<u8>>,
    timeout: Duration,
}

/// What came back, or why nothing did.
#[derive(Debug)]
enum Answer {
    Response { status: u16, headers: BTreeMap<String, String>, body: Vec<u8> },
    Failed(String),
}

/// One host side's requests, and the answers on their way back.
pub struct Net {
    internet: Internet,
    in_flight: Cell<usize>,
    answers: Sender<(WaitId, Answer)>,
    arrived: Receiver<(WaitId, Answer)>,
    wake: Option<Wake>,
    /// Where each request and how it went is told, as "net: GET api.example.com 200"
    trace: Option<Print>,
    /// Each waiting request, as the trace names it
    waiting: RefCell<HashMap<WaitId, String>>,
}

impl Net {
    pub fn new(internet: Internet, wake: Option<Wake>, trace: Option<Print>) -> Rc<Self> {
        let (answers, arrived) = mpsc::channel();
        Rc::new(Self { internet, in_flight: Cell::new(0), answers, arrived, wake, trace, waiting: RefCell::default() })
    }

    /// Hands each answer that arrived to the callback waiting on it; the VM resumes them after.
    pub fn deliver(&self, lua: &Lua, waits: &Waits) -> Result<()> {
        while let Ok((id, answer)) = self.arrived.try_recv() {
            self.in_flight.set(self.in_flight.get() - 1);
            let asked = self.waiting.borrow_mut().remove(&id).unwrap_or_default();
            if let Some(trace) = &self.trace {
                match &answer {
                    Answer::Response { status, .. } => trace(format!("net: {asked} {status}")),
                    Answer::Failed(why) => trace(format!("net: {asked} failed: {why}")),
                }
            }
            waits.answer(id, Value::Table(response_table(lua, answer)?));
        }
        Ok(())
    }

    fn start(&self, request: Request, id: WaitId) {
        self.in_flight.set(self.in_flight.get() + 1);
        let host = request.url.host_str().unwrap_or_default();
        self.waiting.borrow_mut().insert(id, format!("{} {host}", request.method));
        if self.internet == Internet::Off {
            return self.fail(id, INTERNET_OFF.to_owned());
        }
        let (answers, wake) = (self.answers.clone(), self.wake.clone());
        let spawned = thread::Builder::new().name("net".into()).spawn(move || {
            let answer = send(request).unwrap_or_else(|e| Answer::Failed(format!("{e:#}")));
            // The host side may have stopped meanwhile; then nobody wants the answer.
            if answers.send((id, answer)).is_ok()
                && let Some(wake) = wake
            {
                wake();
            }
        });
        if let Err(e) = spawned {
            self.fail(id, format!("starting the request: {e}"));
        }
    }

    fn fail(&self, id: WaitId, why: String) {
        self.answers.send((id, Answer::Failed(why))).expect("this has the other end");
        if let Some(wake) = &self.wake {
            wake();
        }
    }

    /// Checks a request from Luau: a URL string (a GET) or a request table.
    fn parse(&self, value: Value) -> Result<Request> {
        let request = match value {
            Value::String(url) => Request { method: Method::Get, url: parse_url(&url.to_str().lua_context("reading the URL")?)?, headers: Vec::new(), body: None, timeout: DEFAULT_TIMEOUT },
            Value::Table(table) => request_from_table(&table)?,
            other => bail!("a request must be a URL or a table with url, not a {}", other.type_name()),
        };
        ensure!(self.in_flight.get() < MAX_IN_FLIGHT, "{MAX_IN_FLIGHT} requests are already waiting; wait for one first");
        Ok(request)
    }
}

fn parse_url(text: &str) -> Result<Url> {
    let url = Url::parse(text).map_err(|e| anyhow!("{text} isn't a URL: {e}"))?;
    ensure!(matches!(url.scheme(), "http" | "https"), "{text} must start with http:// or https://");
    Ok(url)
}

fn request_from_table(table: &Table) -> Result<Request> {
    let url: String = table.get::<Option<String>>("url").lua_context("reading url")?.ok_or_else(|| anyhow!("the request has no url"))?;
    let url = parse_url(&url)?;
    let method = match table.get::<Option<String>>("method").lua_context("reading method")?.as_deref() {
        None => Method::Get,
        Some(text) => Method::parse(text)?,
    };
    let headers = match table.get::<Option<Table>>("headers").lua_context("reading headers")? {
        Some(headers) => headers.pairs::<String, String>().collect::<mlua::Result<Vec<_>>>().lua_context("reading headers (names and values are strings)")?,
        None => Vec::new(),
    };
    let body = table.get::<Option<mlua::LuaString>>("body").lua_context("reading body")?.map(|b| b.as_bytes().to_vec());
    if let Some(body) = &body {
        ensure!(method.takes_body(), "a {method} request can't have a body");
        ensure!(body.len() <= MAX_REQUEST_BYTES, "the body is {} bytes, more than the {MAX_REQUEST_BYTES} a request may send", body.len());
    }
    let timeout = match table.get::<Option<f64>>("timeout").lua_context("reading timeout")? {
        None => DEFAULT_TIMEOUT,
        Some(seconds) if seconds > 0.0 && seconds <= MAX_TIMEOUT.as_secs_f64() => Duration::from_secs_f64(seconds),
        Some(seconds) => bail!("the timeout {seconds} must be between 0 and {} seconds", MAX_TIMEOUT.as_secs()),
    };
    Ok(Request { method, url, headers, body, timeout })
}

/// Whether `to` can be trusted with what was sent to `from`: the same scheme, host and port, or its HTTPS version.
fn same_site(from: &Url, to: &Url) -> bool {
    let upgraded = from.scheme() == "http" && to.scheme() == "https" && from.port().is_none() && to.port().is_none();
    from.host() == to.host() && (upgraded || (from.scheme() == to.scheme() && from.port_or_known_default() == to.port_or_known_default()))
}

/// The request a redirect asks for. `None` if the response is the answer: it isn't a redirect, or
/// following it would send the body to another site.
fn redirected(request: &Request, status: u16, location: Option<&str>) -> Result<Option<Request>> {
    let (301 | 302 | 303 | 307 | 308, Some(location)) = (status, location) else { return Ok(None) };
    let url = request.url.join(location).map_err(|e| anyhow!("redirected to {location}, which isn't a URL: {e}"))?;
    let url = parse_url(url.as_str()).context("redirected")?;
    let same_site = same_site(&request.url, &url);
    // As browsers do, which is what servers expect
    let becomes_get = status == 303 || (matches!(status, 301 | 302) && request.method == Method::Post);
    if request.body.is_some() && !becomes_get && !same_site {
        return Ok(None);
    }
    let keeps = |name: &str| {
        let name = name.to_ascii_lowercase();
        (same_site || PLAIN_HEADERS.contains(&name.as_str())) && !(becomes_get && name.starts_with("content-"))
    };
    Ok(Some(Request {
        method: if becomes_get { Method::Get } else { request.method },
        url,
        headers: request.headers.iter().filter(|(name, _)| keeps(name)).cloned().collect(),
        body: request.body.clone().filter(|_| !becomes_get),
        timeout: request.timeout,
    }))
}

/// Runs on the request's own thread. ureq's own redirects would take API keys to other sites.
fn send(mut request: Request) -> Result<Answer> {
    let deadline = Instant::now() + request.timeout;
    for _ in 0..=MAX_REDIRECTS {
        let response = send_once(&request, deadline)?;
        let location = response.headers().get("location").and_then(|l| l.to_str().ok());
        match redirected(&request, response.status().as_u16(), location)? {
            Some(next) => request = next,
            None => return read_answer(response),
        }
    }
    bail!("redirected more than {MAX_REDIRECTS} times")
}

fn send_once(request: &Request, deadline: Instant) -> Result<ureq::http::Response<ureq::Body>> {
    let left = deadline.saturating_duration_since(Instant::now());
    ensure!(!left.is_zero(), "timed out");
    let agent = ureq::Agent::config_builder()
        .timeout_global(Some(left))
        .http_status_as_error(false)
        .max_redirects(0)
        .build()
        .new_agent();
    let mut builder = ureq::http::Request::builder().method(request.method.as_str()).uri(request.url.as_str());
    for (name, value) in &request.headers {
        builder = builder.header(name, value);
    }
    match &request.body {
        Some(body) => agent.run(builder.body(body.clone())?),
        None => agent.run(builder.body(())?),
    }
    .map_err(|e| anyhow!("{e}"))
}

fn read_answer(mut response: ureq::http::Response<ureq::Body>) -> Result<Answer> {
    let status = response.status().as_u16();
    let mut headers = BTreeMap::new();
    for (name, value) in response.headers() {
        let value = String::from_utf8_lossy(value.as_bytes()).into_owned();
        headers.entry(name.as_str().to_owned()).and_modify(|v: &mut String| *v = format!("{v}, {value}")).or_insert(value);
    }
    let body = response.body_mut().with_config().limit(MAX_RESPONSE_BYTES).read_to_vec().map_err(|e| match e {
        ureq::Error::BodyExceedsLimit(_) => anyhow!("the response is larger than {} MB", MAX_RESPONSE_BYTES / 1024 / 1024),
        other => anyhow!("{other}"),
    })?;
    Ok(Answer::Response { status, headers, body })
}

fn response_table(lua: &Lua, answer: Answer) -> Result<Table> {
    let table = lua.create_table().lua_context("making a response")?;
    let set = |key: &str, value: Value| table.raw_set(key, value).lua_context("making a response");
    match answer {
        Answer::Response { status, headers, body } => {
            set("ok", Value::Boolean((200..300).contains(&status)))?;
            set("status", Value::Integer(i64::from(status)))?;
            let names = lua.create_table().lua_context("making headers")?;
            for (name, value) in headers {
                names.raw_set(name, value).lua_context("making headers")?;
            }
            set("headers", Value::Table(names))?;
            set("body", Value::String(lua.create_string(&body).lua_context("making body")?))?;
        }
        Answer::Failed(why) => {
            set("ok", Value::Boolean(false))?;
            set("status", Value::Integer(0))?;
            set("headers", Value::Table(lua.create_table().lua_context("making headers")?))?;
            set("body", Value::String(lua.create_string("").lua_context("making body")?))?;
            set("error", Value::String(lua.create_string(&why).lua_context("making error")?))?;
        }
    }
    Ok(table)
}

/// The `net` table: requests are checked at the call, so misuse fails where it's written.
pub fn net_api(lua: &Lua, net: &Rc<Net>, sockets: &Rc<crate::websocket::Sockets>, waits: &Waits, wait: Function) -> Result<Table> {
    let (started, handle) = (Rc::clone(net), waits.clone());
    let start = lua
        .create_function(move |lua, value: Value| {
            handle.check_can_wait(lua, "net")?;
            let request = started.parse(value).map_err(|e| mlua::Error::runtime(format!("net: {e:#}")))?;
            let id = handle.next_id();
            started.start(request, id);
            Ok(id)
        })
        .lua_context("creating net")?;
    let websocket = crate::websocket::websocket_function(lua, sockets)?;
    lua.load(NET_GLUE).set_name("net").call((start, wait, websocket)).lua_context("creating net")
}

#[cfg(test)]
mod tests {
    use std::io::{BufRead, BufReader, Read, Write};
    use std::net::TcpListener;

    use glassdeck_luau::Vm;

    use super::*;

    /// Answers each connection with `200 OK`, echoing the method, path, body and `x-api-key` as JSON.
    /// `/go/<status>/<location>` redirects.
    fn echo_server() -> u16 {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        thread::spawn(move || {
            for stream in listener.incoming().flatten() {
                thread::spawn(move || {
                    let mut reader = BufReader::new(stream.try_clone().unwrap());
                    let mut line = String::new();
                    reader.read_line(&mut line).unwrap();
                    let mut parts = line.split_whitespace();
                    let (method, path) = (parts.next().unwrap().to_owned(), parts.next().unwrap().to_owned());
                    let mut length = 0;
                    let mut key = String::new();
                    loop {
                        let mut header = String::new();
                        reader.read_line(&mut header).unwrap();
                        if header.trim().is_empty() {
                            break;
                        }
                        if let Some(value) = header.to_ascii_lowercase().strip_prefix("content-length:") {
                            length = value.trim().parse().unwrap();
                        }
                        if let Some(value) = header.strip_prefix("x-api-key:") {
                            key = value.trim().to_owned();
                        }
                    }
                    let mut body = vec![0; length];
                    reader.read_exact(&mut body).unwrap();
                    let (status, location) = match path.strip_prefix("/go/").and_then(|go| go.split_once('/')) {
                        Some((status, location)) => (format!("{status} Redirect"), format!("location: {location}\r\n")),
                        None if path == "/missing" => ("404 Not Found".into(), String::new()),
                        None => ("200 OK".into(), String::new()),
                    };
                    let reply = serde_json_like(&method, &path, &String::from_utf8(body).unwrap(), &key);
                    let mut stream = stream;
                    write!(stream, "HTTP/1.1 {status}\r\ncontent-type: application/json\r\nx-test: yes\r\n{location}content-length: {}\r\nconnection: close\r\n\r\n{reply}", reply.len()).unwrap();
                });
            }
        });
        port
    }

    fn serde_json_like(method: &str, path: &str, body: &str, key: &str) -> String {
        format!(r#"{{"method":"{method}","path":"{path}","key":"{key}","body":"{}"}}"#, body.replace('"', "\\\""))
    }

    fn host() -> (Vm, Waits, Rc<Net>) {
        let mut vm = Vm::new().unwrap();
        let (waits, wait) = vm.allow_waiting().unwrap();
        let net = Net::new(Internet::On, None, None);
        let lua = vm.lua();
        lua.globals().set("net", net_api(lua, &net, &crate::websocket::Sockets::new(Internet::On, None), &waits, wait).unwrap()).unwrap();
        lua.globals().set("json", glassdeck_luau::json::json_api(lua).unwrap()).unwrap();
        vm.seal().unwrap();
        (vm, waits, net)
    }

    /// Delivers answers until no callback waits, or fails after a few seconds.
    fn settle(vm: &Vm, waits: &Waits, net: &Net) {
        let deadline = Instant::now() + Duration::from_secs(5);
        while vm.is_waiting() {
            assert!(Instant::now() < deadline, "no answer came");
            thread::sleep(Duration::from_millis(5));
            net.deliver(vm.lua(), waits).unwrap();
            vm.resume_answered().unwrap();
        }
    }

    fn run(vm: &Vm, source: &str) {
        vm.load::<()>(&format!("function go() {source} end"), "t").unwrap();
        vm.run(&vm.lua().globals().get::<Function>("go").unwrap(), ()).unwrap();
    }

    #[test]
    fn a_callback_waits_for_its_response_and_all_runs_requests_together() {
        let port = echo_server();
        let (vm, waits, net) = host();
        let base = format!("http://127.0.0.1:{port}");
        run(&vm, &format!(
            r#"local r = net.get("{base}/one")
            got = r.status .. " " .. json.decode(r.body).path .. " " .. r.headers["x-test"]
            local posted = net.request({{ method = "POST", url = "{base}/two", body = json.encode({{ n = 1 }}) }})
            body = json.decode(posted.body).body
            local both = net.all({{ "{base}/a", "{base}/missing" }})
            all = json.decode(both[1].body).path .. " " .. tostring(both[2].ok) .. " " .. both[2].status"#
        ));
        settle(&vm, &waits, &net);
        let read = |name: &str| vm.lua().globals().get::<String>(name).unwrap();
        assert_eq!(read("got"), "200 /one yes");
        assert_eq!(read("body"), r#"{"n":1}"#);
        assert_eq!(read("all"), "/a false 404");
    }

    #[test]
    fn bad_requests_fail_at_the_call() {
        let (vm, _, _) = host();
        let error = |source: &str| {
            vm.load::<()>(&format!("function go() {source} end"), "t").unwrap();
            format!("{:#}", vm.run(&vm.lua().globals().get::<Function>("go").unwrap(), ()).unwrap_err())
        };
        assert!(error(r#"net.get("api.example.com")"#).contains("isn't a URL"));
        assert!(error(r#"net.get("file:///C:/secret.txt")"#).contains("must start with http:// or https://"));
        assert!(error(r#"net.request({ url = "https://api.example.com/", body = "x" })"#).contains("GET request can't have a body"));
        assert!(error(r#"net.request({ method = "TRACE", url = "https://api.example.com/" })"#).contains("the method must be GET"));
        let top = format!("{:#}", vm.load::<Value>(r#"return net.get("https://api.example.com/")"#, "t").unwrap_err());
        assert!(top.contains("only works inside a callback"), "{top}");
    }

    #[test]
    fn redirects_are_followed_without_taking_keys_to_other_sites() {
        let (here, there) = (format!("http://127.0.0.1:{}", echo_server()), format!("http://127.0.0.1:{}", echo_server()));
        let (vm, waits, net) = host();
        run(&vm, &format!(
            r#"local function go(method, url, body)
                local r = net.request({{ method = method, url = url, body = body, headers = {{ ["x-api-key"] = "secret" }} }})
                if not r.ok then return r.status .. " " .. (r.error or "") end
                local got = json.decode(r.body)
                return got.method .. " " .. got.path .. " [" .. got.key .. "] [" .. got.body .. "]"
            end
            same = go("GET", "{here}/go/302//end")
            other = go("GET", "{here}/go/302/{there}/end")
            back = go("GET", "{here}/go/302/{there}/go/302/{here}/end")
            posted = go("POST", "{here}/go/303//end", "data")
            kept = go("POST", "{here}/go/307//end", "data")
            stopped = go("POST", "{here}/go/307/{there}/end", "data")
            file = go("GET", "{here}/go/302/file:///C:/secret.txt")
            loop = go("GET", "{here}/go/302/")"#
        ));
        settle(&vm, &waits, &net);
        let read = |name: &str| vm.lua().globals().get::<String>(name).unwrap();
        assert_eq!(read("same"), "GET /end [secret] []");
        assert_eq!(read("other"), "GET /end [] []");
        assert_eq!(read("back"), "GET /end [] []", "a key doesn't come back once it's dropped");
        assert_eq!(read("posted"), "GET /end [secret] []");
        assert_eq!(read("kept"), "POST /end [secret] [data]");
        assert_eq!(read("stopped").trim(), "307");
        assert!(read("file").contains("must start with http:// or https://"), "{}", read("file"));
        assert!(read("loop").contains("more than 10 times"), "{}", read("loop"));
    }

    #[test]
    fn a_site_is_its_scheme_host_and_port_or_its_https_version() {
        let same = |from: &str, to: &str| same_site(&Url::parse(from).unwrap(), &Url::parse(to).unwrap());
        assert!(same("https://a.example/x", "https://A.example:443/y"));
        assert!(same("http://a.example/", "https://a.example/"));
        for (from, to) in [
            ("https://a.example/", "http://a.example/"),
            ("https://a.example/", "https://b.example/"),
            ("https://a.example/", "https://sub.a.example/"),
            ("https://a.example/", "https://a.example:8443/"),
            ("http://a.example:8080/", "https://a.example/"),
            ("http://a.example/", "https://a.example:8443/"),
        ] {
            assert!(!same(from, to), "{from} and {to}");
        }
    }

    #[test]
    fn other_sites_only_get_plain_headers() {
        let headers = ["Accept", "Content-Type", "Authorization", "Cookie", "X-Api-Key", "Host"].map(|name| (name.to_owned(), "v".to_owned()));
        let request = |method, body| Request { method, url: Url::parse("https://a.example/x").unwrap(), headers: headers.to_vec(), body, timeout: DEFAULT_TIMEOUT };
        let names = |r: Request| r.headers.into_iter().map(|(name, _)| name).collect::<Vec<_>>();
        let follow = |r: &Request, status, to| redirected(r, status, Some(to)).unwrap();

        assert_eq!(names(follow(&request(Method::Get, None), 302, "https://b.example/").unwrap()), ["Accept", "Content-Type"]);
        assert_eq!(names(follow(&request(Method::Get, None), 302, "http://a.example/").unwrap()), ["Accept", "Content-Type"]);
        let post = request(Method::Post, Some(b"data".to_vec()));
        let got = follow(&post, 303, "https://b.example/").unwrap();
        assert_eq!((got.method, &got.body), (Method::Get, &None));
        assert_eq!(names(got), ["Accept"]);
        assert_eq!(follow(&post, 308, "https://b.example/"), None);
        assert_eq!(follow(&post, 308, "/y").unwrap(), Request { url: Url::parse("https://a.example/y").unwrap(), ..post.clone() });
        assert_eq!(redirected(&post, 302, None).unwrap(), None);
        assert_eq!(follow(&post, 304, "/y"), None);
    }

    #[test]
    fn no_answer_comes_back_as_a_failed_response() {
        let server = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = server.local_addr().unwrap().port();
        thread::spawn(move || server.incoming().for_each(drop));
        let (vm, waits, net) = host();
        run(&vm, &format!(r#"local r = net.get("http://127.0.0.1:{port}/") failed = tostring(r.ok) .. " " .. r.status .. " " .. tostring(r.error ~= nil)"#));
        settle(&vm, &waits, &net);
        assert_eq!(vm.lua().globals().get::<String>("failed").unwrap(), "false 0 true");
    }
}
