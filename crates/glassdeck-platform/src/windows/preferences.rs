//! The user's regional format from Windows' settings.

use anyhow::{Context, Result};
use windows::Win32::Globalization::{GetLocaleInfoEx, LOCALE_IMEASURE, LOCALE_SDECIMAL, LOCALE_SNAME, LOCALE_SSHORTTIME};
use windows::core::PCWSTR;

use crate::preferences::{Locale, Temperature};

/// The measurement system Windows calls U.S., where temperatures are in Fahrenheit.
const MEASURE_US: &str = "1";

pub fn locale() -> Result<Locale> {
    Ok(Locale {
        language: setting(LOCALE_SNAME, "the language")?,
        hour24: setting(LOCALE_SSHORTTIME, "the time format")?.contains('H'),
        temperature: if setting(LOCALE_IMEASURE, "the measurement system")? == MEASURE_US { Temperature::Fahrenheit } else { Temperature::Celsius },
        decimal: setting(LOCALE_SDECIMAL, "the decimal mark")?,
    })
}

/// One of the user's locale settings: a null name means the user's own.
fn setting(kind: u32, what: &str) -> Result<String> {
    let mut text = [0u16; 128];
    // SAFETY: the buffer is as long as the slice says.
    let written = unsafe { GetLocaleInfoEx(PCWSTR::null(), kind, Some(&mut text)) };
    let written = usize::try_from(written).ok().filter(|n| *n > 0).with_context(|| format!("reading {what} from Windows' regional settings"))?;
    Ok(String::from_utf16_lossy(&text[..written - 1]))
}
