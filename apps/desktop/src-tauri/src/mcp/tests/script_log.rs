//! What an AI reads of the scripts the user applied.

use chrono::{Local, TimeZone};
use glassdeck_api::{ScriptFile, ScriptLog, ScriptLogLine, ScriptOutput};

use super::writing::with_ai;
use super::*;

const WEATHER: &str = "widget.local.user.weather";

/// Said at 14:03 today, `second` seconds in.
fn line(second: u32, script: impl Into<Option<ScriptFile>>, kind: ScriptOutput, text: &str) -> ScriptLogLine {
    let time = Local::now().date_naive().and_hms_opt(14, 3, second).unwrap();
    let at = Local.from_local_datetime(&time).unwrap();
    ScriptLogLine { at_ms: at.timestamp_millis().try_into().unwrap(), from: WEATHER.into(), script: script.into(), kind, text: text.into() }
}

#[test]
fn an_ai_reads_what_the_applied_scripts_printed_on_the_pc_and_the_keyboard() {
    let room = Room::new("script-log");
    let lines = vec![
        line(22, ScriptFile::Host, ScriptOutput::Print, "asking with ***"),
        line(23, ScriptFile::Keyboard, ScriptOutput::Print, "got rain"),
        line(24, ScriptFile::Host, ScriptOutput::Error, "[string \"host.luau\"]:4: gone"),
    ];
    *room.app.script_log.lock().unwrap() = Some(ScriptLog { lines, earlier: 12 });
    with_ai(&room, async |ai| {
        let said = |at: &str, script: &str, kind: &str, text: &str| json!({ "at": at, "from": WEATHER, "script": script, "kind": kind, "text": text });
        assert_eq!(ai.call("script_log", json!({})).await.unwrap(), json!({
            "lines": [
                said("14:03:22", "host.luau", "print", "asking with ***"),
                said("14:03:23", "keyboard.luau", "print", "got rain"),
                said("14:03:24", "host.luau", "error", "[string \"host.luau\"]:4: gone"),
            ],
            "notes": ["the log is cut: 12 earlier lines are left out"]
        }));
    });
}

#[test]
fn an_ai_reads_why_a_background_without_a_script_failed() {
    let room = Room::new("script-log-failure");
    *room.app.script_log.lock().unwrap() = Some(ScriptLog { lines: vec![line(22, None, ScriptOutput::Error, "no picture")], earlier: 0 });
    with_ai(&room, async |ai| {
        assert_eq!(ai.call("script_log", json!({})).await.unwrap(), json!({
            "lines": [{ "at": "14:03:22", "from": WEATHER, "kind": "error", "text": "no picture" }],
            "notes": []
        }));
    });
}

#[test]
fn an_ai_hears_that_the_log_isnt_known_while_glassdeckd_isnt_running() {
    let room = Room::new("script-log-stopped");
    with_ai(&room, async |ai| {
        assert_eq!(ai.call("script_log", json!({})).await.unwrap_err(), "glassdeckd isn't running, so Glassdeck can't tell what the applied scripts printed");
    });
}
