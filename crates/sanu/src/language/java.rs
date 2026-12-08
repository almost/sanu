//! Java, laid out by the shared engine in `code`. Strings, text blocks and
//! characters stay whole, so a text block keeps its contents and the indentation
//! of its closing delimiter. Java turns `\u` escapes into characters before it
//! reads tokens or comments, so one in code, or one in a comment that could end
//! the comment, leaves the file as written.

use super::code::{Code, Rules, declarations::by_name, no_meaningful_space, no_spans, not_pinned};
use super::{Problem, Refusal};
use crate::declarations::Kind as Declares;
use crate::source::Kind;
use difftastic_matching::tree_sitter::Tree;
use std::ops::Range;

pub static JAVA: Code = Code {
    rules: Rules {
        name: "Java",
        grammar: || tree_sitter_java_orchard::LANGUAGE.into(),
        formatter: super::code::Formatter::Own,
        lays_out: true,
        comments: &["line_comment", "block_comment"],
        protected: &[
            ("string_literal", Kind::String),
            ("character_literal", Kind::String),
        ],
        spans: no_spans,
        lists: &[
            "argument_list",
            "formal_parameters",
            "array_initializer",
            "element_value_array_initializer",
            "annotation_argument_list",
            "type_arguments",
            "type_parameters",
            "inferred_parameters",
            "enum_body",
            "record_pattern_body",
            "type_list",
            "throws",
        ],
        binary: &["binary_expression"],
        assignments: &["variable_declarator", "assignment_expression"],
        chains: &["method_invocation"],
        chain_signs: &["."],
        chain_objects: &[],
        chain_suffixes: &[],
        angle_brackets: &["type_arguments", "type_parameters"],
        newline_ends_statements: false,
        newline_free_inside: &[],
        meaningful_space: no_meaningful_space,
        pinned: not_pinned,
        unbroken: &[],
        protected_spaces: false,
        routines: &[
            "class_declaration",
            "interface_declaration",
            "enum_declaration",
            "record_declaration",
            "annotation_type_declaration",
            "method_declaration",
            "constructor_declaration",
            "compact_constructor_declaration",
        ],
        statements: &[
            "package_declaration",
            "import_declaration",
            "field_declaration",
            "constant_declaration",
            "static_initializer",
            "local_variable_declaration",
            "expression_statement",
            "return_statement",
            "throw_statement",
            "yield_statement",
            "break_statement",
            "continue_statement",
            "assert_statement",
            "if_statement",
            "for_statement",
            "enhanced_for_statement",
            "while_statement",
            "do_statement",
            "try_statement",
            "try_with_resources_statement",
            "synchronized_statement",
            "labeled_statement",
            "switch_expression",
            "explicit_constructor_invocation",
        ],
        bodies: &[],
        scopes: &[
            ("class_declaration", Declares::Class),
            ("interface_declaration", Declares::Trait),
            ("enum_declaration", Declares::Class),
            ("record_declaration", Declares::Class),
            ("annotation_type_declaration", Declares::Trait),
        ],
        declared: by_name,
        same_tree: false,
        continuation: "    ",
        check: unicode_escapes,
    },
};

const STRINGS: [&str; 2] = ["string_literal", "character_literal"];
const COMMENTS: [&str; 2] = ["line_comment", "block_comment"];

/// Refuses a `\u` escape that Java reads before it finds the tokens and comments,
/// where it could change them: one in code, or one in a comment that stands for a
/// line break, `*` or `/`, which could end the comment. One in a string or a
/// character literal is the literal's business, and its bytes stay as written.
fn unicode_escapes(text: &str, tree: &Tree) -> Result<(), Refusal> {
    if !text.contains("\\u") {
        return Ok(());
    }
    let (mut strings, mut comments) = (vec![], vec![]);
    let mut cursor = tree.walk();
    'tree: loop {
        let node = cursor.node();
        if STRINGS.contains(&node.kind()) {
            strings.push(node.byte_range());
        } else if COMMENTS.contains(&node.kind()) {
            comments.push(node.byte_range());
        } else if cursor.goto_first_child() {
            continue;
        }
        while !cursor.goto_next_sibling() {
            if !cursor.goto_parent() {
                break 'tree;
            }
        }
    }
    let inside = |ranges: &[Range<usize>], at: usize| ranges.iter().any(|it| it.contains(&at));
    let outside = text.match_indices("\\u").map(|(at, _)| at).find(|&at| {
        // `\\u` is a backslash and a `u`: only a backslash after an even number of
        // them starts an escape.
        let before = text[..at].bytes().rev().take_while(|&b| b == b'\\').count();
        if before % 2 == 1 || inside(&strings, at) {
            return false;
        }
        !inside(&comments, at) || escaped(&text[at + 1..]).is_none_or(|c| "\n\r*/".contains(c))
    });
    match outside {
        None => Ok(()),
        Some(at) => Err(Refusal {
            problem: Problem::Unchecked,
            detail: "a \\u escape outside a string, which Java reads before its tokens".into(),
            from_line: Some(text[..at].matches('\n').count() + 1),
            to_line: None,
        }),
    }
}

/// The character that a `u`, any more `u`s and four hex digits stand for.
fn escaped(text: &str) -> Option<char> {
    let digits = text.trim_start_matches('u');
    let hex = digits
        .get(..4)
        .filter(|it| it.bytes().all(|b| b.is_ascii_hexdigit()))?;
    char::from_u32(u32::from_str_radix(hex, 16).ok()?)
}
