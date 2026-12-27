//! Decides what an import does with one item, from what the project, the library and the record have of it.

use glassdeck_mcp::WhyKept;

use crate::revision::Contents;

/// The revision of an item that the user deleted.
pub const DELETED: &str = "deleted";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Decision {
    Add,
    Replace,
    Same,
    /// It would lose what the library has
    Stop(WhyKept),
}

/// `last` is what the project last had from the library, and `allowed` the revision that may be replaced.
pub fn decide(project: &Contents, library: Option<&Contents>, last: Option<&Contents>, allowed: Option<&str>) -> Decision {
    let Some(library) = library else {
        return if last.is_some() && allowed != Some(DELETED) { Decision::Stop(WhyKept::UserDeleted) } else { Decision::Add };
    };
    let now = library.revision();
    if now == project.revision() {
        return Decision::Same;
    }
    match last.map(Contents::revision) {
        _ if allowed == Some(now.as_str()) => Decision::Replace,
        Some(last) if last == now => Decision::Replace,
        Some(_) => Decision::Stop(WhyKept::UserChanged),
        None => Decision::Stop(WhyKept::NeverCopied),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_import_only_replaces_what_the_project_had_or_names() {
        let [ai, before, user] = ["ai", "before", "user"].map(Contents::of_text);
        let user_revision = user.revision();
        let named = Some(user_revision.as_str());
        let cases = [
            (None, None, None, Decision::Add),
            (None, Some(&before), None, Decision::Stop(WhyKept::UserDeleted)),
            (None, Some(&before), Some(DELETED), Decision::Add),
            (Some(&ai), None, None, Decision::Same),
            (Some(&ai), Some(&before), None, Decision::Same),
            (Some(&before), Some(&before), None, Decision::Replace),
            (Some(&user), Some(&before), None, Decision::Stop(WhyKept::UserChanged)),
            (Some(&user), Some(&before), named, Decision::Replace),
            (Some(&before), None, named, Decision::Stop(WhyKept::NeverCopied)),
            (Some(&user), None, None, Decision::Stop(WhyKept::NeverCopied)),
            (Some(&user), None, named, Decision::Replace),
        ];
        for (at, (library, last, allowed, decision)) in cases.into_iter().enumerate() {
            assert_eq!(decide(&ai, library, last, allowed), decision, "case {at}");
        }
    }
}
