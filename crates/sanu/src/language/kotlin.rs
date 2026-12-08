//! Kotlin, laid out by the shared engine in `code`, for `.kt` files and `.kts`
//! scripts with top-level statements and a shebang line.
//!
//! A newline can end a Kotlin statement, so a line breaks only where the grammar
//! must go on: after an opening bracket or a comma in a list, after a binary
//! operator, and before the `.` or `?.` of a call chain. Any other newline that
//! comes or goes keeps the file as written, and two layouts must give the same
//! syntax tree, so the grammar proves every break. Strings, with their templates,
//! and triple-quoted strings stay whole, which keeps the text `trimIndent()` sees.

use super::code::{
    Code, Rules, declarations::Named, no_check, no_meaningful_space, no_spans, not_pinned,
};
use crate::declarations::Kind as Declares;
use crate::source::Kind;
use difftastic_matching::tree_sitter::Node;

pub static KOTLIN: Code = Code {
    rules: Rules {
        name: "Kotlin",
        grammar: || tree_sitter_kotlin_sg::LANGUAGE.into(),
        formatter: super::code::Formatter::Own,
        lays_out: true,
        // The shebang line reads as a comment that only a script's first line holds.
        comments: &["line_comment", "multiline_comment", "shebang_line"],
        spans: no_spans,
        protected: &[
            ("string_literal", Kind::String),
            ("character_literal", Kind::String),
        ],
        lists: &[
            "value_arguments",
            "function_value_parameters",
            "primary_constructor",
            "type_arguments",
            "type_parameters",
            "collection_literal",
            "indexing_suffix",
            "function_type_parameters",
            "multi_variable_declaration",
            "enum_class_body",
        ],
        // Kotlin's grammar allows a newline after each of these operators. Not
        // `as`, `in`, `is` or an infix call, whose operators are words.
        binary: &[
            "additive_expression",
            "multiplicative_expression",
            "range_expression",
            "comparison_expression",
            "equality_expression",
            "conjunction_expression",
            "disjunction_expression",
            "elvis_expression",
        ],
        // Kotlin's grammar allows a newline after the `=` of a property or an
        // assignment (not `+=` and the like). An expression body may break there
        // too, but its `=` comes after the parameters, so it stays with them.
        assignments: &["property_declaration", "assignment"],
        // A newline may come before `.` and `?.` but not before `::`.
        chains: &["navigation_expression"],
        chain_signs: &[".", "?."],
        chain_objects: &["call_expression", "indexing_expression"],
        chain_suffixes: &["navigation_suffix"],
        angle_brackets: &["type_arguments", "type_parameters"],
        newline_ends_statements: true,
        // Kotlin's lexer skips line breaks inside these, up to a `{`.
        newline_free_inside: &["(", "["],
        meaningful_space: no_meaningful_space,
        pinned: not_pinned,
        unbroken: &[],
        protected_spaces: false,
        routines: &[
            "class_declaration",
            "object_declaration",
            "companion_object",
            "function_declaration",
            "secondary_constructor",
            "anonymous_initializer",
        ],
        statements: &[
            "package_header",
            "import_header",
            "type_alias",
            "property_declaration",
            "getter",
            "setter",
            "assignment",
            "if_expression",
            "when_expression",
            "for_statement",
            "while_statement",
            "do_while_statement",
            "try_expression",
            "jump_expression",
        ],
        bodies: &[
            "class_body",
            "enum_class_body",
            "function_body",
            "control_structure_body",
            "{",
        ],
        scopes: &[
            // Also an interface, which is a trait.
            ("class_declaration", Declares::Class),
            ("object_declaration", Declares::Object),
            ("companion_object", Declares::Object),
        ],
        declared,
        same_tree: true,
        continuation: "    ",
        check: no_check,
    },
};

/// Kotlin's grammar has no `name` field: a declaration is named by its first
/// identifier, an extension function keyed by its receiver. An interface is a
/// trait, and a companion object without a name is `Companion`.
fn declared(node: Node<'_>, text: &str, kind: Declares) -> Option<Named> {
    let mut cursor = node.walk();
    let children: Vec<Node> = node.children(&mut cursor).collect();
    let first = |kinds: &[&str]| {
        let found = children.iter().find(|child| kinds.contains(&child.kind()));
        found.map(|it| text[it.byte_range()].to_string())
    };
    let (kind, name) = match node.kind() {
        "secondary_constructor" => (kind, Some("constructor".to_string())),
        "anonymous_initializer" => (kind, Some("init".to_string())),
        "companion_object" => (
            kind,
            first(&["type_identifier"]).or(Some("Companion".to_string())),
        ),
        "class_declaration" if first(&["interface"]).is_some() => {
            (Declares::Trait, first(&["type_identifier"]))
        }
        _ => (kind, first(&["type_identifier", "simple_identifier"])),
    };
    Some(Named {
        kind,
        name: name?,
        key: node
            .child_by_field_name("receiver")
            .map(|it| text[it.byte_range()].to_string()),
    })
}
