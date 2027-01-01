//! `net.websocket(url, options)`: a live connection for `host.luau`. Each socket has a thread that
//! connects, reads and writes; what it hears comes back on the script's thread, where `on_message` and
//! `on_close` run. Sockets close when the script asks or when its host side stops.

use std::cell::{Cell, RefCell};
use std::collections::BTreeMap;
use std::io::ErrorKind;
use std::net::{TcpStream, ToSocketAddrs};
use std::rc::Rc;
use std::sync::mpsc::{self, Receiver, Sender, TryRecvError};
use std::thread;
use std::time::Duration;

use anyhow::{Context, Result, bail, ensure};
use glassdeck_luau::{LuaResultExt, Vm};
use mlua::{Function, Lua, Table, Value};
use tungstenite::client::IntoClientRequest;
use tungstenite::protocol::WebSocketConfig;
use tungstenite::stream::MaybeTlsStream;
use tungstenite::{Message, WebSocket};
use url::Url;

use crate::net::{INTERNET_OFF, Internet, Wake};

const MAX_SOCKETS: usize = 8;
const MAX_MESSAGE_BYTES: usize = 4 * 1024 * 1024;
const MAX_SENT_BYTES: usize = 1024 * 1024;
const CONNECT_TIMEOUT: Duration = Duration::from_secs(10);
/// How long a socket waits to hear something before it looks for messages to send.
const TURN: Duration = Duration::from_millis(20);
/// The close code for a connection that ended without one, as browsers report it.
const ABNORMAL_CLOSE: u16 = 1006;

type SocketId = u32;

enum Heard {
    Message(Vec<u8>),
    Closed { code: u16, reason: String },
}

enum Outgoing {
    Text(String),
    Close,
}

struct Socket {
    outgoing: Sender<Outgoing>,
    on_message: Option<Function>,
    on_close: Option<Function>,
}

/// One host side's sockets, and what they heard on its way to the script.
pub struct Sockets {
    internet: Internet,
    next_id: Cell<SocketId>,
    open: RefCell<BTreeMap<SocketId, Socket>>,
    heard: Sender<(SocketId, Heard)>,
    arrived: Receiver<(SocketId, Heard)>,
    wake: Option<Wake>,
}

impl Sockets {
    pub fn new(internet: Internet, wake: Option<Wake>) -> Rc<Self> {
        let (heard, arrived) = mpsc::channel();
        Rc::new(Self { internet, next_id: Cell::new(1), open: RefCell::default(), heard, arrived, wake })
    }

    /// Runs `on_message` and `on_close` for what the sockets heard. A socket that closed is gone after.
    pub fn deliver(&self, vm: &Vm) -> Result<()> {
        while let Ok((id, heard)) = self.arrived.try_recv() {
            match heard {
                Heard::Message(bytes) => {
                    let callback = self.open.borrow().get(&id).and_then(|socket| socket.on_message.clone());
                    if let Some(callback) = callback {
                        vm.run(&callback, vm.lua().create_string(&bytes).lua_context("reading a message")?).context("in a socket's on_message")?;
                    }
                }
                Heard::Closed { code, reason } => {
                    let callback = self.open.borrow_mut().remove(&id).and_then(|socket| socket.on_close);
                    if let Some(callback) = callback {
                        vm.run(&callback, (code, reason)).context("in a socket's on_close")?;
                    }
                }
            }
        }
        Ok(())
    }

    fn open(self: &Rc<Self>, url: Url, headers: Vec<(String, String)>) -> Result<SocketId> {
        ensure!(self.open.borrow().len() < MAX_SOCKETS, "{MAX_SOCKETS} sockets are already open; close one first");
        let id = self.next_id.get();
        self.next_id.set(id + 1);
        let (outgoing, to_send) = mpsc::channel();
        self.open.borrow_mut().insert(id, Socket { outgoing, on_message: None, on_close: None });
        if self.internet == Internet::Off {
            self.heard.send((id, Heard::Closed { code: ABNORMAL_CLOSE, reason: INTERNET_OFF.to_owned() })).expect("this has the other end");
            if let Some(wake) = &self.wake {
                wake();
            }
            return Ok(id);
        }
        let (heard, wake) = (self.heard.clone(), self.wake.clone());
        thread::Builder::new()
            .name("websocket".into())
            .spawn(move || {
                let tell = |what: Heard| {
                    if heard.send((id, what)).is_ok()
                        && let Some(wake) = &wake
                    {
                        wake();
                    }
                };
                if let Err(e) = run(&url, &headers, &to_send, &mut |bytes| tell(Heard::Message(bytes)), &mut |code, reason| tell(Heard::Closed { code, reason })) {
                    tell(Heard::Closed { code: ABNORMAL_CLOSE, reason: format!("{e:#}") });
                }
            })
            .context("starting the socket")?;
        Ok(id)
    }

    fn with_socket<T>(&self, id: SocketId, act: impl FnOnce(&mut Socket) -> T) -> Result<T> {
        let mut open = self.open.borrow_mut();
        let socket = open.get_mut(&id).context("the socket is closed")?;
        Ok(act(socket))
    }
}

fn parse(url: &str) -> Result<Url> {
    let url = Url::parse(url).with_context(|| format!("{url:?} isn't a URL"))?;
    ensure!(matches!(url.scheme(), "ws" | "wss"), "a socket's URL must start with ws:// or wss://, not {}://", url.scheme());
    Ok(url)
}

/// Connects, then takes turns hearing and sending until either side closes.
fn run(url: &Url, headers: &[(String, String)], to_send: &Receiver<Outgoing>, heard: &mut dyn FnMut(Vec<u8>), closed: &mut dyn FnMut(u16, String)) -> Result<()> {
    let mut socket = connect(url, headers)?;
    let mut closing = false;
    loop {
        match socket.read() {
            Ok(Message::Text(text)) => heard(text.as_bytes().to_vec()),
            Ok(Message::Binary(bytes)) => heard(bytes.to_vec()),
            Ok(Message::Close(frame)) => {
                let (code, reason) = frame.map_or((ABNORMAL_CLOSE, String::new()), |frame| (u16::from(frame.code), frame.reason.to_string()));
                closed(code, reason);
                return Ok(());
            }
            Ok(Message::Ping(_) | Message::Pong(_) | Message::Frame(_)) => {}
            Err(tungstenite::Error::Io(e)) if matches!(e.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut) => {}
            Err(tungstenite::Error::ConnectionClosed | tungstenite::Error::AlreadyClosed) => {
                closed(1000, String::new());
                return Ok(());
            }
            Err(e) => return Err(e).context("reading from the socket"),
        }
        loop {
            match to_send.try_recv() {
                Ok(Outgoing::Text(text)) => socket.send(Message::Text(text.into())).context("sending")?,
                Ok(Outgoing::Close) | Err(TryRecvError::Disconnected) if !closing => {
                    closing = true;
                    socket.close(None).context("closing")?;
                }
                Ok(Outgoing::Close) | Err(TryRecvError::Disconnected) | Err(TryRecvError::Empty) => break,
            }
        }
        match socket.flush() {
            Ok(()) => {}
            Err(tungstenite::Error::Io(e)) if matches!(e.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut) => {}
            Err(tungstenite::Error::ConnectionClosed | tungstenite::Error::AlreadyClosed) => {}
            Err(e) => return Err(e).context("sending"),
        }
    }
}

fn connect(url: &Url, headers: &[(String, String)]) -> Result<WebSocket<MaybeTlsStream<TcpStream>>> {
    let host = url.host_str().context("the URL has no host")?;
    let port = url.port_or_known_default().context("the URL has no port")?;
    let address = (host, port).to_socket_addrs().with_context(|| format!("finding {host}"))?.next().with_context(|| format!("{host} has no address"))?;
    let stream = TcpStream::connect_timeout(&address, CONNECT_TIMEOUT).with_context(|| format!("connecting to {host}"))?;
    stream.set_read_timeout(Some(CONNECT_TIMEOUT)).context("setting a timeout")?;
    let mut request = url.as_str().into_client_request().context("making the request")?;
    for (name, value) in headers {
        let name = tungstenite::http::HeaderName::from_bytes(name.as_bytes()).with_context(|| format!("{name:?} isn't a valid header name"))?;
        let value = value.parse().with_context(|| format!("the {name} header has a value that can't be sent"))?;
        request.headers_mut().insert(name, value);
    }
    let config = WebSocketConfig::default().max_message_size(Some(MAX_MESSAGE_BYTES)).max_frame_size(Some(MAX_MESSAGE_BYTES));
    let (socket, _) = tungstenite::client_tls_with_config(request, stream, Some(config), None).map_err(|e| anyhow::anyhow!("{e}")).with_context(|| format!("opening {url}"))?;
    let tcp = match socket.get_ref() {
        MaybeTlsStream::Plain(tcp) => tcp,
        MaybeTlsStream::Rustls(tls) => &tls.sock,
        _ => bail!("the socket uses an unsupported type of stream"),
    };
    tcp.set_read_timeout(Some(TURN)).context("setting a timeout")?;
    Ok(socket)
}

/// `net.websocket`, as a Luau function.
pub fn websocket_function(lua: &Lua, sockets: &Rc<Sockets>) -> Result<Function> {
    let sockets = Rc::clone(sockets);
    lua.create_function(move |lua, (url, options): (String, Option<Table>)| {
        let fail = |e: anyhow::Error| mlua::Error::runtime(format!("net.websocket: {e:#}"));
        let url = parse(&url).map_err(fail)?;
        let headers = match options {
            Some(options) => headers_of(&options).map_err(fail)?,
            None => Vec::new(),
        };
        let id = sockets.open(url, headers).map_err(fail)?;
        socket_table(lua, &sockets, id)
    })
    .lua_context("creating net.websocket")
}

fn headers_of(options: &Table) -> Result<Vec<(String, String)>> {
    match options.get::<Value>("headers").lua_context("reading headers")? {
        Value::Nil => Ok(Vec::new()),
        Value::Table(headers) => headers.pairs::<String, String>().map(|pair| pair.lua_context("reading a header")).collect(),
        other => bail!("headers must be a table of names and values, not a {}", other.type_name()),
    }
}

fn socket_table(lua: &Lua, sockets: &Rc<Sockets>, id: SocketId) -> mlua::Result<Table> {
    let socket = lua.create_table()?;
    let registering = Rc::clone(sockets);
    socket.set(
        "on_message",
        lua.create_function(move |_, callback: Function| {
            registering.with_socket(id, |socket| socket.on_message = Some(callback)).map_err(|e| mlua::Error::runtime(format!("on_message: {e:#}")))
        })?,
    )?;
    let registering = Rc::clone(sockets);
    socket.set(
        "on_close",
        lua.create_function(move |_, callback: Function| {
            registering.with_socket(id, |socket| socket.on_close = Some(callback)).map_err(|e| mlua::Error::runtime(format!("on_close: {e:#}")))
        })?,
    )?;
    let sending = Rc::clone(sockets);
    socket.set(
        "send",
        lua.create_function(move |_, (_, text): (Value, String)| {
            let fail = |e: anyhow::Error| mlua::Error::runtime(format!("send: {e:#}"));
            if text.len() > MAX_SENT_BYTES {
                return Err(fail(anyhow::anyhow!("a message can be up to {} MB", MAX_SENT_BYTES >> 20)));
            }
            sending.with_socket(id, |socket| socket.outgoing.send(Outgoing::Text(text))).map_err(fail)?.map_err(|_| fail(anyhow::anyhow!("the socket is closed")))
        })?,
    )?;
    let closing = Rc::clone(sockets);
    socket.set(
        "close",
        lua.create_function(move |_, _: Value| {
            closing.with_socket(id, |socket| drop(socket.outgoing.send(Outgoing::Close))).map_err(|e| mlua::Error::runtime(format!("close: {e:#}")))
        })?,
    )?;
    Ok(socket)
}

#[cfg(test)]
mod tests {
    use std::net::TcpListener;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};

    use super::*;

    /// Echoes each text message as "echo: <text>", then closes with 4000 "done" after "bye".
    fn echo_server() -> u16 {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        thread::spawn(move || {
            for stream in listener.incoming().flatten() {
                thread::spawn(move || {
                    let mut socket = tungstenite::accept(stream).unwrap();
                    while let Ok(message) = socket.read() {
                        if let Message::Text(text) = message {
                            if text.as_str() == "bye" {
                                let frame = tungstenite::protocol::CloseFrame { code: 4000.into(), reason: "done".into() };
                                let _ = socket.close(Some(frame));
                            } else {
                                let _ = socket.send(Message::Text(format!("echo: {text}").into()));
                            }
                        }
                    }
                });
            }
        });
        port
    }

    #[test]
    fn a_script_hears_the_echo_and_the_close() {
        let port = echo_server();
        let vm = Vm::new().unwrap();
        let woken = Arc::new(AtomicUsize::new(0));
        let counter = Arc::clone(&woken);
        let sockets = Sockets::new(crate::net::Internet::On, Some(Arc::new(move || {
            counter.fetch_add(1, Ordering::Relaxed);
        })));
        vm.lua().globals().set("websocket", websocket_function(vm.lua(), &sockets).unwrap()).unwrap();
        vm.seal().unwrap();
        let script = format!(
            "heard = {{}}\nlocal socket = websocket('ws://127.0.0.1:{port}/feed')\nsocket.on_message(function(text) table.insert(heard, text) end)\nsocket.on_close(function(code, reason) closed = code .. ' ' .. reason end)\nsocket:send('hi')\nsocket:send('bye')"
        );
        vm.load::<()>(&script, "t").unwrap();
        let deadline = std::time::Instant::now() + Duration::from_secs(10);
        while vm.lua().globals().get::<Option<String>>("closed").unwrap().is_none() {
            assert!(std::time::Instant::now() < deadline, "the socket never closed");
            thread::sleep(Duration::from_millis(10));
            sockets.deliver(&vm).unwrap();
        }
        let heard: Vec<String> = vm.lua().globals().get("heard").unwrap();
        assert_eq!(heard, ["echo: hi"]);
        assert_eq!(vm.lua().globals().get::<String>("closed").unwrap(), "4000 done");
        assert!(woken.load(Ordering::Relaxed) >= 2, "each arrival wakes the host");
        assert!(sockets.open.borrow().is_empty(), "a closed socket is gone");
    }

    #[test]
    fn bad_sockets_fail_at_the_call() {
        let vm = Vm::new().unwrap();
        let sockets = Sockets::new(crate::net::Internet::On, None);
        vm.lua().globals().set("websocket", websocket_function(vm.lua(), &sockets).unwrap()).unwrap();
        vm.seal().unwrap();
        let error = |source: &str| format!("{:#}", vm.load::<()>(source, "t").unwrap_err());
        assert!(error("websocket('https://example.com')").contains("must start with ws:// or wss://, not https://"));
        assert!(error("websocket('not a url')").contains("isn't a URL"));
        assert!(error("websocket('ws://127.0.0.1:1', { headers = 5 })").contains("headers must be a table"));
    }

    #[test]
    fn a_socket_that_cant_connect_closes_with_the_reason() {
        let vm = Vm::new().unwrap();
        let sockets = Sockets::new(crate::net::Internet::On, None);
        vm.lua().globals().set("websocket", websocket_function(vm.lua(), &sockets).unwrap()).unwrap();
        vm.seal().unwrap();
        let unused = TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port();
        vm.load::<()>(&format!("websocket('ws://127.0.0.1:{unused}').on_close(function(code, reason) closed = code end)"), "t").unwrap();
        let deadline = std::time::Instant::now() + Duration::from_secs(15);
        while vm.lua().globals().get::<Option<u16>>("closed").unwrap().is_none() {
            assert!(std::time::Instant::now() < deadline, "no close came");
            thread::sleep(Duration::from_millis(20));
            sockets.deliver(&vm).unwrap();
        }
        assert_eq!(vm.lua().globals().get::<u16>("closed").unwrap(), ABNORMAL_CLOSE);
    }
}
