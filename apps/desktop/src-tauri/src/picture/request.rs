//! Checks what an AI asks for, and says what is allowed when it can't be done.

use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::{Duration, SystemTime};

use anyhow::{Context, Result, anyhow, bail, ensure};
use glassdeck_key_layers::Options;
use glassdeck_layout::key_id::KeyId;
use glassdeck_luau::options::{Kind as OptionKind, OptionItem, OptionValue, OptionsScript, Panel};
use glassdeck_mcp::{OptionValues, PressedKey};
use glassdeck_package::{BoardPictures, CONFIG_SCRIPT, Deck, DeckManifest, Kind, MANIFEST, NothingToCompile, QualifiedId, Resize, SourceCanvas, WidgetSize, pack_folder, read_script};
use glassdeck_widget::Installed;

use super::presses::Press;
use crate::check::Target;
use crate::effect_preview::LAYOUT;
use crate::library::Dims;
use crate::projects::ItemId;

const LONGEST: f64 = 10.0;

/// A package to run, with a manifest that reads.
pub struct Package {
    pub id: QualifiedId,
    pub folder: PathBuf,
    pub kind: Kind<SourceCanvas>,
}

impl Package {
    /// `target` is a library id, or one package's folder.
    pub fn find(target: &str, library: &Path) -> Result<Self> {
        match Target::parse(target)? {
            Target::Item(ItemId::Layer { id, .. }) => bail!("{id} would be a layer's id, and only a package can run, such as widget.local.user.clock. `keyboard_picture` shows layers"),
            Target::Item(item) => Self::open(item.find_in_library(library)?),
            Target::Folder(folder) => {
                ensure!(folder.is_dir(), "there is no folder {}", folder.display());
                ensure!(folder.join(MANIFEST).is_file(), "{} has no {MANIFEST}, so it isn't one package's folder", folder.display());
                Self::open(folder)
            }
        }
    }

    pub fn open(folder: PathBuf) -> Result<Self> {
        let read = DeckManifest::read(&folder).and_then(|(deck, _)| Ok((QualifiedId::new(deck.kind, &deck.id), deck.manifest()?.kind)));
        let (id, kind) = read.map_err(|e| unbuildable(&folder.display().to_string(), &e))?;
        Ok(Self { id, folder, kind })
    }

    /// `asked`, when the package has those options and takes those values.
    pub fn options(&self, asked: &OptionValues) -> Result<Options> {
        check_options(asked, &[&self.panel()?])?;
        Ok(asked.clone())
    }

    /// The options the package doesn't have, or not with that value. It runs with their defaults.
    pub fn ignored(&self, options: &Options) -> Result<Vec<String>> {
        let panel = self.panel()?;
        let taken = |path: &str, value: &serde_json::Value| panel.options().iter().any(|option| option.path.as_str() == path && takes(&option.kind, value));
        Ok(options.iter().filter(|(path, value)| !taken(path, value)).map(|(path, _)| path.clone()).collect())
    }

    /// Built in `scratch`.
    pub fn deck(&self, scratch: &Path) -> Result<Deck> {
        pack_folder(&self.folder, &scratch.join(format!("{}.deck", self.id))).map_err(|e| self.unbuildable(&e))
    }

    /// `deck` as the keyboard gets it, for a package with nothing to compile.
    pub fn installed(&self, deck: &Deck, scratch: &Path) -> Result<Installed> {
        let board = deck.write_board(&scratch.join(format!("{}.board", self.id)), NothingToCompile, BoardPictures::AsTheyAre);
        Ok(Installed { package: Rc::new(board.map_err(|e| self.unbuildable(&e))?), modified: SystemTime::now() })
    }

    fn panel(&self) -> Result<Panel> {
        match self.config()? {
            Some(source) => OptionsScript::new(&source).first_pass().map_err(|e| self.unbuildable(&e)),
            None => Ok(Panel { items: Vec::new() }),
        }
    }

    pub fn config(&self) -> Result<Option<String>> {
        read_script(&self.folder, CONFIG_SCRIPT).map_err(|e| self.unbuildable(&e))
    }

    pub fn unbuildable(&self, why: &anyhow::Error) -> anyhow::Error {
        unbuildable(self.id.as_str(), why)
    }
}

fn unbuildable(what: &str, why: &anyhow::Error) -> anyhow::Error {
    anyhow!("{what} can't be built: {why:#}\nRun `check` on it to find every mistake")
}

pub fn run_for(seconds: f64) -> Result<Duration> {
    ensure!((0.0..=LONGEST).contains(&seconds), "scripts can run for 0 to {LONGEST} seconds, not {seconds}");
    Ok(Duration::from_secs_f64(seconds))
}

/// The size asked for, or the widget's own for a side left out.
pub fn widget_size(id: &QualifiedId, own: WidgetSize, width: Option<u32>, height: Option<u32>) -> Result<Dims> {
    let size = glassdeck_package::Size { w: width.unwrap_or(own.size.w), h: height.unwrap_or(own.size.h) };
    if !own.resize.allows(own.size, size) {
        let allowed = match own.resize {
            Resize::Fixed => format!("it is always {} x {}", own.size.w, own.size.h),
            Resize::Between { min, max } => format!("it can be from {} x {} to {} x {}", min.w, min.h, max.w, max.h),
        };
        bail!("{id} can't be {} x {}: {allowed}", size.w, size.h);
    }
    Ok(Dims { w: size.w, h: size.h })
}

/// `key_of` finds a key by the name the AI gives.
pub fn presses(asked: &[PressedKey], run_for: Duration, key_of: impl Fn(&str) -> Result<usize>) -> Result<Vec<Press>> {
    let mut presses: Vec<Press> = Vec::with_capacity(asked.len());
    for PressedKey { key, down_at, up_at } in asked {
        let time = |seconds: f64| Duration::try_from_secs_f64(seconds).map_err(|_| anyhow!("{seconds} isn't a time for {key}: times are seconds from the start"));
        let press = Press { key: key_of(key)?, down_at: time(*down_at)?, up_at: up_at.map(time).transpose()? };
        ensure!(press.down_at <= run_for, "{key} goes down at {down_at} seconds, but the run ends at {}", run_for.as_secs_f64());
        ensure!(press.up_at.is_none_or(|up| up > press.down_at), "{key} has to come up after it goes down at {down_at} seconds");
        ensure!(!presses.iter().any(|other| other.overlaps(&press)), "{key} goes down while it's already down. Give its first press an earlier up_at");
        presses.push(press);
    }
    Ok(presses)
}

/// Where the key with this id is on the keyboard in the picture.
pub fn keyboard_key(id: &str) -> Result<usize> {
    let key = KeyId::parse(id)?;
    key.position(LAYOUT).with_context(|| format!("the keyboard in the picture has no {key}"))
}

/// Fails unless one of `panels` has each option, and every one that does takes its value.
pub fn check_options(asked: &OptionValues, panels: &[&Panel]) -> Result<()> {
    for (path, value) in asked {
        ensure!(!panels.iter().any(|panel| panel.is_secret(path)), "{path} is a secret, and a script gets none here");
        let options: Vec<&OptionItem> = panels.iter().flat_map(|panel| panel.options()).filter(|option| option.path.as_str() == path).collect();
        ensure!(!options.is_empty(), "there is no option {path}: {}", known(panels));
        if let Some(refusing) = options.iter().find(|option| !takes(&option.kind, value)) {
            bail!("the option {path} takes {}, not {value}", described(&refusing.kind));
        }
    }
    Ok(())
}

fn takes(kind: &OptionKind, value: &serde_json::Value) -> bool {
    OptionValue::from_json(kind, value).is_ok_and(|value| kind.refuses(&value).is_none())
}

fn known(panels: &[&Panel]) -> String {
    let mut paths: Vec<&str> = panels.iter().flat_map(|panel| panel.options()).map(|option| option.path.as_str()).collect();
    paths.sort_unstable();
    paths.dedup();
    if paths.is_empty() { "the package has no options".to_owned() } else { format!("the package has {}", paths.join(", ")) }
}

fn described(kind: &OptionKind) -> String {
    match kind {
        OptionKind::Color { .. } => "a color such as \"#ff8800\" or \"#ff8800cc\"".to_owned(),
        OptionKind::Range { min, max, .. } => format!("a number from {min} to {max}"),
        OptionKind::Number { min, max, .. } => match (min, max) {
            (Some(min), Some(max)) => format!("a number from {min} to {max}"),
            (Some(min), None) => format!("a number of at least {min}"),
            (None, Some(max)) => format!("a number of at most {max}"),
            (None, None) => "a number".to_owned(),
        },
        OptionKind::Toggle { .. } => "true or false".to_owned(),
        OptionKind::Text { max_length: Some(most), .. } => format!("text of at most {most} characters"),
        OptionKind::Text { max_length: None, .. } => "text".to_owned(),
        OptionKind::Choice { values, .. } => format!("one of {}", values.join(", ")),
    }
}
