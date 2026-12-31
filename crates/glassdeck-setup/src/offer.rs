//! What the app can do about Glassdeck on the keyboard, given the package that comes with it.

use anyhow::Result;
use glassdeck_package::keyboard_build::{Build, BuildId, RunState, Running, Versions};

use crate::bridge::Reported;
use crate::update::{Allow, History, Store};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Offer {
    /// The last update hasn't been confirmed. While the keyboard runs another build, the update never
    /// started there, so it can be sent again.
    Unfinished { on_another_build: bool },
    UpToDate,
    /// It's up to date, but its startup scripts are new, and only run once it's replugged.
    Replug,
    /// It's up to date, but hasn't been up for long enough to count as working.
    Starting,
    /// Part of the keyboard is newer than this app, which would take it back.
    AppIsOlder,
    /// This app's build is the one before the keyboard's. Builds can't be put in order, but this one
    /// has been replaced.
    Replaced,
    /// The versions change, and glassdeckd hasn't said which it has, as while it starts.
    GlassdeckdUnknown,
    /// The versions change, and glassdeckd has other ones.
    GlassdeckdFirst,
    Update(Change),
}

/// An update, as it's shown to the user. It only starts if this is still what it would do.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Change {
    /// `None` if the keyboard can't say which build it's running.
    pub from: Option<BuildId>,
    pub to: BuildId,
    pub versions_change: bool,
    /// What's applied was made for another version.
    pub apply_again: bool,
    pub can_go_back: bool,
}

impl Change {
    /// What the user accepts by accepting this.
    pub(crate) fn allows(&self) -> Allow {
        Allow { no_rollback: !self.can_go_back, version_changes: self.versions_change }
    }
}

/// `glassdeckd` is the running glassdeckd's versions, or `None` while it hasn't said them.
pub fn offer(store: &Store, package: &Build, reported: &Reported, glassdeckd: Option<&Versions>) -> Result<Offer> {
    let running = match reported {
        Reported::Running(running) => Some(running),
        Reported::Nothing | Reported::Unreadable(_) => None,
    };
    let saved = match running {
        Some(running) => store.has(&running.build.id)?,
        None => false,
    };
    Ok(decide(&store.history()?, package, running, saved, glassdeckd))
}

fn decide(history: &History, package: &Build, running: Option<&Running>, saved: bool, glassdeckd: Option<&Versions>) -> Offer {
    if let Some(trying) = &history.trying {
        return Offer::Unfinished { on_another_build: running.is_some_and(|running| running.build.id != trying.build) };
    }
    if let Some(running) = running.filter(|running| running.build.id == package.id) {
        return match running.state {
            RunState::Starting => Offer::Starting,
            RunState::Up if running.started_with != package.startup => Offer::Replug,
            RunState::Up => Offer::UpToDate,
        };
    }
    let versions = running.map(|running| &running.build.versions);
    if versions.is_some_and(|theirs| any_newer(theirs, &package.versions)) {
        return Offer::AppIsOlder;
    }
    if history.worked.contains(&package.id) {
        return Offer::Replaced;
    }
    let versions_change = versions != Some(&package.versions);
    if versions_change {
        match glassdeckd {
            None => return Offer::GlassdeckdUnknown,
            Some(theirs) if theirs != &package.versions => return Offer::GlassdeckdFirst,
            Some(_) => {}
        }
    }
    Offer::Update(Change {
        from: running.map(|running| running.build.id.clone()),
        to: package.id.clone(),
        versions_change,
        apply_again: versions.is_none_or(|theirs| applied(theirs) != applied(&package.versions)),
        can_go_back: saved,
    })
}

/// The versions that what's applied is made for.
fn applied(versions: &Versions) -> (u32, u32, u32) {
    (versions.board, versions.canvas, versions.murrine)
}

fn any_newer(theirs: &Versions, ours: &Versions) -> bool {
    theirs.link.newer_than(&ours.link) || theirs.board > ours.board || theirs.canvas > ours.canvas || theirs.api.newer_than(&ours.api)
}

#[cfg(test)]
mod tests {
    use super::*;
    use glassdeck_package::keyboard_build::{BuildApi, BuildLink};

    const OURS: Versions = Versions::CURRENT;

    fn id(text: &str) -> BuildId {
        BuildId::parse(&format!("{text:0>16}")).unwrap()
    }

    fn build(name: &str, versions: Versions) -> Build {
        Build { id: id(name), commit: name.into(), startup: id("5"), versions }
    }

    fn up(name: &str, versions: Versions) -> Running {
        Running { build: build(name, versions), run: "1".into(), state: RunState::Up, started_with: id("5") }
    }

    /// Ours, on the same wire, but from Link release `release`.
    fn link_released(release: [u16; 3]) -> Versions {
        let BuildLink::Released(mut version) = OURS.link else { unreachable!("ours is this kind of Link") };
        version.release = release;
        Versions { link: BuildLink::Released(version), ..OURS }
    }

    fn older_link() -> Versions {
        Versions { link: BuildLink::Older { major: 18, minor: 0 }, ..OURS }
    }

    #[test]
    fn an_update_is_offered_with_what_the_user_has_to_accept() {
        let package = build("b", OURS);
        let offered = |running: Option<&Running>, saved| match decide(&History::default(), &package, running, saved, Some(&OURS)) {
            Offer::Update(change) => change,
            other => panic!("{other:?}"),
        };
        let plain = Change { from: Some(id("a")), to: id("b"), versions_change: false, apply_again: false, can_go_back: true };
        assert_eq!(offered(Some(&up("a", OURS)), true), plain);
        assert_eq!(offered(Some(&up("a", OURS)), false), Change { can_go_back: false, ..plain.clone() });
        assert_eq!(offered(Some(&up("a", older_link())), true), Change { versions_change: true, ..plain.clone() });
        let board = Versions { board: OURS.board - 1, ..OURS };
        assert_eq!(offered(Some(&up("a", board)), true), Change { versions_change: true, apply_again: true, ..plain.clone() });
        let unknown = Change { from: None, versions_change: true, apply_again: true, can_go_back: false, ..plain.clone() };
        assert_eq!(offered(None, false), unknown);

        assert!(!plain.allows().no_rollback && !plain.allows().version_changes);
        assert!(unknown.allows().no_rollback && unknown.allows().version_changes);
    }

    #[test]
    fn everything_else_isnt_offered_as_an_update() {
        let package = build("b", OURS);
        let decided = |history: &History, running: &Running, glassdeckd: Option<&Versions>| decide(history, &package, Some(running), true, glassdeckd);
        let none = History::default();
        let same = up("b", OURS);
        assert_eq!(decided(&none, &same, None), Offer::UpToDate);
        assert_eq!(decided(&none, &Running { state: RunState::Starting, ..same.clone() }, None), Offer::Starting);
        assert_eq!(decided(&none, &Running { started_with: id("6"), ..same.clone() }, None), Offer::Replug);

        for newer in [
            link_released([1, 0, 0]),
            link_released([0, 2, 0]),
            Versions { board: OURS.board + 1, ..OURS },
            Versions { canvas: OURS.canvas + 1, ..OURS },
            Versions { canvas: OURS.canvas + 1, ..older_link() },
            Versions { api: BuildApi { release: glassdeck_package::ApiVersion::parse("99.0.0").unwrap(), fingerprint: None }, ..OURS },
        ] {
            assert_eq!(decided(&none, &up("a", newer), Some(&OURS)), Offer::AppIsOlder, "{newer:?}");
        }
        let replaced = History { worked: vec![id("b"), id("c")], trying: None };
        assert_eq!(decided(&replaced, &up("c", OURS), Some(&OURS)), Offer::Replaced);

        let older = up("a", older_link());
        assert_eq!(decided(&none, &older, None), Offer::GlassdeckdUnknown);
        assert_eq!(decided(&none, &older, Some(&older_link())), Offer::GlassdeckdFirst);
        assert_eq!(decide(&none, &package, None, false, None), Offer::GlassdeckdUnknown);
        assert!(matches!(decided(&none, &up("a", OURS), None), Offer::Update(_)), "only a version change needs glassdeckd");

        let unfinished = none.try_build(&id("b"), None);
        for (running, on_another_build) in [(&same, false), (&older, true), (&up("a", OURS), true)] {
            assert_eq!(decided(&unfinished, running, Some(&OURS)), Offer::Unfinished { on_another_build });
        }
        assert_eq!(decide(&unfinished, &package, None, false, Some(&OURS)), Offer::Unfinished { on_another_build: false });
    }
}
