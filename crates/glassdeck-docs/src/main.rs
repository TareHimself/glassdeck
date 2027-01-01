use std::fs;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail, ensure};
use glassdeck_docs::site::{self, Repo};
use glassdeck_docs::{Reference, written_pages};

/// Left in the folder `site` writes, so it only ever replaces a folder it made.
const MADE_HERE: &str = ".made-by-glassdeck-docs";

const USAGE: &str = "glassdeck-docs site --root <repo> --out <folder>";

fn main() -> Result<()> {
    let mut args = std::env::args().skip(1);
    ensure!(args.next().as_deref() == Some("site"), "usage: {USAGE}");
    let (mut root, mut out) = (None, None);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--root" => root = args.next().map(PathBuf::from),
            "--out" => out = args.next().map(PathBuf::from),
            other => bail!("{other}? usage: {USAGE}"),
        }
    }
    let root = root.with_context(|| format!("no --root: {USAGE}"))?;
    let out = out.with_context(|| format!("no --out: {USAGE}"))?;
    let reference = Reference::read(&root.join("crates/glassdeck-luau/types"))?;
    let written = written_pages(&root.join("docs"))?;
    let pages = site::pages(&reference, &written, &Folder(&root))?;
    write(&out, &pages, &root.join("docs/pictures"))?;
    println!("wrote {} pages to {}", pages.len(), out.display());
    Ok(())
}

struct Folder<'a>(&'a Path);

impl Repo for Folder<'_> {
    fn read(&self, path: &str) -> Result<String> {
        fs::read_to_string(self.0.join(path)).with_context(|| format!("reading {path}"))
    }

    fn list(&self, folder: &str) -> Result<Vec<String>> {
        let mut names = Vec::new();
        for entry in fs::read_dir(self.0.join(folder)).with_context(|| format!("reading {folder}"))? {
            let entry = entry?;
            let name = entry.file_name().into_string().map_err(|name| anyhow::anyhow!("{name:?} isn't UTF-8"))?;
            names.push(if entry.file_type()?.is_dir() { format!("{name}/") } else { name });
        }
        Ok(names)
    }

    fn exists(&self, path: &str) -> bool {
        self.0.join(path).exists()
    }
}

/// Everything but the marker, so a clear that fails partway, like while `astro dev` holds a file, can run again
fn clear(out: &Path) -> Result<()> {
    for entry in fs::read_dir(out)? {
        let entry = entry?;
        if entry.file_name() == MADE_HERE {
            continue;
        }
        let path = entry.path();
        let removed = if entry.file_type()?.is_dir() { fs::remove_dir_all(&path) } else { fs::remove_file(&path) };
        removed.with_context(|| format!("clearing {}", path.display()))?;
    }
    Ok(())
}

fn write(out: &Path, pages: &[site::Page], pictures: &Path) -> Result<()> {
    if out.exists() {
        ensure!(out.join(MADE_HERE).exists(), "{} wasn't made by glassdeck-docs, so it isn't changed", out.display());
        clear(out)?;
    }
    fs::create_dir_all(out)?;
    fs::write(out.join(MADE_HERE), "")?;
    for page in pages {
        let path = out.join(&page.path);
        fs::create_dir_all(path.parent().context("a page outside the folder")?)?;
        fs::write(&path, &page.text).with_context(|| format!("writing {}", path.display()))?;
    }
    if pictures.exists() {
        fs::create_dir_all(out.join("pictures"))?;
        for entry in fs::read_dir(pictures)? {
            let entry = entry?;
            fs::copy(entry.path(), out.join("pictures").join(entry.file_name())).with_context(|| format!("copying {}", entry.path().display()))?;
        }
    }
    Ok(())
}
