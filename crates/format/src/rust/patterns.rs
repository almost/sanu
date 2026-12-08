//! Patterns, after rustfmt's `patterns.rs`: bindings with `ref`, `mut` and
//! `@`, references, ranges, tuples and tuple structs, slices, structs and
//! or-patterns. Literals, `_`, `..` and paths are tokens and paths (see
//! [`super::literals`] and [`super::paths`]).

use crate::rust::RustKind;
use tree_sitter::Node;

use super::parts::{
    Layout, array_width, bracketed, flat_list_width, flat_width, item,
    items_between, part, spaced, struct_lit_width,
};
use crate::comments::Comments;
use crate::doc::{self, Doc};
use crate::shared::{fill, separated};
use crate::{Formatter, tree};

pub fn doc<'a>(node: Node<'a>, f: &mut Formatter<'_, '_, 'a>) -> Option<Doc<'a>> {
    match node.rust_kind() {
        "mut_pattern"
        | "ref_pattern"
        | "reference_pattern"
        | "captured_pattern"
        | "range_pattern"
        | "box_pattern"
        | "generic_pattern" => spaced(node, f),
        "field_pattern" => field(node, f),
        "tuple_pattern" | "tuple_struct_pattern" => tuple(node, f),
        "slice_pattern" => slice(node, f),
        "struct_pattern" => structure(node, f),
        "or_pattern" => or(node, f),
        _ => None,
    }
}

/// `(a, b)`, `(a,)` and `Some(x)`. A tuple struct's lone tuple, struct or
/// tuple struct pattern hugs the parentheses, as rustfmt lets it overflow:
/// `Some(Foo {` and `})`.
fn tuple<'a>(node: Node<'a>, f: &Formatter<'_, '_, 'a>) -> Option<Doc<'a>> {
    let path = tree::field(node, "type");
    let (items, comma) = items_between(node, "(", ")");
    let mut docs = items
        .iter()
        .map(|parts| item(parts, f))
        .collect::<Option<Vec<_>>>()?;
    let head = path.map_or(Doc::Null, doc::child);
    let lone = match items.as_slice() {
        [only] => only.as_slice(),
        _ => &[],
    };
    let list = match (path, lone) {
        (Some(_), [only]) if hugs(*only) => {
            doc::concat(vec!["(".into(), doc::child(*only), ")".into()])
        }
        // A pattern in parentheses, with no comma, is no tuple.
        (None, [_]) if !comma => doc::concat(vec!["(".into(), docs.remove(0), ")".into()]),
        // A one-item tuple keeps the comma that makes it one.
        (None, [only]) if only.rust_kind() != "remaining_field_pattern" => {
            docs[0] = doc::concat(vec![docs[0].clone(), ",".into()]);
            bracketed(node, "(", ")", docs, false, Layout::Fit)
        }
        _ => bracketed(node, "(", ")", docs, true, Layout::Fit),
    };
    Some(doc::concat(vec![head, list]))
}

/// `name: pattern`, the pattern going on the next line, indented, when its
/// first line does not fit after the `name:` (rustfmt's `PatField`). A
/// shorthand `ref mut name` stays as it is.
fn field<'a>(node: Node<'a>, f: &mut Formatter<'_, '_, 'a>) -> Option<Doc<'a>> {
    match crate::rust::parts::children(node).as_slice() {
        [name, colon, pattern] if colon.rust_kind() == ":" => {
            let id = f.group_id("field pattern");
            Some(doc::concat(vec![
                doc::child(*name),
                ":".into(),
                doc::group_with_id(id, doc::indent(doc::line())),
                doc::indent_if_break(doc::child(*pattern), id),
            ]))
        }
        _ => spaced(node, f),
    }
}

/// Whether a tuple struct's lone pattern may overflow its parentheses
/// (rustfmt's `can_be_overflowed_pat`, for the patterns that can break).
fn hugs(node: Node<'_>) -> bool {
    match node.rust_kind() {
        "tuple_pattern" | "struct_pattern" | "tuple_struct_pattern" => true,
        "reference_pattern" => crate::rust::parts::named(node).last().is_some_and(|inner| hugs(*inner)),
        _ => false,
    }
}

/// `[a, b, rest @ ..]`, on one line only when its items fit in rustfmt's
/// `array_width`.
fn slice<'a>(node: Node<'a>, f: &Formatter<'_, '_, 'a>) -> Option<Doc<'a>> {
    let (items, _) = items_between(node, "[", "]");
    let docs = items
        .iter()
        .map(|parts| item(parts, f))
        .collect::<Option<Vec<_>>>()?;
    let comments = f.context().comments().clone();
    let width = list_width(&items, f.context().source(), &comments);
    let layout = match width {
        Some(width) if width <= array_width(f) => Layout::Fit,
        _ => Layout::Vertical,
    };
    Some(bracketed(node, "[", "]", docs, true, layout))
}

/// The flat width of ITEMS joined by `, `, when each is one node.
fn list_width(items: &[Vec<Node<'_>>], source: &str, comments: &Comments<'_>) -> Option<usize> {
    let nodes = items
        .iter()
        .map(|parts| match parts.as_slice() {
            [only] => Some(*only),
            _ => None,
        })
        .collect::<Option<Vec<_>>>()?;
    flat_list_width(&nodes, source, comments)
}

/// `Foo { a, b: c, .. }`, after rustfmt's `rewrite_struct_pat`. The fields
/// share one line only when they fit in `struct_lit_width`; when they do
/// but not with the `..` after them, they go on one line of their own
/// inside the braces. Broken one to a line, each field takes a comma, but
/// never the `..`.
fn structure<'a>(node: Node<'a>, f: &Formatter<'_, '_, 'a>) -> Option<Doc<'a>> {
    let path = tree::field(node, "type")?;
    let (items, _) = items_between(node, "{", "}");
    // A field with attributes: they go on lines of their own above it, and
    // the fields one to a line.
    let mut attributed: Vec<(Node<'a>, Vec<Node<'a>>)> = Vec::new();
    let nodes = items
        .iter()
        .map(|parts| match parts.as_slice() {
            [only] if only.rust_kind() != "attributes" => Some(*only),
            [attributes @ .., last]
                if !attributes.is_empty()
                    && attributes
                        .iter()
                        .all(|part| matches!(part.rust_kind(), "attribute_item" | "attributes")) =>
            {
                attributed.push((*last, attributes.to_vec()));
                Some(*last)
            }
            _ => None,
        })
        .collect::<Option<Vec<_>>>()?;
    let head = doc::concat(vec![doc::child(path), " ".into()]);
    if nodes.is_empty() {
        return Some(doc::concat(vec![head, super::parts::empty_braces(node)]));
    }
    let rest = nodes
        .last()
        .is_some_and(|last| last.rust_kind() == "remaining_field_pattern");
    let fields = &nodes[..nodes.len() - usize::from(rest)];
    let comments = f.context().comments().clone();
    let limit = struct_lit_width(f);
    let width = flat_list_width(fields, f.context().source(), &comments);
    let with_rest = |width: usize| match (rest, fields.is_empty()) {
        (false, _) => width,
        (true, true) => 2,
        (true, false) => width + 4,
    };
    let docs: Vec<Doc<'a>> = nodes
        .iter()
        .map(|&field| match attributed.iter().find(|(node, _)| *node == field) {
            Some((_, attributes)) => {
                let mut docs = Vec::with_capacity(attributes.len() * 2 + 1);
                for attribute in attributes {
                    docs.extend([doc::child(*attribute), doc::hard_line()]);
                }
                // `attributes` holds them all, one to a line.
                docs.push(part(field));
                doc::concat(docs)
            }
            None => part(field),
        })
        .collect();
    if !attributed.is_empty() {
        return Some(doc::concat(vec![head, braced(docs, rest, false, Layout::Vertical)]));
    }
    let body = match width {
        // The fields fit in `struct_lit_width`. When they do but not with
        // the `..`, or the line is too long for them, rustfmt still keeps
        // them, `..` included, on one line of their own inside the braces
        // if they fit there.
        Some(width) if width <= limit => {
            let layout = if with_rest(width) > limit {
                Layout::Vertical
            } else {
                Layout::Fit
            };
            braced(docs, rest, rest, layout)
        }
        _ => braced(docs, rest, false, Layout::Vertical),
    };
    Some(doc::concat(vec![head, body]))
}

/// `{ a, b }` with spaces inside, or broken with the fields indented: one
/// to a line, or when SHARED, on one line if they fit.
fn braced(docs: Vec<Doc<'_>>, rest: bool, shared: bool, layout: Layout) -> Doc<'_> {
    let fields = separated(docs, doc::line(), !rest);
    let contents = vec![
        "{".into(),
        doc::indent(vec![doc::line(), if shared { doc::group(fields) } else { fields }]),
        doc::line(),
        "}".into(),
    ];
    match layout {
        Layout::Fit => doc::group(contents),
        Layout::Vertical => doc::expanded_group(contents),
    }
}

/// `A | B | C`. Short alternatives fill each line, with the `|` starting
/// the next; others share a line only when all fit on it, else go one to a
/// line. Either way the `|` lines stay at the first one's indent.
fn or<'a>(node: Node<'a>, f: &Formatter<'_, '_, 'a>) -> Option<Doc<'a>> {
    let comments = f.context().comments().clone();
    let mut alternatives = Vec::new();
    flatten(node, &comments, &mut alternatives)?;
    let source = f.context().source();
    let short = alternatives
        .iter()
        .all(|&alternative| is_short(alternative, source, &comments));
    let mut docs = alternatives.into_iter().map(part);
    let first = docs.next()?;
    if short {
        let mut entries = vec![first];
        entries.extend(docs.map(|alternative| doc::concat(vec!["| ".into(), alternative])));
        return Some(fill(doc::line(), entries));
    }
    let mut parts = vec![first];
    for alternative in docs {
        parts.extend([doc::line(), "| ".into(), alternative]);
    }
    Some(doc::group(parts))
}

/// How wide the last line of NODE is, an `or_pattern` of short
/// alternatives that fill their lines from INDENT up to WIDTH (see [`or`]);
/// `None` for any other pattern.
pub(super) fn filled_last_line<'a>(
    node: Node<'a>,
    indent: usize,
    width: usize,
    f: &Formatter<'_, '_, 'a>,
) -> Option<usize> {
    if node.rust_kind() != "or_pattern" {
        return None;
    }
    let comments = f.context().comments().clone();
    let source = f.context().source();
    let mut alternatives = Vec::new();
    flatten(node, &comments, &mut alternatives)?;
    if !alternatives.iter().all(|&alternative| is_short(alternative, source, &comments)) {
        return None;
    }
    let mut widths = alternatives.iter().map(|&alternative| flat_width(alternative, source, &comments));
    let mut column = indent + widths.next()??;
    for alternative in widths {
        let entry = alternative? + 2;
        column = if column + 1 + entry <= width { column + 1 + entry } else { indent + entry };
    }
    Some(column - indent)
}

/// The alternatives of an `or_pattern`, whose grammar nests one inside
/// another for each `|`. `None` when a nested one holds a comment.
fn flatten<'a>(node: Node<'a>, comments: &Comments<'a>, out: &mut Vec<Node<'a>>) -> Option<()> {
    for child in crate::rust::parts::children(node) {
        if !child.is_named() && child.rust_kind() == "|" {
            continue;
        }
        if child.rust_kind() == "or_pattern" && !super::parts::has_own_comments(child, comments) {
            flatten(child, comments, out)?;
        } else {
            out.push(child);
        }
    }
    Some(())
}

/// rustfmt's `is_short_pattern`: at most 20 columns, and a single token, a
/// path, a reference to a short pattern, or a tuple or one-segment tuple
/// struct of at most one short pattern.
fn is_short(node: Node<'_>, source: &str, comments: &Comments<'_>) -> bool {
    flat_width(node, source, comments).is_some_and(|width| width <= 20) && short_kind(node)
}

fn short_kind(node: Node<'_>) -> bool {
    let inner = || crate::rust::parts::named(node).last().copied();
    match node.rust_kind() {
        // A path (`a::B`) is not short.
        "_" | "remaining_field_pattern" | "identifier"
        | "self" | "crate" | "super" | "metavariable" | "boolean_literal" | "char_literal"
        | "float_literal" | "integer_literal" | "negative_literal" | "string_literal"
        | "raw_string_literal" | "const_block" => true,
        // `ref x` and `mut x` bind a name with no pattern after it.
        "mut_pattern" | "ref_pattern" => inner().is_some_and(short_kind_binding),
        "reference_pattern" => inner().is_some_and(short_kind),
        "or_pattern" => crate::rust::parts::named(node).into_iter().all(short_kind),
        "tuple_pattern" => crate::rust::parts::named(node).len() <= 1,
        "tuple_struct_pattern" => {
            let path = tree::field(node, "type");
            path.is_some_and(|path| path.rust_kind() == "identifier")
                && crate::rust::parts::named(node).len() <= 2
        }
        _ => false,
    }
}

/// The name after `ref` or `mut`, or `mut` after `ref`.
fn short_kind_binding(node: Node<'_>) -> bool {
    match node.rust_kind() {
        "identifier" => true,
        "mut_pattern" => crate::rust::parts::named(node).last().is_some_and(|n| short_kind_binding(*n)),
        _ => false,
    }
}
