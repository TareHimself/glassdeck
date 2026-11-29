//! Tries our own GPU driver once. The marker is deleted before the driver is used, so however the
//! trial ends, the next start goes back to the usual driver.

use std::fs;
use std::io::ErrorKind;
use std::path::Path;

use anyhow::{Context, Result};

use crate::WidgetDriver;

/// Our driver if there's a `marker`, which this deletes, or else `usual`.
pub fn take(marker: &Path, usual: WidgetDriver) -> Result<WidgetDriver> {
    match fs::remove_file(marker) {
        Ok(()) => Ok(WidgetDriver::Mali),
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(usual),
        Err(e) => Err(e).with_context(|| format!("deleting {}", marker.display())),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_marker_only_counts_once() {
        let marker = std::env::temp_dir().join(format!("glassdeck-trial-{}", std::process::id()));
        assert_eq!(take(&marker, WidgetDriver::Gl).unwrap(), WidgetDriver::Gl);
        fs::write(&marker, "").unwrap();
        assert_eq!(take(&marker, WidgetDriver::Gl).unwrap(), WidgetDriver::Mali);
        assert_eq!(take(&marker, WidgetDriver::Gl).unwrap(), WidgetDriver::Gl);
    }

    #[test]
    fn a_marker_that_cant_be_deleted_is_an_error() {
        let marker = std::env::temp_dir().join(format!("glassdeck-trial-folder-{}", std::process::id()));
        fs::create_dir_all(marker.join("inside")).unwrap();
        assert!(take(&marker, WidgetDriver::Gl).is_err());
        fs::remove_dir_all(&marker).unwrap();
    }
}
