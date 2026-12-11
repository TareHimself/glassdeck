//! Which source owns the screen: a PC stream first, then the most recent local background, then the built-in canvas.

use std::fmt;

use anyhow::Result;
use glassdeck_package::{Board, PackageType, QualifiedId};
use glassdeck_proto::BUILT_IN_BACKGROUND;

/// A background package's id, checked so its file in the packages folder can't be anywhere else.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BackgroundName(QualifiedId);

impl BackgroundName {
    pub fn parse(name: &str) -> Result<Self> {
        let id = QualifiedId::parse(name)?;
        anyhow::ensure!(id.package_type() == PackageType::Background, "{name} is not a background");
        Ok(Self(id))
    }

    pub fn as_str(&self) -> &str {
        self.0.as_str()
    }

    /// Its file in the packages folder.
    pub fn file_name(&self) -> String {
        Board::file_name(&self.0)
    }
}

impl fmt::Display for BackgroundName {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// The background the user chose for when nothing streams: the built-in canvas, which is the default
/// and always on the keyboard, or a background package in the packages folder.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Selection {
    BuiltIn,
    File(BackgroundName),
}

impl Selection {
    pub fn parse(name: &str) -> Result<Self> {
        match name {
            BUILT_IN_BACKGROUND => Ok(Self::BuiltIn),
            file => BackgroundName::parse(file).map(Self::File),
        }
    }

    pub fn as_str(&self) -> &str {
        match self {
            Self::BuiltIn => BUILT_IN_BACKGROUND,
            Self::File(name) => name.as_str(),
        }
    }

    /// The file to come back to after a stream or an install; none means the built-in canvas.
    fn file(&self) -> Option<BackgroundName> {
        match self {
            Self::BuiltIn => None,
            Self::File(name) => Some(name.clone()),
        }
    }
}

impl fmt::Display for Selection {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Screen {
    /// The built-in canvas: chosen, or shown because nothing else can be. `recent` is a background that
    /// stopped on its own; it's retried when a stream ends.
    Fallback { recent: Option<BackgroundName> },
    /// A PC stream; `recent` comes back when it ends.
    Stream { recent: Option<BackgroundName> },
    /// A background playing on the keyboard itself.
    Local(BackgroundName),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Event {
    StreamStarted,
    StreamEnded,
    /// The sender's connection closed; a stream it left open ends with it.
    SenderGone,
    BackgroundSelected(Selection),
    /// The background that owns the screen stopped by itself: it failed, or its renderer exited.
    BackgroundStopped,
}

/// What's on screen is never stopped here: it stops once whatever replaces it has a picture up.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Effect {
    /// Start this background, to take over the screen once it has a picture.
    Start(BackgroundName),
    /// The same for the built-in canvas.
    ShowFallback,
    /// Stop whatever was starting: a stream takes over instead.
    Abandon,
    /// Persist the choice, so the keyboard plays it after a restart.
    Remember(Selection),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ScreenError {
    NoStreamToEnd,
    NoBackgroundRunning,
}

impl fmt::Display for ScreenError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NoStreamToEnd => write!(f, "a stream ended while none owned the screen"),
            Self::NoBackgroundRunning => write!(f, "a background stopped while none was running"),
        }
    }
}

impl std::error::Error for ScreenError {}

impl Screen {
    /// Where the keyboard starts: the remembered background, or the built-in canvas by default.
    pub fn at_boot(remembered: Option<Selection>) -> (Self, Vec<Effect>) {
        match remembered {
            Some(Selection::File(background)) => (Self::Local(background.clone()), vec![Effect::Start(background)]),
            Some(Selection::BuiltIn) | None => (Self::Fallback { recent: None }, vec![Effect::ShowFallback]),
        }
    }
}

/// Every change of screen owner goes through here; the test walks the full table.
pub fn step(screen: Screen, event: Event) -> Result<(Screen, Vec<Effect>), ScreenError> {
    use Effect::{Abandon, Remember, ShowFallback, Start};
    use Screen::{Fallback, Local, Stream};
    Ok(match (screen, event) {
        (Fallback { recent }, Event::StreamStarted) => (Stream { recent }, vec![Abandon]),
        (Local(background), Event::StreamStarted) => (Stream { recent: Some(background) }, vec![Abandon]),
        (stream @ Stream { .. }, Event::StreamStarted) => (stream, vec![]),

        (Stream { recent: Some(background) }, Event::StreamEnded | Event::SenderGone) => (Local(background.clone()), vec![Start(background)]),
        (Stream { recent: None }, Event::StreamEnded | Event::SenderGone) => (Fallback { recent: None }, vec![ShowFallback]),
        (Fallback { .. } | Local(_), Event::StreamEnded) => return Err(ScreenError::NoStreamToEnd),
        (screen @ (Fallback { .. } | Local(_)), Event::SenderGone) => (screen, vec![]),

        (Local(running), Event::BackgroundSelected(Selection::File(background))) if running == background => (Local(running), vec![]),
        (Fallback { .. } | Local(_), Event::BackgroundSelected(Selection::File(background))) => {
            (Local(background.clone()), vec![Remember(Selection::File(background.clone())), Start(background)])
        }
        (Fallback { .. }, Event::BackgroundSelected(Selection::BuiltIn)) => (Fallback { recent: None }, vec![Remember(Selection::BuiltIn)]),
        (Local(_), Event::BackgroundSelected(Selection::BuiltIn)) => (Fallback { recent: None }, vec![Remember(Selection::BuiltIn), ShowFallback]),
        (Stream { .. }, Event::BackgroundSelected(selection)) => (Stream { recent: selection.file() }, vec![Remember(selection)]),

        (Local(background), Event::BackgroundStopped) => (Fallback { recent: Some(background) }, vec![ShowFallback]),
        (Fallback { .. } | Stream { .. }, Event::BackgroundStopped) => return Err(ScreenError::NoBackgroundRunning),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    type Row = (Screen, Event, Result<(Screen, Vec<Effect>), ScreenError>);

    fn background(name: &str) -> BackgroundName {
        BackgroundName::parse(name).unwrap()
    }

    #[test]
    fn walks_the_whole_transition_table() {
        use Effect::{Abandon, Remember, ShowFallback, Start};
        use Event::{BackgroundSelected, BackgroundStopped, SenderGone, StreamEnded, StreamStarted};
        use ScreenError::{NoBackgroundRunning, NoStreamToEnd};
        let (a, b) = (background("background.local.a.one"), background("background.local.b.two"));
        let fallback = Screen::Fallback { recent: None };
        let fallback_after_a = Screen::Fallback { recent: Some(a.clone()) };
        let stream = Screen::Stream { recent: None };
        let stream_over_a = Screen::Stream { recent: Some(a.clone()) };
        let local_a = Screen::Local(a.clone());
        let local_b = Screen::Local(b.clone());
        let select_b = || BackgroundSelected(Selection::File(b.clone()));
        let select_built_in = || BackgroundSelected(Selection::BuiltIn);
        let remember_b = || Remember(Selection::File(b.clone()));
        let table: Vec<Row> = vec![
            (fallback.clone(), StreamStarted, Ok((stream.clone(), vec![Abandon]))),
            (fallback_after_a.clone(), StreamStarted, Ok((stream_over_a.clone(), vec![Abandon]))),
            (local_a.clone(), StreamStarted, Ok((stream_over_a.clone(), vec![Abandon]))),
            (stream.clone(), StreamStarted, Ok((stream.clone(), vec![]))),
            (stream_over_a.clone(), StreamEnded, Ok((local_a.clone(), vec![Start(a.clone())]))),
            (stream.clone(), StreamEnded, Ok((fallback.clone(), vec![ShowFallback]))),
            (fallback.clone(), StreamEnded, Err(NoStreamToEnd)),
            (local_a.clone(), StreamEnded, Err(NoStreamToEnd)),
            (stream_over_a.clone(), SenderGone, Ok((local_a.clone(), vec![Start(a.clone())]))),
            (stream.clone(), SenderGone, Ok((fallback.clone(), vec![ShowFallback]))),
            (fallback_after_a.clone(), SenderGone, Ok((fallback_after_a.clone(), vec![]))),
            (local_a.clone(), SenderGone, Ok((local_a.clone(), vec![]))),
            (fallback.clone(), select_b(), Ok((local_b.clone(), vec![remember_b(), Start(b.clone())]))),
            (fallback_after_a.clone(), select_b(), Ok((local_b.clone(), vec![remember_b(), Start(b.clone())]))),
            (local_a.clone(), select_b(), Ok((local_b.clone(), vec![remember_b(), Start(b.clone())]))),
            (local_b.clone(), select_b(), Ok((local_b.clone(), vec![]))),
            (stream_over_a.clone(), select_b(), Ok((Screen::Stream { recent: Some(b.clone()) }, vec![remember_b()]))),
            (fallback_after_a.clone(), select_built_in(), Ok((fallback.clone(), vec![Remember(Selection::BuiltIn)]))),
            (local_a.clone(), select_built_in(), Ok((fallback.clone(), vec![Remember(Selection::BuiltIn), ShowFallback]))),
            (stream_over_a.clone(), select_built_in(), Ok((stream.clone(), vec![Remember(Selection::BuiltIn)]))),
            (local_a.clone(), BackgroundStopped, Ok((fallback_after_a.clone(), vec![ShowFallback]))),
            (fallback.clone(), BackgroundStopped, Err(NoBackgroundRunning)),
            (stream.clone(), BackgroundStopped, Err(NoBackgroundRunning)),
        ];
        for (from, event, expected) in table {
            assert_eq!(step(from.clone(), event.clone()), expected, "from {from:?} on {event:?}");
        }
    }

    #[test]
    fn boots_into_the_remembered_background_or_the_built_in_canvas() {
        let a = background("background.local.a.one");
        assert_eq!(Screen::at_boot(Some(Selection::File(a.clone()))), (Screen::Local(a.clone()), vec![Effect::Start(a)]));
        assert_eq!(Screen::at_boot(Some(Selection::BuiltIn)), (Screen::Fallback { recent: None }, vec![Effect::ShowFallback]));
        assert_eq!(Screen::at_boot(None), (Screen::Fallback { recent: None }, vec![Effect::ShowFallback]));
    }

    #[test]
    fn background_names_are_package_ids() {
        assert!(BackgroundName::parse("background.local.converted.late-night-2").is_ok());
        assert_eq!(BackgroundName::parse("background.local.a.b").unwrap().file_name(), "background.local.a.b.board");
        for bad in ["", "late", "local.a.b", "widget.local.a.b", "../background.x.y.z", "background.a/b.c.d", ".hidden.x", "x.deck\0", "background.Late.Night.x"] {
            assert!(BackgroundName::parse(bad).is_err(), "{bad:?} should be refused");
        }
    }
}
