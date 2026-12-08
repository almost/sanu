//! Small helpers the C# rules share for reading a node's parts.

use ruff_formatter::{Buffer, write};
use tree_sitter::Node;

use crate::comments::{Comments, leading_comments, trailing_comments};
use crate::doc::{self, Doc};
use crate::source::newlines_between;
use crate::tree;

/// The named children of NODE, comments left out.
pub fn items<'a>(node: Node<'a>, comments: &Comments<'a>) -> Vec<Node<'a>> {
    tree::named(node)
        .into_iter()
        .filter(|&child| !comments.is_comment(child))
        .collect()
}

/// The tokens and named children of NODE, leaving attached comments to their owners.
pub fn code_parts<'a>(node: Node<'a>, comments: &Comments<'a>) -> Vec<Node<'a>> {
    tree::children(node)
        .into_iter()
        .filter(|&n| !comments.is_comment(n))
        .collect()
}

/// Children in token order, with one space after each comma.
pub fn comma_spaced_parts<'a>(node: Node<'a>, comments: &Comments<'a>) -> Doc<'a> {
    let mut docs = Vec::new();
    for token in code_parts(node, comments) {
        docs.push(part(token));
        if token.kind() == "," {
            docs.push(" ".into());
        }
    }
    doc::concat(docs)
}

/// The named children of NODE of KIND.
pub fn named_of<'a>(node: Node<'a>, kind: &str) -> Vec<Node<'a>> {
    tree::named(node)
        .into_iter()
        .filter(|child| child.kind() == kind)
        .collect()
}

/// The first unnamed child of NODE of KIND, a keyword or punctuation.
pub fn token_of<'a>(node: Node<'a>, kind: &str) -> Option<Node<'a>> {
    tree::children(node)
        .into_iter()
        .find(|child| !child.is_named() && child.kind() == kind)
}

pub fn has_token(node: Node<'_>, kind: &str) -> bool {
    token_of(node, kind).is_some()
}

/// The keyword or punctuation of KIND in NODE, followed by SUFFIX, as
/// CSharpier's `Token.PrintWithSuffix`; nothing when NODE has none.
pub fn token_with<'a>(node: Node<'a>, kind: &str, suffix: Doc<'a>) -> Doc<'a> {
    match token_of(node, kind) {
        Some(token) => doc::concat(vec![doc::leaf(token), suffix]),
        None => Doc::Null,
    }
}

/// The first child after the unnamed child of KIND, such as the value after
/// `=`. It may be unnamed itself, as `this` is.
pub fn after_token<'a>(node: Node<'a>, kind: &str, comments: &Comments<'a>) -> Option<Node<'a>> {
    let children = tree::children(node);
    let at = children
        .iter()
        .position(|child| !child.is_named() && child.kind() == kind)?;
    children[at + 1..]
        .iter()
        .copied()
        .find(|child| !comments.is_comment(*child))
}

/// A part of a node: a named child through [`crate::node`], an unnamed one
/// (a keyword such as `this`) as written.
pub fn part(node: Node<'_>) -> Doc<'_> {
    if node.is_named() {
        doc::child(node)
    } else {
        doc::leaf(node)
    }
}

/// Whether the author left a blank line before NODE and its leading
/// comments: CSharpier's `ExtraNewLines`.
pub fn blank_before(node: Node<'_>, comments: &Comments<'_>, source: &str) -> bool {
    let start = comments.start_with_leading(node, 0);
    let mut previous = node.prev_sibling();
    while let Some(before) = previous {
        if before.end_byte() <= start {
            // A preprocessor line ends with its line break.
            let end = source[..before.end_byte()].trim_end().len();
            return newlines_between(source, end, start) >= 2;
        }
        previous = before.prev_sibling();
    }
    false
}

/// The leading comments of NODE, for a rule that formats NODE's parts
/// without going through [`crate::node`].
pub fn leading<'a>(node: Node<'a>) -> Doc<'a> {
    doc::format(move |f| write!(f, [leading_comments(node)]))
}

/// The trailing comments of NODE, as [`leading`].
pub fn trailing<'a>(node: Node<'a>) -> Doc<'a> {
    doc::format(move |f| write!(f, [trailing_comments(node)]))
}

/// NODE through [`crate::node`], leaving out its leading comments that start
/// before OFFSET, which the rule has written already.
pub fn child_after<'a>(node: Node<'a>, offset: usize) -> Doc<'a> {
    doc::format(move |f| write!(f, [crate::node(node).after(offset)]))
}

/// CSharpier breaks a list with a block comment. A comment following a
/// comma stays on the comma's line, even when the next argument moves.
/// Read the immediate children in order so that spacing follows the token
/// beside the comment. Nested lists still choose their own layout.
pub fn block_commented_body<'a>(
    node: Node<'a>,
    comments: &Comments<'a>,
    source: &str,
    add_comma: bool,
) -> Option<Doc<'a>> {
    let children = tree::children(node);
    let [open, inner @ .., _close] = children.as_slice() else {
        return None;
    };
    if !inner.iter().any(|&n| comments.is_comment(n)) {
        return None;
    }
    let mut docs = Vec::new();
    let mut previous = *open;
    let mut entry = false;
    let mut nonempty = false;
    for &token in inner {
        if comments.is_comment(token) {
            let c = comments.find(token)?;
            if !c.block || comments.starts_off(c, source) || comments.ends_off(c, source) {
                return None;
            }
            docs.push(match c.lines_before {
                0 => " ".into(),
                1 => doc::hard_line(),
                _ => doc::concat(vec![doc::hard_line(), doc::hard_line()]),
            });
            docs.push(doc::leaf(token));
        } else if token.kind() == "," {
            docs.push(",".into());
            entry = false;
        } else {
            // Some initializers have several grammar nodes per entry.
            if entry || !token.is_named() {
                return None;
            }
            let glued = comments.find(previous).is_some_and(|c| {
                c.position == crate::comments::Position::OwnLine && c.lines_after == 0
            });
            if !glued {
                docs.push(doc::hard_line());
            }
            docs.push(doc::format(move |f| crate::context::format_contents(token, f)));
            entry = true;
            nonempty = true;
        }
        previous = token;
    }
    if !nonempty {
        return None;
    }
    if entry && add_comma {
        docs.push(",".into());
    }
    Some(doc::concat(vec![doc::indent(docs), doc::hard_line()]))
}

/// A comment between a named argument's colon and value stays with the
/// colon if it followed on that line. The value starts on the next line.
pub fn commented_named_argument<'a>(node: Node<'a>, comments: &Comments<'a>) -> Option<Doc<'a>> {
    let children = tree::children(node);
    let [name, colon, middle @ .., value] = children.as_slice() else {
        return None;
    };
    if colon.kind() != ":" || middle.is_empty() || !middle.iter().all(|&n| comments.is_comment(n)) {
        return None;
    }
    let name = *name;
    let mut docs = vec![
        doc::format(move |f| crate::context::format_contents(name, f)),
        part(*colon),
    ];
    for &comment in middle {
        let c = comments.find(comment)?;
        docs.push(if c.lines_before == 0 {
            " ".into()
        } else {
            doc::hard_line()
        });
        docs.push(doc::leaf(comment));
    }
    docs.push(doc::hard_line());
    let value = *value;
    docs.push(doc::format(move |f| crate::context::format_contents(value, f)));
    Some(doc::concat(docs))
}
