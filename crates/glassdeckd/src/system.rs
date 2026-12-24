//! Windows plumbing: one glassdeckd per user, and starting at login.

use std::fmt;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use windows::Win32::Foundation::{ERROR_ALREADY_EXISTS, GetLastError, HANDLE};
use windows::Win32::System::Registry::{
    HKEY, HKEY_CURRENT_USER, KEY_SET_VALUE, REG_SZ, RegCloseKey, RegDeleteValueW, RegOpenKeyExW, RegSetValueExW,
};
use windows::Win32::System::Threading::CreateMutexW;
use windows::core::{HSTRING, w};

const RUN_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
const RUN_VALUE: &str = "Glassdeck";

/// Held for glassdeckd's whole life; a second glassdeckd finds it and exits.
pub struct SingleInstance(#[expect(dead_code, reason = "it only has to stay open")] HANDLE);

#[derive(Debug)]
pub struct AlreadyRunning {
    api_file: PathBuf,
}

impl fmt::Display for AlreadyRunning {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "glassdeckd is already running for this user (its API is in {})", self.api_file.display())
    }
}

impl std::error::Error for AlreadyRunning {}

pub fn single_instance(api_file: &Path) -> Result<SingleInstance> {
    let handle = unsafe { CreateMutexW(None, true, w!("Local\\glassdeckd")) }.context("creating the single-instance mutex")?;
    if unsafe { GetLastError() } == ERROR_ALREADY_EXISTS {
        return Err(AlreadyRunning { api_file: api_file.to_owned() }.into());
    }
    Ok(SingleInstance(handle))
}

/// For log lines that show how long something takes.
pub fn time_of_day() -> impl std::fmt::Display {
    chrono::Local::now().format("%H:%M:%S%.3f")
}

/// Adds `glassdeckd run --log` to this user's startup programs.
pub fn install() -> Result<()> {
    let exe = std::env::current_exe()?;
    let command = format!("\"{}\" run --log", exe.display());
    let value: Vec<u16> = command.encode_utf16().chain([0]).collect();
    let bytes = unsafe { std::slice::from_raw_parts(value.as_ptr().cast::<u8>(), value.len() * 2) };
    with_run_key(|key| unsafe { RegSetValueExW(key, &HSTRING::from(RUN_VALUE), None, REG_SZ, Some(bytes)) }.ok())
        .context("adding glassdeckd to startup programs")?;
    println!("glassdeckd starts at login: {command}");
    Ok(())
}

pub fn uninstall() -> Result<()> {
    with_run_key(|key| unsafe { RegDeleteValueW(key, &HSTRING::from(RUN_VALUE)) }.ok()).context("removing glassdeckd from startup programs")?;
    println!("glassdeckd no longer starts at login");
    Ok(())
}

fn with_run_key(act: impl FnOnce(HKEY) -> windows::core::Result<()>) -> Result<()> {
    let mut key = HKEY::default();
    unsafe { RegOpenKeyExW(HKEY_CURRENT_USER, &HSTRING::from(RUN_KEY), None, KEY_SET_VALUE, &mut key) }.ok()?;
    let result = act(key);
    let _ = unsafe { RegCloseKey(key) };
    Ok(result?)
}
