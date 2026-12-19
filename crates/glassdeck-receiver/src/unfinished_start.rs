//! Notices a start that never finished, so the next one comes up without what the keyboard remembered.
//! Whatever stopped it (a crash, a hang, the power) would otherwise stop every start the same way, and
//! the PC couldn't reach the keyboard to change it.

use std::fs::{self, File};
use std::io::ErrorKind;
use std::path::Path;
use std::thread;
use std::time::Duration;

use anyhow::{Context, Result};

/// How long the receiver stays up before a start counts as finished. As long as the launcher's `CONFIRM_AFTER_S`.
pub const UP_AFTER: Duration = Duration::from_secs(60);
/// In the keyboard's state folder, from the start of a run until it has been up `UP_AFTER`
const MARKER: &str = "starting";

/// What a run starts with.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Start {
    /// The background, key effect and widgets the keyboard remembered
    Remembered,
    /// The built-in canvas, no key effect and no widgets, as the last start never finished
    Bare,
}

/// Decides this run's start, and marks it unfinished until it has been up `UP_AFTER`.
pub fn begin(state: &Path) -> Start {
    let start = match mark(state) {
        Ok(start) => start,
        Err(e) => {
            eprintln!("error: can't mark this start, so a start that stops won't be noticed: {e:#}");
            Start::Remembered
        }
    };
    if start == Start::Bare {
        println!("The last start never finished, so this one leaves out the remembered background, key effect and widgets");
    }
    let state = state.to_owned();
    let watch = thread::Builder::new().name("start watch".into()).spawn(move || {
        thread::sleep(UP_AFTER);
        if let Err(e) = finish(&state) {
            eprintln!("error: can't mark this start finished, so the next one leaves out what's remembered: {e:#}");
        }
    });
    if let Err(e) = watch {
        eprintln!("error: can't watch this start, so the next one leaves out what's remembered: {e}");
    }
    start
}

fn mark(state: &Path) -> Result<Start> {
    fs::create_dir_all(state).with_context(|| format!("creating the state folder {}", state.display()))?;
    let marker = state.join(MARKER);
    if marker.exists() {
        return Ok(Start::Bare);
    }
    File::create(&marker).and_then(|file| file.sync_all()).with_context(|| format!("writing {}", marker.display()))?;
    kept_through_a_power_cut(state)?;
    Ok(Start::Remembered)
}

fn finish(state: &Path) -> Result<()> {
    let marker = state.join(MARKER);
    match fs::remove_file(&marker) {
        Ok(()) => Ok(()),
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(()),
        Err(e) => Err(e).with_context(|| format!("removing {}", marker.display())),
    }
}

/// A new file is only sure to be there after a power cut once its folder is synced too.
#[cfg(unix)]
fn kept_through_a_power_cut(folder: &Path) -> Result<()> {
    File::open(folder).and_then(|folder| folder.sync_all()).with_context(|| format!("syncing {}", folder.display()))
}

#[cfg(not(unix))]
fn kept_through_a_power_cut(_folder: &Path) -> Result<()> {
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scratch(name: &str) -> std::path::PathBuf {
        let folder = std::env::temp_dir().join(format!("glassdeck-unfinished-start-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&folder);
        folder
    }

    #[test]
    fn a_start_after_one_that_never_finished_is_bare() {
        let state = scratch("unfinished");
        assert_eq!(mark(&state).unwrap(), Start::Remembered);
        assert_eq!(mark(&state).unwrap(), Start::Bare);
        assert_eq!(mark(&state).unwrap(), Start::Bare, "and stays bare until one finishes");
        fs::remove_dir_all(&state).unwrap();
    }

    #[test]
    fn a_start_after_one_that_finished_has_what_was_remembered() {
        let state = scratch("finished");
        assert_eq!(mark(&state).unwrap(), Start::Remembered);
        finish(&state).unwrap();
        assert_eq!(mark(&state).unwrap(), Start::Remembered);
        finish(&state).unwrap();
        finish(&state).unwrap();
        fs::remove_dir_all(&state).unwrap();
    }

    #[test]
    fn a_bare_start_that_finishes_lets_the_next_one_try_what_was_remembered() {
        let state = scratch("bare-finished");
        mark(&state).unwrap();
        assert_eq!(mark(&state).unwrap(), Start::Bare);
        finish(&state).unwrap();
        assert_eq!(mark(&state).unwrap(), Start::Remembered);
        fs::remove_dir_all(&state).unwrap();
    }
}
