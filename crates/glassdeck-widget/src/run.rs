//! A script that runs until something in it fails. Widgets, key sets and controllers all run as one.

use std::panic::{AssertUnwindSafe, catch_unwind};

use anyhow::{Result, anyhow};
use glassdeck_luau::{ScriptError, is_crash};

use crate::Installed;

/// Turns a panic into an error, so one script's doesn't stop the rest. After one, the script must never
/// run again. It can't catch a full stack or running out of memory.
pub(crate) fn contained<T>(act: impl FnOnce() -> Result<T>) -> Result<T> {
    catch_unwind(AssertUnwindSafe(act)).unwrap_or_else(|panic| {
        let text = panic.downcast_ref::<String>().map(String::as_str).or_else(|| panic.downcast_ref::<&str>().copied());
        Err(anyhow!("Glassdeck crashed running this script: {}", text.unwrap_or("it didn't say why")))
    })
}

/// A running `T`, or why it stopped.
pub struct ScriptRun<T> {
    label: String,
    state: State<T>,
}

enum State<T> {
    Running(Box<T>),
    Stopped(Stopped),
}

struct Stopped {
    error: ScriptError,
    /// The package is broken, rather than a call took too long.
    crashed: bool,
    /// `take_stop` gave the error already
    told: bool,
}

impl Stopped {
    fn blocked(error: &str) -> Self {
        Self { error: ScriptError::from_text(error), crashed: true, told: false }
    }
}

impl<T> ScriptRun<T> {
    /// Never fails: one that can't start is stopped from the beginning, and logs why.
    pub(crate) fn start(label: String, start: impl FnOnce() -> Result<T>) -> Self {
        let state = match contained(start) {
            Ok(running) => State::Running(Box::new(running)),
            Err(e) => State::Stopped(stopped(&label, &e)),
        };
        Self { label, state }
    }

    /// One that isn't run, because its package is blocked.
    pub(crate) fn blocked(label: String, error: &str) -> Self {
        println!("{label}: not run, because it crashed before: {error}");
        Self { label, state: State::Stopped(Stopped::blocked(error)) }
    }

    /// Stops it, because its package is blocked now.
    pub fn block(&mut self, error: &str) {
        self.state = State::Stopped(Stopped::blocked(error));
    }

    /// What `act` gives, or nothing if the script has stopped, before or in `act`.
    pub(crate) fn with<R>(&mut self, act: impl FnOnce(&mut T) -> Result<R>) -> Option<R> {
        let State::Running(running) = &mut self.state else { return None };
        match contained(|| act(running)) {
            Ok(done) => Some(done),
            Err(e) => {
                self.state = State::Stopped(stopped(&self.label, &e));
                None
            }
        }
    }

    pub(crate) fn running(&self) -> Option<&T> {
        match &self.state {
            State::Running(running) => Some(running),
            State::Stopped(_) => None,
        }
    }

    pub(crate) fn running_mut(&mut self) -> Option<&mut T> {
        match &mut self.state {
            State::Running(running) => Some(running),
            State::Stopped(_) => None,
        }
    }

    /// The error that stopped the script, if one did.
    pub fn error(&self) -> Option<&ScriptError> {
        match &self.state {
            State::Stopped(stopped) => Some(&stopped.error),
            State::Running(_) => None,
        }
    }

    /// The error that stopped the script, only the first time it's asked for.
    pub fn take_stop(&mut self) -> Option<ScriptError> {
        let State::Stopped(stopped) = &mut self.state else { return None };
        (!std::mem::replace(&mut stopped.told, true)).then(|| stopped.error.clone())
    }

    /// The error, if the package is broken. It isn't one for a call that took too long.
    pub fn crash(&self) -> Option<&ScriptError> {
        match &self.state {
            State::Stopped(Stopped { error, crashed: true, .. }) => Some(error),
            State::Stopped(Stopped { crashed: false, .. }) | State::Running(_) => None,
        }
    }
}

fn stopped(label: &str, error: &anyhow::Error) -> Stopped {
    eprintln!("error: {label}: {error:#}");
    Stopped { error: ScriptError::of(error), crashed: is_crash(error), told: false }
}

/// A package's script, whatever the package is.
pub trait PackageScript {
    fn installed(&self) -> &Installed;
    fn error(&self) -> Option<&ScriptError>;
    fn crash(&self) -> Option<&ScriptError>;
    /// The error that stopped it, only the first time it's asked for
    fn take_stop(&mut self) -> Option<ScriptError>;
    fn block(&mut self, error: &str);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_panic_is_an_error_that_says_what_it_said() {
        assert!(contained(|| -> Result<()> { panic!("as {}", "text") }).unwrap_err().to_string().contains("as text"));
        assert!(contained(|| -> Result<()> { panic!("plain") }).unwrap_err().to_string().contains("plain"));
    }

    #[test]
    fn a_script_that_fails_never_runs_again() {
        let mut run = ScriptRun::start("test".into(), || Ok(1));
        assert_eq!((run.with(|n| Ok(*n + 1)), run.error()), (Some(2), None));
        assert_eq!(run.with(|_| -> Result<()> { Err(anyhow!("broke")) }), None);
        assert_eq!(run.error().map(|e| e.message.as_str()), Some("broke"));
        assert_eq!(run.with(|_| -> Result<()> { panic!("ran again") }), None);
        assert_eq!(run.error().map(|e| e.message.as_str()), Some("broke"));
    }
}
