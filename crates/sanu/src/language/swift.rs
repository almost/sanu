//! Swift, laid out by the shared engine in `code`.
//!
//! Swift reads an operator as prefix, postfix or infix by the spaces round it:
//! `a - b`, `a -b` and `a- b` are three different things. So the space or its
//! absence on each side of an operator means something: the printer never breaks
//! a line where there is no space, and a change there is an edit. A newline can
//! end a statement, so a line breaks only where Swift must go on: after an opening
//! bracket or a comma in a list, after an infix operator or the `=` of a
//! declaration, and before the `.` of a call chain. Two layouts must also give the
//! same syntax tree. Strings, multiline strings and extended-delimiter strings stay
//! whole, which keeps the indentation that a multiline string's closing `"""`
//! strips from its lines. The grammar reads every `#if` branch, whether a build
//! takes it or not, so an edit in any branch shows. Where it cannot read a branch,
//! or reads a directive as part of an expression, as in a chain of calls, the file
//! shows as written.

use super::code::{
    Code, Rules,
    declarations::{self, Named},
    no_spans, not_pinned,
};
use super::{Problem, Refusal};
use crate::declarations::Kind as Declares;
use crate::source::{Kind, Source};
use difftastic_matching::tree_sitter::{Node, Tree};

pub static SWIFT: Code = Code {
    rules: Rules {
        name: "Swift",
        grammar: || tree_sitter_swift::LANGUAGE.into(),
        formatter: super::code::Formatter::Own,
        lays_out: true,
        comments: &["comment", "multiline_comment", "shebang_line"],
        spans: no_spans,
        protected: &[
            ("line_string_literal", Kind::String),
            ("multi_line_string_literal", Kind::String),
            ("raw_string_literal", Kind::String),
            // A `!` that forces a value. The scanner reads it as a leaf of its own
            // or as a node round a `!`, and which one differs between a native
            // build and WebAssembly (it shifts `1UL` by 32, which is 0 where a
            // long has 32 bits), so it is one sign either way.
            ("bang", Kind::Punctuation),
            ("regex_literal", Kind::Regex),
        ],
        // Function parameters have no node of their own, so their declaration
        // breaks after its commas but not after its `(`.
        lists: &[
            "value_arguments",
            "array_literal",
            "dictionary_literal",
            "tuple_expression",
            "tuple_type",
            "type_arguments",
            "type_parameters",
            "capture_list",
            "function_declaration",
            "init_declaration",
            "protocol_function_declaration",
            "subscript_declaration",
            "lambda_function_type_parameters",
            "enum_entry",
        ],
        // Not `infix_expression`, whose operator is a named node, and which the
        // grammar also gives to `a != nil`.
        binary: &[
            "additive_expression",
            "multiplicative_expression",
            "comparison_expression",
            "equality_expression",
            "conjunction_expression",
            "disjunction_expression",
            "nil_coalescing_expression",
            "bitwise_operation",
        ],
        assignments: &["property_declaration", "assignment"],
        // A line may start with `.` to go on with a chain.
        chains: &["navigation_expression"],
        chain_signs: &["."],
        chain_objects: &["call_expression"],
        chain_suffixes: &["navigation_suffix"],
        angle_brackets: &["type_arguments", "type_parameters"],
        newline_ends_statements: true,
        // Inside these Swift reads a line break as a space, but not before a `(`,
        // `[` or `{`, which `meaningful_space` sees to.
        newline_free_inside: &["(", "["],
        meaningful_space,
        pinned: not_pinned,
        unbroken: &[],
        protected_spaces: false,
        routines: &[
            "class_declaration",
            "protocol_declaration",
            "function_declaration",
            "protocol_function_declaration",
            "init_declaration",
            "deinit_declaration",
            "subscript_declaration",
            "typealias_declaration",
        ],
        statements: &[
            "import_declaration",
            "property_declaration",
            "protocol_property_declaration",
            "assignment",
            "if_statement",
            "guard_statement",
            "for_statement",
            "while_statement",
            "repeat_while_statement",
            "do_statement",
            "switch_statement",
            "control_transfer_statement",
            "enum_entry",
        ],
        bodies: &[
            "class_body",
            "protocol_body",
            "enum_class_body",
            "function_body",
            "computed_property",
            "{",
        ],
        scopes: &[
            // Also a struct, an enum, an actor and an extension, which is an impl.
            ("class_declaration", Declares::Class),
            ("protocol_declaration", Declares::Trait),
        ],
        declared,
        same_tree: true,
        continuation: "    ",
        check: directives,
    },
};

/// The characters of Swift's operators that the grammar's ASCII set holds.
const OPERATOR: &str = "/=-+!*%<>&|^~?.";

/// Whether a token is an operator, or a sign made of operator characters such as
/// `->`, `?` or `.`, whose spaces Swift reads.
fn operator(source: &Source, token: usize) -> bool {
    let kind = source.tokens[token].kind;
    let text = source.token_text(token);
    !matches!(
        kind,
        Kind::String | Kind::Regex | Kind::Comment | Kind::Open | Kind::Close | Kind::Comma
    ) && !text.is_empty()
        && text.chars().all(|c| OPERATOR.contains(c))
}

/// The code token before this one.
fn before(source: &Source, token: usize) -> Option<usize> {
    (0..token)
        .rev()
        .find(|&it| source.tokens[it].kind != Kind::Comment)
}

fn gap(source: &Source, before: usize, token: usize) -> &str {
    &source.text[source.tokens[before].range.end..source.tokens[token].range.start]
}

/// The space before a token means something when the token is an operator or
/// follows one. A `.` may start a line to go on with a chain, so before a `.`
/// that follows no operator only a space on the same line counts, and after a `.`
/// any space at all. A `(`, `[` or `{` that starts a line after code that could
/// end an expression starts a new one, where on the same line it would call,
/// subscript or pass a closure, so there a line break counts. After an opening
/// bracket, a comma, a `:` or a `;`, which Swift counts as space, neither does.
fn meaningful_space(source: &Source, token: usize) -> bool {
    if source.tokens[token].kind == Kind::Comment {
        return false;
    }
    let Some(previous) = before(source, token) else {
        return false;
    };
    let after_operator = operator(source, previous);
    let previous_text = source.token_text(previous);
    let goes_on = matches!(source.tokens[previous].kind, Kind::Open | Kind::Comma)
        || matches!(previous_text, ":" | ";");
    match (previous_text, source.token_text(token)) {
        (_, "(" | "[" | "{" | ".") if goes_on => false,
        (_, "(" | "[" | "{") if !after_operator => gap(source, previous, token).contains('\n'),
        (".", _) => !gap(source, previous, token).is_empty(),
        (_, ".") if !after_operator => {
            let gap = gap(source, previous, token);
            !gap.is_empty() && !gap.contains('\n')
        }
        _ => after_operator || operator(source, token),
    }
}

/// Where the grammar reads a `#if`, `#elseif`, `#else` or `#endif` line between
/// statements, where it can check the code of each branch.
const BETWEEN_STATEMENTS: [&str; 4] = [
    "source_file",
    "statements",
    "switch_statement",
    "switch_entry",
];

/// Refuses a directive that the grammar reads inside an expression, such as one
/// round a call in a chain, where it cannot check the code of each branch.
fn directives(text: &str, tree: &Tree) -> Result<(), Refusal> {
    if !text.contains('#') {
        return Ok(());
    }
    let mut cursor = tree.walk();
    'tree: loop {
        let node = cursor.node();
        if node.kind() == "directive" {
            let parent = node.parent().map(|it| it.kind());
            if !parent.is_some_and(|it| BETWEEN_STATEMENTS.contains(&it)) {
                return Err(Refusal {
                    problem: Problem::Unchecked,
                    detail: "Swift has an #if that the grammar reads inside an expression".into(),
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

/// An extension is an impl, keyed by `extension` apart from the type itself.
/// `init`, `deinit` and `subscript` are named by their keyword.
fn declared(node: Node<'_>, text: &str, kind: Declares) -> Option<Named> {
    let name = match node.kind() {
        "init_declaration" => "init",
        "deinit_declaration" => "deinit",
        "subscript_declaration" => "subscript",
        _ => {
            let mut named = declarations::by_name(node, text, kind)?;
            let what = node.child_by_field_name("declaration_kind");
            if what.is_some_and(|what| what.kind() == "extension") {
                named.kind = Declares::Impl;
            }
            return Some(named);
        }
    };
    Some(Named {
        kind,
        name: name.to_string(),
        key: None,
    })
}
