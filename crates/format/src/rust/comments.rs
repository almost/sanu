//! Where Rust comments go, on top of the framework's placement (see
//! [`crate::comments`]).
//!
//! - A comment at the end of the line of an opening bracket stays there, as
//!   rustfmt keeps it: `{ // why`. It dangles on the list or block the
//!   bracket opens, whose rule writes it after the bracket.
//! - A comment never attaches across a token, so that printing it with its
//!   node keeps it on the same side of every token.
//! - A `//` comment that trails a line too long for the width moves onto a
//!   line of its own just above that line, where Šanû's check lets it (see
//!   [`landing`]): [`moves`] finds them in one layout for the next.

use crate::rust::RustKind;
use std::cell::RefCell;
use std::collections::HashSet;

use tree_sitter::{Node, Tree};

use crate::comments::{Decorated, Place, Position};

thread_local! {
    /// The comments, by their start in the source, that go above the line
    /// they trail.
    static MOVED: RefCell<HashSet<usize>> = RefCell::new(HashSet::new());
}

thread_local! {
    /// The trailing comments, by their start, whose width counts toward
    /// their line's, and whose arms keep their braces: ones that could not
    /// move in the source, but could have once the line they end changed
    /// shape (see [`moves`]).
    static HELD: RefCell<HashSet<usize>> = RefCell::new(HashSet::new());
}

/// Sets the comments whose lines keep a shape they cannot move from.
pub fn set_held(held: &HashSet<usize>) {
    HELD.with(|set| set.borrow_mut().clone_from(held));
}

/// Whether the trailing comment at START keeps its line's shape.
pub fn held(start: usize) -> bool {
    HELD.with(|set| set.borrow().contains(&start))
}

/// Sets the comments that go above the line they trail, by their start.
pub fn set_moved(moved: &HashSet<usize>) {
    MOVED.with(|set| set.borrow_mut().clone_from(moved));
}

/// The lists and blocks whose rules write a comment after their opening
/// bracket.
fn opens(kind: &str) -> bool {
    matches!(
        kind,
        "block"
            | "declaration_list"
            | "match_block"
            | "field_declaration_list"
            | "enum_variant_list"
            | "arguments"
            | "parameters"
            | "array_expression"
            | "tuple_expression"
            | "field_initializer_list"
            | "use_list"
    )
}

pub fn place<'a>(comment: &Decorated<'a>) -> Place<'a> {
    if MOVED.with(|set| set.borrow().contains(&comment.comment.start_byte()))
        && let Some(node) = landing(comment.comment)
    {
        return Place::Above(node);
    }
    match placed(comment) {
        // An operand rather than a run of operators, which the binary rule
        // flattens: the comment prints beside the operand it touches. One
        // before the whole run, as above a tail expression, leads the run.
        Place::Leading(node) if comment.comment.start_byte() < node.start_byte()
            && node.parent().is_some_and(|parent| parent.rust_kind() == "block") =>
        {
            Place::Leading(node)
        }
        Place::Leading(node) => Place::Leading(innermost(node, "left")),
        Place::Trailing(node) => Place::Trailing(innermost(node, "right")),
        other => other,
    }
}

/// NODE, or the operand on its SIDE when it is a binary expression, and so on
/// down.
fn innermost<'a>(mut node: Node<'a>, side: &str) -> Node<'a> {
    while node.rust_kind() == "binary_expression"
        && let Some(operand) = node.child_by_field_name(side)
    {
        node = operand;
    }
    node
}

fn placed<'a>(comment: &Decorated<'a>) -> Place<'a> {
    let after_opening = comment
        .comment
        .prev_sibling()
        .is_some_and(|before| matches!(before.rust_kind(), "{" | "(" | "[") && is_first(before));
    if comment.position == Position::EndOfLine
        && comment.text.starts_with("//")
        && after_opening
        && comment.following.is_some()
        && opens(comment.enclosing.rust_kind())
    {
        return Place::Dangling(comment.enclosing);
    }
    // Never across a token: a comment after a keyword or operator leads
    // the node right after it (`=> // why` then the arm's body), and one on
    // its own line before a token trails the node right before it.
    let prev = sibling(comment.comment, Node::prev_sibling);
    let next = sibling(comment.comment, Node::next_sibling);
    if let (Some(prev), Some(following)) = (prev, comment.following)
        && !prev.is_named()
        && !matches!(prev.rust_kind(), "," | ";" | "{" | "(" | "[" | "<")
        && next == Some(following)
    {
        return Place::Leading(following);
    }
    if let (Some(next), Some(preceding)) = (next, comment.preceding)
        && comment.position == Position::OwnLine
        && !next.is_named()
        && prev == Some(preceding)
    {
        return Place::Trailing(preceding);
    }
    // Between two tokens, as in `_ /* why */: u8`: the token before it,
    // which the rules then write through [`crate::node`].
    if let (Some(prev), Some(next)) = (prev, next)
        && !prev.is_named()
        && !next.is_named()
        && !matches!(prev.rust_kind(), "," | ";" | "{" | "(" | "[" | "<")
    {
        return Place::Trailing(prev);
    }
    // The framework's own placement (see [`crate::comments`]).
    match (comment.position, comment.preceding, comment.following) {
        (Position::OwnLine, _, Some(following)) => Place::Leading(following),
        (Position::InLine, Some(preceding), Some(following)) => {
            if prev == Some(preceding) {
                Place::Trailing(preceding)
            } else {
                Place::Leading(following)
            }
        }
        (_, Some(preceding), _) => Place::Trailing(preceding),
        (_, None, Some(following)) => Place::Leading(following),
        (_, None, None) => Place::Dangling(comment.enclosing),
    }
}

/// The nearest sibling of COMMENT that is not a comment, by STEP.
fn sibling<'a>(comment: Node<'a>, step: fn(&Node<'a>) -> Option<Node<'a>>) -> Option<Node<'a>> {
    std::iter::successors(step(&comment), step)
        .find(|node| !matches!(node.rust_kind(), "line_comment" | "block_comment"))
}

/// Whether TOKEN is the first token of its parent, so it opens it.
fn is_first(token: Node<'_>) -> bool {
    token.prev_sibling().is_none()
}

fn is_comment(node: Node<'_>) -> bool {
    matches!(node.rust_kind(), "line_comment" | "block_comment")
}

/// Whether COMMENT is a `//` comment that is not a doc comment.
fn plain_line(comment: Node<'_>) -> bool {
    let mut cursor = comment.walk();
    comment.rust_kind() == "line_comment"
        && !comment
            .children(&mut cursor)
            .any(|part| matches!(part.rust_kind(), "outer_doc_comment_marker" | "inner_doc_comment_marker" | "doc_comment"))
}

/// The last token of NODE, a comment counting as one token.
fn last_leaf(mut node: Node<'_>) -> Node<'_> {
    while !is_comment(node)
        && let Some(last) = node.child((node.child_count() as u32).wrapping_sub(1))
    {
        node = last;
    }
    node
}

fn first_leaf(mut node: Node<'_>) -> Node<'_> {
    while !is_comment(node)
        && let Some(first) = node.child(0)
    {
        node = first;
    }
    node
}

/// The token before NODE, comments included.
fn token_before(mut node: Node<'_>) -> Option<Node<'_>> {
    loop {
        if let Some(before) = node.prev_sibling() {
            return Some(last_leaf(before));
        }
        node = node.parent()?;
    }
}

/// The token after NODE, comments included.
fn token_after(mut node: Node<'_>) -> Option<Node<'_>> {
    loop {
        if let Some(after) = node.next_sibling() {
            return Some(first_leaf(after));
        }
        node = node.parent()?;
    }
}

/// The lists and bodies whose entries a comment may pass to go above its
/// line: each is one node in Šanû's own Rust tree too, which holds its
/// brackets and separators.
fn holds_entries(kind: &str) -> bool {
    opens(kind)
        || matches!(
            kind,
            "source_file" | "tuple_pattern" | "tuple_type"
        )
}

fn row(node: Node<'_>) -> usize {
    node.start_position().row
}

/// Where COMMENT, a `//` comment that trails code, may go on a line of its
/// own, as Šanû's check allows: just before the entry of a list or body
/// (a statement, item, match arm or list item) that starts on the
/// comment's line and that the comment trails, when nothing else on the
/// line is a comment. Not after a match arm's or closure's braces, which
/// the check lets come and go only with no comment beside them, nor where
/// the entry starts on an earlier line. The node the comment then leads.
pub fn landing(comment: Node<'_>) -> Option<Node<'_>> {
    if !plain_line(comment) {
        return None;
    }
    let before = token_before(comment)?;
    if is_comment(before) || before.end_position().row != row(comment) {
        return None;
    }
    if token_after(comment).is_some_and(|after| row(after) == row(comment)) {
        return None;
    }
    // A match arm's or closure's braces, which may come or go.
    let mut last = before;
    if last.rust_kind() == ","
        && let Some(previous) = token_before(last)
    {
        last = previous;
    }
    if last.rust_kind() == "}"
        && let Some(block) = last.parent()
        && block.rust_kind() == "block"
        && block.parent().is_some_and(|owner| matches!(owner.rust_kind(), "match_arm" | "closure_expression"))
    {
        return None;
    }
    // The entry the comment trails.
    let separator = |node: Node<'_>| !node.is_named() && matches!(node.rust_kind(), "," | ";");
    let bracket = |node: Node<'_>| !node.is_named() && matches!(node.rust_kind(), "{" | "}" | "(" | ")" | "[" | "]");
    let entry = if separator(before) && before.parent().is_some_and(|list| holds_entries(list.rust_kind())) {
        sibling(before, Node::prev_sibling).filter(Node::is_named)?
    } else {
        let mut node = before;
        loop {
            let parent = node.parent()?;
            if holds_entries(parent.rust_kind()) && !bracket(node) && !separator(node) {
                break node;
            }
            node = parent;
        }
    };
    let list = entry.parent()?;
    if row(entry) != row(comment) {
        return None;
    }
    // An attribute belongs to the entry after it, in Šanû's tree as in
    // the layout.
    let attribute = |node: Option<Node<'_>>| node.is_some_and(|node| matches!(node.rust_kind(), "attribute_item" | "attributes"));
    if attribute(Some(entry)) || attribute(sibling(entry, Node::prev_sibling)) {
        return None;
    }
    // Nothing else on the line is a comment, so the comment goes right
    // before the entry's first token.
    let mut token = token_before(comment);
    while let Some(node) = token.filter(|node| row(*node) == row(comment) || node.end_position().row == row(comment)) {
        if is_comment(node) {
            return None;
        }
        token = token_before(node);
    }
    if is_comment(first_leaf(entry)) {
        return None;
    }
    // The code after the comment is in the same list, not inside the entry.
    if let Some(after) = token_after(comment) {
        let mut code = Some(after);
        while let Some(node) = code.filter(|node| is_comment(*node)) {
            code = token_after(node);
        }
        if let Some(code) = code {
            let inside = |outer: Node<'_>| code.start_byte() >= outer.start_byte() && code.end_byte() <= outer.end_byte();
            if inside(entry) || !inside(list) {
                return None;
            }
            // A comma before a closing bracket may come or go only with
            // no comment beside it: the last entry of a list keeps its
            // comment, comma or none.
            let closes = matches!(code.rust_kind(), ")" | "]" | ">")
                || code.rust_kind() == "}" && !matches!(list.rust_kind(), "block" | "declaration_list");
            if closes && code.parent() == Some(list) {
                return None;
            }
        } else if list.rust_kind() != "source_file" {
            return None;
        }
    } else if list.rust_kind() != "source_file" {
        return None;
    }
    Some(entry)
}

/// The comments of SOURCE, by their start, that trail a line of OUT longer
/// than WIDTH and may go above it, and the ones in MOVED that OUT does not
/// show on a line of their own. OUT is SOURCE laid out with MOVED above
/// their lines, and the ones that could not move but would on another
/// pass. Nothing when OUT's comments do not match SOURCE's.
pub struct Moves {
    /// Comments that may go above their lines.
    pub more: Vec<usize>,
    /// Moved comments that did not land on a line of their own.
    pub lost: Vec<usize>,
    /// Comments that could not move in the source but could in OUT: the
    /// next pass would move them.
    pub held: Vec<usize>,
}

pub fn moves(source: &str, out: &str, width: u16, moved: &HashSet<usize>) -> Moves {
    let nothing = || Moves { more: Vec::new(), lost: Vec::new(), held: Vec::new() };
    let Some(from) = source_comments(source) else {
        return nothing();
    };
    let Ok(out_tree) = crate::tree::parse(&super::SPEC, out) else {
        return nothing();
    };
    let to = all_comments(&out_tree);
    if from.len() != to.len() {
        return nothing();
    }
    let mut more = Vec::new();
    let mut lost = Vec::new();
    let mut held = Vec::new();
    for (&(was, lands), &now) in from.iter().zip(&to) {
        let trails = token_before(now).is_some_and(|before| before.end_position().row == row(now));
        if moved.contains(&was) {
            if trails {
                lost.push(was);
            }
            continue;
        }
        if !trails || !plain_line(now) {
            continue;
        }
        let line_start = out[..now.start_byte()].rfind('\n').map_or(0, |at| at + 1);
        let line_end = out[now.end_byte()..].find('\n').map_or(out.len(), |at| now.end_byte() + at);
        if super::width::columns(&out[line_start..line_end]) <= u32::from(width) {
            continue;
        }
        if lands {
            more.push(was);
        } else if landing(now).is_some() {
            held.push(was);
        }
    }
    Moves { more, lost, held }
}

/// A source and what [`source_comments`] found in it.
type SourceComments = (String, Vec<(usize, bool)>);

thread_local! {
    /// The last [`source_comments`].
    static SOURCE_COMMENTS: RefCell<Option<SourceComments>> = const { RefCell::new(None) };
}

/// The start of each comment of SOURCE and whether it has a [`landing`],
/// in order. Each pass of a layout asks this of the same source.
fn source_comments(source: &str) -> Option<Vec<(usize, bool)>> {
    let known = SOURCE_COMMENTS.with(|known| {
        let known = known.borrow();
        let (text, found) = known.as_ref()?;
        (text == source).then(|| found.clone())
    });
    if known.is_some() {
        return known;
    }
    let tree = crate::tree::parse(&super::SPEC, source).ok()?;
    let found: Vec<(usize, bool)> =
        all_comments(&tree).into_iter().map(|comment| (comment.start_byte(), landing(comment).is_some())).collect();
    SOURCE_COMMENTS.with(|known| *known.borrow_mut() = Some((source.to_string(), found.clone())));
    Some(found)
}

fn all_comments(tree: &Tree) -> Vec<Node<'_>> {
    let mut out = Vec::new();
    crate::tree::visit(tree.root_node(), |node| {
        if is_comment(node) {
            out.push(node);
            return false;
        }
        true
    });
    out
}
