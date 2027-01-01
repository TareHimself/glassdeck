//! Moves packages between the library and the project folders that an AI works in.

mod copy;
mod differences;
mod import;
mod plan;
mod record;
pub mod starter;
mod swap;

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard, PoisonError};

use anyhow::{Context, Result, anyhow, ensure};
use glassdeck_package::{MANIFEST, QualifiedId};
use glassdeck_paths::DataFolder;

use crate::check::project::{Project, name_of, sorted_paths};

pub use copy::copy;
pub use import::{AppliedSetup, RunningApp, import, recover};
pub use starter::make;

/// Where a package keeps its own Git repository
const GIT: &str = ".git";

/// A package's id, as an AI gives it.
pub fn package_id(text: &str) -> Result<QualifiedId> {
    QualifiedId::parse(text).map_err(|_| anyhow!("{text:?} isn't a package's id. Use one such as widget.local.user.clock. A layer is a package too, such as layer.local.user.music"))
}

pub fn find_in_library(id: &QualifiedId, library: &Path) -> Result<PathBuf> {
    let place = library.join(id.as_str());
    ensure!(place.is_dir(), "the library has no {id}");
    Ok(place)
}

/// A full path outside Glassdeck's own data, with every link in it followed.
struct ProjectFolder(PathBuf);

impl ProjectFolder {
    fn parse(text: &str, data: &DataFolder) -> Result<Self> {
        ensure!(Path::new(text).is_absolute(), "{text:?} isn't a full path. Use one such as C:\\projects\\my-keys");
        let folder = resolved(Path::new(text))?;
        ensure!(!folder.starts_with(resolved(data.path())?), "{} is in Glassdeck's own data. Use a project folder outside AppData", folder.display());
        Ok(Self(folder))
    }

    /// Where one can be added. `import` and `check` take a folder with a manifest as one package.
    fn parse_for_adding(text: &str, data: &DataFolder) -> Result<Self> {
        let folder = Self::parse(text, data)?;
        ensure!(!folder.0.join(MANIFEST).exists(), "{} is itself a package. Use the folder it's in", folder.0.display());
        ensure!(!folder.0.is_file(), "{} is a file", folder.0.display());
        Ok(folder)
    }

    /// The folder that its record is kept for: a package under its own id, as `copy` puts it, belongs to the folder it's in.
    fn recorded_as(&self) -> &Path {
        let is_copied_package = self.0.join(MANIFEST).is_file() && QualifiedId::parse(&name_of(&self.0)).is_ok();
        self.0.parent().filter(|_| is_copied_package).unwrap_or(&self.0)
    }

    /// Fails if one of `ids` is in the folder already, also under another folder name.
    fn check_free(&self, ids: &[QualifiedId]) -> Result<()> {
        let there = Project::found_in(&self.0)?;
        for id in ids {
            let taken = self.0.join(id.as_str()).exists() || there.package(id.as_str()).is_some();
            ensure!(!taken, "{} already has {id}, so nothing was written", self.0.display());
        }
        Ok(())
    }

    /// Copies each package from its folder to one here, or none of them. Gives the files' names from this folder.
    fn add(&self, packages: &[(QualifiedId, PathBuf)]) -> Result<Vec<String>> {
        let mut written = Vec::new();
        for (at, (id, from)) in packages.iter().enumerate() {
            match copy_files(from, &self.0.join(id.as_str())) {
                Ok(files) => written.extend(files),
                Err(e) => {
                    remove(packages[..=at].iter().map(|(id, _)| self.0.join(id.as_str())))?;
                    return Err(e.context(format!("copying {id}; nothing was written")));
                }
            }
        }
        Ok(written.iter().map(|path| name_from(&self.0, path)).collect())
    }
}

/// One at a time, as each reads what the last one left in the project, its record and the library.
fn alone() -> MutexGuard<'static, ()> {
    static ALONE: Mutex<()> = Mutex::new(());
    ALONE.lock().unwrap_or_else(PoisonError::into_inner)
}

/// The files of a package's folder by name. Links could lead anywhere, and a Git repository of its own isn't
/// part of a package, so neither is in it.
pub fn files_of(place: &Path) -> Result<BTreeMap<String, PathBuf>> {
    let mut files = BTreeMap::new();
    let mut folders = vec![place.to_owned()];
    while let Some(folder) = folders.pop() {
        for path in sorted_paths(&folder)?.into_iter().filter(|path| *path != place.join(GIT)) {
            let kind = fs::symlink_metadata(&path).with_context(|| format!("reading {}", path.display()))?.file_type();
            if kind.is_dir() {
                folders.push(path);
            } else if kind.is_file() {
                files.insert(name_from(place, &path), path);
            }
        }
    }
    Ok(files)
}

fn copy_files(from: &Path, to: &Path) -> Result<Vec<PathBuf>> {
    fs::create_dir_all(to).with_context(|| format!("creating {}", to.display()))?;
    let copy = |(name, path): (String, PathBuf)| {
        let target = to.join(name);
        let copying = || format!("copying {} to {}", path.display(), target.display());
        fs::create_dir_all(target.parent().unwrap_or(to)).with_context(copying)?;
        fs::copy(&path, &target).with_context(copying)?;
        Ok(target)
    };
    files_of(from)?.into_iter().map(copy).collect()
}

fn remove(folders: impl Iterator<Item = PathBuf>) -> Result<()> {
    for folder in folders.filter(|folder| folder.exists()) {
        fs::remove_dir_all(&folder).with_context(|| format!("deleting {}", folder.display()))?;
    }
    Ok(())
}

/// With `/` between folders.
fn name_from(folder: &Path, path: &Path) -> String {
    path.strip_prefix(folder).unwrap_or(path).to_string_lossy().replace('\\', "/")
}

/// The real path of `path`, whose last folders may not be there yet.
fn resolved(path: &Path) -> Result<PathBuf> {
    let path = std::path::absolute(path).with_context(|| format!("reading {}", path.display()))?;
    let there = path.ancestors().find(|folder| folder.exists()).ok_or_else(|| anyhow!("the drive of {} doesn't exist", path.display()))?;
    let real = there.canonicalize().with_context(|| format!("reading {}", there.display()))?;
    let rest = path.strip_prefix(there).expect("an ancestor is a prefix");
    Ok(if rest.as_os_str().is_empty() { usual_form(&real) } else { usual_form(&real).join(rest) })
}

/// Without the `\\?\` that Windows puts before a real path.
fn usual_form(path: &Path) -> PathBuf {
    let text = path.to_string_lossy();
    match (text.strip_prefix(r"\\?\UNC\"), text.strip_prefix(r"\\?\")) {
        (Some(share), _) => PathBuf::from(format!(r"\\{share}")),
        (None, Some(local)) => local.into(),
        (None, None) => path.to_owned(),
    }
}
