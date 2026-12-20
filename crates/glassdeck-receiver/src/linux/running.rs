//! Says which build is running, and once it's been up long enough to count as working, for
//! `glassdeck keyboard update` to read through the stock bridge.

use std::fs;
use std::io::ErrorKind;
use std::path::Path;
use std::thread;

use anyhow::{Context, Result, ensure};
use glassdeck_package::keyboard_build::{BUILD_FILE, Build, BuildId, RUNNING_FILE, RUNNING_FOLDER, RunState, Running, Versions};

use crate::unfinished_start::UP_AFTER;
use crate::whole_file;

/// Restarting the keyboard clears /run, so this has what the first receiver since then came with. The
/// launcher that's running came with it too.
const STARTED_WITH: &str = "/run/glassdeck-started-with";
/// The launcher confirms a build that was just installed only once this is there. Restarting the keyboard clears /run.
const PC_CONNECTED: &str = "/run/glassdeck-pc-connected";
/// A new one each time it's read
const RANDOM_ID: &str = "/proc/sys/kernel/random/uuid";

/// The PC opened the Link over USB, so this build's USB works.
pub fn report_pc_connected() {
    if let Err(e) = fs::write(PC_CONNECTED, "") {
        eprintln!("error: can't say the PC connected, so a build that was just installed isn't confirmed: {e}");
    }
}

/// Without this, an update can't be confirmed, but everything else works.
pub fn report() {
    if let Err(e) = start() {
        eprintln!("error: can't say which build is running: {e:#}");
    }
}

fn start() -> Result<()> {
    let exe = std::env::current_exe().context("finding the receiver's own file")?;
    let path = exe.with_file_name(BUILD_FILE);
    let build: Build = match fs::read(&path) {
        Ok(json) => serde_json::from_slice(&json).with_context(|| format!("reading {}", path.display()))?,
        Err(e) if e.kind() == ErrorKind::NotFound => {
            println!("This receiver isn't from a package, so it has no build to report");
            return Ok(());
        }
        Err(e) => return Err(e).with_context(|| format!("reading {}", path.display())),
    };
    ensure!(build.versions == Versions::CURRENT, "{} is for {:?}, but this receiver has {:?}", path.display(), build.versions, Versions::CURRENT);
    println!("Build {build}");
    let run = fs::read_to_string(RANDOM_ID).with_context(|| format!("reading {RANDOM_ID}"))?.trim().to_owned();
    let started_with = started_with(Path::new(STARTED_WITH), &build.startup)?;
    let running = Running { build, run, state: RunState::Starting, started_with };
    write(&running)?;
    thread::Builder::new().name("running".into()).spawn(move || {
        thread::sleep(UP_AFTER);
        if let Err(e) = write(&Running { state: RunState::Up, ..running }) {
            eprintln!("error: can't say this build is up: {e:#}");
        }
    })?;
    Ok(())
}

/// What `path` says, after making it say `installed` if it isn't there.
fn started_with(path: &Path, installed: &BuildId) -> Result<BuildId> {
    match fs::read_to_string(path) {
        Ok(text) => BuildId::parse(&text).with_context(|| format!("reading {}", path.display())),
        Err(e) if e.kind() == ErrorKind::NotFound => {
            fs::write(path, installed.to_string()).with_context(|| format!("writing {}", path.display()))?;
            Ok(installed.clone())
        }
        Err(e) => Err(e).with_context(|| format!("reading {}", path.display())),
    }
}

fn write(running: &Running) -> Result<()> {
    let folder = Path::new(RUNNING_FOLDER);
    fs::create_dir_all(folder).with_context(|| format!("creating {}", folder.display()))?;
    whole_file::write(&folder.join(RUNNING_FILE), &serde_json::to_vec(running)?)
}
