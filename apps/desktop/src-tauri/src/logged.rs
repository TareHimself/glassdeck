//! The UI says what went wrong in a few plain words. The whole story, with paths and OS errors, goes to
//! the app's log here first, which a built app keeps in `logs\app.log`.

use std::collections::HashMap;
use std::fmt::Display;
use std::path::Path;
use std::sync::{LazyLock, Mutex, PoisonError};
use std::time::{Duration, Instant};

use serde::Serialize;
use specta::Type;

pub const APP_LOG: &str = "app.log";

#[derive(Clone, Copy, Debug, Serialize, Type)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum AppLogError {
    /// A dev build writes to its console instead, and a built app only once it has started.
    NotWritten,
    Failed,
}

/// The app log's file, or why there isn't one.
pub fn app_log(logs: &Path) -> Result<std::path::PathBuf, AppLogError> {
    let file = logs.join(APP_LOG);
    if file.is_file() { Ok(file) } else { Err(AppLogError::NotWritten) }
}

/// How often an error that keeps happening is written again. The app looks at the keyboard every few seconds,
/// so without this the same error fills the log.
const REPEAT_EVERY: Duration = Duration::from_secs(60 * 60);

static REPEATS: LazyLock<Mutex<Repeats>> = LazyLock::new(Mutex::default);

/// Writes what was being done and why it failed to the log, then hands back `shown`, what the UI says.
/// The same error again for the same `doing` is left out, but counted.
pub fn logged<T>(doing: &str, why: &anyhow::Error, shown: T) -> T {
    let message = format!("{why:#}");
    let seen = REPEATS.lock().unwrap_or_else(PoisonError::into_inner).note(Instant::now(), doing, &message);
    if let Some(line) = line(chrono::Local::now().format("%H:%M:%S"), doing, &message, seen) {
        eprintln!("{line}");
    }
    shown
}

/// Whether an error is new for its `doing`, or how many times it has repeated since it was last written.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Seen {
    New,
    Repeated,
    StillHappening { left_out: u32 },
}

struct Repeat {
    message: String,
    written: Instant,
    left_out: u32,
}

#[derive(Default)]
struct Repeats(HashMap<String, Repeat>);

impl Repeats {
    /// Records `message` for `doing`, and says how it relates to the last one.
    fn note(&mut self, now: Instant, doing: &str, message: &str) -> Seen {
        let fresh = || Repeat { message: message.to_owned(), written: now, left_out: 0 };
        match self.0.get_mut(doing) {
            Some(last) if last.message == message && now.duration_since(last.written) < REPEAT_EVERY => {
                last.left_out += 1;
                Seen::Repeated
            }
            Some(last) if last.message == message => {
                let left_out = last.left_out;
                *last = fresh();
                Seen::StillHappening { left_out }
            }
            _ => {
                self.0.insert(doing.to_owned(), fresh());
                Seen::New
            }
        }
    }
}

fn line(now: impl Display, doing: &str, message: &str, seen: Seen) -> Option<String> {
    match seen {
        Seen::New => Some(format!("{now} error: {doing}: {message}")),
        Seen::Repeated => None,
        Seen::StillHappening { left_out } => Some(format!("{now} error: {doing}: {message} (still happening, {left_out} more times since it was last written)")),
    }
}

#[cfg(test)]
pub(crate) mod child {
    use std::process::Command;

    const IN_CHILD: &str = "GLASSDECK_TEST_LOGS";

    /// What the test called `name` writes to the log, by running it again in a process of its own. `None` in
    /// that process, where the test does what is logged.
    pub(crate) fn log_of(name: &str) -> Option<String> {
        if std::env::var_os(IN_CHILD).is_some() {
            return None;
        }
        let run = Command::new(std::env::current_exe().unwrap()).args(["--exact", name, "--nocapture"]).env(IN_CHILD, "1").output().unwrap();
        let log = String::from_utf8(run.stderr).unwrap();
        assert!(run.status.success() && !log.is_empty(), "{name} logged nothing: {log}");
        Some(log)
    }
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, Instant};

    use anyhow::{Context, anyhow};

    use super::{REPEAT_EVERY, Repeats, Seen, line};

    #[test]
    fn the_log_gets_the_whole_chain() {
        let why = Err::<(), _>(anyhow!("The system cannot find the path specified. (os error 3)"))
            .context("finding F:\\packages\\glassdeck-bootstrap.ipk")
            .unwrap_err();
        assert_eq!(
            line("15:04:33", "checking for a keyboard update", &format!("{why:#}"), Seen::New).as_deref(),
            Some("15:04:33 error: checking for a keyboard update: finding F:\\packages\\glassdeck-bootstrap.ipk: The system cannot find the path specified. (os error 3)")
        );
        assert_eq!(line("15:04:43", "checking", "gone", Seen::Repeated), None);
        assert_eq!(
            line("16:04:33", "checking", "gone", Seen::StillHappening { left_out: 359 }).as_deref(),
            Some("16:04:33 error: checking: gone (still happening, 359 more times since it was last written)")
        );
    }

    #[test]
    fn an_error_that_repeats_is_written_once_an_hour_and_a_new_one_at_once() {
        let mut repeats = Repeats::default();
        let start = Instant::now();
        let at = |seconds: u64| start + Duration::from_secs(seconds);
        assert_eq!(repeats.note(at(0), "checking", "missing"), Seen::New);
        assert_eq!(repeats.note(at(10), "checking", "missing"), Seen::Repeated);
        assert_eq!(repeats.note(at(10), "starting glassdeckd", "missing"), Seen::New, "each doing on its own");
        assert_eq!(repeats.note(at(20), "checking", "missing"), Seen::Repeated);
        assert_eq!(repeats.note(at(REPEAT_EVERY.as_secs()), "checking", "missing"), Seen::StillHappening { left_out: 2 });
        assert_eq!(repeats.note(at(REPEAT_EVERY.as_secs() + 10), "checking", "missing"), Seen::Repeated);
        assert_eq!(repeats.note(at(REPEAT_EVERY.as_secs() + 20), "checking", "denied"), Seen::New, "a different error");
        assert_eq!(repeats.note(at(REPEAT_EVERY.as_secs() + 30), "checking", "missing"), Seen::New, "back to the first one");
    }
}
