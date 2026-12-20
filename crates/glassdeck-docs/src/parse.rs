//! Reads only the syntax our type files use. Anything else is an error, so nothing drops out of the docs silently.

use glassdeck_luau_check::definitions::without_read;
use std::fmt::Display;
use std::iter::Peekable;
use std::vec::IntoIter;

use anyhow::{Result, anyhow};

use crate::{File, Item, Kind, Name};

const LOOSE_COMMENT: &str = "a comment followed by a blank line explains nothing: put it right above what it explains, or in the file's first comment";

pub fn parse(file: &str, text: &str) -> Result<File> {
    let text = &without_read(text);
    let mut parser = Parser {
        file,
        lines: text
            .lines()
            .enumerate()
            .map(|(i, text)| Line {
                number: i + 1,
                text: text.trim_end(),
            })
            .collect::<Vec<_>>()
            .into_iter()
            .peekable(),
    };
    let mut doc = None;
    let mut items = Vec::new();
    loop {
        let comment = parser.comments();
        match parser.lines.next() {
            Some(line) if !line.text.is_empty() => {
                items.extend(parser.statement(line, comment.map(|c| c.text))?)
            }
            next => {
                if let Some(comment) = comment {
                    if comment.line != 1 {
                        return Err(parser.error(comment.line, LOOSE_COMMENT));
                    }
                    doc = Some(comment.text);
                }
                if next.is_none() {
                    return Ok(File {
                        name: file.into(),
                        doc,
                        items,
                    });
                }
            }
        }
    }
}

struct Line<'a> {
    number: usize,
    text: &'a str,
}

struct Comment {
    line: usize,
    text: String,
}

struct Parser<'a> {
    file: &'a str,
    lines: Peekable<IntoIter<Line<'a>>>,
}

impl<'a> Parser<'a> {
    fn error(&self, line: usize, message: impl Display) -> anyhow::Error {
        anyhow!("{}:{line}: {message}", self.file)
    }

    fn comments(&mut self) -> Option<Comment> {
        let mut comment: Option<Comment> = None;
        while let Some(text) = self
            .lines
            .peek()
            .and_then(|line| line.text.trim_start().strip_prefix("--"))
        {
            let text = text.strip_prefix(' ').unwrap_or(text).to_owned();
            let line = self.lines.next().expect("peeked").number;
            comment = Some(match comment {
                Some(above) => Comment {
                    text: format!("{}\n{text}", above.text),
                    ..above
                },
                None => Comment { line, text },
            });
        }
        comment
    }

    fn statement(&mut self, line: Line, doc: Option<String>) -> Result<Vec<Item>> {
        let text = line.text;
        if let Some(rest) = text.strip_prefix("declare extern type ") {
            let (name, base) = rest
                .strip_suffix(" with")
                .map(|head| match head.split_once(" extends ") {
                    Some((name, base)) => (name, Some(base)),
                    None => (head, None),
                })
                .filter(|(name, base)| identifier(name) && base.is_none_or(identifier))
                .ok_or_else(|| {
                    self.error(
                        line.number,
                        "expected `declare extern type Name with` or `declare extern type Name extends Base with`",
                    )
                })?;
            let head = Item {
                name: Name::Type {
                    name: name.into(),
                    generics: None,
                },
                kind: Kind::Table {
                    extends: base.into_iter().map(str::to_owned).collect(),
                },
                doc,
                line: line.number,
            };
            return Ok([head]
                .into_iter()
                .chain(self.extern_members(name, line.number)?)
                .collect());
        }
        if let Some(rest) = text.strip_prefix("declare function ") {
            let function = Function::parse(rest).ok_or_else(|| {
                self.error(
                    line.number,
                    "expected `declare function name(params): result`",
                )
            })?;
            return Ok(vec![Item {
                name: Name::Global(function.name.into()),
                kind: Kind::Function(function.signature(function.params)),
                doc,
                line: line.number,
            }]);
        }
        if let Some(rest) = text.strip_prefix("declare ") {
            let (name, ty) = rest
                .split_once(':')
                .filter(|(name, _)| identifier(name))
                .ok_or_else(|| self.error(line.number, "expected `declare name: type`"))?;
            return self.declared(Name::Global(name.into()), ty.trim(), doc, line.number);
        }
        if let Some(rest) = text.strip_prefix("export type ") {
            let (head, ty) = rest
                .split_once(" = ")
                .ok_or_else(|| self.error(line.number, "expected `export type Name = type`"))?;
            let (name, generics) = match head.find('<') {
                Some(open) if head.ends_with('>') => (&head[..open], Some(head[open..].to_owned())),
                Some(_) => return Err(self.error(line.number, "a type's generics end with `>`")),
                None => (head, None),
            };
            if !identifier(name) {
                return Err(self.error(line.number, format!("`{name}` isn't a type name")));
            }
            return self.declared(
                Name::Type {
                    name: name.into(),
                    generics,
                },
                ty.trim(),
                doc,
                line.number,
            );
        }
        Err(self.error(
            line.number,
            format!("`{text}` isn't a declaration this reader knows"),
        ))
    }

    fn declared(
        &mut self,
        name: Name,
        ty: &str,
        doc: Option<String>,
        line: usize,
    ) -> Result<Vec<Item>> {
        let Some(head) = ty.strip_suffix('{') else {
            if !balanced(ty) {
                return Err(self.error(line, "a type that isn't a table has to fit on one line"));
            }
            return Ok(vec![Item {
                name,
                kind: kind_of(ty),
                doc,
                line,
            }]);
        };
        let extends = extends(head.trim()).ok_or_else(|| {
            self.error(
                line,
                "a table written over lines can only follow `Type & ` joins",
            )
        })?;
        let owner = name.path();
        let head = Item {
            name,
            kind: Kind::Table { extends },
            doc,
            line,
        };
        Ok([head]
            .into_iter()
            .chain(self.table_fields(&owner, line)?)
            .collect())
    }

    fn table_fields(&mut self, owner: &str, opened: usize) -> Result<Vec<Item>> {
        let mut items = Vec::new();
        loop {
            let comment = self.comments();
            let line = self
                .lines
                .next()
                .ok_or_else(|| self.error(opened, "this `{` never closes"))?;
            let text = line.text.trim();
            if let Some(comment) = comment.as_ref().filter(|_| text.is_empty() || text == "}") {
                return Err(self.error(comment.line, LOOSE_COMMENT));
            }
            match text {
                "}" => return Ok(items),
                "" => continue,
                _ => {}
            }
            let field = text.strip_suffix(',').unwrap_or(text);
            let (name, ty) = field
                .split_once(':')
                .filter(|(name, _)| identifier(name))
                .ok_or_else(|| self.error(line.number, "expected `name: type,`"))?;
            let ty = ty.trim();
            if !balanced(ty) {
                return Err(self.error(line.number, "a field's type has to fit on its line"));
            }
            items.push(Item {
                name: Name::Field {
                    owner: owner.into(),
                    name: name.into(),
                },
                kind: kind_of(ty),
                doc: comment.map(|c| c.text),
                line: line.number,
            });
        }
    }

    fn extern_members(&mut self, owner: &str, opened: usize) -> Result<Vec<Item>> {
        let mut items = Vec::new();
        loop {
            let comment = self.comments();
            let line = self
                .lines
                .next()
                .ok_or_else(|| self.error(opened, "this extern type has no `end`"))?;
            let text = line.text.trim();
            if let Some(comment) = comment
                .as_ref()
                .filter(|_| text.is_empty() || text == "end")
            {
                return Err(self.error(comment.line, LOOSE_COMMENT));
            }
            let doc = comment.map(|c| c.text);
            if text == "end" {
                return Ok(items);
            }
            if text.is_empty() {
                continue;
            }
            if let Some(rest) = text.strip_prefix("function ") {
                let function = Function::parse(rest).ok_or_else(|| {
                    self.error(
                        line.number,
                        "expected `function name(self, params): result`",
                    )
                })?;
                let params = match function.params {
                    "self" => "",
                    params => params
                        .strip_prefix("self,")
                        .map(str::trim_start)
                        .ok_or_else(|| {
                            self.error(line.number, "a method's first parameter is `self`")
                        })?,
                };
                let name = Name::Method {
                    owner: owner.into(),
                    name: function.name.into(),
                };
                items.push(Item {
                    name,
                    kind: Kind::Function(function.signature(params)),
                    doc,
                    line: line.number,
                });
                continue;
            }
            let (name, ty) = text
                .split_once(':')
                .filter(|(name, _)| identifier(name))
                .ok_or_else(|| {
                    self.error(
                        line.number,
                        "expected `name: type` or `function name(self, ...)`",
                    )
                })?;
            items.push(Item {
                name: Name::Field {
                    owner: owner.into(),
                    name: name.into(),
                },
                kind: kind_of(ty.trim()),
                doc,
                line: line.number,
            });
        }
    }
}

struct Function<'a> {
    name: &'a str,
    generics: &'a str,
    params: &'a str,
    result: &'a str,
}

impl<'a> Function<'a> {
    fn parse(text: &'a str) -> Option<Self> {
        let open = text.find(['<', '('])?;
        let name = &text[..open];
        let (generics, rest) = match text[open..].strip_prefix('<') {
            Some(after) => {
                let close = after.find('>')?;
                (&text[open..open + close + 2], &after[close + 1..])
            }
            None => ("", &text[open..]),
        };
        let close = closing(rest)?;
        let result = rest[close + 1..].trim_start().strip_prefix(':')?.trim();
        (identifier(name) && !result.is_empty()).then_some(Self {
            name,
            generics,
            params: &rest[1..close],
            result,
        })
    }

    fn signature(&self, params: &str) -> String {
        format!("{}({params}) -> {}", self.generics, self.result)
    }
}

fn kind_of(ty: &str) -> Kind {
    if is_function(ty) {
        Kind::Function(ty.into())
    } else {
        Kind::Value(ty.into())
    }
}

/// Overloads joined by `&` count too.
fn is_function(ty: &str) -> bool {
    let ty = ty.trim();
    let ty = match ty.strip_prefix('<') {
        Some(rest) => match rest.find('>') {
            Some(close) => rest[close + 1..].trim_start(),
            None => return false,
        },
        None => ty,
    };
    if ty.starts_with('(')
        && closing(ty).is_some_and(|close| ty[close + 1..].trim_start().starts_with("->"))
    {
        return true;
    }
    let parts = split_top(ty, '&');
    parts.len() > 1
        && parts.iter().map(|part| part.trim()).all(|part| {
            part.starts_with('(')
                && closing(part) == Some(part.len() - 1)
                && is_function(&part[1..part.len() - 1])
        })
}

fn extends(head: &str) -> Option<Vec<String>> {
    if head.is_empty() {
        return Some(Vec::new());
    }
    let joined = head.strip_suffix('&')?;
    joined
        .split('&')
        .map(str::trim)
        .map(|name| identifier(name).then(|| name.to_owned()))
        .collect()
}

fn identifier(text: &str) -> bool {
    let mut chars = text.chars();
    chars
        .next()
        .is_some_and(|c| c.is_ascii_alphabetic() || c == '_')
        && chars.all(|c| c.is_ascii_alphanumeric() || c == '_')
}

/// Brackets inside string literals don't count.
fn brackets(text: &str) -> Vec<(usize, char, i32)> {
    let mut depth = 0;
    let mut quoted = false;
    let mut found = Vec::new();
    for (i, c) in text.char_indices() {
        match c {
            '"' => quoted = !quoted,
            '(' | '{' | '[' if !quoted => {
                found.push((i, c, depth));
                depth += 1;
            }
            ')' | '}' | ']' if !quoted => {
                depth -= 1;
                found.push((i, c, depth));
            }
            _ => {}
        }
    }
    found
}

fn balanced(text: &str) -> bool {
    let found = brackets(text);
    found.iter().all(|&(_, _, depth)| depth >= 0)
        && found
            .iter()
            .filter(|(_, c, _)| matches!(c, '(' | '{' | '['))
            .count()
            * 2
            == found.len()
}

fn closing(text: &str) -> Option<usize> {
    brackets(text)
        .into_iter()
        .skip(1)
        .find(|&(_, _, depth)| depth == 0)
        .map(|(i, _, _)| i)
}

pub(crate) fn split_top(text: &str, separator: char) -> Vec<&str> {
    let mut depth = 0;
    let mut quoted = false;
    let mut parts = Vec::new();
    let mut start = 0;
    for (i, c) in text.char_indices() {
        match c {
            '"' => quoted = !quoted,
            '(' | '{' | '[' if !quoted => depth += 1,
            ')' | '}' | ']' if !quoted => depth -= 1,
            c if c == separator && depth == 0 && !quoted => {
                parts.push(&text[start..i]);
                start = i + c.len_utf8();
            }
            _ => {}
        }
    }
    parts.push(&text[start..]);
    parts
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str = r#"-- what the file is for

-- numbers for people
declare format: {
    -- "42%"
    percent: (n: number) -> string,
    precision: number,
}

-- true when any is
declare function any<T>(section: T): boolean

-- a shape
declare extern type Path extends Shape with
    frames: number
    -- a line to the point
    function line(self, point: vector): Path
    function close(self): Path
end

-- the latest
export type KeyboardState<T> = T

-- a widget
export type Widget = OptionsEvent & Placement & {
    on_draw: (callback: (ui: Ui) -> ()) -> (),
}

-- one or the other
declare option: ((key: string) -> Handle) & ((key: string, label: string) -> Handle)
declare padding: (number | { top: number? })?
"#;

    fn paths(file: &File) -> Vec<(String, &Kind, Option<&str>)> {
        file.items
            .iter()
            .map(|item| (item.name.path(), &item.kind, item.doc.as_deref()))
            .collect()
    }

    #[test]
    fn every_kind_of_declaration_is_read() {
        let file = parse("sample.d.luau", SAMPLE).unwrap();
        assert_eq!(file.doc.as_deref(), Some("what the file is for"));
        let function = |text: &str| Kind::Function(text.into());
        let value = |text: &str| Kind::Value(text.into());
        let table = |extends: &[&str]| Kind::Table {
            extends: extends.iter().map(|name| name.to_string()).collect(),
        };
        assert_eq!(
            paths(&file),
            [
                ("format".into(), &table(&[]), Some("numbers for people")),
                (
                    "format.percent".into(),
                    &function("(n: number) -> string"),
                    Some("\"42%\"")
                ),
                ("format.precision".into(), &value("number"), None),
                (
                    "any".into(),
                    &function("<T>(section: T) -> boolean"),
                    Some("true when any is")
                ),
                ("Path".into(), &table(&["Shape"]), Some("a shape")),
                ("Path.frames".into(), &value("number"), None),
                (
                    "Path:line".into(),
                    &function("(point: vector) -> Path"),
                    Some("a line to the point")
                ),
                ("Path:close".into(), &function("() -> Path"), None),
                ("KeyboardState".into(), &value("T"), Some("the latest")),
                (
                    "Widget".into(),
                    &table(&["OptionsEvent", "Placement"]),
                    Some("a widget")
                ),
                (
                    "Widget.on_draw".into(),
                    &function("(callback: (ui: Ui) -> ()) -> ()"),
                    None
                ),
                (
                    "option".into(),
                    &function(
                        "((key: string) -> Handle) & ((key: string, label: string) -> Handle)"
                    ),
                    Some("one or the other")
                ),
                (
                    "padding".into(),
                    &value("(number | { top: number? })?"),
                    None
                ),
            ]
        );
        assert_eq!(
            file.items[8].name,
            Name::Type {
                name: "KeyboardState".into(),
                generics: Some("<T>".into())
            }
        );
    }

    #[test]
    fn comment_lines_join_with_newlines() {
        let file = parse("a.d.luau", "-- one\n-- two\ndeclare x: number\n").unwrap();
        assert_eq!(file.doc, None);
        assert_eq!(file.items[0].doc.as_deref(), Some("one\ntwo"));
    }

    #[test]
    fn anything_else_is_an_error_at_its_line() {
        for (text, problem) in [
            (
                "declare x: number\nlocal y = 1\n",
                "a.d.luau:2: `local y = 1` isn't a declaration",
            ),
            (
                "declare x: {\n    a: number,\n",
                "a.d.luau:1: this `{` never closes",
            ),
            (
                "declare x: {\n    a: {\n        b: number },\n}\n",
                "a.d.luau:2: a field's type has to fit",
            ),
            (
                "declare x: number\n\n-- loose\n\ndeclare y: number\n",
                "a.d.luau:3: a comment followed by a blank line",
            ),
            (
                "declare x: {\n    a: number,\n    -- loose\n}\n",
                "a.d.luau:3: a comment followed by a blank line",
            ),
            (
                "declare extern type P with\n    function f(n: number): P\nend\n",
                "a.d.luau:2: a method's first parameter is `self`",
            ),
            (
                "declare extern type P with\n    frames: number\n",
                "a.d.luau:1: this extern type has no `end`",
            ),
            (
                "export type A = B | {\n    a: number,\n}\n",
                "a.d.luau:1: a table written over lines",
            ),
        ] {
            let error = parse("a.d.luau", text).unwrap_err().to_string();
            assert!(error.starts_with(problem), "{text:?} gave {error:?}");
        }
    }

    #[test]
    fn functions_are_told_from_other_types() {
        for ty in [
            "() -> ()",
            "(a: number) -> string",
            "<T>(t: T) -> T",
            "((a: number) -> ()) & ((b: string) -> ())",
        ] {
            assert!(is_function(ty), "{ty}");
        }
        for ty in [
            "number",
            "(number | vector)?",
            "{ f: () -> () }",
            "(() -> ())?",
            "Widget & { a: number }",
        ] {
            assert!(!is_function(ty), "{ty}");
        }
    }
}
