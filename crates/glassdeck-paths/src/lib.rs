//! Where Glassdeck keeps its files on the PC: one folder, `%APPDATA%\Glassdeck`. Only [`DataFolder::cache`]
//! can be deleted safely.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

/// Glassdeck's folder, which all of its programs see the same.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DataFolder(PathBuf);

impl DataFolder {
    /// Refuses in an app package, as Windows can give those programs their own copy of AppData.
    pub fn find() -> io::Result<Self> {
        let appdata = std::env::var_os("APPDATA").ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "APPDATA isn't set"))?;
        Self::checked(Path::new(&appdata), app_package()?)
    }

    fn checked(appdata: &Path, package: Option<String>) -> io::Result<Self> {
        match package {
            None => Ok(Self(appdata.join("Glassdeck"))),
            Some(package) => Err(io::Error::new(
                io::ErrorKind::PermissionDenied,
                format!(
                    "this was started by a packaged app ({package}), and Windows can give those their own copy of Glassdeck's files. \
                     Start it from the Start menu or your own terminal instead"
                ),
            )),
        }
    }

    /// The folder that has this `library` in it.
    pub fn around(library: &Path) -> Self {
        Self(library.parent().unwrap_or(library).to_owned())
    }

    /// The app's library: one folder per package.
    pub fn library(&self) -> PathBuf {
        self.0.join("library")
    }

    /// The layout, as it was last applied.
    pub fn theme(&self) -> PathBuf {
        self.0.join("theme.json")
    }

    /// The layers the applied theme's stacks use, as they were when it was applied.
    pub fn key_layers(&self) -> PathBuf {
        self.0.join("key-layers.json")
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

#[cfg(not(windows))]
fn app_package() -> io::Result<Option<String>> {
    Ok(None)
}

/// The app package this program runs in, such as when a packaged app started it.
#[cfg(windows)]
fn app_package() -> io::Result<Option<String>> {
    const SUCCESS: u32 = 0;
    const INSUFFICIENT_BUFFER: u32 = 122;
    const NO_PACKAGE: u32 = 15700;

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetCurrentPackageFullName(length: *mut u32, name: *mut u16) -> u32;
    }

    let failed = |code: u32| Err(io::Error::from_raw_os_error(code.cast_signed()));
    let mut length = 0;
    // SAFETY: with no buffer, it only writes the length the name needs.
    match unsafe { GetCurrentPackageFullName(&mut length, std::ptr::null_mut()) } {
        NO_PACKAGE => return Ok(None),
        INSUFFICIENT_BUFFER => {}
        code => return failed(code),
    }
    let mut name = vec![0; length as usize];
    // SAFETY: `name` has room for `length` characters.
    match unsafe { GetCurrentPackageFullName(&mut length, name.as_mut_ptr()) } {
        SUCCESS => Ok(Some(String::from_utf16_lossy(&name).trim_end_matches('\0').to_owned())),
        code => failed(code),
    }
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
    fn a_program_in_an_app_package_gets_no_folder() {
        let appdata = Path::new("appdata");
        let refused = DataFolder::checked(appdata, Some("Some.App_1.0_x64".into())).unwrap_err();
        assert!(refused.to_string().contains("Some.App_1.0_x64"), "{refused}");
        assert_eq!(DataFolder::checked(appdata, None).unwrap().library(), appdata.join("Glassdeck").join("library"));
    }

    #[test]
    fn nothing_that_has_to_be_kept_is_in_the_cache() {
        let data = DataFolder::checked(Path::new("appdata"), None).unwrap();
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
