//! PHP, laid out by the shared engine in `code`.
//!
//! A PHP file is a template: PHP prints every byte outside its tags, and eats one
//! newline straight after a `?>`. So each stretch of template, from a `?>` to the
//! next `<?php` or `<?=` (or the end of the file), and from the start of the file
//! to the first tag, is one token kept byte for byte, spaces and newlines at its
//! ends too. A region of PHP that shares a line with template text stays as
//! written; the rest wraps like other free-form code. Strings, heredocs and
//! nowdocs stay whole, which keeps the indentation of a closing marker that PHP
//! strips from each line of the body. Everything after `__halt_compiler()` is
//! data, so a file with one shows as written.

use super::code::{Code, Rules, Spans, declarations::by_name, no_meaningful_space, not_pinned};
use super::{Problem, Refusal};
use crate::declarations::Kind as Declares;
use crate::source::Kind;
use difftastic_matching::tree_sitter::{Node, Tree};
use std::ops::Range;

pub static PHP: Code = Code {
    rules: Rules {
        name: "PHP",
        grammar: || tree_sitter_php::LANGUAGE_PHP.into(),
        formatter: super::code::Formatter::Own,
        lays_out: true,
        comments: &["comment"],
        protected: &[
            ("string", Kind::String),
            ("encapsed_string", Kind::String),
            ("heredoc", Kind::String),
            ("nowdoc", Kind::String),
            ("shell_command_expression", Kind::String),
        ],
        lists: &[
            "arguments",
            "formal_parameters",
            "array_creation_expression",
            "list_literal",
            "anonymous_function_use_clause",
            "attribute_group",
            "namespace_use_group",
            "match_block",
        ],
        binary: &["binary_expression"],
        assignments: &[
            "assignment_expression",
            "augmented_assignment_expression",
            "reference_assignment_expression",
        ],
        // `$a->b()->c()` breaks before `->c`; `$this->items->push()` stays whole.
        chains: &["member_call_expression", "nullsafe_member_call_expression"],
        chain_signs: &["->", "?->"],
        chain_objects: &[
            "member_call_expression",
            "nullsafe_member_call_expression",
            "scoped_call_expression",
            "function_call_expression",
        ],
        chain_suffixes: &[],
        angle_brackets: &[],
        newline_ends_statements: false,
        newline_free_inside: &[],
        meaningful_space: no_meaningful_space,
        pinned: not_pinned,
        unbroken: &[],
        protected_spaces: false,
        routines: &[
            "class_declaration",
            "interface_declaration",
            "trait_declaration",
            "enum_declaration",
            "function_definition",
            "method_declaration",
        ],
        statements: &[
            "namespace_definition",
            "namespace_use_declaration",
            "use_declaration",
            "const_declaration",
            "property_declaration",
            "enum_case",
            "expression_statement",
            "echo_statement",
            "return_statement",
            "unset_statement",
            "global_declaration",
            "function_static_declaration",
            "break_statement",
            "continue_statement",
            "if_statement",
            "for_statement",
            "foreach_statement",
            "while_statement",
            "do_statement",
            "switch_statement",
            "try_statement",
            "declare_statement",
        ],
        bodies: &[],
        scopes: &[
            ("class_declaration", Declares::Class),
            ("interface_declaration", Declares::Trait),
            ("trait_declaration", Declares::Trait),
            ("enum_declaration", Declares::Class),
            ("namespace_definition", Declares::Module),
        ],
        declared: by_name,
        same_tree: false,
        continuation: "    ",
        check: halt_compiler,
        spans: template,
    },
};

/// The template text, each stretch one whole span, and the regions of PHP that
/// share a line with some of it, which stay as written.
fn template(text: &str, tree: &Tree) -> Spans {
    let mut whole = vec![];
    let root = tree.root_node();
    // From the start of the file to the end of the first tag, or all of it.
    let mut cursor = root.walk();
    let first_tag = root
        .children(&mut cursor)
        .take(2)
        .find(|child| child.kind() == "php_tag");
    match first_tag {
        Some(tag) => whole.push(0..tag.end_byte()),
        None if root
            .named_child(0)
            .is_none_or(|child| child.kind() == "text") =>
        {
            whole.push(0..text.len());
        }
        None => {}
    }
    let mut cursor = tree.walk();
    'tree: loop {
        let node = cursor.node();
        if node.kind() == "text_interpolation" {
            whole.push(interpolation(text, node));
        } else if cursor.goto_first_child() {
            continue;
        }
        while !cursor.goto_next_sibling() {
            if !cursor.goto_parent() {
                break 'tree;
            }
        }
    }
    whole.sort_by_key(|range| range.start);
    whole.dedup();
    // The PHP between each stretch of template and the next.
    let mut fixed = vec![];
    for (index, span) in whole.iter().enumerate() {
        let end = whole.get(index + 1).map_or(text.len(), |next| next.start);
        if span.end >= end {
            continue;
        }
        let line_start = text[..span.end].rfind('\n').map_or(0, |at| at + 1);
        let before = &text[line_start..span.end];
        let before = &before[..before.rfind("<?").unwrap_or(0)];
        let line_end = text[end..].find('\n').map_or(text.len(), |at| end + at);
        let after = whole.get(index + 1).map_or("", |_| &text[end..line_end]);
        let after = after.strip_prefix("?>").unwrap_or(after);
        if !before.trim().is_empty() || !after.trim().is_empty() {
            fixed.push(span.end..end);
        }
    }
    let whole = whole.into_iter().map(|span| (span, Kind::String)).collect();
    Spans { whole, fixed }
}

/// A `?>`, the text after it and the tag that opens PHP again. When no tag does,
/// the text runs to the end of the file, newlines and all.
fn interpolation(text: &str, node: Node<'_>) -> Range<usize> {
    let mut cursor = node.walk();
    let reopens = node
        .children(&mut cursor)
        .last()
        .is_some_and(|last| last.kind() == "php_tag");
    match reopens {
        true => node.byte_range(),
        false => node.start_byte()..text.len(),
    }
}

/// PHP reads nothing after `__halt_compiler();`, so what follows is data that the
/// grammar would read as code.
fn halt_compiler(text: &str, tree: &Tree) -> Result<(), Refusal> {
    if !text.to_ascii_lowercase().contains("__halt_compiler") {
        return Ok(());
    }
    let mut cursor = tree.walk();
    'tree: loop {
        let node = cursor.node();
        if node.kind() == "name" && text[node.byte_range()].eq_ignore_ascii_case("__halt_compiler")
        {
            return Err(Refusal {
                problem: Problem::Unchecked,
                detail: "data after __halt_compiler(), which PHP does not read".into(),
                from_line: Some(node.start_position().row + 1),
                to_line: None,
            });
        }
        if cursor.goto_first_child() {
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
