//! `script_log`: what the applied scripts printed, and why they stopped.

use anyhow::{Context, Result};
use chrono::{DateTime, Local, Utc};
use glassdeck_api::{ScriptFile, ScriptLog, ScriptLogLine, ScriptOutput};
use glassdeck_mcp::{AppliedLog, AppliedLogLine, LogKind};

use crate::projects::RunningApp;

pub fn applied_log(app: &dyn RunningApp) -> Result<AppliedLog> {
    let ScriptLog { lines, earlier } = app.script_log()?;
    let notes = (earlier > 0).then(|| format!("the log is cut: {earlier} earlier lines aren't here")).into_iter().collect();
    Ok(AppliedLog { lines: lines.into_iter().map(as_read).collect::<Result<_>>()?, notes })
}

fn as_read(ScriptLogLine { at_ms, from, script, kind, text }: ScriptLogLine) -> Result<AppliedLogLine> {
    let script = script.map(|script| match script {
        ScriptFile::Host => "host.luau".to_owned(),
        ScriptFile::Keyboard => "keyboard.luau".to_owned(),
    });
    let kind = match kind {
        ScriptOutput::Print => LogKind::Print,
        ScriptOutput::Error => LogKind::Error,
    };
    let at = i64::try_from(at_ms).ok().and_then(DateTime::<Utc>::from_timestamp_millis).with_context(|| format!("glassdeckd gave a time that isn't one: {at_ms}"))?;
    Ok(AppliedLogLine { at: at.with_timezone(&Local).format("%H:%M:%S").to_string(), from, script, kind, text })
}
