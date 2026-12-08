//! `use` declarations, after rustfmt's `imports.rs` with its default
//! `imports_layout = "Mixed"`, and without reordering or merging anything.
//!
//! A braced list stays on one line when it fits and holds no braced list
//! of its own. Otherwise its items go on the lines after the `{`, indented,
//! as many to a line as fit, each with a comma, and the `}` on a line of
//! its own. In a list that holds a braced list, an item with a `::` starts
//! a new line, and so does the item after it.

use crate::rust::RustKind;
use tree_sitter::Node;

use super::parts::{depth, items_between, part, spaced, token_width};
use crate::doc::{self, Doc, child, concat, hard_line, indent, line, soft_line};
use crate::shared::fill;
use crate::Formatter;

pub fn doc<'a>(node: Node<'a>, f: &mut Formatter<'_, '_, 'a>) -> Option<Doc<'a>> {
    match node.rust_kind() {
        "use_declaration" => declaration(node),
        "scoped_use_list" | "use_wildcard" => {
            Some(concat(crate::rust::parts::children(node).into_iter().map(part).collect()))
        }
        "use_as_clause" => spaced(node, f),
        "use_list" => list(node, f),
        _ => None,
    }
}

/// `pub use path;`.
fn declaration(node: Node<'_>) -> Option<Doc<'_>> {
    let mut docs = Vec::new();
    for part in crate::rust::parts::children(node) {
        match part.rust_kind() {
            "attributes" => docs.extend([child(part), hard_line()]),
            "visibility_modifier" | "use" => docs.extend([super::parts::part(part), " ".into()]),
            ";" => docs.push(";".into()),
            _ if part.is_named() => docs.push(child(part)),
            _ => return None,
        }
    }
    Some(concat(docs))
}

/// `{a, b::c, d::{e, f}}`.
fn list<'a>(node: Node<'a>, f: &mut Formatter<'_, '_, 'a>) -> Option<Doc<'a>> {
    let (items, _) = items_between(node, "{", "}");
    let items = items
        .into_iter()
        .map(|parts| match parts.as_slice() {
            [only] => Some(*only),
            _ => None,
        })
        .collect::<Option<Vec<_>>>()?;
    if items.is_empty() {
        return Some(super::parts::empty_braces(node));
    }
    // A comment that ends its line keeps the list one item to a line, and
    // one after the last item keeps the last comma as written.
    let commented = super::parts::comment_breaks(node, f.context().comments());
    let kept = super::parts::kept_comma(node);
    let nested = items.iter().any(|&item| holds_list(item)) || commented;
    let count = items.len();
    let id = f.group_id("use list");
    let docs = items.iter().enumerate().map(|(index, &item)| {
        let comma = if index + 1 < count || (nested && kept.is_none()) || kept == Some(true) {
            ",".into()
        } else if kept.is_some() {
            Doc::Null
        } else {
            doc::if_break(",", Doc::Null, Some(id))
        };
        concat(vec![child(item), comma])
    });
    if !nested {
        // rustfmt lets the outermost list stay on one line when the line
        // runs up to three columns over (its `};` and one more).
        if let Some(width) = declaration_width(node, f) {
            let limit = f.options().line_width.value() as usize + 3;
            let unit = f.options().indent_width.value() as usize;
            let docs: Vec<Doc<'a>> = items.iter().map(|&item| child(item)).collect();
            // The width counts a space inside each brace and one after the
            // `::` before it, which the flat list does not have.
            let after_path = node.parent().is_some_and(|p| p.rust_kind() == "scoped_use_list");
            let extra = 2 + usize::from(after_path);
            if depth(node, f.context().comments()) * unit + width - extra <= limit {
                return Some(concat(vec!["{".into(), doc::join(", ".into(), docs), "}".into()]));
            }
            let docs = items.iter().map(|&item| concat(vec![child(item), ",".into()])).collect();
            return Some(concat(vec![
                "{".into(),
                indent(vec![hard_line(), fill(line(), docs)]),
                hard_line(),
                "}".into(),
            ]));
        }
        return Some(doc::group_with_id(id, vec![
            "{".into(),
            indent(vec![soft_line(), fill(line(), docs.collect())]),
            soft_line(),
            "}".into(),
        ]));
    }
    // Rows: a path with `::` starts one, and so does the item after it.
    let mut rows: Vec<Vec<Doc<'a>>> = Vec::new();
    let mut previous_path = false;
    for (doc, &item) in docs.zip(&items) {
        let path = f.context().text(item).contains("::");
        match rows.last_mut() {
            Some(row) if !path && !previous_path && !commented => row.push(doc),
            _ => rows.push(vec![doc]),
        }
        previous_path = path;
    }
    let rows = rows.into_iter().map(|row| fill(line(), row));
    Some(concat(vec![
        "{".into(),
        super::parts::after_opening(node),
        indent(vec![hard_line(), doc::join(hard_line(), rows)]),
        hard_line(),
        "}".into(),
    ]))
}

/// The width of the `use` declaration whose outermost list is LIST, on one
/// line without its attributes; `None` when LIST is nested in another list
/// or the declaration cannot go on one line.
fn declaration_width(list: Node<'_>, f: &Formatter<'_, '_, '_>) -> Option<usize> {
    let mut current = list.parent()?;
    while current.rust_kind() != "use_declaration" {
        if current.rust_kind() == "use_list" {
            return None;
        }
        current = current.parent()?;
    }
    let parts: Vec<Node<'_>> = crate::rust::parts::children(current)
        .into_iter()
        .filter(|part| part.rust_kind() != "attributes")
        .collect();
    token_width(&parts, f.context().source(), f.context().comments())
}

/// Whether a use tree holds a braced list.
fn holds_list(node: Node<'_>) -> bool {
    matches!(node.rust_kind(), "use_list" | "scoped_use_list")
}
