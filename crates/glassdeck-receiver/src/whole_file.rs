//! Files the receiver keeps, written so a crash or power cut never leaves half of one.

use std::fs;
use std::path::Path;

use anyhow::{Context, Result};

/// Writes it under another name first, so `path` is always whole.
pub fn write(path: &Path, contents: &[u8]) -> Result<()> {
    let mut staging = path.as_os_str().to_owned();
    staging.push(".tmp");
    fs::write(&staging, contents).with_context(|| format!("writing {}", Path::new(&staging).display()))?;
    fs::rename(&staging, path).with_context(|| format!("moving {} into place", path.display()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_whole_file_replaces_the_last() {
        let folder = std::env::temp_dir().join(format!("glassdeck-whole-{}", std::process::id()));
        fs::create_dir_all(&folder).unwrap();
        let path = folder.join("report.txt");
        write(&path, b"first").unwrap();
        write(&path, b"second").unwrap();
        assert_eq!(fs::read(&path).unwrap(), b"second");
        assert_eq!(fs::read_dir(&folder).unwrap().count(), 1);
        fs::remove_dir_all(&folder).unwrap();
    }
}
