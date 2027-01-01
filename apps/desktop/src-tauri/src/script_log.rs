//! What a package's scripts and its compiling say, in the app's own log.

use std::rc::Rc;

use glassdeck_luau::{Print, ScriptError};
use glassdeck_slang::warning::Warning;

use crate::logged::logged;

pub fn printer(package: &str) -> Print {
    let package = package.to_owned();
    Rc::new(move |text| println!("{package}: {text}"))
}

pub fn stopped(package: &str, error: &ScriptError) {
    eprintln!("error: {package}: {error}");
}

/// A package's live preview couldn't start, or stopped.
pub fn preview_failed(package: &str, error: &anyhow::Error) {
    logged(&format!("previewing {package}"), error, ());
}

/// Stored options that no longer fit, each with why.
pub fn dropped_options(package: &str, dropped: &[String]) {
    for why in dropped {
        eprintln!("Options: {package}: {why}; the default applies");
    }
}

pub fn warnings(package: &str, warnings: &[Warning]) {
    for warning in warnings {
        eprintln!("warning: {package}: {warning}");
    }
}
