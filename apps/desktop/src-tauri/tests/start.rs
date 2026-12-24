//! The app as it's started, in a folder where Windows redirects new files.

use std::fs;
use std::io::{BufRead, BufReader};
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::sync::mpsc;
use std::time::Duration;

/// A real folder a packaged app's programs get their own copy of, or `None` when this test isn't run by one.
fn redirected_folder() -> Option<PathBuf> {
    let local = PathBuf::from(std::env::var_os("LOCALAPPDATA")?);
    let name = format!("glassdeck-start-test-{}", std::process::id());
    let file = local.join("Microsoft").join(&name);
    fs::write(&file, "").unwrap();
    let copied = fs::read_dir(local.join("Packages")).is_ok_and(|mut packages| {
        packages.any(|package| package.unwrap().path().join("LocalCache").join("Local").join("Microsoft").join(&name).exists())
    });
    fs::remove_file(&file).unwrap();
    copied.then(|| local.join("Microsoft"))
}

#[test]
fn the_app_refuses_to_start_when_its_files_would_be_redirected() {
    let Some(folder) = redirected_folder() else {
        eprintln!("NOT CHECKED: this only happens in a program that a packaged app started");
        return;
    };
    let mut app = Command::new(env!("CARGO_BIN_EXE_glassdeck-desktop")).env("APPDATA", &folder).stderr(Stdio::piped()).spawn().unwrap();
    let (said, lines) = mpsc::channel();
    let stderr = BufReader::new(app.stderr.take().unwrap());
    std::thread::spawn(move || stderr.lines().map_while(Result::ok).try_for_each(|line| said.send(line)));
    let first = lines.recv_timeout(Duration::from_secs(20));
    // It waits for someone to close its message, so it's stopped here.
    app.kill().unwrap();
    app.wait().unwrap();
    let first = first.unwrap();
    assert!(first.starts_with("error: this was started by a packaged app ("), "{first}");
    assert!(!folder.join("Glassdeck").exists());
}
