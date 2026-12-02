//! Ctrl+C, Ctrl+Break, closing the console, signing out and shutting down. Each one lets the stream stop
//! properly first, or Wallpaper Engine is left muted with a hidden window playing.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;
use std::sync::{Condvar, Mutex};
use std::time::Duration;

use anyhow::{Context, Result};
use windows::Win32::Foundation::FALSE;
use windows::Win32::System::Console::SetConsoleCtrlHandler;
use windows::core::BOOL;

use crate::Event;

/// Windows ends a closing console about 5 s after asking.
const CLEAN_UP_WITHIN: Duration = Duration::from_secs(4);

static ASKED: AtomicBool = AtomicBool::new(false);
/// The attached session's events, while there is one
static SESSION: Mutex<Option<mpsc::Sender<Event>>> = Mutex::new(None);
static CLEANED_UP: Mutex<bool> = Mutex::new(false);
static CLEANED_UP_NOW: Condvar = Condvar::new();

pub fn listen() -> Result<()> {
    unsafe { SetConsoleCtrlHandler(Some(asked_to_stop), true) }.context("listening for Ctrl+C and the console closing")
}

pub fn asked() -> bool {
    ASKED.load(Ordering::SeqCst)
}

/// Where to say it's time to stop, while a session is attached.
pub fn session_started(events: mpsc::Sender<Event>) {
    *SESSION.lock().expect("the stop lock") = Some(events);
}

pub fn session_ended() {
    SESSION.lock().expect("the stop lock").take();
}

/// Lets Windows end the process, now that nothing is left muted or open.
pub fn cleaned_up() {
    *CLEANED_UP.lock().expect("the stop lock") = true;
    CLEANED_UP_NOW.notify_all();
}

/// On a thread of Windows' own. Returning FALSE hands the event on, which ends the process.
unsafe extern "system" fn asked_to_stop(_event: u32) -> BOOL {
    ASKED.store(true, Ordering::SeqCst);
    let attached = SESSION.lock().is_ok_and(|session| session.as_ref().is_some_and(|events| events.send(Event::Stop).is_ok()));
    if attached {
        let waited = CLEANED_UP.lock().map(|cleaned| CLEANED_UP_NOW.wait_timeout_while(cleaned, CLEAN_UP_WITHIN, |cleaned| !*cleaned));
        if !matches!(waited, Ok(Ok((_, ref waited))) if !waited.timed_out()) {
            eprintln!("error: the stream didn't stop within {CLEAN_UP_WITHIN:?}, so Wallpaper Engine may still be muted, with its hidden window open");
        }
    }
    FALSE
}
