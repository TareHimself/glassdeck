//! `glassdeck status` finds the running glassdeckd through its `api.json`, wherever it's started from.

use std::fs;
use std::io::{Read, Write};
use std::net::TcpListener;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use glassdeck_api::{API_FORMAT_VERSION, ApiError, ApiFile, ErrorCode};

const ANSWER: &str = "the glassdeckd this test stands in for";

/// Answers one request with an error `status` prints as is, and returns the request.
fn answer_one(listener: &TcpListener) -> String {
    let deadline = Instant::now() + Duration::from_secs(10);
    listener.set_nonblocking(true).unwrap();
    let mut socket = loop {
        match listener.accept() {
            Ok((socket, _)) => break socket,
            Err(e) => assert!(e.kind() == std::io::ErrorKind::WouldBlock && Instant::now() < deadline, "status never called: {e}"),
        }
        std::thread::sleep(Duration::from_millis(10));
    };
    socket.set_nonblocking(false).unwrap();
    socket.set_read_timeout(Some(Duration::from_secs(10))).unwrap();
    let mut request = Vec::new();
    while !request.ends_with(b"\r\n\r\n") {
        let mut byte = [0];
        socket.read_exact(&mut byte).unwrap();
        request.push(byte[0]);
    }
    let body = serde_json::to_string(&ApiError { code: ErrorCode::Unavailable, error: ANSWER.into(), package: None }).unwrap();
    write!(socket, "HTTP/1.1 503 Service Unavailable\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len()).unwrap();
    String::from_utf8(request).unwrap()
}

#[test]
fn status_reaches_the_glassdeckd_its_api_file_names() {
    let appdata = std::env::temp_dir().join(format!("glassdeck-status-{}", std::process::id()));
    let folder = appdata.join("Glassdeck").join("glassdeckd");
    fs::create_dir_all(&folder).unwrap();
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let api = ApiFile { format: API_FORMAT_VERSION, port, stream_port: port, token: "test-token".into() };
    fs::write(folder.join("api.json"), serde_json::to_vec(&api).unwrap()).unwrap();

    let status = Command::new(env!("CARGO_BIN_EXE_glassdeck")).arg("status").env("APPDATA", &appdata).stderr(Stdio::piped()).spawn().unwrap();
    let request = answer_one(&listener);
    let said = String::from_utf8(status.wait_with_output().unwrap().stderr).unwrap();
    fs::remove_dir_all(&appdata).unwrap();

    assert!(request.starts_with("GET /status ") && request.contains("Bearer test-token"), "{request}");
    assert!(said.contains(ANSWER), "{said}");
}
