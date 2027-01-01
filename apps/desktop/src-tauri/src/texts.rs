//! The texts that Windows shows for the app. Its pages have theirs in `src/texts/en.ts`.

use std::path::Path;

pub const APP: &str = "Glassdeck";

pub const OPEN: &str = "Open Glassdeck";
pub const QUIT: &str = "Quit";

/// What a file dialog calls the files it shows.
pub const PACKAGE_FILES: &str = "Glassdeck package";
pub const VIDEO_FILES: &str = "Video";
pub const PICTURE_FILES: &str = "Picture";
pub const BACKUP_FILES: &str = "Backup";
pub const ZIP_FILES: &str = "Zip";

pub const NO_APPDATA: &str = "Glassdeck can't start because Windows doesn't say where your AppData folder is. Sign out of Windows, sign in and try again.";
pub const PRIVATE_COPY: &str = "Glassdeck can't start from inside another app. Open it from the Start menu instead.";

pub fn data_folder_unusable(folder: &Path) -> String {
    format!("Glassdeck can't start because it can't write to its data folder:\n{}\n\nCheck that you're allowed to change files there, then try again.", folder.display())
}

pub fn log_unusable(log: &Path) -> String {
    format!("Glassdeck can't start because it can't write to its log:\n{}\n\nClose any other program that has the file open, then try again.", log.display())
}
