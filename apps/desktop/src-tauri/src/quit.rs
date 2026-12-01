//! Quitting the app, from its window or the tray. If it's busy, the window says what it's waiting for,
//! and it quits once that's done.

use std::sync::{Mutex, MutexGuard, PoisonError};

use serde::Serialize;
use specta::Type;
use tauri::{AppHandle, Manager};
use tauri_specta::Event as _;

use crate::tray;

/// What the app has to finish before it quits.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum Task {
    KeyboardUpdate,
    Backup,
    VideoConversion,
    Apply,
}

/// What the window shows about quitting.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Type, tauri_specta::Event)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum QuitState {
    /// Nothing
    Open,
    /// Each running task, so there can be several of one kind.
    Waiting { tasks: Vec<Task> },
    /// It didn't complete while the app waited, so the user decides whether to quit.
    Failed { task: Task },
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Phase {
    #[default]
    Open,
    Waiting,
    Failed(Task),
    Quitting,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Event {
    Started(Task),
    Completed(Task),
    Failed(Task),
    AskedToQuit,
    KeepOpen,
}

/// | Phase    | Asked to quit       | Completed           | Failed   | Keep open | Started  |
/// |----------|---------------------|---------------------|----------|-----------|----------|
/// | Open     | Waiting or Quitting | Open                | Open     | Open      | Open     |
/// | Waiting  | Waiting or Quitting | Waiting or Quitting | Failed   | Open      | Waiting  |
/// | Failed   | Waiting or Quitting | Failed              | Failed   | Open      | Failed   |
/// | Quitting | Quitting            | Quitting            | Quitting | Quitting  | Quitting |
///
/// Where there are two, it waits while it's `busy` after the event, and otherwise quits.
fn step(phase: Phase, event: Event, busy: bool) -> Phase {
    let wait_or_quit = if busy { Phase::Waiting } else { Phase::Quitting };
    match (phase, event) {
        (Phase::Quitting, _) => Phase::Quitting,
        (_, Event::AskedToQuit) => wait_or_quit,
        (_, Event::KeepOpen) => Phase::Open,
        (Phase::Waiting, Event::Completed(_)) => wait_or_quit,
        (Phase::Waiting, Event::Failed(task)) => Phase::Failed(task),
        (_, Event::Started(_) | Event::Completed(_) | Event::Failed(_)) => phase,
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct Tracker {
    running: Vec<Task>,
    phase: Phase,
}

impl Tracker {
    fn after(mut self, event: Event) -> Self {
        match event {
            Event::Started(task) => self.running.push(task),
            Event::Completed(task) | Event::Failed(task) => {
                if let Some(at) = self.running.iter().position(|&running| running == task) {
                    self.running.remove(at);
                }
            }
            Event::AskedToQuit | Event::KeepOpen => {}
        }
        self.running.sort_unstable();
        self.phase = step(self.phase, event, !self.running.is_empty());
        self
    }

    /// `None` as it quits, when the window keeps what it shows.
    fn shown(&self) -> Option<QuitState> {
        match self.phase {
            Phase::Open => Some(QuitState::Open),
            Phase::Waiting => Some(QuitState::Waiting { tasks: self.running.clone() }),
            Phase::Failed(task) => Some(QuitState::Failed { task }),
            Phase::Quitting => None,
        }
    }
}

#[derive(Default)]
pub struct Quit(Mutex<Tracker>);

impl Quit {
    pub fn state(&self) -> QuitState {
        self.lock().shown().unwrap_or(QuitState::Open)
    }

    /// Each change replaces the whole tracker, so it's still good if a thread panicked while it had the lock.
    fn lock(&self) -> MutexGuard<'_, Tracker> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// Keeps the app from quitting until it's dropped. That counts as a failure, unless it's `completed`.
pub struct Busy {
    app: AppHandle,
    task: Task,
    completed: bool,
}

impl Busy {
    pub fn start(app: &AppHandle, task: Task) -> Self {
        handle(app, Event::Started(task));
        Self { app: app.clone(), task, completed: false }
    }

    pub fn completed(mut self) {
        self.completed = true;
    }
}

impl Drop for Busy {
    fn drop(&mut self) {
        let ended = if self.completed { Event::Completed } else { Event::Failed };
        handle(&self.app, ended(self.task));
    }
}

/// Quits, once nothing is running. Until then, the window is shown, with what it's waiting for.
pub fn ask(app: &AppHandle) {
    handle(app, Event::AskedToQuit);
}

pub fn keep_open(app: &AppHandle) {
    handle(app, Event::KeepOpen);
}

fn handle(app: &AppHandle, event: Event) {
    let (before, after) = {
        let quit = app.state::<Quit>();
        let mut tracker = quit.lock();
        let before = std::mem::take(&mut *tracker);
        *tracker = before.clone().after(event);
        // Sent while it's locked, so an older state never follows a newer one.
        if let Some(shown) = tracker.shown().filter(|shown| before.shown().as_ref() != Some(shown))
            && let Err(e) = shown.emit(app)
        {
            eprintln!("emitting what quitting is waiting for: {e}");
        }
        (before.phase, tracker.phase)
    };
    // Not while it's locked, as these can wait for the main thread, which may be waiting for the lock.
    match after {
        Phase::Quitting if before != after => app.exit(0),
        Phase::Waiting if event == Event::AskedToQuit => tray::show(app),
        Phase::Failed(_) if before != after => tray::show(app),
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const FIRST: Task = Task::KeyboardUpdate;
    const OTHER: Task = Task::Backup;

    #[test]
    fn walks_the_whole_table() {
        use Phase::{Failed, Open, Quitting, Waiting};
        let events = [Event::AskedToQuit, Event::Completed(OTHER), Event::Failed(OTHER), Event::KeepOpen, Event::Started(OTHER)];
        let table = [
            (Open, true, [Waiting, Open, Open, Open, Open]),
            (Open, false, [Quitting, Open, Open, Open, Open]),
            (Waiting, true, [Waiting, Waiting, Failed(OTHER), Open, Waiting]),
            (Waiting, false, [Quitting, Quitting, Failed(OTHER), Open, Waiting]),
            (Failed(FIRST), true, [Waiting, Failed(FIRST), Failed(FIRST), Open, Failed(FIRST)]),
            (Failed(FIRST), false, [Quitting, Failed(FIRST), Failed(FIRST), Open, Failed(FIRST)]),
            (Quitting, true, [Quitting; 5]),
            (Quitting, false, [Quitting; 5]),
        ];
        for (phase, busy, expected) in table {
            for (event, expected) in events.into_iter().zip(expected) {
                assert_eq!(step(phase, event, busy), expected, "{phase:?} on {event:?}, busy: {busy}");
            }
        }
    }

    fn after(events: &[Event]) -> Tracker {
        events.iter().fold(Tracker::default(), |tracker, &event| tracker.after(event))
    }

    #[test]
    fn it_quits_once_every_task_has_completed() {
        let (video, update) = (Task::VideoConversion, Task::KeyboardUpdate);
        assert_eq!(after(&[Event::AskedToQuit]).phase, Phase::Quitting, "nothing is running");
        assert_eq!(after(&[Event::Started(video), Event::Failed(video), Event::AskedToQuit]).phase, Phase::Quitting, "it failed before it was asked to quit");

        let mut events = vec![Event::Started(video), Event::Started(update), Event::Started(video), Event::AskedToQuit];
        assert_eq!(after(&events).shown(), Some(QuitState::Waiting { tasks: vec![update, video, video] }));
        events.push(Event::Completed(video));
        assert_eq!(after(&events).shown(), Some(QuitState::Waiting { tasks: vec![update, video] }), "one of each is left");
        events.extend([Event::Started(Task::Apply), Event::Completed(update), Event::Completed(video)]);
        assert_eq!(after(&events).shown(), Some(QuitState::Waiting { tasks: vec![Task::Apply] }), "it waits for later ones too");
        events.push(Event::Completed(Task::Apply));
        assert_eq!((after(&events).phase, after(&events).shown()), (Phase::Quitting, None));
    }

    #[test]
    fn a_failure_waits_for_the_user_even_if_the_rest_complete() {
        let (backup, video) = (Task::Backup, Task::VideoConversion);
        let mut events = vec![Event::Started(backup), Event::Started(video), Event::AskedToQuit, Event::Failed(backup)];
        assert_eq!(after(&events).shown(), Some(QuitState::Failed { task: backup }));
        let quit_anyway = [&events[..], &[Event::AskedToQuit]].concat();
        assert_eq!(after(&quit_anyway).shown(), Some(QuitState::Waiting { tasks: vec![video] }), "the rest still have to complete");
        events.push(Event::Completed(video));
        assert_eq!(after(&events).phase, Phase::Failed(backup));
        assert_eq!(after(&[&events[..], &[Event::AskedToQuit]].concat()).phase, Phase::Quitting);
        assert_eq!(after(&[&events[..], &[Event::KeepOpen]].concat()).phase, Phase::Open);
    }

    #[test]
    fn keeping_it_open_means_it_doesnt_quit_when_the_task_completes() {
        let kept = after(&[Event::Started(FIRST), Event::AskedToQuit, Event::KeepOpen, Event::Completed(FIRST)]);
        assert_eq!(kept, Tracker::default());
    }
}
