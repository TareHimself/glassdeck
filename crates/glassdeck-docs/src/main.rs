use std::fs;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail, ensure};
use glassdeck_docs::site::{self, Version};
use glassdeck_docs::{Reference, written_pages};

/// Left in the folder `site` writes, so it only ever replaces a folder it made.
const MADE_HERE: &str = ".made-by-glassdeck-docs";

const USAGE: &str = "glassdeck-docs site --root <repo> --out <folder> [--released]";

fn main() -> Result<()> {
    let mut args = std::env::args().skip(1);
    ensure!(args.next().as_deref() == Some("site"), "usage: {USAGE}");
    let (mut root, mut out, mut released) = (None, None, false);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--root" => root = args.next().map(PathBuf::from),
            "--out" => out = args.next().map(PathBuf::from),
            "--released" => released = true,
            other => bail!("{other}? usage: {USAGE}"),
        }
    }
    let root = root.with_context(|| format!("no --root: {USAGE}"))?;
    let out = out.with_context(|| format!("no --out: {USAGE}"))?;
    let api = api_version(&root)?;
    let reference = Reference::read(&root.join("crates/glassdeck-luau/types"))?;
    let written = written_pages(&root.join("docs"))?;
    let read_sample = |path: &str| fs::read_to_string(root.join(path)).with_context(|| format!("reading {path}"));
    let pages = site::pages(&reference, &written, read_sample, &Version { api: &api, released })?;
    write(&out, &pages)?;
    println!("wrote {} pages for API {api} to {}", pages.len(), out.display());
    Ok(())
}

fn api_version(root: &Path) -> Result<String> {
    let path = root.join("device/packages/glassdeck-bootstrap/versions.json");
    let text = fs::read_to_string(&path).with_context(|| format!("reading {}", path.display()))?;
    let versions: serde_json::Value = serde_json::from_str(&text)?;
    versions["api"].as_str().map(str::to_owned).with_context(|| format!("{} has no api", path.display()))
}

fn write(out: &Path, pages: &[site::Page]) -> Result<()> {
    if out.exists() {
        ensure!(out.join(MADE_HERE).exists(), "{} wasn't made by glassdeck-docs, so it's left alone", out.display());
        fs::remove_dir_all(out).with_context(|| format!("clearing {}", out.display()))?;
    }
    fs::create_dir_all(out)?;
    fs::write(out.join(MADE_HERE), "")?;
    for page in pages {
        let path = out.join(&page.path);
        fs::create_dir_all(path.parent().context("a page outside the folder")?)?;
        fs::write(&path, &page.text).with_context(|| format!("writing {}", path.display()))?;
    }
    Ok(())
}
