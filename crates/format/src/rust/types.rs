//! Types other than paths: references and pointers, tuples, arrays and
//! slices, fn pointers, `impl` and `dyn` with their `+` bounds, `for<'a>`
//! and `?Sized`.
//!
//! As rustfmt lays them out: a tuple and a fn pointer's parameters break
//! like an argument list, one to a line with a trailing comma, and bounds
//! break before each `+`, indented.

use crate::rust::RustKind;
use tree_sitter::Node;

use super::parts::{Layout, bracketed, item, items_between, part, spaced};
use crate::comments::Comments;
use crate::doc::{self, Doc};
use crate::{Formatter, tree};

pub fn doc<'a>(node: Node<'a>, f: &mut Formatter<'_, '_, 'a>) -> Option<Doc<'a>> {
    match node.rust_kind() {
        "reference_type"
        | "pointer_type"
        | "array_type"
        | "dynamic_type"
        | "abstract_type"
        | "removed_trait_bound"
        | "unsafe_bound_type"
        | "use_bounds"
        | "function_type"
        | "function_modifiers"
        | "extern_modifier"
        | "parameter"
        | "self_parameter"
        | "variadic_parameter" => spaced(node, f),
        "lifetime_parameter" => spaced(node, f),
        // `for<'a> &'a T`: a space after the `>`, whatever follows.
        "higher_ranked_trait_bound" => {
            let generics = tree::field(node, "type_parameters")?;
            let type_ = tree::field(node, "type")?;
            (crate::rust::parts::children(node).len() == 3).then(|| {
                doc::concat(vec!["for".into(), doc::child(generics), " ".into(), doc::child(type_)])
            })
        }
        // `for<'a, 'b>`, which rustfmt keeps on one line. The generics of an
        // item are the item rules'.
        "type_parameters"
            if node
                .parent()
                .is_some_and(|p| p.rust_kind() == "higher_ranked_trait_bound") =>
        {
            let (items, _) = items_between(node, "<", ">");
            let docs = items
                .iter()
                .map(|parts| item(parts, f))
                .collect::<Option<Vec<_>>>()?;
            Some(doc::concat(vec!["<".into(), doc::join(", ".into(), docs), ">".into()]))
        }
        // A signature's parameters are the item rules'.
        "parameters" if node.parent().is_some_and(|p| p.rust_kind() == "function_type") => {
            parameters(node, f)
        }
        "tuple_type" => tuple_type(node, f),
        "bounded_type" => {
            let comments = f.context().comments().clone();
            let mut bounds = Vec::new();
            flatten(node, &comments, &mut bounds)?;
            Some(plus_separated(bounds.into_iter().map(part).collect()))
        }
        "trait_bounds" => {
            let bounds: Vec<Node<'a>> = crate::rust::parts::named(node);
            if bounds.is_empty() {
                // `where T:`, with no bounds.
                return (crate::rust::parts::children(node).len() == 1).then(|| ":".into());
            }
            Some(doc::concat(vec![": ".into(), plus_separated(bound_docs(node))]))
        }
        _ => None,
    }
}

/// `(A, B)`, and `(A,)` with the comma that makes it a tuple.
fn tuple_type<'a>(node: Node<'a>, f: &Formatter<'_, '_, 'a>) -> Option<Doc<'a>> {
    let (items, comma) = items_between(node, "(", ")");
    let mut docs = items
        .iter()
        .map(|parts| item(parts, f))
        .collect::<Option<Vec<_>>>()?;
    if let [only] = docs.as_mut_slice() {
        // A type in parentheses, with no comma, is no tuple.
        if !comma {
            return Some(doc::concat(vec!["(".into(), only.clone(), ")".into()]));
        }
        *only = doc::concat(vec![only.clone(), ",".into()]);
        return Some(bracketed(node, "(", ")", docs, false, Layout::Fit));
    }
    Some(bracketed(node, "(", ")", docs, true, Layout::Fit))
}

/// A fn pointer's `(A, B)`, broken as rustfmt breaks a signature. No comma
/// follows a C variadic `...`.
fn parameters<'a>(node: Node<'a>, f: &Formatter<'_, '_, 'a>) -> Option<Doc<'a>> {
    let (items, _) = items_between(node, "(", ")");
    let variadic = items
        .last()
        .and_then(|parts| parts.last())
        .is_some_and(|last| last.rust_kind() == "variadic_parameter");
    let docs = items
        .iter()
        .map(|parts| item(parts, f))
        .collect::<Option<Vec<_>>>()?;
    Some(bracketed(node, "(", ")", docs, !variadic, Layout::Fit))
}

/// The bounds of a `bounded_type`, whose grammar nests one inside another
/// for each `+`, but for a nested one with comments of its own, which is a
/// bound.
fn flatten<'a>(node: Node<'a>, comments: &Comments<'a>, out: &mut Vec<Node<'a>>) -> Option<()> {
    for child in crate::rust::parts::named(node) {
        if child.rust_kind() == "bounded_type" && !super::parts::has_own_comments(child, comments) {
            flatten(child, comments, out)?;
        } else {
            out.push(child);
        }
    }
    Some(())
}

/// The bounds of a `trait_bounds` node, each with the `~const`, `async` or
/// `!` written before it.
pub fn bound_docs(node: Node<'_>) -> Vec<Doc<'_>> {
    let mut bounds = Vec::new();
    let mut before = Vec::new();
    for child in crate::rust::parts::children(node) {
        match child.rust_kind() {
            ":" | "+" => {}
            _ if !child.is_named() => {
                before.push(part(child));
                if child.rust_kind() != "!" {
                    before.push(" ".into());
                }
            }
            _ => {
                before.push(part(child));
                bounds.push(doc::concat(std::mem::take(&mut before)));
            }
        }
    }
    bounds
}

/// BOUNDS joined by ` + `, or when they do not fit, one to a line with the
/// `+` in front, indented.
pub fn plus_separated(bounds: Vec<Doc<'_>>) -> Doc<'_> {
    let mut rest = Vec::with_capacity(bounds.len() * 3);
    let mut bounds = bounds.into_iter();
    let first = bounds.next().unwrap_or(Doc::Null);
    for bound in bounds {
        rest.push(doc::line());
        rest.push("+ ".into());
        rest.push(bound);
    }
    doc::group(vec![first, doc::indent(rest)])
}
