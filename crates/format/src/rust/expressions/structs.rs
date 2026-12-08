//! Struct literals, after rustfmt's `rewrite_struct_lit`: `Name { a, b: 1 }`
//! on one line when the fields fit there and take no more than
//! `struct_lit_width` (18), else one field to a line with a trailing comma,
//! none after `..base` or `..`.

use crate::rust::RustKind;
use tree_sitter::Node;

use super::super::parts::{items_between, struct_lit_width};
use super::one_line;
use crate::doc::{self, Doc, child, concat, indent, line};
use crate::shared::separated;
use crate::{Formatter, tree};

/// `Name { fields }`.
pub fn structure(node: Node<'_>) -> Option<Doc<'_>> {
    let name = tree::field(node, "name")?;
    let body = tree::field(node, "body")?;
    if crate::rust::parts::children(node).len() != 2 {
        return None;
    }
    Some(concat(vec![child(name), " ".into(), child(body)]))
}

/// Whether the fields of BODY, a struct literal's, may take one line by
/// `struct_lit_width`.
pub fn fields_fit<'a>(body: Node<'a>, f: &Formatter<'_, '_, 'a>) -> bool {
    let (items, _) = items_between(body, "{", "}");
    let mut total = 2 * items.len().saturating_sub(1);
    for item in &items {
        let [only] = item.as_slice() else {
            return false;
        };
        match one_line(*only, f) {
            Some(width) => total += width,
            None => return false,
        }
    }
    total <= struct_lit_width(f)
}

/// `{ a, b: 1, ..base }`. FORCE_BREAK keeps it off one line.
pub fn fields<'a>(node: Node<'a>, f: &Formatter<'_, '_, 'a>, force_break: bool) -> Option<Doc<'a>> {
    let (items, trailing) = items_between(node, "{", "}");
    if items.is_empty() {
        return Some(super::super::parts::empty_braces(node));
    }
    // Inside a macro call laid out, a trailing comma stays as written.
    let in_macro = super::super::macros::inside(node);
    let mut docs = Vec::with_capacity(items.len());
    let mut base = false;
    for item in &items {
        let [only] = item.as_slice() else {
            return None;
        };
        base = matches!(only.rust_kind(), "base_field_initializer" | "field_ellipsis" | "..");
        docs.push(if only.is_named() {
            child(*only)
        } else {
            crate::rust::parts::part(*only)
        });
    }
    // A comment after the last field keeps the comma as written too.
    let kept = if in_macro { Some(trailing) } else { super::super::parts::kept_comma(node) };
    let contents = vec![
        "{".into(),
        super::super::parts::after_opening(node),
        indent(vec![
            line(),
            match kept {
                Some(comma) => concat(vec![separated(docs, line(), false), if comma { ",".into() } else { Doc::Null }]),
                None => separated(docs, line(), !base),
            },
        ]),
        line(),
        "}".into(),
    ];
    let attributes = items.iter().flatten().any(|field| has_attributes(*field));
    Some(if !force_break && !attributes && fields_fit(node, f) {
        doc::group(contents)
    } else {
        doc::expanded_group(contents)
    })
}

/// `name: value`, `name`, `..base`.
pub fn field<'a>(node: Node<'a>, f: &mut Formatter<'_, '_, 'a>) -> Option<Doc<'a>> {
    let children = crate::rust::parts::children(node);
    // Attributes go on lines of their own above the field.
    let (before, parts) = match children.split_first() {
        Some((first, rest)) if first.rust_kind() == "attributes" => {
            (concat(vec![child(*first), doc::hard_line()]), rest)
        }
        _ => (Doc::Null, children.as_slice()),
    };
    let field = match node.rust_kind() {
        "field_initializer" => {
            let name = tree::field(node, "field")?;
            let value = tree::field(node, "value")?;
            if parts.len() != 3 {
                return None;
            }
            // At a narrow width, a value that does not fit after the
            // name goes on the next line, as rustfmt's `rewrite_assign_rhs`
            // puts it.
            let next_line = crate::rust::narrow::forced(node);
            if !next_line {
                crate::rust::narrow::offer(node);
            }
            concat(vec![child(name), super::super::parts::after_sign(":".into(), value, next_line)])
        }
        _ => super::super::parts::joined(parts, f)?,
    };
    Some(concat(vec![before, field]))
}

/// Whether FIELD, an item of a struct literal, has attributes, which put
/// the fields one to a line.
fn has_attributes(field: Node<'_>) -> bool {
    crate::rust::parts::children(field).first().is_some_and(|first| first.rust_kind() == "attributes")
}
