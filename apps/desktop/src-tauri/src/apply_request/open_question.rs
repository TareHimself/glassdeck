//! The one question an AI has open in the app, and who waits for the user's answer.

use std::collections::BTreeMap;
use std::fmt;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use anyhow::{Context, Result, bail};
use glassdeck_mcp::ApplyRequest;
use serde::{Deserialize, Serialize};
use specta::Type;

use super::proposal::{SetupChange, Proposal};

/// AI programs give up on a tool after a minute or so.
const WAIT: Duration = Duration::from_secs(50);
/// How long an answer waits for the AI that stopped waiting for it. After that, asking the same asks the user.
const KEPT_FOR: Duration = Duration::from_mins(5);

/// Why it isn't applied. The AI hears `Display`, and the dialog has its own words.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ApplyFailure {
    /// `shown` is what the page tells the user
    Refused { shown: String },
    /// The library has changed, so that it can't be applied any more
    CantApplyNow { why: String },
    WindowReloaded,
}

impl fmt::Display for ApplyFailure {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Refused { shown: why } | Self::CantApplyNow { why } => f.write_str(why),
            Self::WindowReloaded => f.write_str("Glassdeck's window reloaded while this was being applied, so it may be on the keyboard already."),
        }
    }
}

/// What the dialog asks. Another change to ask about is another question, with a higher id.
#[derive(Clone, Debug, Serialize, Type, tauri_specta::Event)]
pub struct ApplyQuestion {
    pub id: u32,
    pub change: SetupChange,
    pub stage: Stage,
}

/// How far the user is with it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum Stage {
    /// `changed`: the library changed since the AI asked, so the change isn't the one that was shown first.
    Asking { changed: bool },
    Applying,
    Failed { why: ApplyFailure },
}

/// What the user did in the dialog.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Type)]
#[serde(tag = "pressed", rename_all = "snake_case")]
pub enum Pressed {
    Apply,
    /// Applying is done
    Applied,
    ApplyFailed { why: ApplyFailure },
    /// Not now, Escape or the X
    Close,
    ShowInOverview,
}

/// What the AI hears.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Outcome {
    Applied,
    No,
    ShownInOverview,
    Failed { why: ApplyFailure },
}

/// | State    | Apply    | Applied | ApplyFailed | Close  | ShowInOverview | PageLoaded | LibraryChanged |
/// |----------|----------|---------|-------------|--------|----------------|------------|----------------|
/// | Closed   |          |         |             |        |                |            |                |
/// | Asking   | Applying |         |             | No     | Shown          | Asking     | Asking         |
/// | Applying |          | Applied | Failed      |        |                | Failed     |                |
/// | Failed   | Applying |         |             | Failed | Shown          | Failed     | Asking         |
///
/// An empty one is refused. Close, ShowInOverview and Applied close it with that outcome.
#[derive(Debug)]
enum State {
    Closed { unheard: Option<Unheard> },
    Asking { question: Question, changed: bool },
    /// A page that loads again meanwhile can't tell how that ends.
    Applying(Question),
    /// The dialog says why, and stays open.
    Failed(Question, ApplyFailure),
}

/// What moves it on.
#[derive(Debug)]
enum Event {
    Pressed(Pressed),
    PageLoaded,
    LibraryChanged { id: u32, listed: Box<Listed> },
}

#[derive(Debug)]
struct Question {
    id: u32,
    asked: ApplyRequest,
    listed: Listed,
    waiting: Vec<Sender<Outcome>>,
}

/// What the dialog lists, with the version of everything that would be applied.
#[derive(Debug)]
struct Listed {
    change: SetupChange,
    versions: BTreeMap<String, String>,
}

/// An answer that nobody waited for any more.
#[derive(Debug)]
struct Unheard {
    asked: ApplyRequest,
    versions: BTreeMap<String, String>,
    outcome: Outcome,
    since: Instant,
}

enum Next {
    Open(State),
    Close(Question, Outcome),
    Refused(State),
}

fn step(state: State, event: Event) -> Next {
    match (state, event) {
        (State::Asking { question, .. } | State::Failed(question, _), Event::Pressed(Pressed::Apply)) => Next::Open(State::Applying(question)),
        (State::Applying(question), Event::Pressed(Pressed::Applied)) => Next::Close(question, Outcome::Applied),
        (State::Applying(question), Event::Pressed(Pressed::ApplyFailed { why })) => Next::Open(State::Failed(question, why)),
        (State::Asking { question, .. }, Event::Pressed(Pressed::Close)) => Next::Close(question, Outcome::No),
        (State::Failed(question, why), Event::Pressed(Pressed::Close)) => Next::Close(question, Outcome::Failed { why }),
        (State::Asking { question, .. } | State::Failed(question, _), Event::Pressed(Pressed::ShowInOverview)) => Next::Close(question, Outcome::ShownInOverview),
        (State::Applying(question), Event::PageLoaded) => Next::Open(State::Failed(question, ApplyFailure::WindowReloaded)),
        (same @ (State::Asking { .. } | State::Failed(..)), Event::PageLoaded) => Next::Open(same),
        (State::Asking { question, .. } | State::Failed(question, _), Event::LibraryChanged { id, listed }) => Next::Open(State::Asking { question: Question { id, listed: *listed, ..question }, changed: true }),
        (state, _) => Next::Refused(state),
    }
}

impl State {
    fn question(&self) -> Option<&Question> {
        match self {
            Self::Closed { .. } => None,
            Self::Asking { question, .. } | Self::Applying(question) | Self::Failed(question, _) => Some(question),
        }
    }

    fn question_mut(&mut self) -> Option<&mut Question> {
        match self {
            Self::Closed { .. } => None,
            Self::Asking { question, .. } | Self::Applying(question) | Self::Failed(question, _) => Some(question),
        }
    }

    fn shown(&self) -> Option<ApplyQuestion> {
        let (question, stage) = match self {
            Self::Closed { .. } => return None,
            Self::Asking { question, changed } => (question, Stage::Asking { changed: *changed }),
            Self::Applying(question) => (question, Stage::Applying),
            Self::Failed(question, why) => (question, Stage::Failed { why: why.clone() }),
        };
        Some(ApplyQuestion { id: question.id, change: question.listed.change.clone(), stage })
    }

    /// Goes on with `event`, or stays as it is and fails if it can't take that now.
    fn take(&mut self, event: Event) -> Result<()> {
        let refused = format!("the question can't take {event:?} now");
        match step(std::mem::replace(self, Self::Closed { unheard: None }), event) {
            Next::Open(next) => *self = next,
            Next::Close(question, outcome) => *self = Self::Closed { unheard: tell(question, outcome) },
            Next::Refused(same) => {
                *self = same;
                bail!(refused);
            }
        }
        Ok(())
    }
}

/// What asking finds.
pub enum Asked {
    AlreadyOpen(Receiver<Outcome>),
    Another,
    Closed,
}

pub struct OpenQuestion {
    state: Mutex<State>,
    opened: AtomicU32,
    asking: Mutex<()>,
    wait: Duration,
}

impl Default for OpenQuestion {
    fn default() -> Self {
        Self::waiting_for(WAIT)
    }
}

impl OpenQuestion {
    pub fn waiting_for(wait: Duration) -> Self {
        Self { state: Mutex::new(State::Closed { unheard: None }), opened: AtomicU32::new(0), asking: Mutex::new(()), wait }
    }

    /// Held from looking for an open question until it's open, so there's never a second one.
    pub fn start_asking(&self) -> MutexGuard<'_, ()> {
        self.asking.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub fn ask(&self, asked: &ApplyRequest) -> Asked {
        let mut state = self.lock();
        let Some(question) = state.question_mut() else { return Asked::Closed };
        if question.asked != *asked {
            return Asked::Another;
        }
        let (sender, waiting) = channel();
        question.waiting.push(sender);
        Asked::AlreadyOpen(waiting)
    }

    /// The answer to the same question, if the AI had stopped waiting for it. It's told once.
    pub fn take_unheard(&self, asked: &ApplyRequest, proposal: &Proposal) -> Option<Outcome> {
        let State::Closed { unheard } = &mut *self.lock() else { return None };
        let same = |answer: &mut Unheard| answer.asked == *asked && answer.versions == proposal.versions && answer.since.elapsed() < KEPT_FOR;
        unheard.take_if(same).map(|answer| answer.outcome)
    }

    /// Nothing if another was opened first.
    pub fn open(&self, asked: &ApplyRequest, Proposal { change, versions, .. }: Proposal) -> Option<(ApplyQuestion, Receiver<Outcome>)> {
        let mut state = self.lock();
        if state.question().is_some() {
            return None;
        }
        let (sender, waiting) = channel();
        let question = Question { id: self.next_id(), asked: asked.clone(), listed: Listed { change, versions }, waiting: vec![sender] };
        *state = State::Asking { question, changed: false };
        Some((state.shown()?, waiting))
    }

    /// The answer, or nothing if the user takes longer than an AI waits, which it does since `asked_at`.
    pub fn wait(&self, waiting: Receiver<Outcome>, asked_at: Instant) -> Option<Outcome> {
        if let Ok(outcome) = waiting.recv_timeout(self.wait.saturating_sub(asked_at.elapsed())) {
            return Some(outcome);
        }
        self.stop_waiting(waiting)
    }

    /// The answer, if it's there already. Until `waiting` is dropped it counts as waiting, so an answer is
    /// either heard here or kept as unheard.
    pub fn stop_waiting(&self, waiting: Receiver<Outcome>) -> Option<Outcome> {
        let _state = self.lock();
        let late = waiting.try_recv().ok();
        drop(waiting);
        late
    }

    pub fn shown(&self) -> Option<ApplyQuestion> {
        self.lock().shown()
    }

    /// What the AI asked in the question that is open, if it's `id`.
    pub fn asked(&self, id: u32) -> Option<ApplyRequest> {
        self.lock().question().filter(|question| question.id == id).map(|question| question.asked.clone())
    }

    /// Whether the question `id` lists what would be applied now. If not, one that does takes its place.
    pub fn is_current(&self, id: u32, proposal: Proposal) -> Result<bool> {
        self.is_current_in(&mut self.lock(), id, proposal)
    }

    /// The same for the question that an AI asks again. The user can have answered or accepted it by now, and
    /// then it stays as it is.
    pub fn renew(&self, asked: &ApplyRequest, proposal: Proposal) {
        let mut state = self.lock();
        let open = match &*state {
            State::Asking { question, .. } | State::Failed(question, _) if question.asked == *asked => question.id,
            _ => return,
        };
        if let Err(e) = self.is_current_in(&mut state, open, proposal) {
            eprintln!("error: showing what an AI asks once more: {e:#}");
        }
    }

    fn is_current_in(&self, state: &mut State, id: u32, Proposal { change, versions, .. }: Proposal) -> Result<bool> {
        let listed = &open_as(state, id)?.listed;
        // With nothing left to change, what it lists has been applied already, and applying it again is fine.
        if listed.versions == versions || change.sections.is_empty() {
            return Ok(true);
        }
        state.take(Event::LibraryChanged { id: self.next_id(), listed: Box::new(Listed { change, versions }) })?;
        Ok(false)
    }

    /// Fails for a question that isn't open any more, and for a button that isn't there now.
    pub fn press(&self, id: u32, pressed: Pressed) -> Result<()> {
        let mut state = self.lock();
        open_as(&state, id)?;
        state.take(Event::Pressed(pressed))
    }

    /// A new page shows the open question, if there is one.
    pub fn page_loaded(&self) -> Option<ApplyQuestion> {
        let mut state = self.lock();
        state.question()?;
        if let Err(e) = state.take(Event::PageLoaded) {
            eprintln!("error: showing what an AI asks in a new page: {e:#}");
        }
        state.shown()
    }

    fn next_id(&self) -> u32 {
        self.opened.fetch_add(1, Ordering::Relaxed)
    }

    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

fn open_as(state: &State, id: u32) -> Result<&Question> {
    state.question().filter(|question| question.id == id).with_context(|| format!("the question {id} isn't open any more"))
}

/// Tells every AI that waits. The answer is returned if there was none.
fn tell(Question { asked, listed: Listed { versions, .. }, waiting, .. }: Question, outcome: Outcome) -> Option<Unheard> {
    let heard = waiting.iter().filter(|waiting| waiting.send(outcome.clone()).is_ok()).count();
    (heard == 0).then(|| Unheard { asked, versions, outcome, since: Instant::now() })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn question() -> Question {
        let wanted = serde_json::from_value(serde_json::json!({ "format": 1, "background": { "package": "b", "options": {} } })).unwrap();
        let change = SetupChange { wanted, parts: Vec::new(), sections: Vec::new() };
        Question { id: 0, asked: ApplyRequest::default(), listed: Listed { change, versions: BTreeMap::new() }, waiting: Vec::new() }
    }

    fn name(next: &Next) -> &'static str {
        match next {
            Next::Open(State::Applying(_)) => "applying",
            Next::Open(State::Failed(..)) => "failed",
            Next::Open(State::Asking { changed, .. }) => if *changed { "asking anew" } else { "asking" },
            Next::Open(State::Closed { .. }) => "closed",
            Next::Close(_, Outcome::Applied) => "told applied",
            Next::Close(_, Outcome::No) => "told no",
            Next::Close(_, Outcome::ShownInOverview) => "told shown",
            Next::Close(_, Outcome::Failed { .. }) => "told failed",
            Next::Refused(_) => "refused",
        }
    }

    const STATES: [fn() -> State; 4] = [
        || State::Closed { unheard: None },
        || State::Asking { question: question(), changed: false },
        || State::Applying(question()),
        || State::Failed(question(), ApplyFailure::Refused { shown: "no keyboard".to_owned() }),
    ];

    #[test]
    fn walks_the_whole_table() {
        let table = [
            ["refused"; 7],
            ["applying", "refused", "refused", "told no", "told shown", "asking", "asking anew"],
            ["refused", "told applied", "failed", "refused", "refused", "failed", "refused"],
            ["applying", "refused", "refused", "told failed", "told shown", "failed", "asking anew"],
        ];
        for (state, expected) in STATES.into_iter().zip(table) {
            let presses = [Pressed::Apply, Pressed::Applied, Pressed::ApplyFailed { why: ApplyFailure::Refused { shown: "no keyboard".to_owned() } }, Pressed::Close, Pressed::ShowInOverview];
            let library = Event::LibraryChanged { id: 1, listed: Box::new(question().listed) };
            for (event, expected) in presses.into_iter().map(Event::Pressed).chain([Event::PageLoaded, library]).zip(expected) {
                let doing = format!("{:?} on {event:?}", state());
                assert_eq!(name(&step(state(), event)), expected, "{doing}");
            }
        }
    }

    #[test]
    fn a_page_that_loads_can_always_close_the_question() {
        for state in STATES.into_iter().skip(1) {
            let Next::Open(shown) = step(state(), Event::PageLoaded) else { panic!("{:?} closed", state()) };
            assert!(matches!(step(shown, Event::Pressed(Pressed::Close)), Next::Close(..)), "{:?}", state());
        }
    }
}
