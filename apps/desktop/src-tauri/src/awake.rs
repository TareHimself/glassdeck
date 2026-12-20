//! Keeping the PC awake while the app does something to the keyboard that sleep would cut off.

use crate::logged::logged;

/// Keeps the PC from going to sleep by itself until it's dropped.
pub struct Awake(Option<Box<dyn FnOnce() + Send>>);

impl Awake {
    /// If Windows refuses, that's logged and the PC may sleep.
    pub fn hold() -> Self {
        match system::keep_awake() {
            Ok(release) => Self::until(release),
            Err(e) => logged("keeping the PC awake", &e, Self(None)),
        }
    }

    /// Runs `release` once, when it's dropped.
    pub fn until(release: impl FnOnce() + Send + 'static) -> Self {
        Self(Some(Box::new(release)))
    }
}

impl Drop for Awake {
    fn drop(&mut self) {
        if let Some(release) = self.0.take() {
            release();
        }
    }
}

#[cfg(windows)]
mod system {
    use anyhow::Context as _;
    use windows::Win32::Foundation::{CloseHandle, HANDLE};
    use windows::Win32::System::Power::{PowerCreateRequest, PowerRequestSystemRequired, PowerSetRequest};
    use windows::Win32::System::Threading::{POWER_REQUEST_CONTEXT_SIMPLE_STRING, REASON_CONTEXT, REASON_CONTEXT_0};
    use windows::core::PWSTR;

    /// What `powercfg /requests` shows.
    const REASON: &str = "Glassdeck is backing up or updating the keyboard";
    const SIMPLE_CONTEXT_VERSION: u32 = 0;

    /// Asks Windows not to sleep while idle. A power request belongs to the process, not a thread, so
    /// whichever thread ends the work can end it. What it returns ends it.
    pub fn keep_awake() -> anyhow::Result<impl FnOnce() + Send> {
        let mut reason: Vec<u16> = REASON.encode_utf16().chain([0]).collect();
        let context = REASON_CONTEXT {
            Version: SIMPLE_CONTEXT_VERSION,
            Flags: POWER_REQUEST_CONTEXT_SIMPLE_STRING,
            Reason: REASON_CONTEXT_0 { SimpleReasonString: PWSTR(reason.as_mut_ptr()) },
        };
        // SAFETY: `context` and the string it points at outlive the call, which copies them.
        let request = unsafe { PowerCreateRequest(&context) }.context("creating a power request")?;
        // SAFETY: `request` is the open handle just made.
        if let Err(e) = unsafe { PowerSetRequest(request, PowerRequestSystemRequired) } {
            close(request);
            return Err(e).context("setting the power request");
        }
        let request = request.0 as isize;
        Ok(move || close(HANDLE(request as *mut std::ffi::c_void)))
    }

    /// Closing a power request's handle ends the request.
    fn close(request: HANDLE) {
        // SAFETY: `request` is an open power request that nothing else closes.
        if let Err(e) = unsafe { CloseHandle(request) } {
            eprintln!("error: letting the PC sleep again: {e}");
        }
    }
}

#[cfg(not(windows))]
mod system {
    pub fn keep_awake() -> anyhow::Result<impl FnOnce() + Send> {
        Ok(|| {})
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;
    use std::sync::atomic::{AtomicU32, Ordering};

    use super::*;

    #[test]
    fn the_pc_may_sleep_again_once_and_only_when_its_dropped() {
        let released = Arc::new(AtomicU32::new(0));
        let count = Arc::clone(&released);
        let awake = Awake::until(move || {
            count.fetch_add(1, Ordering::SeqCst);
        });
        assert_eq!(released.load(Ordering::SeqCst), 0);
        std::thread::spawn(move || drop(awake)).join().unwrap();
        assert_eq!(released.load(Ordering::SeqCst), 1, "released from another thread than held it");
    }

    #[cfg(windows)]
    #[test]
    fn windows_takes_the_power_request_and_ends_it() {
        let release = system::keep_awake().expect("Windows takes a power request");
        release();
    }
}
