//! What the type checker found wrong in a script, read from the wrapper's text.

use std::fmt;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TypeProblem {
    pub file: String,
    /// From 1, as is `column`
    pub line: u32,
    pub column: u32,
    /// Luau's own, which can have several lines
    pub message: String,
}

/// `keyboard.luau:12:5: Unknown global 'x'`
impl fmt::Display for TypeProblem {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}:{}:{}: {}", self.file, self.line, self.column, self.message)
    }
}

/// The problems in the wrapper's text: each starts with "file:line:column: ", and a long message goes on
/// in the lines after it.
pub(crate) fn problems_in(text: &str) -> Vec<TypeProblem> {
    let mut problems: Vec<TypeProblem> = Vec::new();
    for line in text.lines() {
        match (problem_start(line), problems.last_mut()) {
            (Some(problem), _) => problems.push(problem),
            (None, Some(last)) => last.message.extend(["\n", line]),
            (None, None) => unreachable!("the type checker's output must start with a file and line, not {line:?}"),
        }
    }
    for problem in &mut problems {
        problem.message = with_short_lists(&problem.message);
    }
    problems
}

fn problem_start(line: &str) -> Option<TypeProblem> {
    let mut parts = line.splitn(4, ':');
    let (file, line, column, message) = (parts.next()?, parts.next()?, parts.next()?, parts.next()?);
    let (line, column) = (line.parse().ok()?, column.parse().ok()?);
    file.ends_with(".luau").then(|| TypeProblem { file: file.to_owned(), line, column, message: message.trim_start().to_owned() })
}

const TEXTS_SHOWN: usize = 5;

/// `message` with each long list of texts, such as every key's id, cut to its first few. The editor's
/// `withShortLists` does the same.
fn with_short_lists(message: &str) -> String {
    let between = "\" | \"";
    let mut parts = message.split(between);
    let mut short = parts.next().unwrap_or_default().to_owned();
    let mut texts = 1;
    for part in parts {
        texts += 1;
        let end = part.find(['"', '\'']);
        if texts <= TEXTS_SHOWN {
            short.extend([between, part]);
        } else if let Some(end) = end {
            let after = part[end..].trim_start_matches('"');
            short.push_str("\" | ...");
            short.push_str(after.split_once("*TRUNCATED*").map_or(after, |(_, after)| after));
        }
        if end.is_some() {
            texts = 1;
        }
    }
    short
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_long_message_is_one_problem() {
        let text = "keyboard.luau:20:19: Type\n\t'string'\ncould not be converted into\n\t'number'\nconfig.luau:1:1: Unknown global 'x'\n";
        let problem = |file: &str, line, column, message: &str| TypeProblem { file: file.into(), line, column, message: message.into() };
        assert_eq!(
            problems_in(text),
            [
                problem("keyboard.luau", 20, 19, "Type\n\t'string'\ncould not be converted into\n\t'number'"),
                problem("config.luau", 1, 1, "Unknown global 'x'"),
            ]
        );
    }

    #[test]
    fn long_lists_of_texts_are_cut_short() {
        let list = |last: &str| format!("Expected this to be '\"A\" | \"B\" | \"C\" | \"D\" | \"E\" | \"F\" | \"G{last}', but got '\"X\"'");
        for last in ["\"", "\"... *TRUNCATED*", "... *TRUNCATED*", "\" | ... *TRUNCATED*"] {
            assert_eq!(with_short_lists(&list(last)), "Expected this to be '\"A\" | \"B\" | \"C\" | \"D\" | \"E\" | ...', but got '\"X\"'", "{last}");
        }
        for short in ["Expected this to be '\"A\" | \"B\"', but got 'number'", "Unknown global 'x'"] {
            assert_eq!(with_short_lists(short), short);
        }
    }
}
