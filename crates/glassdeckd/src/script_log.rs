//! The latest lines of the applied scripts, from both the PC and the keyboard. They're only in memory.

use std::collections::{HashMap, VecDeque};
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use glassdeck_api::{ScriptFile, ScriptLogLine, ScriptOutput};
use glassdeck_proto::{LineText, ScriptLineKind, unix_micros};

const MOST_LINES: usize = 200;

pub struct ScriptLog {
    lines: Mutex<Lines>,
    started: Instant,
}

impl Default for ScriptLog {
    fn default() -> Self {
        Self::started_at(Instant::now())
    }
}

/// Oldest first, by when each was written. The time of day can't order them, as the PC's clock can be set back.
#[derive(Default)]
struct Lines {
    kept: VecDeque<(Instant, ScriptLogLine)>,
    /// How many came before them
    earlier: u64,
    /// From when a package's lines from the keyboard count. Before that it ran another version
    keyboard_since: HashMap<String, Instant>,
}

impl ScriptLog {
    fn started_at(started: Instant) -> Self {
        Self { lines: Mutex::default(), started }
    }

    /// A line of a `host.luau` on this PC, with its secrets hidden already.
    pub fn add_from_host(&self, package: &str, kind: ScriptOutput, text: String) {
        let line = ScriptLogLine { at_ms: now_ms(), from: package.to_owned(), script: Some(ScriptFile::Host), kind, text: LineText::new(text).into_string() };
        self.lock().add(Instant::now(), line);
    }

    /// What the keyboard sent, with secrets hidden by `hide`. It keeps lines while no PC is there, and those
    /// from before this start are only counted.
    pub fn add_from_keyboard(&self, log: glassdeck_proto::ScriptLog, hide: impl Fn(&LineText) -> String) {
        let (now, now_ms) = (Instant::now(), now_ms());
        let mut lines = self.lock();
        lines.earlier += u64::from(log.left_out);
        let since = lines.keyboard_since.get(&log.from).copied();
        for line in log.lines {
            let (script, kind) = match line.kind {
                ScriptLineKind::Print => (Some(ScriptFile::Keyboard), ScriptOutput::Print),
                ScriptLineKind::Error => (Some(ScriptFile::Keyboard), ScriptOutput::Error),
                ScriptLineKind::Failure => (None, ScriptOutput::Error),
            };
            let Some(written) = now.checked_sub(Duration::from_millis(line.ago_ms.into())).filter(|written| *written >= self.started) else {
                lines.earlier += 1;
                continue;
            };
            if since.is_some_and(|since| written < since) {
                continue;
            }
            lines.add(written, ScriptLogLine { at_ms: now_ms.saturating_sub(line.ago_ms.into()), from: log.from.clone(), script, kind, text: hide(&line.text) });
        }
    }

    /// Another version of `package` runs on this PC from now on, or none.
    pub fn host_starts_over(&self, package: &str) {
        self.lock().kept.retain(|(_, line)| line.from != package || !from_host(line));
    }

    /// The keyboard got another version of `package`, or none. What the old one printed before `when` can still arrive.
    pub fn keyboard_starts_over(&self, package: &str, when: Instant) {
        let mut lines = self.lock();
        lines.kept.retain(|(written, line)| line.from != package || from_host(line) || *written >= when);
        lines.keyboard_since.insert(package.to_owned(), when);
    }

    /// Whether the keyboard got another version of `package` after `when`.
    pub fn keyboard_started_over_after(&self, package: &str, when: Instant) -> bool {
        self.lock().keyboard_since.get(package).is_some_and(|since| *since > when)
    }

    pub fn read(&self) -> glassdeck_api::ScriptLog {
        let lines = self.lock();
        glassdeck_api::ScriptLog { lines: lines.kept.iter().map(|(_, line)| line.clone()).collect(), earlier: lines.earlier }
    }

    fn lock(&self) -> MutexGuard<'_, Lines> {
        self.lines.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl Lines {
    /// Lines from the keyboard arrive late, so each goes where its time puts it.
    fn add(&mut self, written: Instant, line: ScriptLogLine) {
        let after = self.kept.partition_point(|(kept, _)| *kept <= written);
        self.kept.insert(after, (written, line));
        if self.kept.len() > MOST_LINES {
            self.kept.pop_front();
            self.earlier += 1;
        }
    }
}

fn from_host(line: &ScriptLogLine) -> bool {
    line.script == Some(ScriptFile::Host)
}

fn now_ms() -> u64 {
    unix_micros() / 1000
}

#[cfg(test)]
mod tests {
    use glassdeck_proto::ScriptLine;

    use super::*;

    const CLOCK: &str = "widget.local.user.clock";

    fn from_keyboard(ago_ms: u32, text: &str, left_out: u32) -> glassdeck_proto::ScriptLog {
        let line = ScriptLine { kind: ScriptLineKind::Error, ago_ms, text: LineText::new(text.into()) };
        glassdeck_proto::ScriptLog { from: CLOCK.into(), lines: vec![line], left_out }
    }

    #[test]
    fn a_line_that_arrives_late_goes_where_its_time_puts_it() {
        let log = ScriptLog::started_at(Instant::now().checked_sub(Duration::from_secs(120)).unwrap());
        log.add_from_host(CLOCK, ScriptOutput::Print, "on the PC".into());
        log.add_from_keyboard(from_keyboard(60_000, "a minute ago with hunter2", 0), |text| text.as_str().replace("hunter2", "***"));
        let lines = log.read().lines;
        assert_eq!((lines[0].text.as_str(), lines[0].script, lines[0].kind), ("a minute ago with ***", Some(ScriptFile::Keyboard), ScriptOutput::Error));
        assert_eq!((lines[1].text.as_str(), lines[1].script), ("on the PC", Some(ScriptFile::Host)));
        assert!(lines[1].at_ms - lines[0].at_ms >= 60_000);
    }

    #[test]
    fn a_line_of_an_older_version_that_arrives_late_is_left_out() {
        let log = ScriptLog::started_at(Instant::now().checked_sub(Duration::from_secs(120)).unwrap());
        log.add_from_host(CLOCK, ScriptOutput::Print, "old, on the PC".into());
        log.add_from_host("widget.local.user.other", ScriptOutput::Print, "another package".into());
        log.host_starts_over(CLOCK);
        log.keyboard_starts_over(CLOCK, Instant::now());
        log.add_from_keyboard(from_keyboard(60_000, "old, on the keyboard", 0), |text| text.as_str().to_owned());
        log.add_from_keyboard(from_keyboard(0, "new", 0), |text| text.as_str().to_owned());
        let read = log.read();
        let texts: Vec<&str> = read.lines.iter().map(|line| line.text.as_str()).collect();
        assert_eq!((texts, read.earlier), (vec!["another package", "new"], 0));
    }

    #[test]
    fn a_line_from_before_glassdeckd_started_is_only_counted() {
        let log = ScriptLog::default();
        log.add_from_keyboard(from_keyboard(3_600_000, "last night", 0), |text| text.as_str().to_owned());
        assert_eq!((log.read().lines, log.read().earlier), (Vec::new(), 1));
    }

    #[test]
    fn new_lines_come_last_after_the_pcs_clock_is_set_back() {
        let log = ScriptLog::default();
        (0..200).for_each(|n| log.add_from_host(CLOCK, ScriptOutput::Print, n.to_string()));
        for (_, line) in &mut log.lock().kept {
            line.at_ms += 3_600_000;
        }
        log.add_from_host(CLOCK, ScriptOutput::Error, "on the PC".into());
        log.add_from_keyboard(from_keyboard(0, "on the keyboard", 0), |text| text.as_str().to_owned());
        let last: Vec<String> = log.read().lines.into_iter().skip(198).map(|line| line.text).collect();
        assert_eq!(last, ["on the PC", "on the keyboard"]);
    }

    #[test]
    fn the_last_200_lines_are_kept_and_the_rest_counted_on_both_sides() {
        let log = ScriptLog::default();
        (0..203).for_each(|n| log.add_from_host(CLOCK, ScriptOutput::Print, n.to_string()));
        log.add_from_keyboard(from_keyboard(0, "last", 5), |text| text.as_str().to_owned());
        let read = log.read();
        assert_eq!((read.lines.len(), read.earlier), (200, 9));
        assert_eq!(read.lines[199].text, "last");
    }

    #[test]
    fn a_host_line_is_cut_like_the_keyboards() {
        let log = ScriptLog::default();
        log.add_from_host(CLOCK, ScriptOutput::Print, "x".repeat(5000));
        assert_eq!(log.read().lines[0].text.len(), glassdeck_proto::MOST_CHARACTERS);
    }
}
