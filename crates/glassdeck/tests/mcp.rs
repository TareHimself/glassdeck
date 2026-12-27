//! `glassdeck mcp` as an AI program starts it.

use std::fs;
use std::io::{BufRead, BufReader, Lines, Read, Write};
use std::net::TcpListener;
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};

use serde_json::{Value, json};

struct Mcp {
    program: Child,
    say: ChildStdin,
    hear: Lines<BufReader<ChildStdout>>,
}

impl Mcp {
    /// `proxy` is what a PC behind one sets for every program.
    fn start(appdata: &Path, proxy: &str) -> Self {
        let mut command = Command::new(env!("CARGO_BIN_EXE_glassdeck"));
        command.arg("mcp").env("APPDATA", appdata).stdin(Stdio::piped()).stdout(Stdio::piped());
        for name in ["ALL_PROXY", "HTTPS_PROXY", "HTTP_PROXY"] {
            command.env(name, proxy);
        }
        let mut program = command.spawn().unwrap();
        let (say, hear) = (program.stdin.take().unwrap(), BufReader::new(program.stdout.take().unwrap()).lines());
        let mut mcp = Self { program, say, hear };
        let hello = json!({ "protocolVersion": "2025-06-18", "capabilities": {}, "clientInfo": { "name": "test", "version": "1" } });
        mcp.send(&json!({ "jsonrpc": "2.0", "id": 1, "method": "initialize", "params": hello }));
        assert_eq!(mcp.answer()["result"]["serverInfo"]["name"], "glassdeck");
        mcp.send(&json!({ "jsonrpc": "2.0", "method": "notifications/initialized" }));
        mcp
    }

    fn send(&mut self, message: &Value) {
        writeln!(self.say, "{message}").unwrap();
    }

    fn answer(&mut self) -> Value {
        serde_json::from_str(&self.hear.next().expect("glassdeck mcp stopped").unwrap()).unwrap()
    }

    fn list(&mut self) -> Value {
        self.send(&json!({ "jsonrpc": "2.0", "id": 2, "method": "tools/call", "params": { "name": "list", "arguments": {} } }));
        self.answer()["result"].take()
    }

    fn close(mut self) {
        drop(self.say);
        assert!(self.program.wait().unwrap().success(), "it ends with the AI program");
    }
}

fn empty_appdata(name: &str) -> PathBuf {
    let appdata = std::env::temp_dir().join(format!("glassdeck-mcp-{name}-{}", std::process::id()));
    fs::create_dir_all(&appdata).unwrap();
    appdata
}

#[test]
fn an_ai_is_told_to_open_glassdeck() {
    let appdata = empty_appdata("closed");
    let mut mcp = Mcp::start(&appdata, "");
    let refused = mcp.list();
    mcp.close();
    assert_eq!(fs::read_dir(&appdata).unwrap().count(), 0, "it writes nothing");
    fs::remove_dir_all(&appdata).unwrap();
    assert_eq!(refused["isError"], true);
    assert!(refused["content"][0]["text"].as_str().unwrap().contains("Ask the user to open Glassdeck"), "{refused}");
}

#[test]
fn the_app_is_reached_past_a_proxy() {
    let appdata = empty_appdata("proxy");
    let app = TcpListener::bind("127.0.0.1:0").unwrap();
    let connection = json!({ "format": 1, "port": app.local_addr().unwrap().port(), "token": "test" });
    fs::create_dir_all(appdata.join("Glassdeck/app")).unwrap();
    fs::write(appdata.join("Glassdeck/app/mcp.json"), connection.to_string()).unwrap();
    std::thread::spawn(move || {
        let (mut socket, _) = app.accept().unwrap();
        assert!(socket.read(&mut [0; 4096]).unwrap() > 0);
        let body = r#"{"items":[]}"#;
        write!(socket, "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len()).unwrap();
        // Closing with some of the request unread would reset the connection before the answer arrives.
        std::io::copy(&mut socket, &mut std::io::sink()).unwrap();
    });
    let mut mcp = Mcp::start(&appdata, "http://127.0.0.1:9");
    let listed = mcp.list();
    mcp.close();
    fs::remove_dir_all(&appdata).unwrap();
    assert_eq!(listed["content"][0]["text"], r#"{"items":[]}"#, "{listed}");
}
