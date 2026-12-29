//! What is different between two setups, as the rows of the dialog.

use std::collections::{BTreeMap, BTreeSet};

use glassdeck_api::{RunsOn, ThemeBackground, ThemeWidget};
use glassdeck_key_layers::StackEntry;
use serde::Serialize;
use specta::Type;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum Difference {
    Added,
    Removed,
    Moved,
    Resized,
    NewOptions,
    NowControlled,
    NowAlwaysOn,
    /// The background, from the keyboard to the PC
    NowOnPc,
    NowOnKeyboard,
    /// The library has another version than the keyboard
    NewVersion,
    /// It's in the setup, but the keyboard has no copy that it can use
    NotOnKeyboard,
}

/// What has to go to the keyboard though the setup names it already, and why: `NewVersion` or `NotOnKeyboard`.
pub type Unsent = BTreeMap<String, Difference>;

/// One thing that would change: a layer's or a package's id, and how.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Changed {
    pub id: String,
    pub controlled: bool,
    pub differences: Vec<Difference>,
}

impl Changed {
    fn new(id: &str, differences: Vec<Difference>) -> Self {
        Self { id: id.to_owned(), controlled: false, differences }
    }
}

/// Both stacks are topmost first. What is removed comes last.
pub fn layer_changes(before: &[StackEntry], after: &[StackEntry], unsent: &Unsent) -> Vec<Changed> {
    let ids = |stack: &[StackEntry]| stack.iter().map(|entry| entry.layer.0.clone()).collect::<Vec<_>>();
    let in_place = longest_kept_order(&ids(before), &ids(after));
    let now = after.iter().map(|entry| {
        let id = &entry.layer.0;
        let differences = match before.iter().find(|old| old.layer == entry.layer) {
            None => vec![Difference::Added],
            Some(old) => {
                let moved = (!in_place.contains(id)).then_some(Difference::Moved);
                let switched = (old.controlled != entry.controlled).then_some(if entry.controlled { Difference::NowControlled } else { Difference::NowAlwaysOn });
                moved.into_iter().chain(switched).chain(unsent.get(id).copied()).collect()
            }
        };
        Changed { controlled: entry.controlled, ..Changed::new(id, differences) }
    });
    let gone = before.iter().filter(|old| after.iter().all(|entry| entry.layer != old.layer));
    let gone = gone.map(|old| Changed { controlled: old.controlled, ..Changed::new(&old.layer.0, vec![Difference::Removed]) });
    now.chain(gone).filter(|changed| !changed.differences.is_empty()).collect()
}

/// The most ids that are in the same order in both, so that as few as possible count as moved.
fn longest_kept_order(before: &[String], after: &[String]) -> BTreeSet<String> {
    let mut best: Vec<Vec<usize>> = vec![Vec::new(); after.len() + 1];
    for id in before {
        for at in (0..after.len()).rev() {
            if after[at] == *id {
                let mut longer = best[at].clone();
                longer.push(at);
                if longer.len() > best[at + 1].len() {
                    best[at + 1] = longer;
                }
            }
        }
        for at in 0..after.len() {
            if best[at].len() > best[at + 1].len() {
                best[at + 1] = best[at].clone();
            }
        }
    }
    best.pop().unwrap_or_default().into_iter().map(|at| after[at].clone()).collect()
}

/// For a part that has one package or none. `same_options` is for one that stays.
pub fn package_changes(before: Option<&str>, after: Option<&str>, same_options: bool, unsent: &Unsent) -> Vec<Changed> {
    if before == after {
        let differences: Vec<Difference> = [(!same_options).then_some(Difference::NewOptions), after.and_then(|id| unsent.get(id).copied())].into_iter().flatten().collect();
        return after.filter(|_| !differences.is_empty()).map(|id| Changed::new(id, differences)).into_iter().collect();
    }
    let added = after.map(|id| Changed::new(id, vec![Difference::Added]));
    added.into_iter().chain(before.map(|id| Changed::new(id, vec![Difference::Removed]))).collect()
}

pub fn background_changes(before: &ThemeBackground, after: &ThemeBackground, unsent: &Unsent) -> Vec<Changed> {
    let mut changed = package_changes(Some(&before.package), Some(&after.package), before.options == after.options, unsent);
    if before.runs_on != after.runs_on {
        let moved = match after.runs_on {
            RunsOn::Host => Difference::NowOnPc,
            RunsOn::Keyboard => Difference::NowOnKeyboard,
        };
        match changed.iter_mut().find(|row| row.id == after.package) {
            Some(row) => row.differences.push(moved),
            None => changed.push(Changed::new(&after.package, vec![moved])),
        }
    }
    changed
}

/// A widget is the same one as before when it has the same package, starting with those that stay as they are.
pub fn widget_changes(before: &[ThemeWidget], after: &[ThemeWidget], unsent: &Unsent) -> Vec<Changed> {
    let mut left: Vec<&ThemeWidget> = before.iter().collect();
    let mut olds: Vec<Option<&ThemeWidget>> = after.iter().map(|widget| take(&mut left, |old| old == widget)).collect();
    for (old, widget) in olds.iter_mut().zip(after).filter(|(old, _)| old.is_none()) {
        *old = take(&mut left, |old| old.package == widget.package);
    }
    let now = olds.into_iter().zip(after).map(|(old, widget)| {
        let differences = match old {
            None => vec![Difference::Added],
            Some(old) => {
                let differences = [
                    ((old.x, old.y) != (widget.x, widget.y), Difference::Moved),
                    ((old.w, old.h) != (widget.w, widget.h), Difference::Resized),
                    (old.options != widget.options, Difference::NewOptions),
                ];
                let differences = differences.into_iter().filter(|(differs, _)| *differs).map(|(_, difference)| difference);
                differences.chain(unsent.get(&widget.package).copied()).collect()
            }
        };
        Changed::new(&widget.package, differences)
    });
    let gone = left.into_iter().map(|old| Changed::new(&old.package, vec![Difference::Removed]));
    now.chain(gone).filter(|changed| !changed.differences.is_empty()).collect()
}

fn take<'a>(left: &mut Vec<&'a ThemeWidget>, wanted: impl Fn(&ThemeWidget) -> bool) -> Option<&'a ThemeWidget> {
    left.iter().position(|old| wanted(old)).map(|at| left.remove(at))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn as_few_layers_as_possible_count_as_moved() {
        let stack = |ids: &str| ids.chars().map(|id| StackEntry { layer: glassdeck_key_layers::LayerId(id.into()), priority: Default::default(), controlled: false }).collect::<Vec<_>>();
        for (before, after, moved) in [("abcd", "dabc", "d"), ("abcd", "bcda", "a"), ("abcd", "abcd", ""), ("ab", "ba", "b"), ("abcde", "aecbd", "ec")] {
            let changed = layer_changes(&stack(before), &stack(after), &Unsent::new());
            assert!(changed.iter().all(|row| row.differences == [Difference::Moved]));
            assert_eq!(changed.iter().map(|row| row.id.as_str()).collect::<String>(), moved, "{before} to {after}");
        }
    }
}
