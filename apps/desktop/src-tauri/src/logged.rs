//! The UI says what went wrong in a few plain words. The whole story, with paths and OS errors, goes to
//! the app's log here first, which a built app keeps in `logs\app.log`.

use std::fmt::Display;
use std::path::Path;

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

/// Writes what was being done and why it failed to the log, then hands back `shown`, what the UI says.
pub fn logged<T>(doing: &str, why: &anyhow::Error, shown: T) -> T {
    eprintln!("{}", line(chrono::Local::now().format("%H:%M:%S"), doing, why));
    shown
}

fn line(now: impl Display, doing: &str, why: &anyhow::Error) -> String {
    format!("{now} error: {doing}: {why:#}")
}

#[cfg(test)]
mod tests {
    use anyhow::{Context, anyhow};

    use super::line;

    #[test]
    fn the_log_gets_the_whole_chain() {
        let why = Err::<(), _>(anyhow!("The system cannot find the path specified. (os error 3)"))
            .context("finding F:\\packages\\glassdeck-bootstrap.ipk")
            .unwrap_err();
        assert_eq!(
            line("15:04:33", "checking for a keyboard update", &why),
            "15:04:33 error: checking for a keyboard update: finding F:\\packages\\glassdeck-bootstrap.ipk: The system cannot find the path specified. (os error 3)"
        );
    }
}
