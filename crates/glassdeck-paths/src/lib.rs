//! Where Glassdeck keeps its files on the PC: one folder, `%APPDATA%\Glassdeck`. Only [`DataFolder::cache`]
//! can be deleted safely.

use std::error::Error;
use std::ffi::OsStr;
use std::fmt;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

/// Glassdeck's folder, which all of its programs see the same.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DataFolder(PathBuf);

/// Why a program can't save anything in [`DataFolder`].
#[derive(Debug)]
pub enum DataFolderError {
    /// Windows doesn't say where it is
    NoAppData,
    /// Files can't be made in it
    Unusable { folder: PathBuf, error: io::Error },
    /// Windows gives the packaged app that started this program its own copy of the folder
    PrivateCopy { app: PathBuf },
}

impl fmt::Display for DataFolderError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NoAppData => f.write_str(NO_APPDATA),
            Self::Unusable { folder, error } => write!(f, "couldn't write to {}: {error}", folder.display()),
            Self::PrivateCopy { app } => write!(
                f,
                "this was started by a packaged app ({}), and Windows can give those their own copy of Glassdeck's files. \
                 Start it from the Start menu or your own terminal instead",
                app.display()
            ),
        }
    }
}

impl Error for DataFolderError {}

const NO_APPDATA: &str = "APPDATA isn't set";

impl DataFolder {
    /// The folder for reading, which is never refused. A program that will save here starts with
    /// [`Self::find_to_write`].
    pub fn find() -> io::Result<Self> {
        Ok(Self::in_appdata(&appdata()?))
    }

    /// Refuses when Windows would put this program's new files in a packaged app's own copy of AppData.
    pub fn find_to_write() -> Result<Self, DataFolderError> {
        Self::checked(&appdata().map_err(|_| DataFolderError::NoAppData)?)
    }

    fn checked(appdata: &Path) -> Result<Self, DataFolderError> {
        let unusable = |error| DataFolderError::Unusable { folder: appdata.to_owned(), error };
        fs::create_dir_all(appdata).map_err(unusable)?;
        refuse_redirect(appdata, &new_files_land_in(appdata).map_err(unusable)?)?;
        Ok(Self::in_appdata(appdata))
    }

    fn in_appdata(appdata: &Path) -> Self {
        Self(appdata.join("Glassdeck"))
    }

    /// The folder that has this `library` in it.
    pub fn around(library: &Path) -> Self {
        Self(library.parent().unwrap_or(library).to_owned())
    }

    pub fn path(&self) -> &Path {
        &self.0
    }

    /// The app's library: one folder per package.
    pub fn library(&self) -> PathBuf {
        self.0.join("library")
    }

    /// The layout, as it was last applied.
    pub fn theme(&self) -> PathBuf {
        self.0.join("theme.json")
    }

    /// Keyboard backups, unless the user picks another folder.
    pub fn backups(&self) -> PathBuf {
        self.0.join("backups")
    }

    /// The keyboard builds needed to go back, and their history.
    pub fn keyboard_updates(&self) -> PathBuf {
        self.0.join("keyboard-updates")
    }

    /// Locked by the program that's using the keyboard over USB.
    pub fn keyboard_lock(&self) -> PathBuf {
        self.keyboard_updates().join("keyboard.lock")
    }

    /// glassdeckd's own files.
    pub fn glassdeckd(&self) -> PathBuf {
        self.0.join("glassdeckd")
    }

    /// How to reach the running glassdeckd.
    pub fn api(&self) -> PathBuf {
        self.glassdeckd().join("api.json")
    }

    /// glassdeckd's copies of the packages in use.
    pub fn active(&self) -> PathBuf {
        self.glassdeckd().join("active")
    }

    /// The app's own files, besides the library.
    pub fn app(&self) -> PathBuf {
        self.0.join("app")
    }

    /// How `glassdeck mcp` reaches the running app.
    pub fn mcp(&self) -> PathBuf {
        self.app().join("mcp.json")
    }

    /// What each project folder last had from the library.
    pub fn imports(&self) -> PathBuf {
        self.app().join("imports")
    }

    /// Only there while an import runs. It's beside the library, so moving files between them is one step.
    pub fn importing(&self) -> PathBuf {
        self.0.join("importing")
    }

    /// The app's and glassdeckd's logs.
    pub fn logs(&self) -> PathBuf {
        self.0.join("logs")
    }

    /// Where glassdeckd writes when it has no console, as when the app starts it.
    pub fn glassdeckd_log(&self) -> PathBuf {
        self.logs().join("glassdeckd.log")
    }

    /// What can be made again.
    pub fn cache(&self) -> PathBuf {
        self.0.join("cache")
    }
}

/// Writes `bytes` to `file` through a copy beside it, so a crash mid-write leaves the old file whole.
/// Makes the folder if it isn't there.
pub fn write_atomically(file: &Path, bytes: &[u8]) -> io::Result<()> {
    let failed = |doing: String| move |e: io::Error| io::Error::new(e.kind(), format!("{doing}: {e}"));
    if let Some(folder) = file.parent() {
        fs::create_dir_all(folder).map_err(failed(format!("creating {}", folder.display())))?;
    }
    let mut staging = file.as_os_str().to_owned();
    staging.push(".tmp");
    let staging = PathBuf::from(staging);
    fs::write(&staging, bytes).map_err(failed(format!("writing {}", staging.display())))?;
    fs::rename(&staging, file).map_err(failed(format!("moving {} into place", file.display())))
}

/// The Cargo `target` folder a dev build of a program runs from, given the program's folder (`target/debug` or
/// `target/release`). None for a program that was shipped, so it uses what was shipped beside it.
pub fn cargo_target(program_folder: &Path) -> Option<&Path> {
    program_folder.parent().filter(|target| target.join("CACHEDIR.TAG").is_file())
}

/// The folder a developer points a program at with the environment variable `variable`. A release build
/// ignores it, so nothing in the environment makes a shipped program load files from elsewhere.
pub fn dev_folder(variable: &str) -> Option<PathBuf> {
    dev_folder_if(cfg!(debug_assertions), std::env::var_os(variable))
}

fn dev_folder_if(dev_build: bool, set: Option<std::ffi::OsString>) -> Option<PathBuf> {
    set.filter(|_| dev_build).map(PathBuf::from)
}

fn appdata() -> io::Result<PathBuf> {
    std::env::var_os("APPDATA").map(PathBuf::from).ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, NO_APPDATA))
}

/// Goes by the private copy's own path, not by where `appdata` opens from: a folder that's only in the copy
/// opens from there too.
fn refuse_redirect(appdata: &Path, landed: &Path) -> Result<(), DataFolderError> {
    match private_copy_of(landed) {
        Some(package) if private_copy_of(appdata) != Some(package) => Err(DataFolderError::PrivateCopy { app: package.into() }),
        _ => Ok(()),
    }
}

/// The app whose private copy `folder` is in: `Some.App_id` for `...\Packages\Some.App_id\LocalCache\Roaming`.
fn private_copy_of(folder: &Path) -> Option<&OsStr> {
    let parts: Vec<&OsStr> = folder.iter().collect();
    parts.windows(3).find(|parts| parts[0] == "Packages" && parts[2] == "LocalCache").map(|parts| parts[1])
}

/// Windows redirects only new files, and only the path of one that's open shows it: a program that a packaged
/// app started has no package of its own, and existing files still open from the real folder.
#[cfg(windows)]
fn new_files_land_in(folder: &Path) -> io::Result<PathBuf> {
    use std::os::windows::fs::OpenOptionsExt;

    const DELETE: u32 = 0x0001_0000;
    const GENERIC_WRITE: u32 = 0x4000_0000;
    const FILE_FLAG_DELETE_ON_CLOSE: u32 = 0x0400_0000;

    let file = folder.join(format!("glassdeck-check-{}", std::process::id()));
    let _open = fs::File::options().write(true).create_new(true).access_mode(GENERIC_WRITE | DELETE).custom_flags(FILE_FLAG_DELETE_ON_CLOSE).open(&file)?;
    let landed = fs::canonicalize(&file)?;
    Ok(landed.parent().unwrap_or(&landed).to_owned())
}

#[cfg(not(windows))]
fn new_files_land_in(folder: &Path) -> io::Result<PathBuf> {
    fs::canonicalize(folder)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_dev_build_takes_a_folder_from_the_environment() {
        let set = || Some(std::ffi::OsString::from("C:\\elsewhere"));
        assert_eq!(dev_folder_if(true, set()), Some(PathBuf::from("C:\\elsewhere")));
        assert_eq!(dev_folder_if(false, set()), None);
        assert_eq!(dev_folder_if(true, None), None);
    }

    #[test]
    fn new_files_in_a_packaged_apps_copy_are_refused() {
        let appdata = Path::new("me").join("AppData");
        let roaming = appdata.join("Roaming");
        let copy = appdata.join("Local").join("Packages").join("Some.App_x64").join("LocalCache").join("Roaming");
        for landed in [copy.clone(), copy.join("only-in-the-copy")] {
            let refused = refuse_redirect(&roaming, &landed).unwrap_err().to_string();
            assert!(refused.starts_with("this was started by a packaged app (Some.App_x64), "), "{refused}");
        }
        for (appdata, landed) in [(&roaming, &roaming), (&copy, &copy), (&roaming, &appdata.join("Packages").join("notes"))] {
            assert!(refuse_redirect(appdata, landed).is_ok(), "{}", landed.display());
        }
    }

    #[test]
    fn a_folder_that_keeps_its_new_files_passes_and_is_left_empty() {
        let folder = std::env::temp_dir().join(format!("glassdeck-paths-check-{}", std::process::id()));
        let _ = fs::remove_dir_all(&folder);
        for _ in ["when it isn't there yet", "when it is"] {
            assert_eq!(DataFolder::checked(&folder).unwrap(), DataFolder::in_appdata(&folder));
            assert_eq!(fs::read_dir(&folder).unwrap().count(), 0);
        }
        fs::remove_dir_all(&folder).unwrap();
    }

    #[test]
    fn a_folder_that_cant_hold_files_is_refused_with_the_reason() {
        let file = std::env::temp_dir().join(format!("glassdeck-paths-not-a-folder-{}", std::process::id()));
        fs::write(&file, "").unwrap();
        let refused = DataFolder::checked(&file).unwrap_err().to_string();
        fs::remove_file(&file).unwrap();
        assert!(refused.starts_with("couldn't write to "), "{refused}");
    }

    #[test]
    fn nothing_that_has_to_be_kept_is_in_the_cache() {
        let data = DataFolder::in_appdata(Path::new("appdata"));
        assert_eq!(DataFolder::around(&data.library()), data);
        let kept = [data.library(), data.theme(), data.backups(), data.keyboard_updates(), data.keyboard_lock(), data.api(), data.active(), data.app()];
        assert!(kept.iter().all(|path| !path.starts_with(data.cache())));
    }

    #[test]
    fn only_a_program_in_a_cargo_target_folder_is_a_dev_build() {
        let folder = std::env::temp_dir().join(format!("glassdeck-paths-target-{}", std::process::id()));
        let _ = fs::remove_dir_all(&folder);
        let target = folder.join("target");
        fs::create_dir_all(target.join("release")).unwrap();
        fs::create_dir_all(folder.join("native")).unwrap();
        let shipped = folder.join("glassdeck-desktop");
        fs::create_dir_all(&shipped).unwrap();
        assert_eq!(cargo_target(&target.join("release")), None);
        fs::write(target.join("CACHEDIR.TAG"), "Signature: 8a477f597d28d172789f06886806bc55").unwrap();
        assert_eq!(cargo_target(&target.join("release")), Some(target.as_path()));
        assert_eq!(cargo_target(&shipped), None);
        fs::remove_dir_all(&folder).unwrap();
    }

    #[test]
    fn a_file_written_atomically_is_replaced_whole_with_nothing_left_beside_it() {
        let folder = std::env::temp_dir().join(format!("glassdeck-paths-atomic-{}", std::process::id()));
        let _ = fs::remove_dir_all(&folder);
        let file = folder.join("new").join("state.json");
        write_atomically(&file, b"first").unwrap();
        write_atomically(&file, b"second").unwrap();
        assert_eq!(fs::read(&file).unwrap(), b"second");
        assert_eq!(fs::read_dir(folder.join("new")).unwrap().count(), 1);
        fs::remove_dir_all(&folder).unwrap();
    }
}
