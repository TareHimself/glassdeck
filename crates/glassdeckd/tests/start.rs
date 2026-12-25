//! glassdeckd as it's started, in folders where Windows does and doesn't redirect new files.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Output, Stdio};
use std::sync::LazyLock;
use std::time::{Duration, Instant};

const REFUSAL: &str = "this was started by a packaged app";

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

fn run_in(appdata: &Path) -> Output {
    let glassdeckd = Command::new(env!("CARGO_BIN_EXE_glassdeckd"))
        .args(["run", "--keyboard", "127.0.0.1:1"])
        .env("APPDATA", appdata)
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    exited_by_itself(glassdeckd)
}

/// Looked for once, as the tests run at the same time and would remove each other's file.
static REDIRECTED: LazyLock<Option<PathBuf>> = LazyLock::new(redirected_folder);

/// A real folder a packaged app's programs get their own copy of, or `None` when this test isn't run by one.
fn redirected_folder() -> Option<PathBuf> {
    let local = PathBuf::from(std::env::var_os("LOCALAPPDATA")?);
    let name = format!("glassdeckd-start-test-{}", std::process::id());
    let file = local.join("Microsoft").join(&name);
    fs::write(&file, "").unwrap();
    let copied = fs::read_dir(local.join("Packages")).is_ok_and(|mut packages| {
        packages.any(|package| package.unwrap().path().join("LocalCache").join("Local").join("Microsoft").join(&name).exists())
    });
    fs::remove_file(&file).unwrap();
    copied.then(|| local.join("Microsoft"))
}

#[test]
fn glassdeckd_refuses_to_start_when_its_files_would_be_redirected() {
    let Some(folder) = &*REDIRECTED else {
        eprintln!("NOT CHECKED: this only happens in a program that a packaged app started");
        return;
    };
    let refused = run_in(folder);
    let said = String::from_utf8_lossy(&refused.stderr);
    assert!(said.contains(REFUSAL), "{said}");
    assert_eq!(refused.status.code(), Some(1));
    assert!(!folder.join("Glassdeck").exists());
}

/// Windows makes a missing folder in the private copy, so from then on the folder itself opens from there.
#[test]
fn glassdeckd_refuses_a_redirected_folder_that_isnt_there_yet_each_time() {
    let Some(redirected) = &*REDIRECTED else {
        eprintln!("NOT CHECKED: this only happens in a program that a packaged app started");
        return;
    };
    let folder = redirected.join(format!("glassdeckd-fresh-{}", std::process::id()));
    let starts = [run_in(&folder), run_in(&folder)];
    if folder.exists() {
        fs::remove_dir_all(&folder).unwrap();
    }
    for refused in starts {
        let said = String::from_utf8_lossy(&refused.stderr);
        assert!(said.contains(REFUSAL), "{said}");
    }
}

/// A config it can't read stops it right after the check, so the test never runs a second glassdeckd.
#[test]
fn glassdeckd_passes_the_check_when_its_files_stay_put() {
    let folder = std::env::temp_dir().join(format!("glassdeckd-start-{}", std::process::id()));
    let own = folder.join("Glassdeck").join("glassdeckd");
    fs::create_dir_all(&own).unwrap();
    fs::write(own.join("config.json"), "not a config").unwrap();
    let stopped = run_in(&folder);
    let said = String::from_utf8_lossy(&stopped.stderr);
    assert!(said.contains("config.json") || said.contains("already running"), "{said}");
    assert_eq!(fs::read_dir(&folder).unwrap().count(), 1);
    fs::remove_dir_all(&folder).unwrap();
}
