//! Notices a start that never finished, so the next one comes up without what the keyboard remembered.
//! Whatever stopped it (a crash, a hang, the power) would otherwise stop every start the same way, and
//! the PC couldn't reach the keyboard to change it.

use std::fs::{self, File};
use std::io::{ErrorKind, Write};
use std::path::Path;
use std::thread;
use std::time::Duration;

use anyhow::{Context, Result};

/// How long the receiver stays up before a start counts as finished. As long as the launcher's `CONFIRM_AFTER_S`.
pub const UP_AFTER: Duration = Duration::from_secs(60);
/// In the keyboard's state folder, from the start of a run until it has been up `UP_AFTER`
const MARKER: &str = "starting";

/// Unfinished starts in a row, in one boot, before what was on is blocked. The first leads to a bare
/// start; one more means the host sent the same theme again and that stopped it too.
const BLOCK_AFTER: u32 = 2;

/// What a run starts with.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Start {
    /// The background, key effect, widgets and key layers the keyboard remembered
    Remembered,
    /// The built-in canvas, no key effect, no widgets and no key layers
    Bare,
}

/// How the starts before this one went, back to the last that finished.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LastStarts {
    Finished,
    StoppedOnce,
    /// The receiver stopped `BLOCK_AFTER` times or more without the keyboard restarting, so it wasn't the power
    KeptStopping,
}

impl LastStarts {
    pub fn start(self) -> Start {
        match self {
            Self::Finished => Start::Remembered,
            Self::StoppedOnce | Self::KeptStopping => Start::Bare,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Marker {
    /// Which boot of the keyboard its starts were in
    boot: String,
    unfinished: u32,
}

impl Marker {
    fn parse(text: &str) -> Option<Self> {
        let (boot, unfinished) = text.split_once('\n')?;
        Some(Self { boot: boot.to_owned(), unfinished: unfinished.trim().parse().ok()? })
    }

    fn text(&self) -> String {
        format!("{}\n{}", self.boot, self.unfinished)
    }
}

/// How the last starts went, and the marker for this one, which starts in `boot`.
fn after(last: Option<&Marker>, boot: &str) -> (LastStarts, Marker) {
    match last {
        None => (LastStarts::Finished, Marker { boot: boot.to_owned(), unfinished: 1 }),
        Some(last) if last.boot == boot => {
            let starts = if last.unfinished >= BLOCK_AFTER { LastStarts::KeptStopping } else { LastStarts::StoppedOnce };
            (starts, Marker { boot: boot.to_owned(), unfinished: last.unfinished.saturating_add(1) })
        }
        Some(_) => (LastStarts::StoppedOnce, Marker { boot: boot.to_owned(), unfinished: 1 }),
    }
}

/// Says how the last starts went, and marks this one unfinished until it has been up `UP_AFTER`.
pub fn begin(state: &Path) -> LastStarts {
    let last = match this_boot().and_then(|boot| mark(state, &boot)) {
        Ok(last) => last,
        Err(e) => {
            eprintln!("error: can't mark this start, so a start that stops won't be noticed: {e:#}");
            LastStarts::Finished
        }
    };
    if last.start() == Start::Bare {
        println!("The last start never finished, so this one leaves out the remembered background, key effect, widgets and key layers");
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
    last
}

fn mark(state: &Path, boot: &str) -> Result<LastStarts> {
    fs::create_dir_all(state).with_context(|| format!("creating the state folder {}", state.display()))?;
    let marker = state.join(MARKER);
    let last = match fs::read_to_string(&marker) {
        // One that can't be read was still an unfinished start, in a boot that isn't known.
        Ok(text) => Some(Marker::parse(&text).unwrap_or(Marker { boot: String::new(), unfinished: 1 })),
        Err(e) if e.kind() == ErrorKind::NotFound => None,
        Err(e) => return Err(e).with_context(|| format!("reading {}", marker.display())),
    };
    let (starts, now) = after(last.as_ref(), boot);
    write_kept(state, &marker, &now.text())?;
    Ok(starts)
}

fn finish(state: &Path) -> Result<()> {
    let marker = state.join(MARKER);
    match fs::remove_file(&marker) {
        Ok(()) => Ok(()),
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(()),
        Err(e) => Err(e).with_context(|| format!("removing {}", marker.display())),
    }
}

/// Written so that a power cut leaves either the old marker or the new one.
fn write_kept(state: &Path, marker: &Path, text: &str) -> Result<()> {
    let unfinished = marker.with_extension("tmp");
    let write = || -> std::io::Result<()> {
        let mut file = File::create(&unfinished)?;
        file.write_all(text.as_bytes())?;
        file.sync_all()?;
        fs::rename(&unfinished, marker)
    };
    write().with_context(|| format!("writing {}", marker.display()))?;
    kept_through_a_power_cut(state)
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

#[cfg(target_os = "linux")]
fn this_boot() -> Result<String> {
    const BOOT_ID: &str = "/proc/sys/kernel/random/boot_id";
    Ok(fs::read_to_string(BOOT_ID).with_context(|| format!("reading {BOOT_ID}"))?.trim().to_owned())
}

/// The stand-in has no boots to tell apart.
#[cfg(not(target_os = "linux"))]
fn this_boot() -> Result<String> {
    Ok(String::new())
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
    fn starts_that_keep_stopping_in_one_boot_go_bare_and_then_block() {
        let state = scratch("unfinished");
        let starts = [(); 4].map(|()| mark(&state, "boot").unwrap());
        assert_eq!(starts, [LastStarts::Finished, LastStarts::StoppedOnce, LastStarts::KeptStopping, LastStarts::KeptStopping]);
        assert_eq!(starts.map(LastStarts::start), [Start::Remembered, Start::Bare, Start::Bare, Start::Bare]);
        fs::remove_dir_all(&state).unwrap();
    }

    #[test]
    fn starts_cut_short_by_the_power_go_bare_and_never_block() {
        let state = scratch("power");
        assert_eq!(mark(&state, "first").unwrap(), LastStarts::Finished);
        for boot in ["second", "third", "fourth"] {
            assert_eq!(mark(&state, boot).unwrap(), LastStarts::StoppedOnce);
        }
        assert_eq!(mark(&state, "fourth").unwrap(), LastStarts::StoppedOnce);
        assert_eq!(mark(&state, "fourth").unwrap(), LastStarts::KeptStopping);
        fs::remove_dir_all(&state).unwrap();
    }

    #[test]
    fn a_start_that_finishes_lets_the_next_one_have_what_was_remembered() {
        let state = scratch("finished");
        for _ in 0..3 {
            mark(&state, "boot").unwrap();
        }
        finish(&state).unwrap();
        finish(&state).unwrap();
        assert_eq!(mark(&state, "boot").unwrap(), LastStarts::Finished);
        fs::remove_dir_all(&state).unwrap();
    }

    #[test]
    fn a_marker_that_cant_be_read_still_counts_as_an_unfinished_start() {
        let state = scratch("unreadable");
        fs::create_dir_all(&state).unwrap();
        fs::write(state.join(MARKER), "").unwrap();
        assert_eq!(mark(&state, "boot").unwrap(), LastStarts::StoppedOnce);
        assert_eq!(Marker::parse(&fs::read_to_string(state.join(MARKER)).unwrap()), Some(Marker { boot: "boot".into(), unfinished: 1 }));
        fs::remove_dir_all(&state).unwrap();
    }
}
