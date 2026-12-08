//! Tokens: identifiers, keywords, lifetimes and literals. Each prints byte
//! for byte as written; a string is never split or joined, and escapes,
//! raw-string hashes, prefixes and numeric suffixes keep their spelling.

use crate::rust::RustKind;
use tree_sitter::Node;

use super::parts::spaced;
use crate::Formatter;
use crate::doc::Doc;

/// Whether a node of KIND is one token, printed as written.
pub fn is_token(kind: &str) -> bool {
    matches!(
        kind,
        "identifier"
            | "type_identifier"
            | "field_identifier"
            | "shorthand_field_identifier"
            | "primitive_type"
            | "never_type"
            | "self"
            | "super"
            | "crate"
            | "metavariable"
            | "mutable_specifier"
            | "lifetime"
            | "remaining_field_pattern"
            | "boolean_literal"
            | "integer_literal"
            | "float_literal"
            | "char_literal"
            | "string_literal"
            | "raw_string_literal"
            | "string_content"
            | "escape_sequence"
    )
}

pub fn doc<'a>(node: Node<'a>, f: &mut Formatter<'_, '_, 'a>) -> Option<Doc<'a>> {
    match node.rust_kind() {
        // `-1`, as rustfmt writes `- 1`.
        "negative_literal" => spaced(node, f),
        // `()`, as rustfmt writes `( )`.
        "unit_type" => Some("()".into()),
        _ => None,
    }
}
