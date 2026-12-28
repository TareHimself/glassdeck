//! Describes how two versions of a package or layer differ, for an AI to read.

use std::collections::BTreeSet;
use std::time::Duration;

use glassdeck_mcp::{FileChange, FileDifference};
use similar::TextDiff;

use crate::revision::{Contents, FileContent};

const LINES_PER_FILE: usize = 200;
pub const LINES_PER_ANSWER: usize = 2000;
/// After this, the lines are still right but there may be more of them than needed
const LONGEST_COMPARE: Duration = Duration::from_millis(500);

/// What `after` has that `before` doesn't, with at most `room` lines.
pub fn differences(before: &Contents, after: &Contents, room: usize) -> Vec<FileDifference> {
    let names: BTreeSet<&str> = before.names().chain(after.names()).collect();
    let mut left = room;
    let mut found = Vec::new();
    for name in names {
        if let Some(difference) = difference(name, before.file(name), after.file(name), left.min(LINES_PER_FILE)) {
            left -= line_count(&difference);
            found.push(difference);
        }
    }
    found
}

pub fn line_count(difference: &FileDifference) -> usize {
    difference.lines.as_ref().map_or(0, |lines| lines.lines().count())
}

fn difference(name: &str, before: Option<&FileContent>, after: Option<&FileContent>, room: usize) -> Option<FileDifference> {
    let (change, texts) = match (before, after) {
        (Some(before), Some(after)) if before.hash == after.hash => return None,
        (Some(before), Some(after)) => (FileChange::Changed, before.text.as_deref().zip(after.text.as_deref())),
        (None, Some(after)) => (FileChange::Added, after.text.as_deref().map(|after| ("", after))),
        (Some(before), None) => (FileChange::Deleted, before.text.as_deref().map(|before| (before, ""))),
        (None, None) => return None,
    };
    let (lines, lines_left_out) = texts.map(|(before, after)| changed_lines(before, after, room)).unzip();
    Some(FileDifference { name: name.to_owned(), change, lines, lines_left_out: lines_left_out.filter(|left_out| *left_out > 0) })
}

/// The first `room` lines of a unified diff, and how many more it has.
fn changed_lines(before: &str, after: &str, room: usize) -> (String, usize) {
    let diff = TextDiff::configure().timeout(LONGEST_COMPARE).diff_lines(before, after).unified_diff().context_radius(1).to_string();
    let shown: String = diff.split_inclusive('\n').take(room).collect();
    let left_out = diff.lines().count() - shown.lines().count();
    (shown, left_out)
}
