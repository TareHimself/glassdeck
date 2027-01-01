//! `ask_to_apply`: an AI asks the user, in the app, to put something on the keyboard. Only the user's
//! click applies it.

mod changes;
mod open_question;
mod proposal;

use std::sync::mpsc::Receiver;
use std::time::Instant;

use anyhow::{Context, Result, bail};
use glassdeck_api::KeyboardLink;
use glassdeck_mcp::{Answer, ApplyAnswer, ApplyRequest};
use serde::Serialize;
use specta::Type;

pub use open_question::{ApplyFailure, ApplyQuestion, OpenQuestion, Pressed};
#[cfg(test)]
pub use open_question::Stage;

use crate::check::Folders;
use crate::projects::RunningApp;
use crate::logged::logged;
use open_question::{Asked, Outcome};
use proposal::Proposal;

/// Waits for the user's answer, for as long as an AI does. That includes the time to build what it asks for.
pub fn ask_to_apply(asked: &ApplyRequest, folders: &Folders, app: &dyn RunningApp) -> Result<ApplyAnswer> {
    let asked_at = Instant::now();
    let question = app.open_question();
    match ask_the_user(asked, folders, app)? {
        Turn::Over(answer) => Ok(answer),
        Turn::Users { waiting, notes } => Ok(ApplyAnswer { notes, ..question.wait(waiting, asked_at).map_or_else(not_yet, |outcome| told(outcome, app)) }),
    }
}

/// Whether the AI has its answer, or the user is asked.
enum Turn {
    Over(ApplyAnswer),
    Users { waiting: Receiver<Outcome>, notes: Vec<String> },
}

fn ask_the_user(asked: &ApplyRequest, folders: &Folders, app: &dyn RunningApp) -> Result<Turn> {
    let question = app.open_question();
    // Asked before waiting for the turn too, so an answer meanwhile is for this AI as well.
    let (mut found, mut turn) = (question.ask(asked), None);
    if matches!(found, Asked::Closed) {
        turn = Some(question.start_asking());
        found = question.ask(asked);
    }
    match found {
        Asked::AlreadyOpen(waiting) => {
            drop(turn);
            return show_again(asked, waiting, folders, app);
        }
        Asked::Another => bail!(ANOTHER),
        Asked::Closed => {}
    }
    app.check_can_apply()?;
    let proposal = Proposal::find(asked, folders, app)?;
    if let Some(outcome) = question.take_unheard(asked, &proposal) {
        return Ok(Turn::Over(told(outcome, app)));
    }
    let notes = proposal.notes.clone();
    if proposal.change.sections.is_empty() {
        let explanation = match why_not_on_keyboard(app) {
            None => "All of this is already on the keyboard, so the user wasn't asked.".to_owned(),
            Some(why) => format!("The user already applied all of this, so they weren't asked. {why}"),
        };
        return Ok(Turn::Over(ApplyAnswer { answer: Answer::NothingToChange, explanation, notes }));
    }
    app.build(&proposal.change.wanted, &proposal.packages())?;
    let Some((shown, waiting)) = question.open(asked, proposal) else { bail!(ANOTHER) };
    app.show_question(&shown);
    Ok(Turn::Users { waiting, notes })
}

/// Brings the open question to the front, with what the library has now. The user can answer it meanwhile,
/// and that counts whatever is wrong with the library by then.
fn show_again(asked: &ApplyRequest, waiting: Receiver<Outcome>, folders: &Folders, app: &dyn RunningApp) -> Result<Turn> {
    let question = app.open_question();
    let found = Proposal::find(asked, folders, app).and_then(|proposal| {
        app.build(&proposal.change.wanted, &proposal.packages())?;
        Ok(proposal)
    });
    match found {
        Ok(proposal) => question.renew(asked, proposal),
        Err(e) => return question.stop_waiting(waiting).map(|outcome| Turn::Over(told(outcome, app))).ok_or(e),
    }
    if let Some(shown) = question.shown() {
        app.show_question(&shown);
    }
    Ok(Turn::Users { waiting, notes: Vec::new() })
}

/// What the open question `id` would apply now.
fn find_again(id: u32, folders: &Folders, app: &dyn RunningApp) -> Result<Proposal> {
    let asked = app.open_question().asked(id).with_context(|| format!("the question {id} isn't open any more"))?;
    Proposal::find(&asked, folders, app)
}

/// What became of a button the user pressed.
#[derive(Debug, Serialize, Type)]
pub struct PressAnswer {
    /// False if that button couldn't be pressed now, or the dialog has to show something else first
    pub taken: bool,
    /// The question as the dialog shows it from now on. None closes it.
    pub open: Option<ApplyQuestion>,
}

/// What the user pressed in the dialog of the question `id`. An Apply that is taken is the page's to carry
/// out, and it presses `Applied` or `ApplyFailed` after that.
pub fn press(id: u32, pressed: Pressed, folders: impl FnOnce() -> Result<Folders>, app: &dyn RunningApp) -> PressAnswer {
    let question = app.open_question();
    let taken = match pressed {
        Pressed::Apply => press_apply(id, folders, app),
        other => question.press(id, other).map(|()| true),
    };
    let taken = taken.unwrap_or_else(|e| {
        eprintln!("error: answering an AI's request to apply: {e:#}");
        false
    });
    PressAnswer { taken, open: question.shown() }
}

/// Whether to apply it. Not if the library changed, or if it can't be applied any more: the dialog says so.
fn press_apply(id: u32, folders: impl FnOnce() -> Result<Folders>, app: &dyn RunningApp) -> Result<bool> {
    let question = app.open_question();
    match folders().and_then(|folders| question.is_current(id, find_again(id, &folders, app)?)) {
        Ok(true) => question.press(id, Pressed::Apply).map(|()| true),
        Ok(false) => Ok(false),
        Err(e) => {
            question.press(id, Pressed::Apply)?;
            question.press(id, Pressed::ApplyFailed { why: logged("applying an AI's request", &e, ApplyFailure::CantApplyNow { why: for_the_user(&e) }) })?;
            Ok(false)
        }
    }
}

/// An error's next lines say what an AI can do about it.
fn for_the_user(error: &anyhow::Error) -> String {
    format!("{error:#}").lines().next().unwrap_or_default().to_owned()
}

const ANOTHER: &str = "Glassdeck is already asking the user something else. Ask again after they answer";

/// What is applied while the keyboard can't get it is saved, and goes on it later.
fn why_not_on_keyboard(app: &dyn RunningApp) -> Option<String> {
    match app.keyboard_link() {
        Ok(KeyboardLink::Connected) => None,
        Ok(KeyboardLink::Unreachable) => Some("No keyboard is connected. The changes go on the keyboard when one connects.".to_owned()),
        Ok(KeyboardLink::Incompatible { .. }) => Some("The keyboard and the PC have different versions of Glassdeck. The changes go on the keyboard when both have the same version.".to_owned()),
        Err(e) => Some(format!("It may not be on the keyboard yet: {e:#}.")),
    }
}

fn told(outcome: Outcome, app: &dyn RunningApp) -> ApplyAnswer {
    let (answer, explanation) = match outcome {
        Outcome::Applied => match why_not_on_keyboard(app) {
            None => (Answer::Applied, "The user accepted, and it's on the keyboard.".to_owned()),
            Some(why) => (Answer::Saved, format!("The user accepted, and it's saved. {why}")),
        },
        Outcome::No => (Answer::No, "The user said no. Nothing changed.".to_owned()),
        Outcome::ShownInOverview => (Answer::ShownInOverview, "The user is looking at it in the Overview, where they can change it and apply it. It isn't applied yet, and `keyboard` says when it is.".to_owned()),
        Outcome::Failed { why } => (Answer::Failed, format!("The user accepted, but applying it failed: {why}")),
    };
    ApplyAnswer { answer, explanation, notes: Vec::new() }
}

fn not_yet() -> ApplyAnswer {
    let explanation = "The user hasn't answered yet, and Glassdeck is still asking. Nothing is applied. Make the same call again to keep waiting.".to_owned();
    ApplyAnswer { answer: Answer::NotYet, explanation, notes: Vec::new() }
}
