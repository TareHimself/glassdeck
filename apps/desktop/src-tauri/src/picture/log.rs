//! What the scripts of a picture printed, the errors that stopped them, and what an AI should know besides.

use std::cell::RefCell;
use std::collections::VecDeque;
use std::rc::Rc;

use glassdeck_luau::Print;
use glassdeck_mcp::{LogKind, LogLine};

const MOST_LINES: usize = 200;

/// Every clone writes to the same log.
#[derive(Clone, Default)]
pub struct Log(Rc<RefCell<Lines>>);

#[derive(Default)]
struct Lines {
    kept: VecDeque<LogLine>,
    dropped: usize,
    notes: Vec<String>,
}

impl Log {
    pub fn add(&self, from: &str, kind: LogKind, text: String) {
        let mut lines = self.0.borrow_mut();
        lines.kept.push_back(LogLine { from: from.to_owned(), kind, text });
        if lines.kept.len() > MOST_LINES {
            lines.kept.pop_front();
            lines.dropped += 1;
        }
    }

    pub fn error(&self, from: &str, error: &anyhow::Error) {
        self.add(from, LogKind::Error, format!("{error:#}"));
    }

    pub fn note_once(&self, note: String) {
        let mut lines = self.0.borrow_mut();
        if !lines.notes.contains(&note) {
            lines.notes.push(note);
        }
    }

    pub fn notes(&self) -> Vec<String> {
        self.0.borrow().notes.clone()
    }

    /// Takes what the package `from` prints.
    pub fn printer(&self, from: &str) -> Print {
        let (log, from) = (self.clone(), from.to_owned());
        Rc::new(move |text| log.add(&from, LogKind::Print, text))
    }

    /// The last lines, oldest first, and how many came before them.
    pub fn lines(&self) -> (Vec<LogLine>, usize) {
        let lines = self.0.borrow();
        (lines.kept.iter().cloned().collect(), lines.dropped)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_last_200_lines_are_kept() {
        let log = Log::default();
        let print = log.printer("widget.local.user.clock");
        (0..205).for_each(|n| print(n.to_string()));
        let (lines, dropped) = log.lines();
        assert_eq!((lines.len(), dropped), (200, 5));
        assert_eq!((lines[0].text.as_str(), lines[199].text.as_str()), ("5", "204"));
    }
}
