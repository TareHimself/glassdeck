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

/// Writes it under another name first, so `path` is always whole.
pub fn write_whole(path: &Path, contents: &[u8]) -> Result<()> {
    let mut staging = path.as_os_str().to_owned();
    staging.push(".tmp");
    fs::write(&staging, contents).with_context(|| format!("writing {}", Path::new(&staging).display()))?;
    fs::rename(&staging, path).with_context(|| format!("moving {} into place", path.display()))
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

    #[test]
    fn a_whole_file_replaces_the_last() {
        let folder = std::env::temp_dir().join(format!("glassdeck-whole-{}", std::process::id()));
        fs::create_dir_all(&folder).unwrap();
        let path = folder.join("report.txt");
        write_whole(&path, b"first").unwrap();
        write_whole(&path, b"second").unwrap();
        assert_eq!(fs::read(&path).unwrap(), b"second");
        assert_eq!(fs::read_dir(&folder).unwrap().count(), 1);
        fs::remove_dir_all(&folder).unwrap();
    }
}
