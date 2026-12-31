//! Language servers for the editors. Each runs as a child process speaking LSP over stdio; this relays
//! its JSON-RPC messages to the webview and back unchanged, and knows nothing about any language.

use glassdeck_luau_check::definitions::without_read;
use crate::logged::logged;
use std::collections::HashMap;
use std::ffi::OsString;
use std::io::{self, BufRead, BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex};

use serde::{Deserialize, Serialize};
use specta::Type;

use glassdeck_package::QualifiedId;
use glassdeck_slang::pack::API_FILES;
use glassdeck_package::ScriptFile;
use glassdeck_slang::types::{HalfTypes, ScriptTypes};

use crate::library::LibraryError;

const DEFINITIONS: &str = "@glassdeck";

/// Which server an editor tab talks to. Each Luau script kind has its own, because each runs with
/// different globals and luau-lsp takes definition files per server, not per file.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum LspServer {
    LuauKeyboard,
    LuauHost,
    LuauOptions,
    /// `bridge.luau`, typed by the kinds messages are written with
    LuauBridge,
    Slang,
}

/// The last types each package's scripts had when they worked, so a broken script or shader doesn't turn
/// its language support off.
#[derive(Default)]
pub struct PackageTypes(Mutex<HashMap<QualifiedId, ScriptTypes>>);

impl PackageTypes {
    pub fn set(&self, id: QualifiedId, types: ScriptTypes) {
        self.lock().insert(id, types);
    }

    pub fn set_halves(&self, id: QualifiedId, folder: &Path, halves: HalfTypes) -> anyhow::Result<()> {
        let types = self.current(&id, folder)?.with_halves(halves);
        self.set(id, types);
        Ok(())
    }

    /// With its files as they are now.
    pub fn current(&self, id: &QualifiedId, folder: &Path) -> anyhow::Result<ScriptTypes> {
        let known = self.lock().get(id).cloned();
        match known {
            Some(types) => Ok(types.with_files(folder)),
            None => ScriptTypes::untyped(id.package_type(), folder),
        }
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, HashMap<QualifiedId, ScriptTypes>> {
        self.0.lock().expect("the package types aren't poisoned")
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize, Type)]
#[serde(transparent)]
pub struct LspSession(u32);

/// A started server: its session, the `file://` URI of the folder it works in (documents sit under it),
/// and the settings to answer its `workspace/configuration` requests with, by section.
#[derive(Clone, Debug, Serialize, Type)]
pub struct LspStarted {
    pub session: LspSession,
    pub root: String,
    pub settings: serde_json::Map<String, serde_json::Value>,
}

/// `path` as a `file://` URI, the form LSP names documents and folders by.
pub fn file_uri(path: &Path) -> String {
    let text = path.to_string_lossy().replace('\\', "/");
    let mut uri = String::from("file://");
    if !text.starts_with('/') {
        uri.push('/');
    }
    for byte in text.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~' | b'/' | b':' => uri.push(byte as char),
            other => uri.push_str(&format!("%{other:02X}")),
        }
    }
    uri
}

#[derive(Clone, Debug, PartialEq, Serialize, Type)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum LspError {
    /// The server isn't installed beside the app, or wouldn't start; the log says why
    Unavailable,
    /// The package the editor asked about can't be found in the library
    Library { error: LibraryError },
    /// The session has stopped, or never existed
    NoSession { session: LspSession },
    /// Its files or pipes failed; the log says how
    Io,
}

/// One JSON-RPC message from a server.
#[derive(Clone, Debug, Serialize, Type, tauri_specta::Event)]
pub struct LspMessage {
    pub session: LspSession,
    pub message: String,
}

/// A server's process ended; its session is gone.
#[derive(Clone, Debug, Serialize, Type, tauri_specta::Event)]
pub struct LspExited {
    pub session: LspSession,
    pub reason: String,
}

/// What the sessions report, for the app to emit.
#[derive(Clone, Debug)]
pub enum Output {
    Message(LspMessage),
    Exited(LspExited),
}

/// Where the servers' temporary files go.
pub fn temporary_root() -> PathBuf {
    std::env::temp_dir().join("glassdeck-lsp")
}

/// Deletes what a crash left behind. Only for when no servers are running.
pub fn clear_temporary(root: &Path) -> io::Result<()> {
    match std::fs::remove_dir_all(root) {
        Err(e) if e.kind() != io::ErrorKind::NotFound => Err(e),
        _ => Ok(()),
    }
}

/// A server's own folder, for what it can only read from disk. Deleted when dropped.
#[derive(Debug)]
struct TemporaryFolder(PathBuf);

impl TemporaryFolder {
    fn create(root: &Path) -> io::Result<Self> {
        static NEXT: AtomicU32 = AtomicU32::new(1);
        std::fs::create_dir_all(root)?;
        loop {
            let folder = root.join(format!("{}-{}", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed)));
            match std::fs::create_dir(&folder) {
                Err(e) if e.kind() == io::ErrorKind::AlreadyExists => continue,
                created => return created.map(|()| Self(folder)),
            }
        }
    }

    fn write(&self, name: &str, text: &str) -> io::Result<PathBuf> {
        let path = self.0.join(name);
        std::fs::write(&path, text)?;
        Ok(path)
    }
}

impl Drop for TemporaryFolder {
    fn drop(&mut self) {
        if let Err(e) = std::fs::remove_dir_all(&self.0) {
            eprintln!("deleting {}: {e}", self.0.display());
        }
    }
}

/// How to run a server: its program, arguments, the package's folder, and the settings to answer its
/// `workspace/configuration` requests with, by section.
#[derive(Debug)]
pub struct Launch {
    pub program: PathBuf,
    pub args: Vec<OsString>,
    pub folder: PathBuf,
    pub settings: serde_json::Map<String, serde_json::Value>,
    files: Option<TemporaryFolder>,
}

impl Launch {
    /// Not the package's folder, as Windows wouldn't let an import replace that while the server runs.
    fn starts_in(&self) -> &Path {
        self.files.as_ref().map_or(&self.folder, |files| &files.0)
    }
}

/// The program for `server`, from the native libraries folder, working in the package's `folder`. What it
/// can only read from disk goes in a folder of its own in `temporary`.
pub fn launch(server: LspServer, types: &ScriptTypes, folder: &Path, native: &Path, temporary: &Path) -> Result<Launch, LspError> {
    let (name, script) = match server {
        LspServer::LuauKeyboard => ("luau-lsp", Some(ScriptFile::Keyboard)),
        LspServer::LuauHost => ("luau-lsp", Some(ScriptFile::Host)),
        LspServer::LuauOptions => ("luau-lsp", Some(ScriptFile::Options)),
        LspServer::LuauBridge => ("luau-lsp", Some(ScriptFile::Bridge)),
        LspServer::Slang => ("slangd", None),
    };
    let program = native.join(format!("{name}{}", std::env::consts::EXE_SUFFIX));
    if !program.is_file() {
        return Err(logged("starting a language server", &anyhow::anyhow!("{name} isn't installed in {}", native.display()), LspError::Unavailable));
    }
    let io = |e: io::Error| logged(&format!("writing {name}'s temporary files"), &e.into(), LspError::Io);
    let files = TemporaryFolder::create(temporary).map_err(io)?;
    let mut args: Vec<OsString> = Vec::new();
    let mut settings = serde_json::Map::new();
    match script {
        Some(script) => {
            let mut definitions = OsString::from(format!("--definitions:{DEFINITIONS}="));
            definitions.push(files.write("types.d.luau", &joined_definitions(types, script)).map_err(io)?);
            let docs = glassdeck_docs::luau_lsp_docs(DEFINITIONS, types.definitions(script).iter().map(|file| (file.name, file.text)))
                .map_err(|e| logged("reading the API's docs", &e, LspError::Unavailable))?;
            let mut docs_file = OsString::from("--docs=");
            docs_file.push(files.write("docs.json", &docs).map_err(io)?);
            args.extend(["lsp".into(), "--stdio".into(), definitions, docs_file]);
        }
        None => {
            for (name, text) in API_FILES {
                files.write(name, text).map_err(io)?;
            }
            // So it never uses an out-of-date glassdeck.slang that's in the package
            settings.insert("slang.additionalSearchPaths".into(), serde_json::json!([files.0.to_string_lossy()]));
            settings.insert("slang.searchInAllWorkspaceDirectories".into(), serde_json::json!(false));
        }
    }
    Ok(Launch { program, args, folder: folder.to_path_buf(), settings, files: Some(files) })
}

/// The script's definitions in one file, because luau-lsp loads separate files in an order of its own, and
/// a file that uses a type from one not loaded yet (`Resource`) fails whole.
fn joined_definitions(types: &ScriptTypes, script: ScriptFile) -> String {
    let mut joined = String::new();
    let mut declared = std::collections::HashSet::new();
    let definitions: Vec<String> = types.definitions(script).iter().map(|file| without_read(file.text)).collect();
    // Files that each declare the same alias can't share one file twice.
    for line in definitions.iter().flat_map(|text| text.lines()) {
        if line.starts_with("export type ") && !declared.insert(line) {
            continue;
        }
        joined.push_str(line);
        joined.push('\n');
    }
    joined
}

/// LSP's base protocol: each message is `Content-Length: N`, a blank line, then N bytes of JSON.
pub mod frame {
    use super::*;

    pub fn encode(message: &str) -> Vec<u8> {
        let mut out = format!("Content-Length: {}\r\n\r\n", message.len()).into_bytes();
        out.extend_from_slice(message.as_bytes());
        out
    }

    /// The next message, or `None` when the stream ends between messages.
    pub fn read(reader: &mut impl BufRead) -> io::Result<Option<String>> {
        let mut length = None;
        let mut line = String::new();
        loop {
            line.clear();
            if reader.read_line(&mut line)? == 0 {
                return match length {
                    None => Ok(None),
                    Some(_) => Err(io::Error::new(io::ErrorKind::UnexpectedEof, "the stream ended inside a message's headers")),
                };
            }
            let header = line.trim_end_matches(['\r', '\n']);
            if header.is_empty() {
                break;
            }
            if let Some((name, value)) = header.split_once(':')
                && name.trim().eq_ignore_ascii_case("content-length")
            {
                let parsed = value.trim().parse::<usize>().map_err(|e| io::Error::new(io::ErrorKind::InvalidData, format!("Content-Length {value:?}: {e}")))?;
                length = Some(parsed);
            }
        }
        let length = length.ok_or_else(|| io::Error::new(io::ErrorKind::InvalidData, "a message without Content-Length"))?;
        let mut body = vec![0; length];
        reader.read_exact(&mut body)?;
        String::from_utf8(body).map(Some).map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))
    }
}

struct Running {
    child: Child,
    stdin: ChildStdin,
    /// Deleted once `drop` has ended the server
    _files: Option<TemporaryFolder>,
}

impl Drop for Running {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// Every running server, by session.
pub struct Sessions {
    next: AtomicU32,
    running: Arc<Mutex<HashMap<LspSession, Running>>>,
    out: Arc<dyn Fn(Output) + Send + Sync>,
}

impl Sessions {
    pub fn new(out: impl Fn(Output) + Send + Sync + 'static) -> Self {
        Self { next: AtomicU32::new(1), running: Arc::default(), out: Arc::new(out) }
    }

    /// Starts the server; its messages arrive as `Output::Message` until `Output::Exited`.
    pub fn start(&self, launch: Launch) -> Result<LspSession, LspError> {
        let mut command = Command::new(&launch.program);
        command.args(&launch.args).current_dir(launch.starts_in()).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped());
        hide_console(&mut command);
        let mut child = command.spawn().map_err(|e| logged(&format!("starting {}", launch.program.display()), &e.into(), LspError::Unavailable))?;
        let (Some(stdin), Some(stdout), Some(stderr)) = (child.stdin.take(), child.stdout.take(), child.stderr.take()) else {
            unreachable!("all three pipes were asked for");
        };
        let session = LspSession(self.next.fetch_add(1, Ordering::Relaxed));
        self.lock().insert(session, Running { child, stdin, _files: launch.files });
        let name = launch.program.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
        let (running, out) = (Arc::clone(&self.running), Arc::clone(&self.out));
        let spawned = std::thread::Builder::new().name(format!("lsp {name} {}", session.0)).spawn(move || relay(session, stdout, &running, &*out));
        if let Err(e) = spawned {
            self.lock().remove(&session);
            return Err(logged("starting a language server's reader thread", &e.into(), LspError::Io));
        }
        let _ = std::thread::Builder::new().name(format!("lsp {name} {} stderr", session.0)).spawn(move || {
            for line in BufReader::new(stderr).lines().map_while(Result::ok) {
                eprintln!("{name} ({}): {line}", session.0);
            }
        });
        Ok(session)
    }

    pub fn send(&self, session: LspSession, message: &str) -> Result<(), LspError> {
        let mut running = self.lock();
        let server = running.get_mut(&session).ok_or(LspError::NoSession { session })?;
        server.stdin.write_all(&frame::encode(message)).and_then(|()| server.stdin.flush()).map_err(|e| logged("writing to a language server", &e.into(), LspError::Io))
    }

    /// Ends the server; its `Output::Exited` says it was stopped.
    pub fn stop(&self, session: LspSession) -> Result<(), LspError> {
        let stopped = self.lock().remove(&session).ok_or(LspError::NoSession { session })?;
        drop(stopped);
        Ok(())
    }

    /// For when the app quits, as it doesn't drop what it manages.
    pub fn stop_all(&self) {
        self.lock().clear();
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, HashMap<LspSession, Running>> {
        self.running.lock().expect("the LSP sessions aren't poisoned")
    }
}

/// Reads the server's messages until its output ends, then reports why.
fn relay(session: LspSession, stdout: impl Read, running: &Mutex<HashMap<LspSession, Running>>, out: &dyn Fn(Output)) {
    let mut reader = BufReader::new(stdout);
    let ended = loop {
        match frame::read(&mut reader) {
            Ok(Some(message)) => out(Output::Message(LspMessage { session, message })),
            Ok(None) => break None,
            Err(e) => break Some(format!("unreadable output: {e}")),
        }
    };
    let still_running = running.lock().expect("the LSP sessions aren't poisoned").remove(&session);
    let reason = match (still_running, ended) {
        (None, _) => "stopped".to_owned(),
        (Some(mut server), problem) => {
            let status = server.child.wait().map(|s| s.to_string()).unwrap_or_else(|e| format!("unknown ({e})"));
            problem.map_or(status.clone(), |p| format!("{p}; {status}"))
        }
    };
    out(Output::Exited(LspExited { session, reason }));
}

#[cfg(windows)]
fn hide_console(command: &mut Command) {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    command.creation_flags(CREATE_NO_WINDOW);
}

#[cfg(not(windows))]
fn hide_console(_: &mut Command) {}

#[cfg(test)]
mod tests {
    use std::sync::mpsc;
    use std::time::Duration;

    use glassdeck_package::PackageType;

    use super::*;

    /// Each server gets its own files, which go when it stops.
    fn assert_no_files(temporary: &Path) {
        assert_eq!(std::fs::read_dir(temporary).unwrap().count(), 0, "{} still has files", temporary.display());
    }

    #[test]
    fn a_servers_files_go_when_it_ends() {
        let root = std::env::temp_dir().join(format!("glassdeck-lsp-files-{}", std::process::id()));
        let with_files = || {
            let files = TemporaryFolder::create(&root).unwrap();
            files.write("types.d.luau", "").unwrap();
            Launch { files: Some(files), ..fake_server() }
        };
        let (sessions, rx) = sessions();
        let first = sessions.start(with_files()).unwrap();
        sessions.start(with_files()).unwrap();
        assert_eq!(std::fs::read_dir(&root).unwrap().count(), 2);
        sessions.stop(first).unwrap();
        assert_eq!(std::fs::read_dir(&root).unwrap().count(), 1);
        sessions.stop_all();
        assert_no_files(&root);
        drop((sessions, rx));

        let no_program = Launch { program: "glassdeck-no-such-server".into(), ..with_files() };
        assert!(self::sessions().0.start(no_program).is_err());
        assert_no_files(&root);

        std::fs::create_dir(root.join("left-by-a-crash")).unwrap();
        clear_temporary(&root).unwrap();
        assert!(!root.exists());
        clear_temporary(&root).unwrap();
    }

    #[test]
    fn a_package_keeps_its_last_types() {
        let folder = std::env::temp_dir().join(format!("glassdeck-lsp-types-{}", std::process::id()));
        let id = QualifiedId::parse("widget.local.user.clock").unwrap();
        let known = PackageTypes::default();
        let untyped = known.current(&id, &folder).unwrap();
        let halves = HalfTypes::of(Some("export type city = HostEvent<string>"), None);
        known.set_halves(id.clone(), &folder, halves.clone()).unwrap();
        let changed = known.current(&id, &folder).unwrap();
        assert_ne!(changed, untyped);
        assert_eq!(changed, untyped.with_halves(halves));
    }

    #[test]
    fn a_layers_last_types_have_its_sub_layers_as_they_are_now() {
        let folder = std::env::temp_dir().join(format!("glassdeck-lsp-sub-layers-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let write = |name: &str| {
            let manifest = format!(r#"{{ "format": 1, "api": "0.3.0", "id": "local.user.game", "title": "Game", "version": "1.0.0", "type": "layer", "details": {{ "format": 1, "sub_layers": [{{ "name": "{name}", "type": "dynamic", "on_by_default": true }}] }} }}"#);
            std::fs::write(folder.join("manifest.json"), manifest).unwrap();
        };
        let id = QualifiedId::parse("layer.local.user.game").unwrap();
        let known = PackageTypes::default();
        write("first_name");
        known.set(id.clone(), known.current(&id, &folder).unwrap());
        write("second_name");
        let has = |name: &str| known.current(&id, &folder).unwrap().definitions(ScriptFile::Keyboard).iter().any(|file| file.text.contains(name));
        assert!(has("second_name") && !has("first_name"));
        std::fs::write(folder.join("manifest.json"), "{").unwrap();
        assert!(has("first_name"), "a broken manifest leaves the last ones");
        std::fs::remove_dir_all(&folder).unwrap();
    }

    #[test]
    fn frames_round_trip_and_tolerate_other_headers() {
        let mut bytes = frame::encode(r#"{"id":1}"#);
        bytes.extend_from_slice(b"Content-Type: application/vscode-jsonrpc; charset=utf-8\r\ncontent-length: 8\r\n\r\n{\"id\":2}");
        let mut reader = io::Cursor::new(bytes);
        assert_eq!(frame::read(&mut reader).unwrap().as_deref(), Some(r#"{"id":1}"#));
        assert_eq!(frame::read(&mut reader).unwrap().as_deref(), Some(r#"{"id":2}"#));
        assert_eq!(frame::read(&mut reader).unwrap(), None, "a clean end between messages");
    }

    #[test]
    fn broken_frames_are_errors() {
        let read = |bytes: &[u8]| frame::read(&mut io::Cursor::new(bytes.to_vec()));
        assert!(read(b"Content-Type: x\r\n\r\n{}").is_err(), "no length");
        assert!(read(b"Content-Length: ten\r\n\r\n").is_err(), "a length that isn't a number");
        assert!(read(b"Content-Length: 10\r\n\r\n{}").is_err(), "a body cut short");
        assert!(read(b"Content-Length: 2\r\n").is_err(), "the stream ends in the headers");
    }

    /// `examples/fake_lsp.rs`, which `cargo test` builds into the profile's `examples` folder above the test binary.
    fn fake_server() -> Launch {
        let name = format!("fake_lsp{}", std::env::consts::EXE_SUFFIX);
        let test_binary = std::env::current_exe().unwrap();
        let program = test_binary
            .ancestors()
            .map(|folder| folder.join("examples").join(&name))
            .find(|candidate| candidate.is_file())
            .unwrap_or_else(|| panic!("no examples/{name} above {}; cargo test builds it", test_binary.display()));
        Launch { program, args: Vec::new(), folder: std::env::temp_dir(), settings: serde_json::Map::new(), files: None }
    }

    fn sessions() -> (Sessions, mpsc::Receiver<Output>) {
        let (tx, rx) = mpsc::channel();
        let tx = Mutex::new(tx);
        // A test may finish before a server's last message; that one has nowhere to go
        (Sessions::new(move |output| drop(tx.lock().unwrap().send(output))), rx)
    }

    fn next(rx: &mpsc::Receiver<Output>) -> Output {
        rx.recv_timeout(Duration::from_secs(10)).expect("the server answered")
    }

    #[test]
    fn a_packages_folder_can_be_moved_while_its_servers_run() {
        let Some(native) = crate::native::native_for_tests() else { return };
        let room = std::env::temp_dir().join(format!("glassdeck-lsp-moved-{}", std::process::id()));
        let (folder, moved) = (room.join("package"), room.join("moved"));
        std::fs::create_dir_all(&folder).unwrap();
        let types = ScriptTypes::untyped(PackageType::Widget, &folder).unwrap();
        let (sessions, rx) = sessions();
        for server in [LspServer::LuauKeyboard, LspServer::Slang] {
            let session = sessions.start(launch(server, &types, &folder, &native, &room.join("servers")).unwrap()).unwrap();
            sessions.send(session, &serde_json::json!({ "jsonrpc": "2.0", "id": 1, "method": "initialize", "params": { "processId": null, "rootUri": file_uri(&folder), "capabilities": {} } }).to_string()).unwrap();
            assert!(matches!(next(&rx), Output::Message(_)), "{server:?} runs");
        }
        std::fs::rename(&folder, &moved).unwrap();
        sessions.stop_all();
        std::fs::remove_dir_all(&room).unwrap();
    }

    #[test]
    #[ignore = "needs luau-lsp in GLASSDECK_NATIVE or target/native"]
    fn hovering_a_built_in_shows_the_comment_above_it_in_the_type_files() {
        let native = crate::native::chosen_native_libraries().unwrap_or_else(|| Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../target/native"));
        let folder = std::env::temp_dir().join(format!("glassdeck-lsp-hover-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let types = ScriptTypes::untyped(PackageType::Widget, &folder).unwrap();
        let launch = launch(LspServer::LuauKeyboard, &types, &folder, &native, &folder.join("servers")).unwrap();
        let (sessions, rx) = sessions();
        let session = sessions.start(launch).unwrap();
        let answer = |id: u64| loop {
            let Output::Message(message) = next(&rx) else { panic!("luau-lsp stopped") };
            let message: serde_json::Value = serde_json::from_str(&message.message).unwrap();
            if message["id"] == id && message.get("method").is_none() {
                return message;
            }
        };
        let send = |message: serde_json::Value| sessions.send(session, &message.to_string()).unwrap();
        send(serde_json::json!({ "jsonrpc": "2.0", "id": 1, "method": "initialize", "params": { "processId": null, "rootUri": file_uri(&folder), "capabilities": {} } }));
        answer(1);
        send(serde_json::json!({ "jsonrpc": "2.0", "method": "initialized", "params": {} }));
        let uri = file_uri(&folder.join("keyboard.luau"));
        let lines = ["system.cpu()", "script.redraw()", "script.on_draw(function(ui) ui:rect() end)"];
        let document = serde_json::json!({ "uri": uri, "languageId": "luau", "version": 1, "text": lines.join("\n") });
        send(serde_json::json!({ "jsonrpc": "2.0", "method": "textDocument/didOpen", "params": { "textDocument": document } }));
        let hovers = [(0, "cpu", "how busy it has been since the last call"), (1, "redraw", "callback again"), (2, "rect", "a box, filled white")];
        for (id, (line, word, comment)) in (10..).zip(hovers) {
            let position = serde_json::json!({ "line": line, "character": lines[line].find(word).unwrap() + 1 });
            send(serde_json::json!({ "jsonrpc": "2.0", "id": id, "method": "textDocument/hover", "params": { "textDocument": { "uri": uri }, "position": position } }));
            let shown = answer(id)["result"]["contents"]["value"].as_str().unwrap_or_default().to_owned();
            assert!(shown.contains(comment), "hovering {word} showed {shown:?}");
        }
        sessions.stop(session).unwrap();
        std::fs::remove_dir_all(&folder).unwrap();
    }

    #[test]
    fn two_sessions_get_their_own_answers() {
        let (sessions, rx) = sessions();
        let (a, b) = (sessions.start(fake_server()).unwrap(), sessions.start(fake_server()).unwrap());
        sessions.send(a, r#"{"to":"a"}"#).unwrap();
        sessions.send(b, r#"{"to":"b"}"#).unwrap();
        let mut answers: Vec<(LspSession, String)> = (0..2)
            .map(|_| match next(&rx) {
                Output::Message(m) => (m.session, m.message),
                other => panic!("expected a message, got {other:?}"),
            })
            .collect();
        answers.sort_by_key(|(s, _)| s.0);
        assert_eq!(answers, vec![(a, r#"{"echo":{"to":"a"}}"#.to_owned()), (b, r#"{"echo":{"to":"b"}}"#.to_owned())]);
    }

    #[test]
    fn a_server_that_exits_is_reported_and_forgotten() {
        let (sessions, rx) = sessions();
        let session = sessions.start(fake_server()).unwrap();
        sessions.send(session, r#"{"method":"exit"}"#).unwrap();
        match next(&rx) {
            Output::Exited(exited) => {
                assert_eq!(exited.session, session);
                assert!(exited.reason.contains('3'), "the exit code is in {:?}", exited.reason);
            }
            other => panic!("expected an exit, got {other:?}"),
        }
        assert_eq!(sessions.send(session, "{}"), Err(LspError::NoSession { session }));
    }

    #[test]
    fn stopping_a_server_ends_it() {
        let (sessions, rx) = sessions();
        let session = sessions.start(fake_server()).unwrap();
        sessions.stop(session).unwrap();
        match next(&rx) {
            Output::Exited(exited) => assert_eq!((exited.session, exited.reason.as_str()), (session, "stopped")),
            other => panic!("expected an exit, got {other:?}"),
        }
        assert_eq!(sessions.stop(session), Err(LspError::NoSession { session }));
    }

    /// The next message `matches` accepts, skipping the rest (logs, progress, other notifications).
    fn wait_for(rx: &mpsc::Receiver<Output>, matches: impl Fn(&serde_json::Value) -> bool) -> serde_json::Value {
        loop {
            match rx.recv_timeout(Duration::from_secs(30)).expect("the server kept answering") {
                Output::Message(m) => {
                    let value: serde_json::Value = serde_json::from_str(&m.message).expect("JSON-RPC");
                    if matches(&value) {
                        return value;
                    }
                }
                Output::Exited(e) => panic!("the server exited: {}", e.reason),
            }
        }
    }

    #[test]
    fn luau_lsp_reports_errors_and_completes_from_our_definitions() {
        let Some(native) = crate::native::native_for_tests() else { return };
        let folder = std::env::temp_dir().join(format!("glassdeck-lsp-test-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::write(folder.join("config.luau"), "option('seconds', field.toggle(true))").unwrap();
        let temporary = folder.join("temporary");
        let types = ScriptTypes::untyped(PackageType::Widget, &folder).unwrap();
        let launch = launch(LspServer::LuauKeyboard, &types, &folder, &native, &temporary).unwrap();
        let (sessions, rx) = sessions();
        let session = sessions.start(launch).unwrap();
        let root = file_uri(&folder);
        let script = format!("{root}/keyboard.luau");
        let send = |value: serde_json::Value| sessions.send(session, &value.to_string()).unwrap();

        send(serde_json::json!({ "jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {
            "processId": null, "rootUri": root, "workspaceFolders": [{ "uri": root, "name": "widget" }],
            "capabilities": { "textDocument": { "publishDiagnostics": {}, "completion": { "completionItem": {} } } }
        }}));
        wait_for(&rx, |v| v["id"] == 1);
        send(serde_json::json!({ "jsonrpc": "2.0", "method": "initialized", "params": {} }));
        let text = "--!strict\nlocal count: number = \"three\"\nscript.\n";
        send(serde_json::json!({ "jsonrpc": "2.0", "method": "textDocument/didOpen", "params": {
            "textDocument": { "uri": script, "languageId": "luau", "version": 1, "text": text }
        }}));
        let published = wait_for(&rx, |v| v["method"] == "textDocument/publishDiagnostics" && v["params"]["diagnostics"].as_array().is_some_and(|d| !d.is_empty()));
        let messages: Vec<&str> = published["params"]["diagnostics"].as_array().unwrap().iter().filter_map(|d| d["message"].as_str()).collect();
        assert!(messages.iter().any(|m| m.contains("string") && m.contains("number")), "a type error for the string: {messages:?}");

        let complete = |id: u32, version: u32, line: &str| {
            send(serde_json::json!({ "jsonrpc": "2.0", "method": "textDocument/didChange", "params": {
                "textDocument": { "uri": script, "version": version }, "contentChanges": [{ "text": format!("--!strict\n{line}\n") }]
            }}));
            send(serde_json::json!({ "jsonrpc": "2.0", "id": id, "method": "textDocument/completion", "params": {
                "textDocument": { "uri": script }, "position": { "line": 1, "character": line.len() },
                "context": { "triggerKind": 2, "triggerCharacter": "." }
            }}));
            let completion = wait_for(&rx, |v| v["id"] == id);
            let items = completion["result"]["items"].as_array().or_else(|| completion["result"].as_array()).cloned().unwrap_or_default();
            items.iter().filter_map(|i| i["label"].as_str().map(str::to_owned)).collect::<Vec<_>>()
        };
        for (id, line, expected) in [
            (2, "script.", ["on_draw", "on_resize", "on_unload", "on_options", "every"].as_slice()),
            (4, "string.", &["format", "split"]),
            (5, "table.", &["insert", "sort"]),
            (6, "keyboard.keys.", &["F7", "PlayPause"]),
        ] {
            let labels = complete(id, id, line);
            assert!(expected.iter().all(|name| labels.iter().any(|label| label == name)), "after {line}: {labels:?}");
            assert!(!labels.iter().any(|label| ["packsize", "foreach"].contains(&label.as_str())), "after {line}: {labels:?}");
        }
        sessions.stop(session).unwrap();
        assert_no_files(&temporary);
        let _ = std::fs::remove_dir_all(folder);
    }

    /// What the editor would mark in `text`, opened as `file` in `folder`, once there is something to mark.
    fn marked_in(folder: &Path, native: &Path, server: LspServer, types: &ScriptTypes, file: &str, text: &str) -> Vec<String> {
        with_open(folder, native, server, types, file, text, |rx, _| {
            let published = wait_for(rx, |v| v["method"] == "textDocument/publishDiagnostics" && v["params"]["diagnostics"].as_array().is_some_and(|d| !d.is_empty()));
            published["params"]["diagnostics"].as_array().unwrap().iter().filter_map(|d| d["message"].as_str().map(str::to_owned)).collect()
        })
    }

    /// What the editor offers at the end of `keyboard.luau`'s only line, `text`.
    fn completed_after(folder: &Path, native: &Path, types: &ScriptTypes, text: &str) -> Vec<String> {
        with_open(folder, native, LspServer::LuauKeyboard, types, "keyboard.luau", text, |rx, send| {
            let uri = format!("{}/keyboard.luau", file_uri(folder));
            send(serde_json::json!({ "jsonrpc": "2.0", "id": 2, "method": "textDocument/completion", "params": {
                "textDocument": { "uri": uri }, "position": { "line": 0, "character": text.len() }
            }}));
            let answer = wait_for(rx, |v| v["id"] == 2);
            let items = answer["result"].as_array().or_else(|| answer["result"]["items"].as_array()).unwrap_or_else(|| panic!("no completions: {answer}"));
            items.iter().filter_map(|item| item["label"].as_str().map(str::to_owned)).collect()
        })
    }

    /// Runs `ask` while a language server has `text` open as `file` in `folder`.
    fn with_open<T>(folder: &Path, native: &Path, server: LspServer, types: &ScriptTypes, file: &str, text: &str, ask: impl FnOnce(&mpsc::Receiver<Output>, &dyn Fn(serde_json::Value)) -> T) -> T {
        let temporary = folder.join("temporary");
        let (sessions, rx) = sessions();
        let session = sessions.start(launch(server, types, folder, native, &temporary).unwrap()).unwrap();
        let root = file_uri(folder);
        let send = |value: serde_json::Value| sessions.send(session, &value.to_string()).unwrap();
        send(serde_json::json!({ "jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {
            "processId": null, "rootUri": root, "workspaceFolders": [{ "uri": root, "name": "package" }],
            "capabilities": { "textDocument": { "publishDiagnostics": {} } }
        }}));
        wait_for(&rx, |v| v["id"] == 1);
        send(serde_json::json!({ "jsonrpc": "2.0", "method": "initialized", "params": {} }));
        send(serde_json::json!({ "jsonrpc": "2.0", "method": "textDocument/didOpen", "params": {
            "textDocument": { "uri": format!("{root}/{file}"), "languageId": "luau", "version": 1, "text": text }
        }}));
        let answer = ask(&rx, &send);
        sessions.stop(session).unwrap();
        assert_no_files(&temporary);
        answer
    }

    /// A layer folder with a dynamic sub-layer `binds` and a fixed one `combat`, whose only action is `label`.
    fn layer_folder(name: &str, keyboard: &str) -> PathBuf {
        let folder = std::env::temp_dir().join(format!("glassdeck-lsp-layer-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        std::fs::create_dir_all(&folder).unwrap();
        let manifest = r#"{ "format": 1, "api": "0.3.0", "id": "local.user.game", "title": "Game", "version": "1.0.0", "type": "layer", "details": { "format": 1, "sub_layers": [
            { "name": "binds", "type": "dynamic", "on_by_default": true }, { "name": "combat", "type": "fixed", "on_by_default": false, "slots": {} } ] } }"#;
        for (file, text) in [("manifest.json", manifest), ("config.luau", "action('label', 'Label')\n"), ("keyboard.luau", keyboard)] {
            std::fs::write(folder.join(file), text).unwrap();
        }
        folder
    }

    #[test]
    fn the_editor_completes_sub_layer_names_and_marks_one_that_doesnt_exist() {
        let Some(native) = crate::native::native_for_tests() else { return };
        let folder = layer_folder("names", "");
        let types = ScriptTypes::untyped(PackageType::Layer, &folder).unwrap();
        let offered = completed_after(&folder, &native, &types, "sublayers.");
        assert!(["binds", "combat"].iter().all(|name| offered.iter().any(|o| o == name)), "{offered:?}");
        let marked = marked_in(&folder, &native, LspServer::LuauKeyboard, &types, "keyboard.luau", "--!strict\nsublayers.combat:set_active(true)\nsublayers.combt:set_active(true)\n");
        assert!(marked.len() == 1 && marked[0].contains("combt"), "{marked:?}");
        std::fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn filling_a_fixed_sub_layer_is_marked_in_the_editor_and_an_error_when_it_runs() {
        let Some(native) = crate::native::native_for_tests() else { return };
        let script = "--!strict\nsublayers.binds:set_keys({ F7 = { id = \"label\" } })\nsublayers.combat:set_keys({ F7 = { id = \"label\" } })\n";
        let folder = layer_folder("fixed", script);
        let types = ScriptTypes::untyped(PackageType::Layer, &folder).unwrap();
        let marked = marked_in(&folder, &native, LspServer::LuauKeyboard, &types, "keyboard.luau", script);
        assert!(marked.len() == 1 && marked[0].contains("set_keys"), "{marked:?}");

        let decks = folder.join("decks");
        std::fs::create_dir_all(&decks).unwrap();
        let deck = glassdeck_package::pack_folder(&folder, &decks.join("layer.deck")).unwrap();
        let board = deck.write_board(&decks.join("layer.board"), glassdeck_package::NothingToCompile, glassdeck_package::BoardPictures::AsTheyAre).unwrap();
        let modified = std::fs::metadata(board.path().unwrap()).unwrap().modified().unwrap();
        let installed = glassdeck_widget::Installed { package: std::rc::Rc::new(board), modified };
        use glassdeck_widget::PackageScript as _;
        let running = glassdeck_widget::layer_script::LayerScript::start(installed, glassdeck_layout::Variant::Ansi, None);
        let error = glassdeck_luau::located::Located::in_error(running.error().unwrap_or_default()).to_string();
        assert_eq!(error, "keyboard.luau:3: combat is a fixed sub-layer, so a script can't fill it: only a dynamic one has set_keys");
        drop(running);
        std::fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn host_luau_knows_its_api_although_it_uses_types_from_common() {
        let Some(native) = crate::native::native_for_tests() else { return };
        let folder = std::env::temp_dir().join(format!("glassdeck-lsp-host-test-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let types = ScriptTypes::untyped(PackageType::Widget, &folder).unwrap();
        let text = "--!strict\nlocal count: number = \"three\"\nscript.every(1, function() print(system.cpu().percent) end)\n";
        let messages = marked_in(&folder, &native, LspServer::LuauHost, &types, "host.luau", text);
        assert!(messages.iter().any(|m| m.contains("string") && m.contains("number")), "the planted type error is found: {messages:?}");
        assert!(!messages.iter().any(|m| m.contains("Unknown global")), "script and system come from host.d.luau: {messages:?}");
        let _ = std::fs::remove_dir_all(folder);
    }

    #[test]
    fn the_editor_marks_unknown_keys_and_old_names_in_a_key_set() {
        let Some(native) = crate::native::native_for_tests() else { return };
        let folder = std::env::temp_dir().join(format!("glassdeck-lsp-key-set-test-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let types = ScriptTypes::untyped(PackageType::KeySet, &folder).unwrap();
        let text = "--!strict\nkeyboard.send(keyboard.keys.PlayPause)\nkeyboard.send(keyboard.keys.PlayPuase)\nkeyboard.send(\"KC_F13\")\nkeyboard.send(keyboard.keys.LeftFn)\nscript.send(\"KC_F13\")\nscript.keys.play.on_pressed(function() end)\n";
        let messages = marked_in(&folder, &native, LspServer::LuauKeyboard, &types, "keyboard.luau", text);
        for says in ["PlayPuase", "KC_F13", "LeftFn", "script.send is now keyboard.send", "ScriptKeysIsNowScriptActions"] {
            assert!(messages.iter().any(|m| m.contains(says)), "{says}: {messages:?}");
        }
        assert_eq!(messages.len(), 5, "{messages:?}");
        let messages = marked_in(&folder, &native, LspServer::LuauOptions, &types, "config.luau", "--!strict\naction(\"play\", \"Play\")\nkey(\"play\", \"Play\")\n");
        assert!(messages.len() == 1 && messages[0].contains("key(...) is now action(...)"), "{messages:?}");
        let _ = std::fs::remove_dir_all(folder);
    }

    #[test]
    fn slangd_uses_the_shared_glassdeck_module_not_an_old_one_in_the_package() {
        let Some(native) = crate::native::native_for_tests() else { return };
        let scratch = std::env::temp_dir().join(format!("glassdeck-slangd-test-{}", std::process::id()));
        let (folder, temporary) = (scratch.join("package"), scratch.join("temporary"));
        std::fs::create_dir_all(folder.join("old")).unwrap();
        std::fs::write(folder.join("old/glassdeck.slang"), "public struct OutOfDate { public float x; };\n").unwrap();
        let types = ScriptTypes::untyped(PackageType::Background, &folder).unwrap();
        let launch = launch(LspServer::Slang, &types, &folder, &native, &temporary).unwrap();
        let settings = launch.settings.clone();
        let (sessions, rx) = sessions();
        let session = sessions.start(launch).unwrap();
        let root = file_uri(&folder);
        let canvas = format!("{root}/canvas.slang");
        let send = |value: serde_json::Value| sessions.send(session, &value.to_string()).unwrap();
        // Answers the server's settings requests the way the editor's client does, until `wanted` arrives
        let answer_until = |wanted: &dyn Fn(&serde_json::Value) -> bool| -> serde_json::Value {
            loop {
                let message = wait_for(&rx, |_| true);
                if message["method"] == "workspace/configuration" {
                    let sections = message["params"]["items"].as_array().unwrap().iter().map(|i| settings.get(i["section"].as_str().unwrap_or("")).cloned().unwrap_or(serde_json::Value::Null));
                    send(serde_json::json!({ "jsonrpc": "2.0", "id": message["id"], "result": sections.collect::<Vec<_>>() }));
                } else if message.get("method").is_some() && message.get("id").is_some() {
                    send(serde_json::json!({ "jsonrpc": "2.0", "id": message["id"], "result": null }));
                } else if wanted(&message) {
                    return message;
                }
            }
        };

        send(serde_json::json!({ "jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {
            "processId": null, "rootUri": root, "workspaceFolders": [{ "uri": root, "name": "canvas" }],
            "capabilities": { "workspace": { "configuration": true }, "textDocument": { "completion": {} } }
        }}));
        answer_until(&|v| v["id"] == 1);
        send(serde_json::json!({ "jsonrpc": "2.0", "method": "initialized", "params": {} }));
        let text = "import glassdeck;\n[Canvas]\nhalf4 c(Pixel p) {\n    \n    return half4(0);\n}\n";
        send(serde_json::json!({ "jsonrpc": "2.0", "method": "textDocument/didOpen", "params": {
            "textDocument": { "uri": canvas, "languageId": "slang", "version": 1, "text": text }
        }}));
        // slangd applies its settings and loads imports in the background, answering from what it has so far
        let mut labels = Vec::new();
        for id in 2..60 {
            send(serde_json::json!({ "jsonrpc": "2.0", "id": id, "method": "textDocument/completion", "params": {
                "textDocument": { "uri": canvas }, "position": { "line": 3, "character": 4 }
            }}));
            let completion = answer_until(&|v| v["id"] == id);
            let items = completion["result"]["items"].as_array().or_else(|| completion["result"].as_array()).cloned().unwrap_or_default();
            labels = items.iter().filter_map(|i| i["label"].as_str().map(str::to_owned)).collect();
            if labels.iter().any(|l| l == "Frame") && !labels.iter().any(|l| l == "OutOfDate") {
                break;
            }
            std::thread::sleep(Duration::from_millis(250));
        }
        for found in ["Frame", "CanvasAttribute", "FormatRGBA16FAttribute"] {
            assert!(labels.iter().any(|l| l == found), "no {found} in the glassdeck module's types: {labels:?}");
        }
        assert!(!labels.iter().any(|l| l == "OutOfDate"), "the package's old module was used: {labels:?}");
        sessions.stop(session).unwrap();
        assert_no_files(&temporary);
        let _ = std::fs::remove_dir_all(scratch);
    }

    #[test]
    fn file_uris_escape_what_they_must() {
        assert_eq!(file_uri(Path::new(r"C:\Users\A B\library\widget.local.user.clock")), "file:///C:/Users/A%20B/library/widget.local.user.clock");
        assert_eq!(file_uri(Path::new("/home/a/x#1")), "file:///home/a/x%231");
    }

    #[test]
    fn a_missing_server_is_unavailable() {
        let missing = std::env::temp_dir().join("glassdeck-no-servers-here");
        let types = ScriptTypes::untyped(PackageType::Background, &missing).unwrap();
        let temporary = missing.join("temporary");
        assert!(matches!(launch(LspServer::Slang, &types, Path::new("."), &missing, &temporary), Err(LspError::Unavailable)));
        assert!(!temporary.exists());
    }
}
