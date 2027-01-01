//! The app as it's started, in a folder where Windows redirects new files.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Output, Stdio};
use std::time::{Duration, Instant};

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

/// What `program` said, only if it ended without help: one that has to be stopped fails the test.
fn exited_by_itself(mut program: Child) -> Output {
    let started = Instant::now();
    while program.try_wait().unwrap().is_none() {
        if started.elapsed() > Duration::from_secs(10) {
            program.kill().unwrap();
            let said = program.wait_with_output().unwrap().stderr;
            panic!("it was still running after 10 seconds and was stopped; it said: {}", String::from_utf8_lossy(&said));
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    program.wait_with_output().unwrap()
}

/// What the app said about why it can't start with its files in `appdata`.
fn refused_start(appdata: &Path) -> String {
    let app = Command::new(env!("CARGO_BIN_EXE_glassdeck-desktop")).env("APPDATA", appdata).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().unwrap();
    let refused = exited_by_itself(app);
    assert_eq!(refused.status.code(), Some(1));
    String::from_utf8_lossy(&refused.stderr).into_owned()
}

#[test]
fn a_failed_start_names_the_folder_that_cant_be_written_to() {
    let file = std::env::temp_dir().join(format!("glassdeck-start-test-file-{}", std::process::id()));
    fs::write(&file, "").unwrap();
    let said = refused_start(&file);
    fs::remove_file(&file).unwrap();
    let (shown, cause) = said.split_once("error: ").unwrap();
    assert!(shown.contains("can't write to its data folder") && shown.contains(file.to_str().unwrap()), "{said}");
    assert!(cause.contains("os error") && !shown.contains("os error"), "{said}");
}

#[test]
fn the_app_refuses_to_start_when_its_files_would_be_redirected() {
    let Some(folder) = redirected_folder() else {
        eprintln!("NOT CHECKED: this only happens in a program that a packaged app started");
        return;
    };
    let said = refused_start(&folder);
    assert!(said.contains("Open it from the Start menu") && said.contains("error: this was started by a packaged app ("), "{said}");
    assert!(!folder.join("Glassdeck").exists());
}
