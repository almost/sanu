//! Items, after rustfmt's `items.rs` and `visitor.rs`: the file and the
//! bodies of `mod`, `impl`, `trait` and `extern` blocks, functions and their
//! signatures, structs, enums, unions, traits, impls, type aliases, consts,
//! statics, `mod`, `extern crate` and extern blocks.
//!
//! - One item to a line, with a blank line kept where the author left one
//!   (never more than one), and none after a `{` or before a `}`, except
//!   after the `{` of a `mod`, where rustfmt keeps it.
//! - A signature keeps its parameters on one line when they fit with the
//!   rest of the line, else puts one to a line with a trailing comma. A
//!   `where` clause starts its own line, one predicate to a line with a
//!   trailing comma, and puts the `{` on a line of its own.
//! - Named fields and enum variants go one to a line with a trailing comma;
//!   a struct variant shares a line only within `struct_variant_width`, and
//!   only when no other variant of its enum takes more than one line.
//! - `macro_rules!` and item macros print as written, re-indented (see
//!   [`super::stub`]).
//!
//! Attributes are [`super::attributes`]'; `use` trees are
//! [`super::uses`]'. Function bodies other than an empty one are the
//! statement rules' (until then, the stub's).

use crate::rust::RustKind;
use ruff_formatter::prelude::{block_indent, empty_line, format_with, token};
use ruff_formatter::{Buffer, GroupId, write};
use tree_sitter::Node;

use super::attributes::{self, inline, skipped};
use super::parts::{
    Layout, bracketed, has_comment, heuristic, item, items_between,
    depth, joined, part, spaced, token_width,
};
use super::types::{bound_docs, plus_separated};
use crate::comments::{Comments, dangling_comments};
use crate::doc::{
    self, Doc, child, concat, group, group_with_id, hard_line, indent, line,
    soft_line,
};
use crate::shared::{braced, lines, separated};
use crate::source::{as_written, as_written_range, newlines_between};
use crate::{Formatter, tree};

/// The rules for the nodes that hold items, which place the comments among
/// them themselves, so they run whether or not a comment sits among their
/// children.
pub fn container<'a>(node: Node<'a>, f: &mut Formatter<'_, '_, 'a>) -> Option<Doc<'a>> {
    match node.rust_kind() {
        "source_file" => Some(source_file(node, f)),
        "declaration_list" => Some(declaration_list(node, f)),
        _ => None,
    }
}

pub fn doc<'a>(node: Node<'a>, f: &mut Formatter<'_, '_, 'a>) -> Option<Doc<'a>> {
    if skipped(node, f.context().source()) {
        return Some(doc::format(move |f| write!(f, [as_written(node)])));
    }
    match node.rust_kind() {
        "function_item" | "function_signature_item" => function(node, f),
        "struct_item" | "union_item" => structure(node),
        "enum_item" => enumeration(node),
        "trait_item" => trait_item(node, f),
        "impl_item" => impl_item(node, f),
        "type_item" => type_item(node, f),
        "const_item" | "static_item" => constant(node, f),
        "mod_item" => module(node),
        // A macro keeps its tokens and line breaks; only its attributes
        // are laid out.
        "macro_definition" | "macro_invocation_item" | "macro_definition_v2" => {
            let Some(attributes) = tree::field(node, "attributes") else {
                return Some(doc::format(move |f| write!(f, [as_written(node)])));
            };
            // A comment after the attributes prints with them.
            let rest = std::iter::successors(attributes.next_sibling(), |next| next.next_sibling())
                .find(|next| !super::parts::is_comment(*next))?;
            Some(concat(vec![
                child(attributes),
                hard_line(),
                doc::format(move |f| {
                    write!(f, [as_written_range(node, rest.start_byte()..node.end_byte())])
                }),
            ]))
        }
        // `#!/usr/bin/env …` and a `---` block at the top of a script.
        "shebang" | "frontmatter" => Some(doc::format(move |f| write!(f, [as_written(node)]))),
        "extern_crate_declaration" => words_item(node),
        "foreign_mod_item" => foreign_mod(node),
        "empty_statement" if is_item_list(node.parent()) => {
            Some(concat(vec![attributes_before(node), ";".into()]))
        }
        "visibility_modifier" => spaced(node, f),
        "parameters" => parameters(node, f),
        "type_parameters" => type_parameters(node, f),
        "type_parameter" | "const_parameter" | "where_predicate" => spaced(node, f),
        "parameter" | "self_parameter" | "variadic_parameter" => parameter(node, f),
        "where_clause" => Some(where_clause(node)),
        "field_declaration_list" => field_list(node, f),
        "ordered_field_declaration_list" => tuple_fields(node),
        "field_declaration" => Some(field(node)),
        "enum_variant_list" => variant_list(node, f),
        "enum_variant" => variant(node),
        _ => None,
    }
}

/// Whether NODE is a list of items: the file or a braced body of items.
fn is_item_list(node: Option<Node<'_>>) -> bool {
    node.is_some_and(|node| matches!(node.rust_kind(), "source_file" | "declaration_list"))
}

/// The children of NODE with the names of their fields.
pub(super) fn fielded<'a>(node: Node<'a>) -> Vec<(Option<&'static str>, Node<'a>)> {
    let mut cursor = node.walk();
    let mut out = Vec::new();
    if cursor.goto_first_child() {
        loop {
            if !super::parts::is_comment(cursor.node()) {
                out.push((cursor.field_name(), cursor.node()));
            }
            if !cursor.goto_next_sibling() {
                break;
            }
        }
    }
    out
}

/// NODE's outer attributes, each on its own line, and the line break after
/// them; nothing when it has none.
pub(super) fn attributes_before(node: Node<'_>) -> Doc<'_> {
    match tree::field(node, "attributes") {
        Some(attributes) => concat(vec![child(attributes), hard_line()]),
        None => Doc::Null,
    }
}

/// Words joined by single spaces.
fn words(docs: Vec<Doc<'_>>) -> Doc<'_> {
    doc::join(" ".into(), docs)
}

/// Whether a braced body holds nothing, not even a comment.
fn is_empty_body(body: Node<'_>, comments: &Comments<'_>) -> bool {
    crate::rust::parts::named(body).is_empty()
        && !comments.has_dangling(body)
        && comments.leading(body).next().is_none()
        && comments.trailing(body).next().is_none()
}

// ------------------------------------------------------------ item lists

fn source_file<'a>(node: Node<'a>, f: &Formatter<'_, '_, 'a>) -> Doc<'a> {
    let items = crate::rust::parts::named(node);
    if skips_body(&items, f.context().source()) {
        return doc::format(move |f| write!(f, [as_written(node).raw()]));
    }
    // The lines between a shebang and a frontmatter stay as written, as
    // Šanû's check reads the frontmatter from the start of its line.
    if let [shebang, frontmatter, ..] = items.as_slice()
        && shebang.rust_kind() == "shebang"
        && frontmatter.rust_kind() == "frontmatter"
    {
        let before = shebang.start_byte()..frontmatter.start_byte();
        return doc::format(move |f| {
            write!(f, [as_written_range(node, before.clone()).raw(), lines(&items[1..]), dangling_comments(node)])
        });
    }
    doc::format(move |f| write!(f, [lines(&items), dangling_comments(node)]))
}

/// Whether an inner `#![rustfmt::skip]` among ITEMS leaves their list as
/// written.
pub(super) fn skips_body(items: &[Node<'_>], source: &str) -> bool {
    items.iter().any(|item| {
        item.rust_kind() == "inner_attribute_item"
            && tree::of_kind(*item, "attribute")
                .is_some_and(|attribute| attributes::is_skip(&source[attribute.byte_range()]))
    })
}

/// `{ items }`, `{}` when it holds nothing. rustfmt keeps a blank line
/// after the `{` of a `mod`, and drops it elsewhere. An `impl` or `trait`
/// with a `where` clause has its empty braces on two lines.
fn declaration_list<'a>(node: Node<'a>, f: &Formatter<'_, '_, 'a>) -> Doc<'a> {
    let comments = f.context().comments().clone();
    let source = f.context().source();
    let items = crate::rust::parts::named(node);
    let parent = node.parent();
    if is_empty_body(node, &comments) {
        let where_ = parent.is_some_and(|parent| tree::of_kind(parent, "where_clause").is_some());
        return if where_ {
            concat(vec!["{".into(), hard_line(), "}".into()])
        } else {
            "{}".into()
        };
    }
    if skips_body(&items, source) {
        return doc::format(move |f| write!(f, [as_written(node).raw()]));
    }
    // The `;` after a macro call, with no comment between, stays on the
    // call's line: `m!(…);`.
    let joined = |item: Node<'a>| {
        item.rust_kind() == "empty_statement"
            && tree::field(item, "attributes").is_none()
            && item.prev_sibling().is_some_and(|previous| {
                previous.rust_kind() == "macro_invocation_item"
                    && comments.trailing(previous).next().is_none()
            })
            && comments.leading(item).next().is_none()
    };
    let semicolons: Vec<usize> = items
        .iter()
        .filter(|item| joined(**item))
        .filter_map(|item| item.prev_sibling().map(|previous| previous.id()))
        .collect();
    let items: Vec<Node<'a>> = items.into_iter().filter(|item| !joined(*item)).collect();
    let blank_first = parent.is_some_and(|parent| parent.rust_kind() == "mod_item")
        && !comments.has_dangling(node)
        && items.iter().find(|item| !comments.is_comment(**item)).is_some_and(|first| {
            let start = comments.start_with_leading(*first, 0);
            newlines_between(source, node.start_byte(), start) >= 2
        });
    doc::format(move |f| {
        let semicolon = |item: Node<'a>, _| -> Doc<'a> {
            if semicolons.contains(&item.id()) { ";".into() } else { Doc::Null }
        };
        let lines = |items| lines(items).after_each(&semicolon);
        if blank_first {
            let inside = format_with(|f: &mut Formatter<'_, '_, 'a>| {
                write!(f, [empty_line(), lines(&items)])
            });
            write!(
                f,
                [token("{"), block_indent(&inside), token("}")]
            )
        } else {
            write!(f, [braced(node, lines(&items))])
        }
    })
}

// ------------------------------------------------------------ functions

/// `fn` items and signatures: `pub const unsafe fn name<T>(a: A) -> R where
/// … { … }`. An empty body is `{}` when the signature takes one line, else
/// `{` and `}` on two.
fn function<'a>(node: Node<'a>, f: &mut Formatter<'_, '_, 'a>) -> Option<Doc<'a>> {
    let comments = f.context().comments().clone();
    let mut head = Vec::new();
    let mut parameters = Vec::new();
    let mut where_ = None;
    let mut body = None;
    let mut semicolon = false;
    for (field, part) in fielded(node) {
        match (field, part.rust_kind()) {
            (Some("attributes"), _) => {}
            (_, "visibility_modifier" | "function_modifiers" | "fn") => head.push(self::part(part)),
            (Some("name"), _) => head.push(child(part)),
            (Some("type_parameters" | "parameters"), _) => parameters.push(child(part)),
            (_, "->") => parameters.push(" -> ".into()),
            (Some("return_type"), _) => parameters.push(child(part)),
            (_, "where_clause") => where_ = Some(part),
            (Some("body"), _) => body = Some(part),
            (_, ";") => semicolon = true,
            _ => return None,
        }
    }
    // rustfmt breaks the parameters whenever the signature takes more than
    // one line, and before anything after them, so the generics and the
    // return type share their group: the parameters, which [`parameters`]
    // leaves ungrouped, break unless all of it fits.
    let id = f.group_id("parameters");
    let returns = tree::field(node, "return_type").is_some();
    let mut docs = vec![attributes_before(node), words(head), group_with_id(id, parameters)];
    if let Some(where_) = where_ {
        // With no return type, `where` follows a broken list's `)`.
        // A comment after the parameters ends their line.
        let commented = tree::field(node, "parameters").is_some_and(|list| comments.trailing(list).next().is_some());
        let before = if returns || commented {
            hard_line()
        } else {
            doc::if_break(" ", hard_line(), Some(id))
        };
        docs.extend([before, child(where_)]);
    }
    match body {
        Some(body) if is_empty_body(body, &comments) => {
            // `{}`, or `{` and `}` on two lines after a signature that
            // takes more than one.
            docs.push(match where_ {
                Some(_) => concat(vec![hard_line(), "{".into(), hard_line(), "}".into()]),
                // A signature whose `{` just fits on its line leaves no room
                // for the `}` (rustfmt's `{` and `}` on two lines when the
                // last line and `{}` overrun).
                None if {
                    let source = f.context().source();
                    let signature: Vec<Node<'_>> = crate::rust::parts::children(node)
                        .into_iter()
                        .filter(|part| part.rust_kind() != "attributes" && *part != body)
                        .collect();
                    let unit = f.options().indent_width.value() as usize;
                    let width = f.options().line_width.value() as usize;
                    token_width(&signature, source, &comments)
                        .is_some_and(|line| depth(node, &comments) * unit + line + 3 > width)
                } =>
                {
                    concat(vec![" {".into(), hard_line(), "}".into()])
                }
                None => concat(vec![
                    " {".into(),
                    doc::if_break(hard_line(), Doc::Null, Some(id)),
                    "}".into(),
                ]),
            });
        }
        Some(body) => {
            docs.push(if where_.is_some() { hard_line() } else { " ".into() });
            docs.push(child(body));
        }
        None if semicolon => docs.push(";".into()),
        None => return None,
    }
    Some(concat(docs))
}

/// A signature's `(a: A, b: B)`: on one line when it fits, else one to a
/// line with a trailing comma, except after a C variadic `...`.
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
    if docs.is_empty() {
        return Some(super::parts::empty_list(node, "(", ")"));
    }
    // The group round them and the return type decides whether they
    // break (see [`function`]).
    let kept = super::parts::kept_comma(node).filter(|_| !variadic);
    Some(concat(vec![
        "(".into(),
        super::parts::after_opening(node),
        indent(vec![
            soft_line(),
            separated(docs, line(), !variadic && kept.is_none()),
            if kept == Some(true) { ",".into() } else { Doc::Null },
        ]),
        soft_line(),
        ")".into(),
    ]))
}

/// A parameter or `self` with attributes, which stay on its line: `#[cfg(x)]
/// a: u8`. One without is the type rules' (see [`super::types`]).
fn parameter<'a>(node: Node<'a>, f: &Formatter<'_, '_, 'a>) -> Option<Doc<'a>> {
    let children = crate::rust::parts::children(node);
    let (first, rest) = children.split_first()?;
    if first.rust_kind() != "attributes" {
        return None;
    }
    Some(inline(Some(*first), joined(rest, f)?))
}

/// An item's `<T: Bound, 'a, const N: usize>`: on one line when it fits,
/// else one to a line with a trailing comma.
fn type_parameters<'a>(node: Node<'a>, f: &Formatter<'_, '_, 'a>) -> Option<Doc<'a>> {
    let (items, _) = items_between(node, "<", ">");
    let docs = items
        .iter()
        .map(|parts| match parts.as_slice() {
            [attributes, rest @ ..] if attributes.rust_kind() == "attributes" => {
                Some(inline(Some(*attributes), item(rest, f)?))
            }
            _ => item(parts, f),
        })
        .collect::<Option<Vec<_>>>()?;
    Some(bracketed(node, "<", ">", docs, true, Layout::Fit))
}

/// `where` and its predicates, one to a line, indented, with a comma
/// between two. rustfmt adds one after the last too, but Šanû's Rust check
/// allows an added comma only before a closing bracket, so the last keeps
/// the comma it has and gets none.
fn where_clause(node: Node<'_>) -> Doc<'_> {
    let (items, trailing) = items_between(node, "where", "");
    let count = items.len();
    let mut predicates = Vec::with_capacity(count * 3);
    for (index, parts) in items.into_iter().enumerate() {
        predicates.push(hard_line());
        predicates.extend(parts.into_iter().map(part));
        if index + 1 < count || trailing {
            predicates.push(",".into());
        }
    }
    concat(vec!["where".into(), indent(predicates)])
}

// ------------------------------------------------------------ structs and enums

/// `struct` and `union`: a unit struct, a tuple struct or one with named
/// fields, with their generics and `where` clause.
fn structure<'a>(node: Node<'a>) -> Option<Doc<'a>> {
    let mut head = Vec::new();
    let mut generics = Doc::Null;
    let mut where_ = None;
    let mut body = None;
    let mut semicolon = false;
    for (field, part) in fielded(node) {
        match (field, part.rust_kind()) {
            (Some("attributes"), _) => {}
            (_, "visibility_modifier" | "struct" | "union") => head.push(self::part(part)),
            (Some("name"), _) => head.push(child(part)),
            (Some("type_parameters"), _) => generics = child(part),
            (_, "where_clause") => where_ = Some(part),
            (Some("body"), _) => body = Some(part),
            (_, ";") => semicolon = true,
            _ => return None,
        }
    }
    let mut docs = vec![attributes_before(node), words(head), generics];
    let where_doc = |where_: Node<'a>| concat(vec![hard_line(), child(where_)]);
    match body {
        Some(body) if body.rust_kind() == "field_declaration_list" => {
            match where_ {
                Some(where_) => docs.extend([where_doc(where_), hard_line()]),
                None => docs.push(before_body(false)),
            }
            docs.push(child(body));
        }
        Some(body) => {
            docs.push(child(body));
            docs.push(where_.map_or(Doc::Null, where_doc));
            docs.push(";".into());
        }
        None if semicolon => {
            docs.push(where_.map_or(Doc::Null, where_doc));
            docs.push(";".into());
        }
        None => return None,
    }
    Some(concat(docs))
}

/// `{ a: A, b: B }`. A struct's or union's fields go one to a line, each with
/// a comma, keeping a blank line where the author left one. A struct
/// variant's share a line within `struct_variant_width`, unless another
/// variant of the enum takes more than one line.
fn field_list<'a>(node: Node<'a>, f: &Formatter<'_, '_, 'a>) -> Option<Doc<'a>> {
    let (items, _) = items_between(node, "{", "}");
    if items.is_empty() {
        return Some(super::parts::empty_braces(node));
    }
    let source = f.context().source();
    let mut docs = Vec::with_capacity(items.len());
    let mut fields = Vec::with_capacity(items.len());
    for parts in &items {
        match parts.as_slice() {
            [attributes, field] if attributes.rust_kind() == "attributes" => {
                docs.push(concat(vec![child(*attributes), hard_line(), child(*field)]));
            }
            [field] => {
                fields.push(*field);
                docs.push(child(*field));
            }
            _ => return None,
        }
    }
    let variant = node.parent().filter(|parent| parent.rust_kind() == "enum_variant");
    if let Some(variant) = variant
        && fields.len() == items.len()
        && !variant_forced_vertical(variant, f)
        && variant_fields_fit(node, f)
    {
        let fields = separated(docs, line(), true);
        return Some(group(vec![
            "{".into(),
            indent(vec![line(), fields]),
            line(),
            "}".into(),
        ]));
    }
    let blanks = blank_lines(&items, source, f.context().comments());
    Some(vertical(node, docs, &blanks))
}

/// Whether the author left a blank line before each of ITEMS, the parts of
/// a list split at its commas (never before the first).
fn blank_lines(items: &[Vec<Node<'_>>], source: &str, comments: &Comments<'_>) -> Vec<bool> {
    let mut blanks = Vec::with_capacity(items.len());
    let mut previous_end = None;
    for parts in items {
        let (Some(first), Some(last)) = (parts.first(), parts.last()) else {
            blanks.push(false);
            continue;
        };
        // Count from the comma after the previous item, if any.
        // The item starts at its first leading comment.
        let blank = previous_end.is_some_and(|end: usize| {
            let from = source[end..first.start_byte()].find(',').map_or(end, |at| end + at + 1);
            let start = comments.start_with_leading(*first, from);
            newlines_between(source, from, start) >= 2
        });
        blanks.push(blank);
        previous_end = Some(last.end_byte());
    }
    blanks
}

/// `{`, DOCS one to a line, each with a comma and a blank line before it
/// where BLANKS says, then `}`.
fn vertical<'a>(list: Node<'a>, docs: Vec<Doc<'a>>, blanks: &[bool]) -> Doc<'a> {
    let count = docs.len();
    let last_comma = super::parts::kept_comma(list).unwrap_or(true);
    let mut inside = Vec::with_capacity(count * 3);
    for (index, doc) in docs.into_iter().enumerate() {
        inside.push(hard_line());
        if blanks.get(index).copied().unwrap_or(false) {
            inside.push(hard_line());
        }
        inside.push(doc);
        if index + 1 < count || last_comma {
            inside.push(",".into());
        }
    }
    concat(vec![
        "{".into(),
        super::parts::after_opening(list),
        indent(inside),
        hard_line(),
        "}".into(),
    ])
}

/// Whether a struct variant's fields fit in `struct_variant_width`.
fn variant_fields_fit(list: Node<'_>, f: &Formatter<'_, '_, '_>) -> bool {
    let comments = f.context().comments();
    let fields: Vec<Node<'_>> = crate::rust::parts::named(list);
    let source = f.context().source();
    let widths = fields.iter().map(|&field| token_width(&[field], source, comments));
    let width = widths.sum::<Option<usize>>().map(|sum| sum + 2 * fields.len().saturating_sub(1));
    width.is_some_and(|width| width <= heuristic(f, 35))
}

/// rustfmt lays out every struct variant of an enum one field to a line
/// when one variant takes more than one line and another takes one.
fn variant_forced_vertical(variant: Node<'_>, f: &Formatter<'_, '_, '_>) -> bool {
    let Some(list) = variant.parent() else {
        return false;
    };
    let variants: Vec<Node<'_>> = crate::rust::parts::named(list)
        .into_iter()
        .filter(|node| node.rust_kind() == "enum_variant")
        .collect();
    let multi = variants.iter().filter(|&&v| variant_is_multiline(v, f)).count();
    multi > 0 && multi < variants.len()
}

/// Whether rustfmt lays out VARIANT over more than one line: it has
/// attributes, or it does not fit its line.
fn variant_is_multiline(variant: Node<'_>, f: &Formatter<'_, '_, '_>) -> bool {
    if tree::of_kind(variant, "attributes").is_some() {
        return true;
    }
    let source = f.context().source();
    let comments = f.context().comments();
    let Some(width) = token_width(&[variant], source, comments) else {
        return true;
    };
    if let Some(body) = tree::field(variant, "body")
        && body.rust_kind() == "field_declaration_list"
        && !variant_fields_fit(body, f)
    {
        return true;
    }
    let indent = depth(variant, f.context().comments()) * f.options().indent_width.value() as usize;
    let limit = f.options().line_width.value() as usize;
    // The variant and its comma.
    indent + width + 1 > limit
}

/// A field: `pub name: Type`.
fn field(node: Node<'_>) -> Doc<'_> {
    let mut docs = Vec::new();
    for part in crate::rust::parts::children(node) {
        match part.rust_kind() {
            ":" => docs.push(": ".into()),
            "visibility_modifier" => docs.extend([child(part), " ".into()]),
            _ => docs.push(self::part(part)),
        }
    }
    concat(docs)
}

/// A tuple struct's or variant's `(pub A, #[attr] B)`: on one line when it
/// fits, else one to a line with a trailing comma.
fn tuple_fields(node: Node<'_>) -> Option<Doc<'_>> {
    let (items, _) = items_between(node, "(", ")");
    let docs = items
        .iter()
        .map(|parts| {
            let (attributes, rest) = match parts.split_first() {
                Some((first, rest)) if first.rust_kind() == "attributes" => (Some(*first), rest),
                _ => (None, parts.as_slice()),
            };
            inline(attributes, words(rest.iter().map(|&part| child(part)).collect()))
        })
        .collect();
    Some(bracketed(node, "(", ")", docs, true, Layout::Fit))
}

/// `enum`, with its generics, `where` clause and variants.
fn enumeration(node: Node<'_>) -> Option<Doc<'_>> {
    let mut head = Vec::new();
    let mut generics = Doc::Null;
    let mut where_ = None;
    let mut body = None;
    for (field, part) in fielded(node) {
        match (field, part.rust_kind()) {
            (Some("attributes"), _) => {}
            (_, "visibility_modifier" | "enum") => head.push(self::part(part)),
            (Some("name"), _) => head.push(child(part)),
            (Some("type_parameters"), _) => generics = child(part),
            (_, "where_clause") => where_ = Some(part),
            (Some("body"), _) => body = Some(part),
            _ => return None,
        }
    }
    let mut docs = vec![attributes_before(node), words(head), generics];
    match where_ {
        Some(where_) => docs.extend([hard_line(), child(where_), hard_line()]),
        None => docs.push(before_body(false)),
    }
    docs.push(child(body?));
    Some(concat(docs))
}

/// `{ A, B(u8), C { x: u8 } }`, one variant to a line, each with a comma.
fn variant_list<'a>(node: Node<'a>, f: &Formatter<'_, '_, 'a>) -> Option<Doc<'a>> {
    let (items, _) = items_between(node, "{", "}");
    if items.is_empty() {
        return Some(super::parts::empty_braces(node));
    }
    let docs = items
        .iter()
        .map(|parts| match parts.as_slice() {
            [only] => Some(child(*only)),
            _ => None,
        })
        .collect::<Option<Vec<_>>>()?;
    let blanks = blank_lines(&items, f.context().source(), f.context().comments());
    Some(vertical(node, docs, &blanks))
}

/// A variant: its attributes on their own lines, then `Name`, its fields
/// and `= discriminant`.
fn variant(node: Node<'_>) -> Option<Doc<'_>> {
    let mut docs = Vec::new();
    for part in crate::rust::parts::children(node) {
        match part.rust_kind() {
            "attributes" => docs.extend([child(part), hard_line()]),
            "visibility_modifier" => docs.extend([child(part), " ".into()]),
            "=" => docs.push(" = ".into()),
            "field_declaration_list" => docs.extend([" ".into(), child(part)]),
            _ if part.is_named() => docs.push(child(part)),
            _ => return None,
        }
    }
    Some(concat(docs))
}

// ------------------------------------------------------------ traits and impls

/// `trait`: `pub unsafe trait Name<T>: Bounds where … { … }`, or an alias
/// `trait Name = Bounds;`. Supertraits that do not fit go on their own
/// line, indented; after them, or after generics that break, the `{` takes
/// a line of its own.
fn trait_item<'a>(node: Node<'a>, f: &mut Formatter<'_, '_, 'a>) -> Option<Doc<'a>> {
    let comments = f.context().comments().clone();
    let mut head = Vec::new();
    let mut generics = Doc::Null;
    let mut bounds = Doc::Null;
    let mut broken = Vec::new();
    let mut where_ = None;
    let mut body = None;
    let mut alias = Vec::new();
    for (field, part) in fielded(node) {
        match (field, part.rust_kind()) {
            (Some("attributes"), _) => {}
            (_, "visibility_modifier" | "unsafe" | "auto" | "trait") => {
                head.push(self::part(part));
            }
            (Some("name"), _) => head.push(child(part)),
            (Some("type_parameters"), _) => {
                let id = f.group_id("trait generics");
                broken.push(id);
                generics = group_with_id(id, child(part));
            }
            (Some("bounds"), _) => {
                let parts: Vec<Node<'a>> = crate::rust::parts::named(part);
                if has_comment(part, &comments) || parts.is_empty() {
                    bounds = child(part);
                } else {
                    let id = f.group_id("supertraits");
                    broken.push(id);
                    bounds = group_with_id(
                        id,
                        vec![":".into(), indent(vec![line(), plus_separated(bound_docs(part))])],
                    );
                }
            }
            (_, "where_clause") => where_ = Some(part),
            (Some("body"), _) => body = Some(part),
            (_, "=") => alias.push(" = ".into()),
            (Some("alias_body"), _) => alias.push(child(part)),
            (_, ";") => alias.push(";".into()),
            _ => return None,
        }
    }
    let mut docs = vec![attributes_before(node), words(head), generics, bounds];
    docs.extend(alias);
    if let Some(where_) = where_ {
        docs.extend([hard_line(), child(where_)]);
    }
    if let Some(body) = body {
        docs.extend(item_body(body, &comments, where_.is_some(), &broken));
    }
    Some(concat(docs))
}

/// An `impl`'s or `trait`'s body and what goes before it: a line break
/// after a `where` clause, or when one of the header groups BROKEN breaks,
/// else a space when the `{` fits. Empty, it is `{}`, or `{` and `}` on two
/// lines when the `{` has a line of its own.
fn item_body<'a>(
    body: Node<'a>,
    comments: &Comments<'a>,
    where_: bool,
    broken: &[GroupId],
) -> [Doc<'a>; 2] {
    if where_ {
        // The body's own rule puts empty braces on two lines.
        return [hard_line(), child(body)];
    }
    let mut before = group(line());
    let mut inside = Doc::Null;
    for &id in broken {
        before = doc::if_break(hard_line(), before, Some(id));
        inside = doc::if_break(hard_line(), inside, Some(id));
    }
    if is_empty_body(body, comments) && !broken.is_empty() {
        return [before, concat(vec!["{".into(), inside, "}".into()])];
    }
    [before, child(body)]
}

/// What goes before a struct's or enum's `{`: a line break after a `where`
/// clause, else a space when the `{` fits.
fn before_body<'a>(where_: bool) -> Doc<'a> {
    if where_ { hard_line() } else { group(line()) }
}

/// `impl`: `unsafe impl<T> !Trait for Type where … { … }`. When the header
/// does not fit, the type (with its `for`) goes on its own line, indented;
/// after it, or after generics that break, the `{` takes a line of its own.
fn impl_item<'a>(node: Node<'a>, f: &mut Formatter<'_, '_, 'a>) -> Option<Doc<'a>> {
    let comments = f.context().comments().clone();
    let mut head = Vec::new();
    let mut generics = Doc::Null;
    let mut broken = Vec::new();
    let mut negative = false;
    let mut trait_ = None;
    let mut type_ = None;
    let mut where_ = None;
    let mut body = None;
    let mut semicolon = false;
    for (field, part) in fielded(node) {
        match (field, part.rust_kind()) {
            (Some("attributes"), _) => {}
            (_, "visibility_modifier" | "unsafe" | "default" | "impl") => {
                head.push(self::part(part));
            }
            (Some("type_parameters"), _) => {
                let id = f.group_id("impl generics");
                broken.push(id);
                generics = group_with_id(id, child(part));
            }
            (_, "!") => negative = true,
            (Some("trait"), _) => trait_ = Some(part),
            (_, "for") => {}
            (Some("type"), _) => type_ = Some(part),
            (_, "where_clause") => where_ = Some(part),
            (Some("body"), _) => body = Some(part),
            (_, ";") => semicolon = true,
            _ => return None,
        }
    }
    let type_ = type_?;
    if negative && trait_.is_none() {
        return None;
    }
    // A break before the trait (or the type of an inherent impl) when
    // `impl<…> Trait` does not fit, and one before `for` when the rest does
    // not; both lines indented.
    let first = f.group_id("impl trait");
    broken.push(first);
    let header = match trait_ {
        Some(trait_) => {
            let second = f.group_id("impl for");
            broken.push(second);
            concat(vec![
                group_with_id(
                    first,
                    indent(vec![
                        line(),
                        if negative { "!".into() } else { Doc::Null },
                        child(trait_),
                    ]),
                ),
                group_with_id(second, indent(vec![line(), "for ".into(), child(type_)])),
            ])
        }
        None => group_with_id(first, indent(vec![line(), child(type_)])),
    };
    let mut docs = vec![attributes_before(node), words(head), generics, header];
    if let Some(where_) = where_ {
        docs.extend([hard_line(), child(where_)]);
    }
    match body {
        Some(body) => docs.extend(item_body(body, &comments, where_.is_some(), &broken)),
        None if semicolon => docs.push(";".into()),
        None => return None,
    }
    Some(concat(docs))
}

// ------------------------------------------------------------ the rest

/// `type Name<T>: Bounds = Type where …;`, the type going on the next line,
/// indented, when it does not fit after the `=`.
fn type_item<'a>(node: Node<'a>, f: &mut Formatter<'_, '_, 'a>) -> Option<Doc<'a>> {
    let mut docs = vec![attributes_before(node)];
    let mut head = Vec::new();
    let mut where_before = false;
    let mut semicolon = false;
    for (field, part) in fielded(node) {
        match (field, part.rust_kind()) {
            (Some("attributes"), _) => {}
            (_, "visibility_modifier" | "type") => head.push(self::part(part)),
            (Some("name"), _) => {
                head.push(child(part));
                docs.push(words(std::mem::take(&mut head)));
            }
            (Some("type_parameters" | "bounds"), _) => docs.push(child(part)),
            (_, "=") => {}
            // A `where` clause before the `=` puts the `=` on a line of
            // its own.
            (Some("type"), _) if where_before => {
                docs.extend([hard_line(), "= ".into(), child(part)]);
            }
            (Some("type"), _) => docs.push(right_hand_side(node, part, f)),
            (_, "where_clause") => {
                where_before = tree::field(node, "type")
                    .is_some_and(|value| value.start_byte() > part.start_byte());
                docs.extend([hard_line(), child(part)]);
            }
            (_, ";") => semicolon = true,
            _ => return None,
        }
    }
    if !semicolon || !head.is_empty() {
        return None;
    }
    docs.push(";".into());
    Some(concat(docs))
}

/// ` = VALUE` for ITEM, after rustfmt's `choose_rhs`: on the same line when
/// it fits there, else on the next line, indented, when it fits there,
/// else on the same line, broken as it must be. The widths are the tokens'
/// on one line, whatever their layout in the source, so a second pass makes
/// the same choice; a value with a comment stays on the same line.
pub(super) fn right_hand_side<'a>(item: Node<'a>, value: Node<'a>, f: &Formatter<'_, '_, 'a>) -> Doc<'a> {
    let next_line = super::narrow::forced(item) || value_on_next_line(item, value, f);
    super::parts::after_sign(" =".into(), value, next_line)
}

/// Whether [`right_hand_side`] puts VALUE on the line after ITEM's `=`.
pub(super) fn value_on_next_line<'a>(item: Node<'a>, value: Node<'a>, f: &Formatter<'_, '_, 'a>) -> bool {
    let source = f.context().source();
    let comments = f.context().comments();
    let prefix: Vec<Node<'_>> = crate::rust::parts::children(item)
        .into_iter()
        .filter(|part| part.rust_kind() != "attributes")
        .take_while(|part| part.rust_kind() != "=")
        .collect();
    on_next_line(item, token_width(&prefix, source, comments), value, f)
}

/// Whether VALUE goes on the line after the `=` of ITEM, whose line before
/// the `=` is PREFIX wide beyond its indent: when it does not fit after the
/// `=` and does on a line of its own. A value that takes more than one line
/// whatever the width (see [`super::statements::one_line_width`]) stays
/// after the `=`.
pub(super) fn on_next_line<'a>(
    item: Node<'a>,
    prefix: Option<usize>,
    value: Node<'a>,
    f: &Formatter<'_, '_, 'a>,
) -> bool {
    let (Some(prefix), Some(value_width)) = (prefix, super::statements::one_line_width(value, f))
    else {
        return false;
    };
    let unit = f.options().indent_width.value() as usize;
    let level = depth(item, f.context().comments()) * unit;
    let width = f.options().line_width.value() as usize;
    // The value and the `;` after it.
    let same_line = level + prefix + 3 + value_width < width;
    let next_line = level + unit + value_width < width;
    !same_line && next_line
}

/// `const` and `static`: `pub static mut NAME: Type = value;`.
fn constant<'a>(node: Node<'a>, f: &mut Formatter<'_, '_, 'a>) -> Option<Doc<'a>> {
    let mut head = Vec::new();
    let mut type_ = Doc::Null;
    let mut value = None;
    let mut semicolon = false;
    for (field, part) in fielded(node) {
        match (field, part.rust_kind()) {
            (Some("attributes"), _) => {}
            (_, "visibility_modifier" | "const" | "static" | "mutable_specifier" | "unsafe"
            | "safe") => head.push(self::part(part)),
            (Some("name"), _) | (_, "_") => head.push(self::part(part)),
            (_, ":") => {}
            (Some("type"), _) => type_ = concat(vec![": ".into(), child(part)]),
            (_, "=") => {}
            (Some("value"), _) => value = Some(part),
            (_, ";") => semicolon = true,
            _ => return None,
        }
    }
    if !semicolon {
        return None;
    }
    let mut docs = vec![attributes_before(node), group(vec![words(head), type_])];
    if let Some(value) = value {
        docs.push(right_hand_side(node, value, f));
    }
    docs.push(";".into());
    Some(concat(docs))
}

/// `mod name;` or `mod name { … }`.
fn module(node: Node<'_>) -> Option<Doc<'_>> {
    let mut head = Vec::new();
    let mut body = Doc::Null;
    for (field, part) in fielded(node) {
        match (field, part.rust_kind()) {
            (Some("attributes"), _) => {}
            (_, "visibility_modifier" | "unsafe" | "mod") => head.push(self::part(part)),
            (Some("name"), _) => head.push(child(part)),
            (Some("body"), _) => body = concat(vec![" ".into(), child(part)]),
            (_, ";") => body = ";".into(),
            _ => return None,
        }
    }
    Some(concat(vec![attributes_before(node), words(head), body]))
}

/// An item of words and a `;`, such as `pub extern crate foo as bar;`.
fn words_item(node: Node<'_>) -> Option<Doc<'_>> {
    let mut head = Vec::new();
    let mut semicolon = false;
    for (field, part) in fielded(node) {
        match (field, part.rust_kind()) {
            (Some("attributes"), _) => {}
            (_, ";") => semicolon = true,
            _ => head.push(self::part(part)),
        }
    }
    semicolon.then(|| concat(vec![attributes_before(node), words(head), ";".into()]))
}

/// `extern "C" { … }`.
fn foreign_mod(node: Node<'_>) -> Option<Doc<'_>> {
    let mut head = Vec::new();
    let mut body = Doc::Null;
    for (field, part) in fielded(node) {
        match (field, part.rust_kind()) {
            (Some("attributes"), _) => {}
            (_, "visibility_modifier" | "unsafe" | "extern_modifier") => {
                head.push(self::part(part));
            }
            (Some("body"), _) => body = concat(vec![" ".into(), child(part)]),
            (_, ";") => body = ";".into(),
            _ => return None,
        }
    }
    Some(concat(vec![attributes_before(node), words(head), body]))
}
