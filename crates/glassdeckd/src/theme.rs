//! The active theme: what the app last pushed, checked against the installed packages, and kept in
//! `theme.json` so glassdeckd restores it at login without the app.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::fs;
use std::io::ErrorKind;
use std::path::Path;
use std::time::SystemTime;

use anyhow::{Context, Result};
use glassdeck_api::{THEME_FORMAT_VERSION, Theme};
use glassdeck_luau::placement::{Placement, PlacedWidget, WidgetArea, check_widgets};
use glassdeck_package::{Deck, PackageType, QualifiedId};
use glassdeck_proto::{BUILT_IN_BACKGROUND, WidgetSlot};
use serde_json::{Map, Value as Json};

use crate::error::bad_request;
use crate::streams::StreamName;

/// Chosen values by option path, as a theme entry stores them.
pub type Chosen = Map<String, Json>;

/// An installed package, and when its file was written, so a rewrite counts as a new version.
pub struct Installed {
    pub package: Deck,
    pub modified: SystemTime,
}

/// Every package glassdeckd holds a copy of.
#[derive(Default)]
pub struct Packages {
    pub installed: HashMap<QualifiedId, Installed>,
    /// Why each of the rest doesn't open, by the id it's named for
    pub unreadable: BTreeMap<String, anyhow::Error>,
}

pub fn packages(folder: &Path) -> Result<Packages> {
    let mut packages = Packages::default();
    let entries = match fs::read_dir(folder) {
        Ok(entries) => entries,
        Err(e) if e.kind() == ErrorKind::NotFound => return Ok(packages),
        Err(e) => return Err(e).with_context(|| format!("reading {}", folder.display())),
    };
    for entry in entries {
        let path = entry?.path();
        if !Deck::is_file(&path) {
            continue;
        }
        let opened = fs::metadata(&path)
            .and_then(|m| m.modified())
            .map_err(anyhow::Error::from)
            .and_then(|modified| Deck::open(&path).map(|package| Installed { package, modified }));
        match opened {
            Ok(installed) => {
                packages.installed.insert(installed.package.id().clone(), installed);
            }
            Err(e) => {
                let id = path.file_stem().unwrap_or_default().to_string_lossy().into_owned();
                packages.unreadable.insert(id, e);
            }
        }
    }
    Ok(packages)
}

/// The packages that open. The rest are reported and left out.
pub fn installed(folder: &Path) -> Result<HashMap<QualifiedId, Installed>> {
    let Packages { installed, unreadable } = packages(folder)?;
    for e in unreadable.values() {
        eprintln!("error: {e:#}");
    }
    Ok(installed)
}

/// A theme entry that's checked: which package, and what the user chose for it.
#[derive(Clone, Debug, PartialEq)]
pub struct Entry {
    pub package: QualifiedId,
    pub options: Chosen,
}

/// A theme that checks out against the installed packages.
#[derive(Clone, Debug, PartialEq)]
pub struct ActiveTheme {
    pub background: Entry,
    pub stream: Option<StreamName>,
    pub widgets: Vec<(Placement, Entry)>,
}

impl ActiveTheme {
    /// The built-in gradient and no widgets, which needs no packages.
    pub fn starting() -> Self {
        let package = QualifiedId::parse(BUILT_IN_BACKGROUND).expect("the built-in background's id is qualified");
        Self { background: Entry { package, options: Chosen::new() }, stream: None, widgets: Vec::new() }
    }

    /// Parses `theme` at the edge: ids, the stream name, a background that's a background, and a
    /// widget layout the keyboard will accept.
    pub fn check(theme: &Theme, packages: &HashMap<QualifiedId, Installed>) -> Result<Self> {
        if theme.format != THEME_FORMAT_VERSION {
            return Err(bad_request(format!("theme format {} is not the {THEME_FORMAT_VERSION} this build reads", theme.format)));
        }
        let id = |text: &str| QualifiedId::parse(text).map_err(|e| bad_request(format!("{e:#}")));
        let background = id(&theme.background.package)?;
        if background.package_type() != PackageType::Background {
            return Err(bad_request(format!("{background} is a widget, not a background")));
        }
        if background.as_str() != BUILT_IN_BACKGROUND && !packages.contains_key(&background) {
            return Err(bad_request(format!("{background} isn't held; push its .deck with the theme")));
        }
        let stream = theme.stream.as_deref().map(StreamName::parse).transpose().map_err(|e| bad_request(format!("{e:#}")))?;
        let mut widgets = Vec::with_capacity(theme.widgets.len());
        for widget in &theme.widgets {
            let placement = Placement { x: widget.x, y: widget.y, w: widget.w, h: widget.h };
            widgets.push((placement, Entry { package: id(&widget.package)?, options: widget.options.clone() }));
        }
        let layout: Vec<PlacedWidget> = widgets.iter().map(|(placement, e)| PlacedWidget { package: e.package.clone(), placement: *placement }).collect();
        check_widgets(&layout, WidgetArea::of_panel().size, |id| packages.get(id).and_then(|i| i.package.manifest().widget().copied()))
            .map_err(|e| bad_request(format!("{e:#}")))?;
        Ok(Self { background: Entry { package: background, options: theme.background.options.clone() }, stream, widgets })
    }

    /// The ids of every package the theme uses, the built-in background aside.
    pub fn package_ids(&self) -> BTreeSet<String> {
        let background = (self.background.package.as_str() != BUILT_IN_BACKGROUND).then(|| self.background.package.to_string());
        background.into_iter().chain(self.widgets.iter().map(|(_, e)| e.package.to_string())).collect()
    }

    /// The layout as the Link carries it.
    pub fn slots(&self) -> Vec<WidgetSlot> {
        self.widgets
            .iter()
            .map(|(p, entry)| WidgetSlot {
                package: entry.package.to_string(),
                x: to_u16(p.x),
                y: to_u16(p.y),
                w: to_u16(p.w),
                h: to_u16(p.h),
            })
            .collect()
    }
}

/// The last theme pushed.
pub enum Current {
    /// What the keyboard is kept up to date with
    Shown { theme: Theme, active: ActiveTheme },
    /// Its packages can't be used as they are now, such as after an update. Nothing of it runs, and the
    /// keyboard is left as it is, until a theme is pushed.
    Unusable { theme: Theme, problem: String },
}

impl Current {
    /// The theme kept from last time, whether or not it can be shown: it's the user's only copy.
    pub fn restored(theme: Theme, packages: &Packages) -> Self {
        match ActiveTheme::check(&theme, &packages.installed) {
            Ok(active) => Self::Shown { theme, active },
            Err(e) => {
                let problem = unreadable_in(&theme, packages).unwrap_or_else(|| format!("{e:#}"));
                Self::Unusable { theme, problem }
            }
        }
    }

    pub fn theme(&self) -> &Theme {
        match self {
            Self::Shown { theme, .. } | Self::Unusable { theme, .. } => theme,
        }
    }

    pub fn active(&self) -> Option<&ActiveTheme> {
        match self {
            Self::Shown { active, .. } => Some(active),
            Self::Unusable { .. } => None,
        }
    }

    pub fn problem(&self) -> Option<&str> {
        match self {
            Self::Shown { .. } => None,
            Self::Unusable { problem, .. } => Some(problem),
        }
    }
}

/// Each reason the theme's packages don't open, after the packages it's for. None if they all open.
fn unreadable_in(theme: &Theme, packages: &Packages) -> Option<String> {
    let used: BTreeSet<&str> = std::iter::once(theme.background.package.as_str()).chain(theme.widgets.iter().map(|w| w.package.as_str())).collect();
    let mut reasons: BTreeMap<String, Vec<&str>> = BTreeMap::new();
    for id in used {
        if let Some(e) = packages.unreadable.get(id) {
            reasons.entry(e.root_cause().to_string()).or_default().push(id);
        }
    }
    let problems: Vec<String> = reasons.into_iter().map(|(reason, ids)| format!("{}: {reason}", ids.join(", "))).collect();
    (!problems.is_empty()).then(|| problems.join("; "))
}

/// Placements are checked to fit the 1920x1080 panel, so they always fit a u16.
fn to_u16(n: u32) -> u16 {
    u16::try_from(n).expect("checked placements fit the panel")
}

/// The theme kept from last time, or the starting one on a fresh install.
pub fn load(path: &Path) -> Result<Theme> {
    match fs::read_to_string(path) {
        Ok(text) => serde_json::from_str(&text).with_context(|| format!("parsing {}", path.display())),
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(Theme::starting(BUILT_IN_BACKGROUND)),
        Err(e) => Err(e).with_context(|| format!("reading {}", path.display())),
    }
}

pub fn save(path: &Path, theme: &Theme) -> Result<()> {
    if let Some(folder) = path.parent() {
        fs::create_dir_all(folder).with_context(|| format!("creating {}", folder.display()))?;
    }
    let staging = path.with_extension("json.tmp");
    fs::write(&staging, serde_json::to_vec_pretty(theme)?).with_context(|| format!("writing {}", staging.display()))?;
    fs::rename(&staging, path).with_context(|| format!("moving {} into place", path.display()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use glassdeck_api::{ThemeBackground, ThemeWidget};

    #[test]
    fn a_theme_must_name_installed_packages_of_the_right_type() {
        let packages = HashMap::new();
        let starting = Theme::starting(BUILT_IN_BACKGROUND);
        let active = ActiveTheme::check(&starting, &packages).unwrap();
        assert_eq!(active.background.package.as_str(), BUILT_IN_BACKGROUND);
        assert!(active.slots().is_empty());

        let missing = Theme { background: ThemeBackground { package: "background.local.converted.nope".into(), options: Map::new() }, ..starting.clone() };
        assert!(format!("{:#}", ActiveTheme::check(&missing, &packages).unwrap_err()).contains("isn't held"));
        let widget = ThemeWidget { package: "widget.local.user.clock".into(), x: 0, y: 0, w: 8, h: 8, options: Map::new() };
        let unknown_widget = Theme { widgets: vec![widget], ..starting.clone() };
        assert!(format!("{:#}", ActiveTheme::check(&unknown_widget, &packages).unwrap_err()).contains("no widget"));
        let widget_as_background = Theme { background: ThemeBackground { package: "widget.local.user.clock".into(), options: Map::new() }, ..starting.clone() };
        assert!(format!("{:#}", ActiveTheme::check(&widget_as_background, &packages).unwrap_err()).contains("not a background"));
        let bad_stream = Theme { stream: Some("Big Screen".into()), ..starting };
        assert!(ActiveTheme::check(&bad_stream, &packages).is_err());
    }

    #[test]
    fn a_theme_that_cant_be_shown_is_kept_with_the_reason() {
        let (clock, weather) = ("widget.local.user.clock", "widget.local.user.weather");
        let widget = |package: &str, x| ThemeWidget { package: package.into(), x, y: 0, w: 64, h: 32, options: Map::new() };
        let theme = Theme { widgets: vec![widget(weather, 0), widget(clock, 64)], ..Theme::starting(BUILT_IN_BACKGROUND) };

        let missing = Current::restored(theme.clone(), &Packages::default());
        assert_eq!((missing.theme(), missing.active()), (&theme, None));
        assert!(missing.problem().unwrap().contains("no widget"), "{:?}", missing.problem());

        let folder = std::env::temp_dir().join(format!("glassdeckd-unusable-{}", std::process::id()));
        fs::create_dir_all(&folder).unwrap();
        for id in [clock, weather, "widget.local.user.unused"] {
            fs::write(folder.join(format!("{id}.deck")), "not a package").unwrap();
        }
        let packages = packages(&folder).unwrap();
        fs::remove_dir_all(&folder).unwrap();
        assert_eq!(packages.unreadable.len(), 3);
        let unreadable = Current::restored(theme.clone(), &packages);
        assert_eq!((unreadable.theme(), unreadable.active()), (&theme, None));
        let problem = unreadable.problem().unwrap();
        let reason = problem.strip_prefix(&format!("{clock}, {weather}: ")).expect(problem);
        assert!(!reason.contains("widget.") && !reason.contains("; "), "{problem}");
    }

    #[test]
    fn a_theme_that_can_be_shown_is() {
        let shown = Current::restored(Theme::starting(BUILT_IN_BACKGROUND), &Packages::default());
        assert_eq!((shown.active(), shown.problem()), (Some(&ActiveTheme::starting()), None));
    }

    #[test]
    fn a_fresh_install_starts_on_the_built_in_gradient() {
        let path = std::env::temp_dir().join(format!("glassdeckd-theme-{}.json", std::process::id()));
        assert_eq!(load(&path).unwrap(), Theme::starting(BUILT_IN_BACKGROUND));
        let theme = Theme { stream: Some("monitor-q27g4zd".into()), ..Theme::starting(BUILT_IN_BACKGROUND) };
        save(&path, &theme).unwrap();
        assert_eq!(load(&path).unwrap(), theme);
        let _ = fs::remove_file(&path);
    }
}
