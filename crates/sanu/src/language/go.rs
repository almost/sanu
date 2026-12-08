//! Go, laid out by the shared engine in `code`.
//!
//! Go ends a statement at a line break after an identifier, a literal, a closing
//! bracket, `return`, `break`, `++` and a few more, so a line may break only after
//! a comma, an opening bracket, a binary operator or an assignment's sign, where
//! it never can. The
//! printer never breaks before a closing bracket, so a list keeps its last element
//! on that bracket's line and needs no trailing comma. Any other line break that
//! comes or goes is a change.
//!
//! Strings, raw strings and runes stay whole. Comments keep their text and place,
//! so build constraints, `//go:` and cgo directives and the cgo preamble before
//! `import "C"` stay as written. Beside those a line break or blank line that
//! comes or goes is a change too, as it can decide whether Go reads them. A
//! `//line` directive numbers the lines after it, so a file with one shows as
//! written.

use super::code::{
    Code, Rules,
    declarations::{self, Named},
    no_meaningful_space, no_spans, not_pinned,
};
use super::{Plugin, Problem, Refusal};
use crate::declarations::{Declaration, Kind as Declares};
use crate::matcher::Matches;
use crate::source::{Kind, Source};
use difftastic_matching::tree_sitter::{Node, Tree};

/// The shared engine, with a check of the lines round directives on top.
pub struct Go {
    code: Code,
}

pub static GO: Go = Go {
    code: Code {
        rules: Rules {
            name: "Go",
            grammar: || tree_sitter_go::LANGUAGE.into(),
            formatter: super::code::Formatter::Own,
            lays_out: true,
            spans: no_spans,
            comments: &["comment"],
            protected: &[
                ("interpreted_string_literal", Kind::String),
                ("raw_string_literal", Kind::String),
                ("rune_literal", Kind::String),
            ],
            lists: &[
                "argument_list",
                "parameter_list",
                "literal_value",
                "type_arguments",
                "type_parameter_list",
                "expression_list",
            ],
            binary: &["binary_expression"],
            // `=`, `:=` and `+=` leave Go nothing to end a statement at.
            assignments: &[
                "assignment_statement",
                "short_var_declaration",
                "var_spec",
                "const_spec",
            ],
            // Go must break after the dot of a chain, and the engine breaks before it.
            chains: &[],
            chain_signs: &[],
            chain_objects: &[],
            chain_suffixes: &[],
            angle_brackets: &[],
            newline_ends_statements: true,
            // Go reads a line break inside brackets as it does outside them.
            newline_free_inside: &[],
            meaningful_space: no_meaningful_space,
            pinned: not_pinned,
            unbroken: &[],
            protected_spaces: false,
            routines: &[
                "function_declaration",
                "method_declaration",
                "type_declaration",
            ],
            statements: &[
                "package_clause",
                "import_declaration",
                "const_declaration",
                "var_declaration",
                "short_var_declaration",
                "assignment_statement",
                "expression_statement",
                "inc_statement",
                "dec_statement",
                "send_statement",
                "return_statement",
                "go_statement",
                "defer_statement",
                "if_statement",
                "for_statement",
                "expression_switch_statement",
                "type_switch_statement",
                "select_statement",
                "labeled_statement",
                "break_statement",
                "continue_statement",
                "goto_statement",
                "fallthrough_statement",
            ],
            // An `if` has its block as `consequence`, and a `switch` or `select`
            // its cases after a `{`.
            bodies: &["block", "{"],
            scopes: &[],
            declared,
            same_tree: true,
            continuation: "\t",
            check: line_directives,
        },
    },
};

impl Plugin for Go {
    fn read(&self, text: &str) -> Source {
        self.code.read(text)
    }

    fn format(&self, text: &str, width: u16) -> Result<String, Refusal> {
        self.code.format(text, width)
    }

    fn same_meaning(&self, from: &Source, to: &Source) -> Result<(), Refusal> {
        self.code.same_meaning(from, to)?;
        directive_lines(from, to)
    }

    fn equivalent_layouts(&self, old: &Source, new: &Source) -> bool {
        self.code.equivalent_layouts(old, new) && directive_lines(old, new).is_ok()
    }

    fn declarations(&self, source: &Source) -> Vec<Declaration> {
        self.code.declarations(source)
    }

    fn require_checked_breaks(&self) -> bool {
        self.code.require_checked_breaks()
    }

    fn finish_matches(&self, matched: &mut Matches, old: &Source, new: &Source) {
        self.code.finish_matches(matched, old, new);
    }

    fn settle_punctuation(&self) -> bool {
        self.code.settle_punctuation()
    }
}

/// Refuses a `//line` or `/*line` directive, as it numbers the lines after it and
/// a layout would move them.
fn line_directives(text: &str, tree: &Tree) -> Result<(), Refusal> {
    if !text.contains("line ") {
        return Ok(());
    }
    let mut cursor = tree.walk();
    'tree: loop {
        let node = cursor.node();
        if node.kind() == "comment" {
            let comment = &text[node.byte_range()];
            if comment.starts_with("//line ") || comment.starts_with("/*line ") {
                return Err(Refusal {
                    problem: Problem::Unchecked,
                    detail: "a line directive, which numbers the lines after it".into(),
                    from_line: Some(node.start_position().row + 1),
                    to_line: None,
                });
            }
        } else if cursor.goto_first_child() {
            continue;
        }
        while !cursor.goto_next_sibling() {
            if !cursor.goto_parent() {
                break 'tree;
            }
        }
    }
    Ok(())
}

/// Comments that start like these are read by the go command, the compiler or
/// cgo, which look at whole lines.
const DIRECTIVES: [&str; 5] = ["//go:", "// +build", "//+build", "//export ", "//extern "];

/// Whether a comment is a directive or part of the cgo preamble, the comments
/// right before `import "C"`.
fn pinned(source: &Source, token: usize) -> bool {
    if source.tokens[token].kind != Kind::Comment {
        return false;
    }
    let text = source.token_text(token);
    if DIRECTIVES.iter().any(|it| text.starts_with(it)) {
        return true;
    }
    let mut code = (token + 1..source.tokens.len())
        .filter(|&it| source.tokens[it].kind != Kind::Comment)
        .map(|it| source.token_text(it));
    code.next() == Some("import") && code.next() == Some("\"C\"")
}

/// Refuses a layout that adds or removes a line break before or after a directive
/// or the cgo preamble. Called once the tokens and comments are known to agree,
/// so the two sides hold the same tokens in the same order.
fn directive_lines(from: &Source, to: &Source) -> Result<(), Refusal> {
    let breaks = |source: &Source, token: usize| {
        let start = token
            .checked_sub(1)
            .map_or(0, |it| source.tokens[it].range.end);
        let end = source
            .tokens
            .get(token + 1)
            .map_or(source.text.len(), |it| it.range.start);
        let range = &source.tokens[token].range;
        (
            source.text[start..range.start].matches('\n').count(),
            source.text[range.end..end].matches('\n').count(),
        )
    };
    let tokens = from.tokens.len().min(to.tokens.len());
    for token in 0..tokens {
        if (pinned(from, token) || pinned(to, token)) && breaks(from, token) != breaks(to, token) {
            return Err(Refusal {
                problem: Problem::Comment,
                detail: "Go line breaks beside a directive or the cgo preamble changed".into(),
                from_line: Some(from.line_at(from.tokens[token].range.start)),
                to_line: Some(to.line_at(to.tokens[token].range.start)),
            });
        }
    }
    Ok(())
}

/// A method is named by itself and keyed by its receiver's type, which is not a
/// scope round it in Go.
fn declared(node: Node<'_>, text: &str, kind: Declares) -> Option<Named> {
    let mut named = declarations::by_name(node, text, kind)?;
    if node.kind() == "method_declaration" {
        let receiver = node.child_by_field_name("receiver")?;
        named.kind = Declares::Method;
        named.key =
            first_of(receiver, "type_identifier").map(|it| text[it.byte_range()].to_string());
    }
    Some(named)
}

/// The first node of this kind in the tree under this one.
fn first_of<'a>(node: Node<'a>, kind: &str) -> Option<Node<'a>> {
    let mut cursor = node.walk();
    'tree: loop {
        if cursor.node().kind() == kind {
            return Some(cursor.node());
        }
        if cursor.goto_first_child() {
            continue;
        }
        loop {
            if cursor.node().id() == node.id() {
                return None;
            }
            if cursor.goto_next_sibling() {
                continue 'tree;
            }
            if !cursor.goto_parent() {
                return None;
            }
        }
    }
}
