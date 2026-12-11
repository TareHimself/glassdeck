//! Which source owns the screen: a PC stream first, then the chosen background, then the built-in canvas.
//! A canvas that runs on the host has its script here and its pictures from the host; the built-in canvas
//! shows whenever those don't come.

use std::fmt;

use anyhow::{Result, bail};
use glassdeck_package::{Board, PackageType, QualifiedId};
use glassdeck_proto::BUILT_IN_BACKGROUND;
pub use glassdeck_proto::RunsOn;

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

/// A background package, and where it's drawn.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Chosen {
    pub name: BackgroundName,
    pub runs_on: RunsOn,
}

/// The background the user chose for when nothing streams: the built-in canvas, which is the default
/// and always on the keyboard, or a background package in the packages folder.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Selection {
    BuiltIn,
    File(Chosen),
}

/// How the keyboard remembers that the host draws the chosen canvas: on the line after its id.
const ON_HOST: &str = "host";

impl Selection {
    /// A background's id, and where it runs. The built-in canvas always runs on the keyboard.
    pub fn parse(name: &str, runs_on: RunsOn) -> Result<Self> {
        match name {
            BUILT_IN_BACKGROUND => Ok(Self::BuiltIn),
            file => Ok(Self::File(Chosen { name: BackgroundName::parse(file)?, runs_on })),
        }
    }

    /// As `remembered` wrote it.
    pub fn read_remembered(text: &str) -> Result<Self> {
        let mut lines = text.lines();
        let name = lines.next().unwrap_or_default().trim();
        let runs_on = match lines.next().map(str::trim) {
            None => RunsOn::Keyboard,
            Some(ON_HOST) => RunsOn::Host,
            Some(other) => bail!("the remembered background runs on {other:?}, which isn't a place"),
        };
        Self::parse(name, runs_on)
    }

    /// The text the keyboard keeps: the id, then `host` on its own line for a canvas the host draws.
    pub fn remembered(&self) -> String {
        match self {
            Self::BuiltIn => BUILT_IN_BACKGROUND.to_owned(),
            Self::File(Chosen { name, runs_on: RunsOn::Keyboard }) => name.to_string(),
            Self::File(Chosen { name, runs_on: RunsOn::Host }) => format!("{name}\n{ON_HOST}"),
        }
    }

    /// The file to come back to after a stream or an install; none means the built-in canvas.
    fn chosen(&self) -> Option<Chosen> {
        match self {
            Self::BuiltIn => None,
            Self::File(chosen) => Some(chosen.clone()),
        }
    }
}

impl fmt::Display for Selection {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::BuiltIn => f.write_str(BUILT_IN_BACKGROUND),
            Self::File(Chosen { name, runs_on: RunsOn::Keyboard }) => write!(f, "{name}"),
            Self::File(Chosen { name, runs_on: RunsOn::Host }) => write!(f, "{name}, drawn on the host"),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Screen {
    /// The built-in canvas: chosen, or shown because nothing else can be. `recent` is a background that
    /// stopped on its own; it's retried when a stream ends.
    BuiltIn { recent: Option<Chosen> },
    /// A PC stream; `recent` comes back when it ends.
    Stream { recent: Option<Chosen> },
    /// A background playing on the keyboard itself.
    Local(BackgroundName),
    /// A canvas the host draws. Its script runs here; `drawing` says whether the host's pictures are
    /// coming, and the built-in canvas shows while they aren't.
    Host { background: BackgroundName, drawing: bool },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Event {
    StreamStarted,
    StreamEnded,
    /// The sender's connection closed; a stream it left open ends with it.
    SenderGone,
    BackgroundSelected(Selection),
    /// The background that owns the screen stopped by itself: it failed, or its renderer exited. For a
    /// canvas the host draws, that's its script.
    BackgroundStopped,
    /// The host's pictures of the background started coming, or came back.
    HostDrawing,
    /// They stopped: their stream ended, or none came for a while.
    HostStopped,
}

/// What's on screen is never stopped here: it stops once whatever replaces it has a picture up.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Effect {
    /// Start this background, to take over the screen once it has a picture.
    Start(BackgroundName),
    /// Start the script of this canvas, which the host draws, in place of any other.
    StartScript(BackgroundName),
    /// Stop the script of the canvas the host draws.
    StopScript,
    /// Start the built-in canvas, to take over the screen once it has a picture.
    ShowBuiltIn,
    /// Show the host's pictures of the background once one comes.
    ShowHost,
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
        match remembered.and_then(|selection| selection.chosen()) {
            Some(chosen) => play(chosen),
            None => (Self::BuiltIn { recent: None }, vec![Effect::ShowBuiltIn]),
        }
    }
}

/// Plays `chosen`: on the keyboard, or with its script here and the built-in canvas until the host's
/// pictures come.
fn play(Chosen { name, runs_on }: Chosen) -> (Screen, Vec<Effect>) {
    match runs_on {
        RunsOn::Keyboard => (Screen::Local(name.clone()), vec![Effect::Start(name)]),
        RunsOn::Host => (Screen::Host { background: name.clone(), drawing: false }, vec![Effect::StartScript(name), Effect::ShowBuiltIn]),
    }
}

/// Plays a newly chosen background, after remembering it and stopping what it replaces.
fn choose(chosen: Chosen, stopping: Vec<Effect>) -> (Screen, Vec<Effect>) {
    let (screen, starting) = play(chosen.clone());
    let effects = [vec![Effect::Remember(Selection::File(chosen))], stopping, starting].concat();
    (screen, effects)
}

/// Every change of screen owner goes through here; the test walks the full table.
pub fn step(screen: Screen, event: Event) -> Result<(Screen, Vec<Effect>), ScreenError> {
    use Effect::{Abandon, Remember, ShowBuiltIn, ShowHost, StopScript};
    use Screen::{BuiltIn, Host, Local, Stream};
    let on_keyboard = |name| Some(Chosen { name, runs_on: RunsOn::Keyboard });
    let on_host = |name| Some(Chosen { name, runs_on: RunsOn::Host });
    Ok(match (screen, event) {
        (BuiltIn { recent }, Event::StreamStarted) => (Stream { recent }, vec![Abandon]),
        (Local(background), Event::StreamStarted) => (Stream { recent: on_keyboard(background) }, vec![Abandon]),
        (Host { background, .. }, Event::StreamStarted) => (Stream { recent: on_host(background) }, vec![Abandon, StopScript]),
        (stream @ Stream { .. }, Event::StreamStarted) => (stream, vec![]),

        (Stream { recent: Some(chosen) }, Event::StreamEnded | Event::SenderGone) => play(chosen),
        (Stream { recent: None }, Event::StreamEnded | Event::SenderGone) => (BuiltIn { recent: None }, vec![ShowBuiltIn]),
        (BuiltIn { .. } | Local(_) | Host { .. }, Event::StreamEnded) => return Err(ScreenError::NoStreamToEnd),
        (screen @ (BuiltIn { .. } | Local(_) | Host { .. }), Event::SenderGone) => (screen, vec![]),

        (Local(running), Event::BackgroundSelected(Selection::File(Chosen { name, runs_on: RunsOn::Keyboard }))) if running == name => {
            (Local(running), vec![])
        }
        (Host { background, drawing }, Event::BackgroundSelected(Selection::File(Chosen { name, runs_on: RunsOn::Host }))) if background == name => {
            (Host { background, drawing }, vec![])
        }
        (BuiltIn { .. } | Local(_), Event::BackgroundSelected(Selection::File(chosen))) => choose(chosen, vec![]),
        (Host { .. }, Event::BackgroundSelected(Selection::File(chosen))) => choose(chosen, vec![StopScript]),
        (BuiltIn { .. }, Event::BackgroundSelected(Selection::BuiltIn)) => (BuiltIn { recent: None }, vec![Remember(Selection::BuiltIn)]),
        (Local(_), Event::BackgroundSelected(Selection::BuiltIn)) => (BuiltIn { recent: None }, vec![Remember(Selection::BuiltIn), ShowBuiltIn]),
        (Host { .. }, Event::BackgroundSelected(Selection::BuiltIn)) => {
            (BuiltIn { recent: None }, vec![Remember(Selection::BuiltIn), StopScript, ShowBuiltIn])
        }
        (Stream { .. }, Event::BackgroundSelected(selection)) => (Stream { recent: selection.chosen() }, vec![Remember(selection)]),

        (Local(background), Event::BackgroundStopped) => (BuiltIn { recent: on_keyboard(background) }, vec![ShowBuiltIn]),
        (Host { background, .. }, Event::BackgroundStopped) => (BuiltIn { recent: on_host(background) }, vec![ShowBuiltIn]),
        (BuiltIn { .. } | Stream { .. }, Event::BackgroundStopped) => return Err(ScreenError::NoBackgroundRunning),

        (Host { background, drawing: false }, Event::HostDrawing) => (Host { background, drawing: true }, vec![ShowHost]),
        (Host { background, drawing: true }, Event::HostStopped) => (Host { background, drawing: false }, vec![ShowBuiltIn]),
        // Pictures nothing waits for: the screen shows something else.
        (screen, Event::HostDrawing | Event::HostStopped) => (screen, vec![]),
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
        use Effect::{Abandon, Remember, ShowBuiltIn, ShowHost, Start, StartScript, StopScript};
        use Event::{BackgroundSelected, BackgroundStopped, HostDrawing, HostStopped, SenderGone, StreamEnded, StreamStarted};
        use ScreenError::{NoBackgroundRunning, NoStreamToEnd};
        let (a, b, c) = (background("background.local.a.one"), background("background.local.b.two"), background("background.local.c.three"));
        let here = |name: &BackgroundName| Chosen { name: name.clone(), runs_on: RunsOn::Keyboard };
        let there = |name: &BackgroundName| Chosen { name: name.clone(), runs_on: RunsOn::Host };
        let built_in = Screen::BuiltIn { recent: None };
        let built_in_after_a = Screen::BuiltIn { recent: Some(here(&a)) };
        let built_in_after_c = Screen::BuiltIn { recent: Some(there(&c)) };
        let stream = Screen::Stream { recent: None };
        let stream_over_a = Screen::Stream { recent: Some(here(&a)) };
        let stream_over_c = Screen::Stream { recent: Some(there(&c)) };
        let local_a = Screen::Local(a.clone());
        let local_b = Screen::Local(b.clone());
        let host_c = Screen::Host { background: c.clone(), drawing: false };
        let host_c_drawing = Screen::Host { background: c.clone(), drawing: true };
        let select = |chosen: Chosen| BackgroundSelected(Selection::File(chosen));
        let select_built_in = || BackgroundSelected(Selection::BuiltIn);
        let remember = |chosen: Chosen| Remember(Selection::File(chosen));
        let table: Vec<Row> = vec![
            (built_in.clone(), StreamStarted, Ok((stream.clone(), vec![Abandon]))),
            (built_in_after_a.clone(), StreamStarted, Ok((stream_over_a.clone(), vec![Abandon]))),
            (local_a.clone(), StreamStarted, Ok((stream_over_a.clone(), vec![Abandon]))),
            (host_c.clone(), StreamStarted, Ok((stream_over_c.clone(), vec![Abandon, StopScript]))),
            (host_c_drawing.clone(), StreamStarted, Ok((stream_over_c.clone(), vec![Abandon, StopScript]))),
            (stream.clone(), StreamStarted, Ok((stream.clone(), vec![]))),
            (stream_over_a.clone(), StreamEnded, Ok((local_a.clone(), vec![Start(a.clone())]))),
            (stream_over_c.clone(), StreamEnded, Ok((host_c.clone(), vec![StartScript(c.clone()), ShowBuiltIn]))),
            (stream.clone(), StreamEnded, Ok((built_in.clone(), vec![ShowBuiltIn]))),
            (built_in.clone(), StreamEnded, Err(NoStreamToEnd)),
            (local_a.clone(), StreamEnded, Err(NoStreamToEnd)),
            (host_c.clone(), StreamEnded, Err(NoStreamToEnd)),
            (stream_over_a.clone(), SenderGone, Ok((local_a.clone(), vec![Start(a.clone())]))),
            (stream_over_c.clone(), SenderGone, Ok((host_c.clone(), vec![StartScript(c.clone()), ShowBuiltIn]))),
            (stream.clone(), SenderGone, Ok((built_in.clone(), vec![ShowBuiltIn]))),
            (built_in_after_a.clone(), SenderGone, Ok((built_in_after_a.clone(), vec![]))),
            (local_a.clone(), SenderGone, Ok((local_a.clone(), vec![]))),
            (host_c_drawing.clone(), SenderGone, Ok((host_c_drawing.clone(), vec![]))),
            (built_in.clone(), select(here(&b)), Ok((local_b.clone(), vec![remember(here(&b)), Start(b.clone())]))),
            (built_in_after_a.clone(), select(here(&b)), Ok((local_b.clone(), vec![remember(here(&b)), Start(b.clone())]))),
            (local_a.clone(), select(here(&b)), Ok((local_b.clone(), vec![remember(here(&b)), Start(b.clone())]))),
            (local_b.clone(), select(here(&b)), Ok((local_b.clone(), vec![]))),
            (built_in.clone(), select(there(&c)), Ok((host_c.clone(), vec![remember(there(&c)), StartScript(c.clone()), ShowBuiltIn]))),
            (local_a.clone(), select(there(&a)), Ok((Screen::Host { background: a.clone(), drawing: false }, vec![remember(there(&a)), StartScript(a.clone()), ShowBuiltIn]))),
            (host_c_drawing.clone(), select(there(&c)), Ok((host_c_drawing.clone(), vec![]))),
            (host_c.clone(), select(there(&c)), Ok((host_c.clone(), vec![]))),
            (host_c_drawing.clone(), select(there(&b)), Ok((Screen::Host { background: b.clone(), drawing: false }, vec![remember(there(&b)), StopScript, StartScript(b.clone()), ShowBuiltIn]))),
            (host_c_drawing.clone(), select(here(&c)), Ok((Screen::Local(c.clone()), vec![remember(here(&c)), StopScript, Start(c.clone())]))),
            (stream_over_a.clone(), select(here(&b)), Ok((Screen::Stream { recent: Some(here(&b)) }, vec![remember(here(&b))]))),
            (stream_over_a.clone(), select(there(&c)), Ok((stream_over_c.clone(), vec![remember(there(&c))]))),
            (built_in_after_a.clone(), select_built_in(), Ok((built_in.clone(), vec![Remember(Selection::BuiltIn)]))),
            (local_a.clone(), select_built_in(), Ok((built_in.clone(), vec![Remember(Selection::BuiltIn), ShowBuiltIn]))),
            (host_c_drawing.clone(), select_built_in(), Ok((built_in.clone(), vec![Remember(Selection::BuiltIn), StopScript, ShowBuiltIn]))),
            (stream_over_a.clone(), select_built_in(), Ok((stream.clone(), vec![Remember(Selection::BuiltIn)]))),
            (local_a.clone(), BackgroundStopped, Ok((built_in_after_a.clone(), vec![ShowBuiltIn]))),
            (host_c_drawing.clone(), BackgroundStopped, Ok((built_in_after_c.clone(), vec![ShowBuiltIn]))),
            (built_in.clone(), BackgroundStopped, Err(NoBackgroundRunning)),
            (stream.clone(), BackgroundStopped, Err(NoBackgroundRunning)),
            (host_c.clone(), HostDrawing, Ok((host_c_drawing.clone(), vec![ShowHost]))),
            (host_c_drawing.clone(), HostDrawing, Ok((host_c_drawing.clone(), vec![]))),
            (host_c_drawing.clone(), HostStopped, Ok((host_c.clone(), vec![ShowBuiltIn]))),
            (host_c.clone(), HostStopped, Ok((host_c.clone(), vec![]))),
            (built_in_after_c.clone(), HostDrawing, Ok((built_in_after_c.clone(), vec![]))),
            (local_a.clone(), HostDrawing, Ok((local_a.clone(), vec![]))),
            (stream_over_c.clone(), HostDrawing, Ok((stream_over_c.clone(), vec![]))),
            (local_a.clone(), HostStopped, Ok((local_a.clone(), vec![]))),
        ];
        for (from, event, expected) in table {
            assert_eq!(step(from.clone(), event.clone()), expected, "from {from:?} on {event:?}");
        }
    }

    #[test]
    fn boots_into_the_remembered_background_or_the_built_in_canvas() {
        let (a, c) = (background("background.local.a.one"), background("background.local.c.three"));
        let chosen = |name: &BackgroundName, runs_on| Some(Selection::File(Chosen { name: name.clone(), runs_on }));
        assert_eq!(Screen::at_boot(chosen(&a, RunsOn::Keyboard)), (Screen::Local(a.clone()), vec![Effect::Start(a)]));
        assert_eq!(
            Screen::at_boot(chosen(&c, RunsOn::Host)),
            (Screen::Host { background: c.clone(), drawing: false }, vec![Effect::StartScript(c), Effect::ShowBuiltIn])
        );
        assert_eq!(Screen::at_boot(Some(Selection::BuiltIn)), (Screen::BuiltIn { recent: None }, vec![Effect::ShowBuiltIn]));
        assert_eq!(Screen::at_boot(None), (Screen::BuiltIn { recent: None }, vec![Effect::ShowBuiltIn]));
    }

    #[test]
    fn the_remembered_choice_says_where_a_canvas_runs() {
        for selection in [
            Selection::BuiltIn,
            Selection::File(Chosen { name: background("background.local.a.one"), runs_on: RunsOn::Keyboard }),
            Selection::File(Chosen { name: background("background.local.c.three"), runs_on: RunsOn::Host }),
        ] {
            assert_eq!(Selection::read_remembered(&selection.remembered()).unwrap(), selection);
        }
        assert_eq!(Selection::read_remembered("background.local.a.one\n").unwrap(), Selection::parse("background.local.a.one", RunsOn::Keyboard).unwrap());
        assert!(Selection::read_remembered("background.local.a.one\nthe moon").is_err());
        assert_eq!(Selection::parse(BUILT_IN_BACKGROUND, RunsOn::Host).unwrap(), Selection::BuiltIn, "the built-in canvas always runs here");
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
