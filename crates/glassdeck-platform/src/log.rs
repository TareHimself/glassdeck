//! Where a program's output goes when nothing reads it: a log file, which every child it starts writes to as well.

use std::fmt::Display;
use std::fs::{self, File, OpenOptions};
use std::io::Write;
use std::path::Path;

use anyhow::{Context, Result};

/// Past this, a log moves to `<name>.log.old` when the next run starts.
const MAX_BYTES: u64 = 10 << 20;

/// Whether this program's output already goes somewhere: a console, a pipe or a file.
pub fn has_output() -> bool {
    #[cfg(unix)]
    return crate::unix::has_output();
    #[cfg(windows)]
    return crate::os::has_output();
    #[cfg(not(any(unix, windows)))]
    false
}

/// Sends stdout and stderr to the end of the log at `path`, after a line saying when this run started, and
/// closes the console if there is one.
pub fn to_file(path: &Path) -> Result<()> {
    let log = open(path, chrono::Local::now().format("%Y-%m-%d %H:%M:%S"))?;
    #[cfg(unix)]
    return crate::unix::send_output_to(log);
    #[cfg(windows)]
    return crate::os::send_output_to(log);
    #[cfg(not(any(unix, windows)))]
    anyhow::bail!("this OS can't send its output to a log yet")
}

fn open(path: &Path, now: impl Display) -> Result<File> {
    if let Some(folder) = path.parent() {
        fs::create_dir_all(folder).with_context(|| format!("creating {}", folder.display()))?;
    }
    if fs::metadata(path).is_ok_and(|m| m.len() > MAX_BYTES) {
        fs::rename(path, path.with_extension("log.old")).with_context(|| format!("moving {} aside", path.display()))?;
    }
    let mut log = OpenOptions::new().create(true).append(true).open(path).with_context(|| format!("opening {}", path.display()))?;
    let gap = if log.metadata()?.len() > 0 { "\n" } else { "" };
    writeln!(log, "{gap}{now} started").with_context(|| format!("writing to {}", path.display()))?;
    Ok(log)
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use super::*;

    fn empty_folder(name: &str) -> PathBuf {
        let folder = std::env::temp_dir().join(format!("glassdeck-log-{name}-{}", std::process::id()));
        if folder.exists() {
            fs::remove_dir_all(&folder).unwrap();
        }
        folder
    }

    #[test]
    fn each_run_adds_to_the_same_log() {
        let folder = empty_folder("runs");
        let path = folder.join("logs").join("app.log");
        writeln!(open(&path, "10:00").unwrap(), "first run").unwrap();
        writeln!(open(&path, "10:05").unwrap(), "second run").unwrap();
        assert_eq!(fs::read_to_string(&path).unwrap(), "10:00 started\nfirst run\n\n10:05 started\nsecond run\n");
        fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn a_full_log_moves_aside_and_the_next_run_starts_a_new_one() {
        let folder = empty_folder("full");
        let path = folder.join("app.log");
        fs::create_dir_all(&folder).unwrap();
        File::create(&path).unwrap().set_len(MAX_BYTES + 1).unwrap();
        drop(open(&path, "10:00").unwrap());
        assert_eq!(fs::read_to_string(&path).unwrap(), "10:00 started\n");
        assert_eq!(fs::metadata(folder.join("app.log.old")).unwrap().len(), MAX_BYTES + 1);
        fs::remove_dir_all(folder).unwrap();
    }
}
