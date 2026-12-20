//! The installed package a key layer names, by qualified id.

use std::fs;
use std::path::Path;
use std::rc::Rc;
use std::time::SystemTime;

use anyhow::{Context, Result, ensure};
use glassdeck_package::{Board, PackageType, QualifiedId};
use glassdeck_widget::Installed;

pub fn open(package: &str, wanted: PackageType, packages: &Path) -> Result<Installed> {
    let id = QualifiedId::parse(package)?;
    ensure!(id.package_type() == wanted, "{package} isn't the right type of package: {wanted:?}");
    let path = packages.join(Board::file_name(&id));
    let modified = fs::metadata(&path).and_then(|m| m.modified()).with_context(|| format!("{} isn't installed", path.display()))?;
    Ok(Installed { package: Rc::new(Board::open(&path)?), modified })
}

/// When the installed package was written, or None if it isn't installed.
pub fn modified(package: &str, packages: &Path) -> Option<SystemTime> {
    let id = QualifiedId::parse(package).ok()?;
    fs::metadata(packages.join(Board::file_name(&id))).and_then(|m| m.modified()).ok()
}
