//! Our packages ask the receiver for something by making a file, which it deletes when it answers.

use std::fs;
use std::io::ErrorKind;
use std::path::Path;

use anyhow::{Context, Result};

/// Whether `request` was made. This deletes it, so it's only answered once.
pub fn take(request: &Path) -> Result<bool> {
    match fs::remove_file(request) {
        Ok(()) => Ok(true),
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(false),
        Err(e) => Err(e).with_context(|| format!("deleting {}", request.display())),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_request_is_only_answered_once() {
        let request = std::env::temp_dir().join(format!("glassdeck-request-{}", std::process::id()));
        assert!(!take(&request).unwrap());
        fs::write(&request, "").unwrap();
        assert!(take(&request).unwrap());
        assert!(!take(&request).unwrap());
    }
}
