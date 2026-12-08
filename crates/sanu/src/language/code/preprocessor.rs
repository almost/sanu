//! The preprocessor rules that C and C++ share.
//!
//! How C++ uses this: its `Rules` take `spans: preprocessor::spans` (or a function
//! that adds its own spans to these and sorts them) and `check: preprocessor::check`.
//! The Tree-sitter C++ grammar extends the C one, so the node kinds below are the
//! same in both. Leave the directive kinds out of `protected`, as `spans` covers them.
//!
//! What it keeps:
//!
//! - Every directive whole, as one token, with its backslash continuations and
//!   any comment the grammar puts inside it. For `#if`, `#ifdef`, `#elif` and
//!   `#else` that is the line that opens the branch; the code in the branch is
//!   read as code, so an edit in any branch stays marked.
//! - Each directive alone on its lines: `check` refuses a text where one does not
//!   start a line or where code follows it on the same line, which the grammar
//!   accepts but the compiler does not read as a directive. Then no two layouts
//!   that pass can disagree on the line breaks round a directive.
//! - The order of includes, as a directive is a token: an include that moves is
//!   a changed token, never formatting only.
//! - The arguments of a call that may be a macro, as one token byte for byte, as a
//!   macro can turn them into a string with `#`. A call may be a macro when its name
//!   is all capitals or a `#define` in the file names it. Its arguments then never
//!   wrap, and a change of space inside them is a change of code.

use super::super::{Problem, Refusal};
use super::Spans;
use crate::source::Kind;
use difftastic_matching::tree_sitter::{Node, Tree};
use std::collections::HashSet;
use std::ops::Range;

/// Directives that are one node from `#` to the end of their last line.
const WHOLE: &[&str] = &[
    "preproc_include",
    "preproc_def",
    "preproc_function_def",
    "preproc_call",
];

/// Directives that open a branch, and the field where their line ends: the
/// condition, the name, or nothing for `#else`.
const BRANCHES: &[(&str, Option<&str>)] = &[
    ("preproc_if", Some("condition")),
    ("preproc_elif", Some("condition")),
    ("preproc_ifdef", Some("name")),
    ("preproc_elifdef", Some("name")),
    ("preproc_else", None),
];

/// Every directive and every argument list of a call that may be a macro, each as
/// one token, in text order.
pub fn spans(text: &str, tree: &Tree) -> Spans {
    let found = find(text, tree);
    let macros = found
        .calls
        .into_iter()
        .filter(|(name, _)| found.defined.contains(name.as_str()) || is_capitals(name));
    let mut spans: Vec<Range<usize>> = found.directives;
    spans.extend(macros.map(|(_, arguments)| arguments));
    spans.sort_by_key(|span| (span.start, std::cmp::Reverse(span.end)));
    // A macro call inside a directive is part of it.
    let mut kept: Vec<Range<usize>> = Vec::with_capacity(spans.len());
    for span in spans {
        if kept.last().is_none_or(|last| span.start >= last.end) {
            kept.push(span);
        }
    }
    Spans {
        whole: kept
            .into_iter()
            .map(|span| (trimmed(text, span), Kind::Name))
            .collect(),
        fixed: vec![],
    }
}

/// Refuses a text where a directive does not stand alone on its lines.
pub fn check(text: &str, tree: &Tree) -> Result<(), Refusal> {
    // The syntax check names a broken file better.
    if tree.root_node().has_error() {
        return Ok(());
    }
    for directive in find(text, tree).directives {
        let directive = trimmed(text, directive);
        let line_start = text[..directive.start].rfind('\n').map_or(0, |at| at + 1);
        let before = &text[line_start..directive.start];
        let joined = text[..line_start]
            .trim_end_matches(['\n', '\r'])
            .ends_with('\\');
        let alone = before.chars().all(|c| c == ' ' || c == '\t') && !joined;
        let after = rest_is_blank(&text[directive.end..]);
        if !alone || !after {
            let detail = match alone {
                false => "a directive that does not start its line",
                true => "code after a directive on its line",
            };
            return Err(Refusal {
                problem: Problem::Unchecked,
                detail: detail.into(),
                from_line: Some(text[..directive.start].matches('\n').count() + 1),
                to_line: None,
            });
        }
    }
    Ok(())
}

/// Whether nothing but spaces and comments comes before the next line.
fn rest_is_blank(mut rest: &str) -> bool {
    loop {
        rest = rest.trim_start_matches([' ', '\t']);
        if rest.is_empty() || rest.starts_with(['\n', '\r']) || rest.starts_with("//") {
            return true;
        }
        let Some(comment) = rest.strip_prefix("/*") else {
            return false;
        };
        let Some(end) = comment.find("*/") else {
            return true;
        };
        rest = &comment[end + 2..];
    }
}

fn is_capitals(name: &str) -> bool {
    name.chars().any(|c| c.is_ascii_uppercase())
        && name
            .chars()
            .all(|c| c.is_ascii_uppercase() || c.is_ascii_digit() || c == '_')
}

#[derive(Default)]
struct Found {
    /// Each directive's bytes, as far as its nodes go.
    directives: Vec<Range<usize>>,
    /// The names `#define` gives.
    defined: HashSet<String>,
    /// Each call by a plain name, with the bytes of its arguments.
    calls: Vec<(String, Range<usize>)>,
}

fn find(text: &str, tree: &Tree) -> Found {
    let mut found = Found::default();
    let mut cursor = tree.walk();
    'tree: loop {
        let node = cursor.node();
        let kind = node.kind();
        if WHOLE.contains(&kind) {
            found.directives.push(node.byte_range());
            if let Some(name) = node.child_by_field_name("name")
                && matches!(kind, "preproc_def" | "preproc_function_def")
            {
                found.defined.insert(text[name.byte_range()].to_string());
            }
        } else {
            if let Some((_, field)) = BRANCHES.iter().find(|(it, _)| *it == kind) {
                found.directives.push(head(node, *field));
            } else if kind == "#endif" {
                found.directives.push(node.byte_range());
            } else if kind == "call_expression"
                && let Some(function) = node.child_by_field_name("function")
                && function.kind() == "identifier"
                && let Some(arguments) = node.child_by_field_name("arguments")
            {
                let name = text[function.byte_range()].to_string();
                found.calls.push((name, arguments.byte_range()));
            }
            if cursor.goto_first_child() {
                continue;
            }
        }
        while !cursor.goto_next_sibling() {
            if !cursor.goto_parent() {
                break 'tree;
            }
        }
    }
    found.directives.retain(|range| !range.is_empty());
    found.directives.sort_by_key(|range| range.start);
    found
}

/// The line that opens a branch: from its `#` to the end of the field, or the
/// directive alone.
fn head(node: Node<'_>, field: Option<&str>) -> Range<usize> {
    let end = field
        .and_then(|field| node.child_by_field_name(field))
        .or_else(|| node.child(0))
        .map_or(node.start_byte(), |last| last.end_byte());
    node.start_byte()..end
}

fn trimmed(text: &str, range: Range<usize>) -> Range<usize> {
    let bytes = &text[range.clone()];
    let start = range.start + (bytes.len() - bytes.trim_start().len());
    let end = range.end - (bytes.len() - bytes.trim_end().len());
    start..end.max(start)
}
