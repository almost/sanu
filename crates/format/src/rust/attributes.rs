//! Attributes, after rustfmt's `attr.rs`: outer `#[...]` and inner `#![...]`,
//! and outer doc comments, which Tree-sitter reads among an item's
//! attributes.
//!
//! - An item's attributes and doc comments go one to a line above it; a
//!   parameter's, a generic parameter's and a tuple field's stay on its line.
//! - An attribute whose arguments read as a meta list (`name`, `name =
//!   "literal"`, `name(list)`, separated by commas) prints with rustfmt's
//!   spacing, and breaks like a call: on one line when its items fit in
//!   `attr_fn_like_width`, else one to a line. A list of one item never
//!   breaks round it: another list hugs it (`#[cfg(any(` … `))]`). rustfmt adds no comma to a
//!   broken attribute, and the formatter adds or drops none inside one.
//! - Anything else, and an attribute with a comment inside, prints as
//!   written.
//! - `#[rustfmt::skip]` leaves its item as written, and an attribute named
//!   in an enclosing `rustfmt::skip::attributes(…)` stays as written.

use crate::rust::RustKind;
use ruff_formatter::{Buffer, write};
use tree_sitter::Node;

use super::parts::{has_comment, heuristic};
use crate::comments::Comments;
use crate::source::as_written;
use crate::doc::{self, Doc, child, concat, group, hard_line, indent, leaf, line, soft_line};
use crate::{Formatter, tree};

pub fn doc<'a>(node: Node<'a>, f: &mut Formatter<'_, '_, 'a>) -> Option<Doc<'a>> {
    match node.rust_kind() {
        "attributes" => attributes(node),
        "attribute_item" => Some(concat(vec!["#[".into(), child(tree::of_kind(node, "attribute")?), "]".into()])),
        "inner_attribute_item" => {
            let attribute = tree::of_kind(node, "attribute")?;
            let before = match tree::field(node, "attributes") {
                Some(attributes) => concat(vec![child(attributes), hard_line()]),
                None => Doc::Null,
            };
            Some(concat(vec![before, "#![".into(), child(attribute), "]".into()]))
        }
        "attribute" => attribute(node, f),
        "line_outer_doc_comment" | "block_outer_doc_comment" => {
            // Šanû's check reads a doc comment's text to the byte, spaces
            // at its end too.
            let text = f.context().text(node);
            let end = node.start_byte() + text.trim_end_matches(['\n', '\r']).len();
            Some(doc::source_range(node.start_byte()..end))
        }
        _ => None,
    }
}

/// Whether TEXT, an attribute without its brackets, is `rustfmt::skip`.
pub fn is_skip(text: &str) -> bool {
    text.trim() == "rustfmt::skip"
}

/// Whether NODE has an outer `#[rustfmt::skip]`. SOURCE is the file.
pub fn skipped(node: Node<'_>, source: &str) -> bool {
    let Some(attributes) = tree::field(node, "attributes") else {
        return false;
    };
    tree::children(attributes).into_iter().any(|item| {
        item.rust_kind() == "attribute_item"
            && tree::of_kind(item, "attribute")
                .is_some_and(|attribute| is_skip(&source[attribute.byte_range()]))
    })
}

/// An item's attributes and doc comments, one to a line. Where a lone
/// attribute stays on its item's line, it is followed by a space; more than
/// one, or a doc comment, go one to a line there too, as rustfmt has them.
fn attributes(node: Node<'_>) -> Option<Doc<'_>> {
    Some(doc::join(hard_line(), crate::rust::parts::named(node).into_iter().map(child)))
}

/// Whether ATTRIBUTES, where attributes may stay on their item's line, do:
/// one attribute that is not a doc comment.
fn stays_inline(attributes: Node<'_>) -> bool {
    match crate::rust::parts::named(attributes).as_slice() {
        [only] => !only.rust_kind().ends_with("doc_comment"),
        _ => false,
    }
}

/// REST after its ATTRIBUTES where they may stay on its line: a lone one
/// stays when both fit on the line, else every one takes a line of its own.
pub fn inline<'a>(attributes: Option<Node<'a>>, rest: Doc<'a>) -> Doc<'a> {
    match attributes {
        None => rest,
        // The line breaks when the item's first line does not fit after it.
        // A comment after it keeps its line.
        Some(attributes) if stays_inline(attributes) => concat(vec![
            child(attributes),
            doc::format(move |f| {
                let commented = f.context().comments().trailing(attributes).next().is_some();
                let after = if commented { hard_line() } else { group(line()) };
                write!(f, [after])
            }),
            rest,
        ]),
        Some(attributes) => concat(vec![child(attributes), hard_line(), rest]),
    }
}

/// `name`, `name = value` or `name(arguments)`.
fn attribute<'a>(node: Node<'a>, f: &Formatter<'_, '_, 'a>) -> Option<Doc<'a>> {
    let comments = f.context().comments().clone();
    let children = crate::rust::parts::children(node);
    let (path, rest) = children.split_first()?;
    if !matches!(path.rust_kind(), "identifier" | "scoped_identifier") {
        return None;
    }
    let source = f.context().source();
    if !rest.is_empty() && skipped_name(node, &source[path.byte_range()], source) {
        return Some(doc::format(move |f| write!(f, [as_written(node).raw()])));
    }
    match rest {
        [] => Some(child(*path)),
        [equals, value] if equals.rust_kind() == "=" => {
            Some(concat(vec![child(*path), " = ".into(), child(*value)]))
        }
        [arguments] if arguments.rust_kind() == "token_tree" => {
            match meta_list(*arguments, &comments, f.context().text(*arguments)) {
                Some(list) => Some(concat(vec![child(*path), list.doc(f)])),
                // Arguments that are not a list of paths and values keep
                // their tokens, as a macro's do.
                None => Some(doc::format(move |f| write!(f, [as_written(node)]))),
            }
        }
        _ => Some(doc::format(move |f| write!(f, [as_written(node)]))),
    }
}

/// Whether an enclosing item, or the file, names the attribute NAME in a
/// `rustfmt::skip::attributes(…)`, which leaves such attributes as written.
fn skipped_name(attribute: Node<'_>, name: &str, source: &str) -> bool {
    let names = |attribute: Node<'_>| {
        source[attribute.byte_range()]
            .strip_prefix("rustfmt::skip::attributes(")
            .and_then(|rest| rest.strip_suffix(')'))
            .is_some_and(|list| list.split(',').any(|listed| listed.trim() == name))
    };
    let lists = |holder: Node<'_>, kind: &str| {
        tree::all_of_kind(holder, kind)
            .into_iter()
            .filter_map(|item| tree::of_kind(item, "attribute"))
            .any(names)
    };
    let mut current = attribute.parent();
    while let Some(node) = current {
        if let Some(attributes) = tree::field(node, "attributes")
            && lists(attributes, "attribute_item")
        {
            return true;
        }
        if matches!(node.rust_kind(), "source_file" | "declaration_list" | "block")
            && lists(node, "inner_attribute_item")
        {
            return true;
        }
        current = node.parent();
    }
    false
}

/// One item of a meta list.
enum Meta<'a> {
    /// `a::b`.
    Path(Vec<Node<'a>>),
    /// `a = "x"`.
    Value(Vec<Node<'a>>, Node<'a>),
    /// `a(…)`.
    List(Vec<Node<'a>>, List<'a>),
    /// `"x"`.
    Literal(Node<'a>),
}

/// A meta list's items, and whether a comma ends it.
struct List<'a> {
    items: Vec<Meta<'a>>,
    trailing: bool,
}

/// The meta list a token tree `( … )` holds, or `None` when it holds
/// anything else or a comment. TEXT is the token tree's source.
fn meta_list<'a>(tree_node: Node<'a>, comments: &Comments<'a>, text: &str) -> Option<List<'a>> {
    if !text.starts_with('(') || has_comment(tree_node, comments) {
        return None;
    }
    let children = tree::children(tree_node);
    let inner = children.get(1..children.len().checked_sub(1)?)?;
    let mut items = Vec::new();
    let mut current: Vec<Node<'a>> = Vec::new();
    let mut trailing = false;
    for &token in inner {
        if token.rust_kind() == "," {
            if current.is_empty() {
                return None;
            }
            items.push(meta(std::mem::take(&mut current), comments)?);
            trailing = true;
        } else {
            current.push(token);
            trailing = false;
        }
    }
    if !current.is_empty() {
        items.push(meta(current, comments)?);
    }
    Some(List { items, trailing })
}

fn is_literal(kind: &str) -> bool {
    matches!(
        kind,
        "string_literal"
            | "raw_string_literal"
            | "char_literal"
            | "integer_literal"
            | "float_literal"
            | "boolean_literal"
    )
}

/// One meta item from its TOKENS.
fn meta<'a>(tokens: Vec<Node<'a>>, comments: &Comments<'a>) -> Option<Meta<'a>> {
    if let [only] = tokens.as_slice()
        && is_literal(only.rust_kind())
    {
        return Some(Meta::Literal(*only));
    }
    let length = tokens
        .iter()
        .position(|token| !matches!(token.rust_kind(), "identifier" | "::" | "self" | "super" | "crate"))
        .unwrap_or(tokens.len());
    let (path, rest) = tokens.split_at(length);
    // A path starts and ends with a name and alternates with `::`.
    let well_formed = !path.is_empty()
        && path.iter().enumerate().all(|(index, token)| (token.rust_kind() == "::") == (index % 2 == 1))
        && path.len() % 2 == 1;
    if !well_formed {
        return None;
    }
    let path = path.to_vec();
    match rest {
        [] => Some(Meta::Path(path)),
        [equals, value] if equals.rust_kind() == "=" && is_literal(value.rust_kind()) => {
            Some(Meta::Value(path, *value))
        }
        [list] if list.rust_kind() == "token_tree" => {
            // A token tree's first token tells its bracket.
            let open = tree::children(*list).first().map(|first| first.rust_kind());
            if open != Some("(") {
                return None;
            }
            Some(Meta::List(path, meta_list(*list, comments, "(")?))
        }
        _ => None,
    }
}

/// The width of PATH's tokens on one line.
fn path_width(path: &[Node<'_>]) -> usize {
    path.iter().map(|token| token.end_byte() - token.start_byte()).sum()
}

impl<'a> Meta<'a> {
    /// The width of the item on one line, or `None` when a literal in it
    /// spans lines.
    fn width(&self) -> Option<usize> {
        let one_line = |node: Node<'_>| {
            (node.start_position().row == node.end_position().row)
                .then(|| node.end_byte() - node.start_byte())
        };
        match self {
            Meta::Path(path) => Some(path_width(path)),
            Meta::Value(path, value) => Some(path_width(path) + 3 + one_line(*value)?),
            Meta::List(path, list) => Some(path_width(path) + 2 + list.width()?),
            Meta::Literal(value) => one_line(*value),
        }
    }

    fn doc(&self, f: &Formatter<'_, '_, 'a>) -> Doc<'a> {
        let path = |path: &[Node<'a>]| concat(path.iter().map(|&token| leaf(token)).collect());
        match self {
            Meta::Path(tokens) => path(tokens),
            Meta::Value(tokens, value) => concat(vec![path(tokens), " = ".into(), leaf(*value)]),
            Meta::List(tokens, list) => concat(vec![path(tokens), list.doc(f)]),
            Meta::Literal(value) => leaf(*value),
        }
    }
}

impl<'a> List<'a> {
    /// The width of the items on one line, joined by `, `, with a comma
    /// that ends the list.
    fn width(&self) -> Option<usize> {
        let mut width = 2 * self.items.len().saturating_sub(1) + usize::from(self.trailing);
        for item in &self.items {
            width += item.width()?;
        }
        Some(width)
    }

    /// `(a, b)`, or broken one item to a line, or hugging a lone list.
    fn doc(&self, f: &Formatter<'_, '_, 'a>) -> Doc<'a> {
        let mut docs: Vec<Doc<'a>> = self.items.iter().map(|item| item.doc(f)).collect();
        if self.trailing
            && let Some(last) = docs.pop()
        {
            docs.push(concat(vec![last, ",".into()]));
        }
        if docs.is_empty() {
            return "()".into();
        }
        // A lone list hugs the parentheses; a lone name or value cannot
        // be shorter broken, so rustfmt keeps it as it is.
        if let [_] = self.items.as_slice()
            && !self.trailing
        {
            return concat(vec!["(".into(), docs.remove(0), ")".into()]);
        }
        let items = doc::join(concat(vec![",".into(), line()]), docs);
        let contents = vec!["(".into(), indent(vec![soft_line(), items]), soft_line(), ")".into()];
        match self.width() {
            Some(width) if width <= heuristic(f, 70) => group(contents),
            _ => doc::expanded_group(contents),
        }
    }
}
