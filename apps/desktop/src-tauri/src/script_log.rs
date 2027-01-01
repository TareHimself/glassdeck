//! What a package's scripts say, in the app's own log.

use crate::logged::logged;

/// A package's live preview couldn't start, or stopped.
pub fn preview_failed(package: &str, error: &anyhow::Error) {
    logged(&format!("previewing {package}"), error, ());
}
