//! Paths and generic arguments, in types and in expressions: `a::b::C`,
//! `Vec<u8>`, `Vec::<u8>::new`, `size_of::<T>`, `<T as Trait>::X` and
//! `Iterator<Item = T>`. A path never breaks at its `::`; a long list of
//! generic arguments breaks as rustfmt breaks it, one to a line with a
//! trailing comma.

use crate::rust::RustKind;
use tree_sitter::Node;

use super::parts::{Layout, bracketed, item, items_between, spaced};
use crate::doc::{self, Doc};
use crate::{Formatter, tree};

pub fn doc<'a>(node: Node<'a>, f: &mut Formatter<'_, '_, 'a>) -> Option<Doc<'a>> {
    match node.rust_kind() {
        "scoped_identifier"
        | "scoped_type_identifier"
        | "generic_type"
        | "generic_type_with_turbofish"
        | "generic_function"
        | "type_binding"
        | "bracketed_type"
        | "qualified_type" => spaced(node, f),
        "type_arguments" => type_arguments(node, f),
        // A const argument or default in braces, `V<{ N + 1 }>`, on one
        // line.
        "block"
            if node
                .parent()
                .is_some_and(|parent| matches!(parent.rust_kind(), "type_arguments" | "const_parameter")) =>
        {
            match crate::rust::parts::children(node).as_slice() {
                [open, inner, close] if open.rust_kind() == "{" && close.rust_kind() == "}" => {
                    Some(doc::concat(vec!["{ ".into(), doc::child(*inner), " }".into()]))
                }
                _ => None,
            }
        }
        _ => None,
    }
}

/// `<A, B>`. A lone tuple type hugs the brackets, as rustfmt lets it
/// overflow: `Vec<(` and `)>` stay together while the tuple breaks.
fn type_arguments<'a>(node: Node<'a>, f: &Formatter<'_, '_, 'a>) -> Option<Doc<'a>> {
    let (items, _) = items_between(node, "<", ">");
    let docs = items
        .iter()
        .map(|parts| item(parts, f))
        .collect::<Option<Vec<_>>>()?;
    if let [only] = items.as_slice()
        && let [only] = only.as_slice()
        && hugs(*only)
    {
        return Some(doc::concat(vec!["<".into(), doc::child(*only), ">".into()]));
    }
    Some(bracketed(node, "<", ">", docs, true, Layout::Fit))
}

/// Whether a lone generic argument or list item of this type may overflow
/// its brackets: a tuple, or a reference or pointer to one (rustfmt's
/// `can_be_overflowed_type`).
pub fn hugs(node: Node<'_>) -> bool {
    match node.rust_kind() {
        "tuple_type" => true,
        "reference_type" | "pointer_type" => tree::field(node, "type").is_some_and(hugs),
        _ => false,
    }
}
