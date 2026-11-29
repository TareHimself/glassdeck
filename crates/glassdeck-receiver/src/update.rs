//! A receiver installed over the running one takes over: this one exits, and the keyboard's launcher
//! starts whatever is installed. So installing needs no replug.

use std::path::{Path, PathBuf};
use std::thread;
use std::time::{Duration, SystemTime};

use anyhow::{Context, Result};

/// How often the installed binary is looked at; an install is seen within two of these.
const LOOK_EVERY: Duration = Duration::from_secs(2);

/// What tells one installed binary from another.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Stamp {
    modified: SystemTime,
    len: u64,
}

fn stamp(path: &Path) -> Option<Stamp> {
    let meta = std::fs::metadata(path).ok()?;
    Some(Stamp { modified: meta.modified().ok()?, len: meta.len() })
}

/// A different binary that stayed the same between two looks, so it's done being written.
fn replaced(running: Stamp, seen: Option<Stamp>, again: Option<Stamp>) -> bool {
    matches!((seen, again), (Some(seen), Some(again)) if seen != running && seen == again)
}

/// Tells this build from any other, and from itself once it's installed again.
#[cfg(target_os = "linux")]
pub fn running_build() -> Result<String> {
    let exe = std::env::current_exe().context("finding the receiver's own file")?;
    let Stamp { modified, len } = stamp(&exe).with_context(|| format!("reading {}", exe.display()))?;
    let modified = modified.duration_since(SystemTime::UNIX_EPOCH).context("the receiver's file is from before 1970")?;
    Ok(format!("{}-{len}", modified.as_nanos()))
}

/// Watches this program's file and exits once a new one has been installed over it.
pub fn exit_when_replaced() -> Result<()> {
    let exe: PathBuf = std::env::current_exe().context("finding the receiver's own file")?;
    let running = stamp(&exe).with_context(|| format!("reading {}", exe.display()))?;
    thread::Builder::new().name("update".into()).spawn(move || {
        let mut seen = None;
        loop {
            thread::sleep(LOOK_EVERY);
            let again = stamp(&exe);
            if replaced(running, seen, again) {
                println!("A new receiver was installed; exiting so the launcher starts it");
                crate::platform::exit_now(0);
            }
            seen = again;
        }
    })?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(seconds: u64, len: u64) -> Stamp {
        Stamp { modified: SystemTime::UNIX_EPOCH + Duration::from_secs(seconds), len }
    }

    #[test]
    fn only_a_finished_new_binary_counts() {
        let running = at(10, 100);
        assert!(!replaced(running, Some(running), Some(running)), "unchanged");
        assert!(!replaced(running, Some(running), Some(at(20, 50))), "just changed, maybe still being written");
        assert!(!replaced(running, Some(at(20, 50)), Some(at(21, 100))), "still being written");
        assert!(!replaced(running, None, None), "gone while it's swapped");
        assert!(replaced(running, Some(at(21, 100)), Some(at(21, 100))), "new and settled");
    }
}
