//! Ruby, laid out by the shared engine in `code`, for `.rb`, `.rake` and
//! `.gemspec` files.
//!
//! A newline ends a Ruby statement unless the line ends with an operator, a comma
//! or an open bracket, so a line breaks only there and before the `.` or `&.` of
//! a call chain, and two layouts must give the same syntax tree. A space can
//! decide what a line means: `foo -1` passes `-1` to `foo`, while `foo - 1`
//! subtracts, and `foo [1]` and `foo (a), b` pass arguments where `foo[1]` and
//! `foo(a), b` do not. Two layouts must agree on each such space, and a change
//! to one shows.
//!
//! A heredoc's body starts on the line after the one that opens it, so that line
//! never breaks, and the body keeps every byte. Magic comments such as
//! `# frozen_string_literal: true` count only on the first lines, so they stay on
//! their lines, and the data after `__END__` stays as written.

use super::code::{
    Code, Rules,
    declarations::{self, Named},
    no_check, no_spans,
};
use crate::declarations::Kind as Declares;
use crate::source::{Kind, Source};
use difftastic_matching::tree_sitter::Node;

pub static RUBY: Code = Code {
    rules: Rules {
        name: "Ruby",
        grammar: || tree_sitter_ruby::LANGUAGE.into(),
        formatter: super::code::Formatter::Own,
        lays_out: true,
        comments: &["comment"],
        protected: &[
            ("string", Kind::String),
            ("character", Kind::String),
            ("regex", Kind::String),
            ("subshell", Kind::String),
            ("delimited_symbol", Kind::String),
            ("string_array", Kind::String),
            ("symbol_array", Kind::String),
            ("heredoc_beginning", Kind::String),
            ("heredoc_body", Kind::String),
            ("uninterpreted", Kind::String),
        ],
        spans: no_spans,
        lists: &[
            "argument_list",
            "array",
            "hash",
            "method_parameters",
            "lambda_parameters",
            "block_parameters",
            "element_reference",
        ],
        binary: &["binary"],
        assignments: &["assignment", "operator_assignment"],
        // Ruby reads a line that starts with `.` or `&.` as going on.
        chains: &["call"],
        chain_signs: &[".", "&."],
        chain_objects: &["call"],
        chain_suffixes: &[],
        angle_brackets: &[],
        newline_ends_statements: true,
        newline_free_inside: &[],
        meaningful_space: argument_start,
        pinned: magic_comment,
        unbroken: &["heredoc_beginning"],
        protected_spaces: true,
        routines: &[
            "class",
            "module",
            "singleton_class",
            "method",
            "singleton_method",
        ],
        statements: &[
            "assignment",
            "operator_assignment",
            "if",
            "unless",
            "while",
            "until",
            "for",
            "case",
            "case_match",
            "begin",
            "return",
            "if_modifier",
            "unless_modifier",
            "rescue_modifier",
        ],
        bodies: &[],
        scopes: &[
            ("class", Declares::Class),
            ("module", Declares::Module),
            // `class << self`, whose methods belong to the class.
            ("singleton_class", Declares::Class),
        ],
        declared,
        same_tree: true,
        continuation: "  ",
        check: no_check,
    },
};

/// Signs that start an argument when a space comes before them and none after,
/// right after a word that may name a method.
const SIGNS: &str = "-+*&!~:?/%<";

/// Whether this token starts an argument because of the spaces round it, as `-1`
/// in `foo -1`, `[1]` in `foo [1]` and `(a)` in `foo (a), b`.
fn argument_start(source: &Source, token: usize) -> bool {
    let Some(before) = token.checked_sub(1) else {
        return false;
    };
    let (start, end) = (
        source.tokens[before].range.end,
        source.tokens[token].range.start,
    );
    let gap = &source.text[start..end];
    if gap.is_empty() || gap.contains('\n') || !is_word(source.token_text(before)) {
        return false;
    }
    let text = source.token_text(token);
    match text.chars().next() {
        Some('(' | '[') => true,
        Some(c) if SIGNS.contains(c) => {
            // A sign on its own starts an argument when what follows hugs it; one
            // that holds more, such as `:name` or `/pattern/`, already does.
            let lone = text.chars().all(|c| SIGNS.contains(c));
            !lone
                || source
                    .tokens
                    .get(token + 1)
                    .is_some_and(|next| next.range.start == source.tokens[token].range.end)
        }
        _ => false,
    }
}

/// A name that may call a method: `foo`, `Foo`, `empty?`, `save!`.
fn is_word(text: &str) -> bool {
    let body = text.strip_suffix(['?', '!']).unwrap_or(text);
    body.starts_with(|c: char| c.is_alphabetic() || c == '_')
        && body.chars().all(|c| c.is_alphanumeric() || c == '_')
}

/// A shebang or a magic comment before any code, which Ruby reads only there:
/// `encoding` only on the first line or after a shebang.
fn magic_comment(source: &Source, token: usize) -> bool {
    let leading = source.tokens[..=token]
        .iter()
        .all(|token| token.kind == Kind::Comment);
    if !leading {
        return false;
    }
    let text = source.token_text(token);
    if text.starts_with("#!") {
        return token == 0;
    }
    let text = text.to_lowercase().replace('-', "_");
    [
        "coding:",
        "coding=",
        "frozen_string_literal:",
        "warn_indent:",
        "shareable_constant_value:",
    ]
    .iter()
    .any(|magic| text.contains(magic))
}

/// `def self.make` is keyed by `self`, apart from an instance method `make`, and
/// `class << self` is named by what follows the `<<`.
fn declared(node: Node<'_>, text: &str, kind: Declares) -> Option<Named> {
    let field = |name: &str| {
        node.child_by_field_name(name)
            .map(|it| text[it.byte_range()].to_string())
    };
    match node.kind() {
        "singleton_class" => Some(Named {
            kind,
            name: field("value")?,
            key: Some("<<".to_string()),
        }),
        "singleton_method" => Some(Named {
            kind,
            name: field("name")?,
            key: field("object"),
        }),
        _ => declarations::by_name(node, text, kind),
    }
}
