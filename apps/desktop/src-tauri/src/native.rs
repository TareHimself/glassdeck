//! Where the native libraries are.

use std::path::PathBuf;

use crate::library::{self, LibraryError};

/// The native libraries' folder a developer or a test run picks with `GLASSDECK_NATIVE`. A release build ignores it.
pub(crate) fn chosen_native_libraries() -> Option<PathBuf> {
    glassdeck_paths::dev_folder("GLASSDECK_NATIVE")
}

/// Where the native libraries are: `GLASSDECK_NATIVE` in a dev build, else `target/native` for a dev build, else beside this program.
pub(crate) fn native_libraries() -> Result<PathBuf, LibraryError> {
    if let Some(dir) = chosen_native_libraries() {
        return Ok(dir);
    }
    let exe = std::env::current_exe().map_err(|e| library::checker_unavailable(anyhow::Error::from(e).context("finding this program")))?;
    let beside = exe.parent().ok_or_else(|| library::checker_unavailable(anyhow::anyhow!("this program has no folder")))?;
    Ok(glassdeck_paths::cargo_target(beside).map_or_else(|| beside.to_path_buf(), |target| target.join("native")))
}
