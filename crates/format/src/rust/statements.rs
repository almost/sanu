//! Blocks, statements and control flow, after rustfmt's `stmt.rs`, the block
//! and control flow parts of `expr.rs`, `Local` in `items.rs` and
//! `matches.rs`.
//!
//! - A block puts its statements one to a line, keeping a blank line where
//!   the author left one (never more than one) and none after its `{` or
//!   before its `}`. Empty, it is `{}`. Where rustfmt lets it (a tail
//!   expression, a `let` value, `unsafe`, `async`, `const` and `try`
//!   blocks), a block that holds one expression stays on one line when it
//!   fits: `unsafe { f() }`.
//! - `if`, `while`, `for`, `loop` and `match` put the `{` after their head,
//!   or on a line of its own after a head that takes more than one line and
//!   does not end in brackets. An `if` with an `else` and one expression in
//!   each branch stays on one line, where rustfmt lets it, within
//!   `single_line_if_else_max_width`.
//! - A `let` chain goes one condition to a line, each after the first
//!   starting with `&&`, unless it is just `name && let …` and fits.
//! - `let` breaks after `=` as items do (see [`super::items`]); a `let`'s
//!   `else` block stays on its line within `single_line_let_else_max_width`.
//! - Match arms follow rustfmt's arm body rules.
//!
//! The edits, as Šanû's Rust check allows them (`Optional::in_tree` in
//! `crates/sanu/src/language/rust/syntax.rs`), and only where rustfmt makes
//! them at width 100, whatever the width: a match arm's braces round one
//! expression go, or come where the expression does not fit on the arm's
//! line; an arm gets a comma unless its body is a plain block; a block's
//! last `return`, `break` or `continue` gets a `;` where the block takes
//! more than one line. They are decided at width 100 with an indent of 4, so
//! the tokens are the same at every width and the narrow layouts differ
//! from the wide one only in their line breaks.
//!
//! rustfmt drops the `;` after `loop {};` and stray `;` statements, and
//! takes the braces off an arm body that is itself a block (`{ { x } }`);
//! Šanû's check refuses those edits, so they stay as written.

use crate::rust::RustKind;
use ruff_formatter::{Buffer, write};
use tree_sitter::Node;

use super::items::{attributes_before, on_next_line, skips_body};
use super::expressions::is_nested_call;
use super::parts::{depth, has_comment, heuristic, spaced, token_width};
use crate::comments::Comments;
use crate::doc::{
    self, Doc, child, concat, group, group_with_id, hard_line, if_break, indent, line,
};
use crate::shared::{braced, lines};
use crate::source::{as_written, newlines_between};
use crate::{Formatter, tree};

/// The width and indent at which the edits are decided (see the module
/// comment).
const EDIT_WIDTH: usize = 100;
const EDIT_INDENT: usize = 4;

/// The rules for the nodes that place the comments among their children
/// themselves: blocks.
pub fn container<'a>(node: Node<'a>, f: &mut Formatter<'_, '_, 'a>) -> Option<Doc<'a>> {
    match node.rust_kind() {
        "block" => block(node, f),
        _ => None,
    }
}

pub fn doc<'a>(node: Node<'a>, f: &mut Formatter<'_, '_, 'a>) -> Option<Doc<'a>> {
    if matches!(node.rust_kind(), "expression_statement" | "let_declaration") && chain_cannot_fit(node, f) {
        return Some(doc::format(move |f| write!(f, [as_written(node)])));
    }
    match node.rust_kind() {
        "expression_statement" => spaced(node, f),
        // `#[cfg(x)]` above `{ … }`, `if` and the like.
        "block_expression_with_attribute" | "expression_with_attribute" => {
            let attributes = tree::field(node, "attributes")?;
            let expression = tree::field(node, "expression")?;
            Some(concat(vec![child(attributes), hard_line(), child(expression)]))
        }
        "empty_statement" => Some(concat(vec![attributes_before(node), ";".into()])),
        "let_declaration" => let_declaration(node, f),
        "label" => Some(doc::source_range(node.byte_range())),
        "return_expression" | "break_expression" | "continue_expression" | "yield_expression"
        | "loop_expression"
        | "unsafe_block" | "async_block" | "const_block" | "gen_block" | "try_block"
        | "else_clause" => words(node, f),
        "let_condition" => {
            let pattern = tree::field(node, "pattern")?;
            let value = tree::field(node, "value")?;
            if crate::rust::parts::children(node).len() != 4 {
                return None;
            }
            let next_line = super::narrow::forced(node) || let_value_below(node, f);
            Some(concat(vec![
                "let ".into(),
                pattern_doc(pattern, f),
                crate::rust::parts::after_sign(" =".into(), value, next_line),
            ]))
        }
        "if_expression" => if_expression(node, f),
        "while_expression" | "for_expression" => looping(node, f),
        "let_chain" => {
            let (chain, _) = let_chain(node, f)?;
            Some(chain)
        }
        "match_expression" => match_expression(node, f),
        "match_block" => Some(match_block(node, f)),
        "match_arm" => match_arm(node, f),
        _ => None,
    }
}

// ------------------------------------------------------------ helpers

/// Whether STATEMENT, too wide for its line, holds a method call with an
/// argument that cannot break (a string, or a macro call printed as
/// written) too wide for a line of its own one level in. rustfmt cannot
/// lay out such a chain, nor the statement round it, which it leaves as
/// written. Only at width 100 and above, where rustfmt's choices are
/// copied.
fn chain_cannot_fit<'a>(statement: Node<'a>, f: &Formatter<'_, '_, 'a>) -> bool {
    let (width, unit) = layout_width(f);
    if width < EDIT_WIDTH || has_comment(statement, &comments(f)) {
        return false;
    }
    let level = level(statement, false, f);
    if width_of(&[statement], f).is_none_or(|own| level * unit + own <= width) {
        return false;
    }
    let room = width.saturating_sub((level + 1) * unit + 1);
    let too_wide = |item: Node<'a>| {
        let unbreakable = matches!(item.rust_kind(), "string_literal" | "raw_string_literal")
            || (item.rust_kind() == "macro_invocation" && !f.context().text(item).contains('\n'));
        unbreakable && width_of(&[item], f).is_some_and(|own| own > room)
    };
    // The arguments of a method call, and of the calls inside them, but
    // not inside a block, which holds statements of its own.
    let mut found = false;
    let mut in_method = 0usize;
    let mut stack: Vec<(Node<'a>, bool)> = vec![(statement, false)];
    while let Some((node, leaving)) = stack.pop() {
        if leaving {
            in_method -= 1;
            continue;
        }
        if found || node.rust_kind().ends_with("block") {
            continue;
        }
        let method = node.rust_kind() == "arguments"
            && node.parent().is_some_and(super::expressions::is_method_call);
        if node.rust_kind() == "arguments"
            && (method || in_method > 0)
            && crate::rust::parts::named(node).into_iter().any(too_wide)
        {
            found = true;
            break;
        }
        if method {
            in_method += 1;
            stack.push((node, true));
        }
        for part in tree::children(node).into_iter().rev() {
            stack.push((part, false));
        }
    }
    found
}

/// NODE's parts with a space between each two, but none before a `:` (after
/// a label): `'a: loop {`, `return x`, `let Some(x) = y`. `None` when a
/// comment or an attribute sits among them.
fn words<'a>(node: Node<'a>, f: &Formatter<'_, '_, 'a>) -> Option<Doc<'a>> {
    let comments = comments(f);
    let mut docs = Vec::new();
    for (index, part) in crate::rust::parts::children(node).into_iter().enumerate() {
        if comments.is_comment(part) || part.rust_kind() == "attributes" {
            return None;
        }
        if index > 0 && part.rust_kind() != ":" {
            docs.push(" ".into());
        }
        docs.push(part_doc(part));
    }
    Some(concat(docs))
}

fn part_doc(node: Node<'_>) -> Doc<'_> {
    if node.is_named() {
        child(node)
    } else {
        crate::rust::parts::part(node)
    }
}

fn comments<'a>(f: &Formatter<'_, '_, 'a>) -> Comments<'a> {
    f.context().comments().clone()
}

/// Whether a comment sits anywhere inside NODE.
pub(super) fn contains_comment(node: Node<'_>, comments: &Comments<'_>) -> bool {
    // Every comment is a node of the tree, so one inside NODE's range is
    // one of its descendants.
    let all = comments.all();
    let first = all.partition_point(|comment| comment.start() < node.start_byte());
    all.get(first).is_some_and(|comment| comment.end() <= node.end_byte())
}

/// The width and the indent of one level at which the formatter lays out.
fn layout_width(f: &Formatter<'_, '_, '_>) -> (usize, usize) {
    let options = f.options();
    (
        options.line_width.value() as usize,
        options.indent_width.value() as usize,
    )
}

/// One of rustfmt's width heuristics, BASE at width 100, at WIDTH (see
/// [`heuristic`]).
fn scaled(base: usize, width: usize) -> usize {
    let ratio = if width > 100 {
        (width as f32 / 100.0 * 10.0).round() / 10.0
    } else {
        1.0
    };
    (base as f32 * ratio).round() as usize
}

/// The indent of NODE's lines, in levels: [`depth`], less one inside a
/// match arm's block whose braces come off, and more one inside an arm body
/// that gets braces, or that goes on the line after the `=>`. AT_EDIT asks
/// for the levels at width 100, where the edits are decided.
fn level<'a>(node: Node<'a>, at_edit: bool, f: &Formatter<'_, '_, 'a>) -> usize {
    let comments = f.context().comments();
    let mut level = depth(node, comments) as isize;
    let mut current = comments.parent(node);
    while let Some(ancestor) = current {
        current = comments.parent(ancestor);
        if ancestor.rust_kind() != "match_arm" {
            continue;
        }
        let Some(arm) = arm_parts(ancestor, f) else {
            continue;
        };
        let inside = arm.value.start_byte() <= node.start_byte()
            && node.end_byte() <= arm.value.end_byte();
        if !inside || (is_block(arm.value) && arm.flat == arm.value) {
            continue;
        }
        let Some(edit) = arm_plan(&arm, EDIT_WIDTH, EDIT_INDENT, f) else {
            continue;
        };
        if edit.placement == Placement::Braced {
            level += isize::from(!is_block(arm.value));
            continue;
        }
        if is_block(arm.value) {
            level -= 1;
        }
        if !at_edit {
            let (width, unit) = layout_width(f);
            let here = arm_plan(&arm, width, unit, f);
            if here.is_some_and(|here| here.placement != Placement::SameLine || here.guard_below) {
                level += 1;
            }
        }
    }
    level.max(0) as usize
}

/// The indent of NODE's line, in levels, as [`level`] counts it at the
/// width.
pub(super) fn line_level<'a>(node: Node<'a>, f: &Formatter<'_, '_, 'a>) -> usize {
    level(node, false, f)
}

/// Whether NODE prints as written, so that its lines are the source's: a
/// macro call whose contents do not lay out, or a node with a comment
/// inside.
fn prints_as_written(node: Node<'_>, comments: &Comments<'_>) -> bool {
    node.rust_kind() == "macro_invocation" || contains_comment(node, comments)
}

/// A width on one line, as [`token_width`] measures it.
fn width_of(nodes: &[Node<'_>], f: &Formatter<'_, '_, '_>) -> Option<usize> {
    token_width(nodes, f.context().source(), f.context().comments())
}

/// Whether NODE is a `return`, `break` or `continue`.
fn is_jump(node: Node<'_>) -> bool {
    matches!(
        node.rust_kind(),
        "return_expression" | "break_expression" | "continue_expression"
    )
}

/// The statements of BLOCK: its named children but its label and comments.
fn statements<'a>(block: Node<'a>, comments: &Comments<'a>) -> Vec<Node<'a>> {
    crate::rust::parts::named(block)
        .into_iter()
        .filter(|node| node.rust_kind() != "label" && !comments.is_comment(*node))
        .collect()
}

/// Whether STATEMENT ends its block with no `;`: the block's value.
fn is_tail(statement: Node<'_>) -> bool {
    if expression_of(statement).is_none() {
        return false;
    }
    let mut next = statement.next_named_sibling();
    while let Some(node) = next {
        if !matches!(node.rust_kind(), "line_comment" | "block_comment") {
            return false;
        }
        next = node.next_named_sibling();
    }
    statement.parent().is_some_and(|parent| parent.rust_kind() == "block")
}

/// The expression a statement holds, if it is one: an expression statement's
/// expression, or a bare expression.
pub(super) fn expression_of(statement: Node<'_>) -> Option<Node<'_>> {
    match statement.rust_kind() {
        "expression_statement" => {
            let ends_with_semicolon =
                crate::rust::parts::children(statement).last().is_some_and(|last| last.rust_kind() == ";");
            (!ends_with_semicolon).then(|| crate::rust::parts::named(statement).into_iter().next())?
        }
        "let_declaration" | "empty_statement" | "label" => None,
        kind if kind.ends_with("_item")
            || kind.ends_with("_declaration")
            || kind == "macro_definition"
            || kind == "attribute_item"
            || kind == "inner_attribute_item" =>
        {
            None
        }
        _ => Some(statement),
    }
}

/// Whether rustfmt formats EXPRESSION as a statement (its
/// `ExprType::Statement`), where a block or an `if` never takes one line: in
/// an expression statement that is not its block's tail, or as a match
/// arm's body.
///
/// rustfmt takes the braces off an arm's block that holds one expression,
/// and puts them back when the expression does not fit after the `=>`; that
/// expression is then a statement too.
fn is_statement(expression: Node<'_>, comments: &Comments<'_>) -> bool {
    let tail_of_arm = |statement: Node<'_>| {
        statement.parent().is_some_and(|block| {
            block.parent().is_some_and(|arm| arm.rust_kind() == "match_arm")
                && flatten_arm_body(block, comments).0 == statement
        })
    };
    let parent = expression.parent().map(|parent| {
        if parent.rust_kind() == "block_expression_with_attribute" {
            parent.parent().unwrap_or(parent)
        } else {
            parent
        }
    });
    match parent {
        Some(parent) if parent.rust_kind() == "expression_statement" => {
            !is_tail(parent) || tail_of_arm(parent) || in_closure_braces(parent)
        }
        Some(parent) if parent.rust_kind() == "match_arm" => true,
        Some(parent) if parent.rust_kind() == "block" => {
            tail_of_arm(expression) || in_closure_braces(expression)
        }
        // A closure's body that gets braces.
        Some(parent) if parent.rust_kind() == "closure_expression" => {
            super::expressions::closure_braces(parent) == Some(true)
        }
        _ => false,
    }
}

/// Whether STATEMENT is the body of a closure, inside braces that print.
fn in_closure_braces(statement: Node<'_>) -> bool {
    statement
        .parent()
        .filter(|block| block.rust_kind() == "block")
        .and_then(|block| block.parent())
        .filter(|closure| closure.rust_kind() == "closure_expression")
        .is_some_and(|closure| super::expressions::closure_braces(closure) == Some(true))
}

/// rustfmt's `last_line_extendable`: whether the last line of TEXT holds
/// only closing brackets and `?`.
fn last_line_extendable(text: &str) -> bool {
    if text.ends_with("\"#") {
        return true;
    }
    let last = text.rsplit('\n').next().unwrap_or(text);
    last.chars()
        .all(|c| matches!(c, '(' | ')' | ']' | '}' | '?' | '>') || c.is_whitespace())
}

/// HEAD, the last part of the head of OWNER (`if cond`, `while cond`, `for
/// x in y`, `match x`) as a document, and what goes between it and the
/// `{`, LAST being the node that ends the head: a line break when the head
/// takes more than one line, unless its last line holds only closing
/// brackets, or when it fits on one line but not with the ` {`; else a
/// space.
///
/// LAST may print as written (a closure or a macro call, or with a comment
/// inside), its lines the source's: then the source decides.
fn with_brace<'a>(
    owner: Node<'a>,
    head: Doc<'a>,
    last: Node<'a>,
    f: &Formatter<'_, '_, 'a>,
) -> Vec<Doc<'a>> {
    let text = f.context().text(last);
    if text.contains('\n') && prints_as_written(last, &comments(f)) {
        // The last line holds more than closing brackets, or starts further
        // in than the head's first line (rustfmt's `last_line_offsetted`).
        let source = f.context().source();
        let indent_at = |offset: usize| {
            let start = source[..offset].rfind('\n').map_or(0, |at| at + 1);
            source[start..].len() - source[start..].trim_start_matches([' ', '\t']).len()
        };
        let last_line = last.end_byte() - text.rsplit('\n').next().map_or(0, str::len);
        let breaks =
            !last_line_extendable(text) || indent_at(last_line) > indent_at(owner.start_byte());
        return vec![head, if breaks { hard_line() } else { " ".into() }];
    }
    // A comment after the head ends its line: the `{` goes on the next.
    let spec = f.context().spec().comments;
    if comments(f)
        .trailing(last)
        .any(|comment| comment.lines_before > 0 || comment.ends_line(&spec))
    {
        return vec![head, hard_line()];
    }
    // A chain or an operator that breaks leaves more than brackets on its
    // last line; a call ends in `)`.
    let open = last.rust_kind() == "let_chain" || super::expressions::last_line_open(last, f);
    let id = f.group_id("head");
    // An `if` that is a `let` value starts far enough along its line that
    // a run of operators whose last operand breaks, leaving only closing
    // brackets on its last line, keeps the `{` there (rustfmt's
    // `last_line_offsetted`).
    if last.rust_kind() == "binary_expression"
        && let Some(column) = let_value_column(owner, f)
    {
        let (operand, runs) = super::expressions::last_operand(last);
        let statement = owner.parent().unwrap_or(owner);
        let unit = layout_width(f).1;
        let indent = (level(statement, false, f) + runs) * unit;
        if super::expressions::closes_when_broken(operand, f) && indent < column {
            let operand_id = f.group_id("last operand");
            super::expressions::mark(operand, operand_id);
            let broken = if_break(" ", hard_line(), Some(operand_id));
            return vec![group_with_id(id, head), if_break(broken, group(line()), Some(id))];
        }
    }
    let broken = if open { hard_line() } else { " ".into() };
    vec![
        group_with_id(id, head),
        if_break(broken, group(line()), Some(id)),
    ]
}

/// Where the condition of OWNER, an `if` that is a `let` value on the
/// `let`'s line, starts on that line.
fn let_value_column<'a>(owner: Node<'a>, f: &Formatter<'_, '_, 'a>) -> Option<usize> {
    let statement = owner.parent().filter(|parent| parent.rust_kind() == "let_declaration")?;
    if owner.rust_kind() != "if_expression" || tree::field(statement, "value") != Some(owner) {
        return None;
    }
    let unit = layout_width(f).1;
    // `let pattern = if `.
    Some(level(statement, false, f) * unit + let_prefix_width(statement, f)? + 3 + 3)
}

/// Whether the head of OWNER takes more than one line: a condition written
/// over more than one line (it prints as written for now), a `let` chain
/// one condition to a line, or a pattern that breaks.
fn head_breaks<'a>(owner: Node<'a>, f: &Formatter<'_, '_, 'a>) -> bool {
    let comments = comments(f);
    let parts = [
        tree::field(owner, "condition"),
        tree::field(owner, "pattern"),
        tree::field(owner, "value"),
    ];
    parts.into_iter().flatten().any(|part| match part.rust_kind() {
        "let_chain" => !let_chain_may_take_one_line(part, &comments),
        "let_condition" => {
            tree::field(part, "pattern").is_some_and(|pattern| pattern_breaks(pattern, f))
                || tree::field(part, "value").is_some_and(|value| {
                    f.context().text(value).contains('\n') && prints_as_written(value, &comments)
                })
        }
        _ if Some(part) == tree::field(owner, "pattern") => pattern_breaks(part, f),
        _ => f.context().text(part).contains('\n') && prints_as_written(part, &comments),
    })
}

/// How wide the head of OWNER is on one line, up to its `{`: `} else if
/// cond` for an `if` after `else`.
fn head_width(owner: Node<'_>, f: &Formatter<'_, '_, '_>) -> Option<usize> {
    let body = tree::field(owner, "body").or_else(|| tree::field(owner, "consequence"))?;
    let head: Vec<Node<'_>> = crate::rust::parts::children(owner)
        .into_iter()
        .take_while(|part| *part != body)
        .collect();
    let width = width_of(&head, f)?;
    let after_else = owner.parent().is_some_and(|parent| parent.rust_kind() == "else_clause");
    Some(width + if after_else { 7 } else { 0 })
}

// ------------------------------------------------------------ blocks

/// `{ statements }`: see the module comment. A block in a type's generic
/// arguments is the path rules'.
fn block<'a>(node: Node<'a>, f: &mut Formatter<'_, '_, 'a>) -> Option<Doc<'a>> {
    let parent = node.parent()?;
    // A const argument or default of one expression is the path rules'.
    if matches!(parent.rust_kind(), "type_arguments" | "const_parameter")
        && crate::rust::parts::children(node).len() == 3
    {
        return None;
    }
    let comments = comments(f);
    let label = tree::of_kind(node, "label");
    let head = match label {
        Some(label) => concat(vec![child(label), ": ".into()]),
        None => Doc::Null,
    };
    let all = statements(node, &comments);
    let empty = all.is_empty()
        && !comments.has_dangling(node)
        && !has_comment(node, &comments);
    if empty {
        // In an `if` with an `else`, `{` and `}` on lines of their own, with
        // the blank line between them kept.
        if in_if_else(node) {
            let text = f.context().text(node);
            let blank = text.matches('\n').count() >= 2;
            return Some(concat(vec![
                head,
                "{".into(),
                hard_line(),
                if blank { hard_line() } else { Doc::Null },
                "}".into(),
            ]));
        }
        // `{` and `}` on two lines when a loop's or an `if`'s head fits on
        // one line but ` {}` after it does not; a head that breaks puts `{}`
        // on a line of its own.
        let (width, unit) = layout_width(f);
        let owner = match parent.rust_kind() {
            "while_expression" | "for_expression" | "loop_expression" | "if_expression" => {
                Some(parent)
            }
            _ => None,
        };
        let parts_break = |owner: Node<'a>| {
            ["condition", "pattern", "value"]
                .into_iter()
                .filter_map(|name| tree::field(owner, name))
                .any(|part| part.rust_kind() != "let_chain" && one_line_width(part, f).is_none())
        };
        if let Some(owner) = owner
            && !head_breaks(owner, f)
            && !parts_break(owner)
            && head_width(owner, f).is_some_and(|head| {
                let used = level(parent, false, f) * unit + head;
                used <= width && used + 3 > width
            })
        {
            return Some(concat(vec![head, "{".into(), hard_line(), "}".into()]));
        }
        return Some(concat(vec![head, "{}".into()]));
    }
    if skips_body(&all, f.context().source()) {
        return Some(doc::format(move |f| write!(f, [as_written(node).raw()])));
    }
    // An empty statement right after another statement, with no comment
    // between, stays on that statement's line: `unsafe {};`.
    let joined: Vec<Node<'a>> = all
        .iter()
        .copied()
        .filter(|&statement| joins_previous(statement, &comments))
        .collect();
    let items: Vec<Node<'a>> = all
        .iter()
        .copied()
        .filter(|statement| !joined.contains(statement))
        .collect();

    let simple = match items.as_slice() {
        [only] => (is_tail(*only) && joined.is_empty() && !contains_comment(node, &comments))
            .then_some(*only),
        _ => None,
    };
    let last = items.last().copied();
    let jump_tail = last.is_some_and(|last| {
        is_jump(last) && is_tail(last) && comments.trailing(last).next().is_none()
    });
    let (one_line, semicolon) = match parent.rust_kind() {
        "let_declaration" if tree::field(parent, "alternative") == Some(node) => {
            let (width, unit) = layout_width(f);
            let at_edit_width = simple.is_some() && let_else_fits(parent, node, EDIT_WIDTH, EDIT_INDENT, f);
            let here = simple.is_some() && let_else_fits(parent, node, width, unit, f);
            (here && (at_edit_width || !jump_tail), jump_tail && !at_edit_width)
        }
        // A closure's body on one line where its braces stay whatever the
        // width (see `expressions::closures`).
        "closure_expression" => {
            let one_line = simple.is_some() && super::expressions::closure_block_may_take_one_line(parent);
            (one_line, jump_tail && !one_line)
        }
        _ => {
            let one_line = simple.is_some() && block_may_take_one_line(node, parent, &comments);
            (one_line, jump_tail && !one_line)
        }
    };
    if let (true, Some(only)) = (one_line, simple) {
        let inside = child(only);
        return Some(concat(vec![
            head,
            group(vec!["{".into(), indent(vec![line(), inside]), line(), "}".into()]),
        ]));
    }
    Some(concat(vec![
        head,
        doc::format(move |f| {
            let after = |item: Node<'a>, is_last: bool| {
                let mut docs = Vec::new();
                let mut next = item.next_named_sibling();
                while let Some(statement) = next.filter(|next| joined.contains(next)) {
                    docs.push(child(statement));
                    next = statement.next_named_sibling();
                }
                if is_last && semicolon {
                    docs.push(";".into());
                }
                concat(docs)
            };
            // A blank line after a statement with joined `;`s counts from
            // the last of them.
            let comments = f.context().comments().clone();
            let source = f.context().source();
            let blank = |previous: Node<'a>, item: Node<'a>, left: bool| {
                let mut last = None;
                let mut next = previous.next_named_sibling();
                while let Some(statement) = next.filter(|next| joined.contains(next)) {
                    last = Some(statement);
                    next = statement.next_named_sibling();
                }
                let Some(last) = last else {
                    return left;
                };
                let start = comments
                    .leading(item)
                    .next()
                    .map_or(item.start_byte(), |comment| comment.start());
                newlines_between(source, last.end_byte(), start) >= 2
            };
            write!(f, [braced(node, lines(&items).after_each(&after).blank_lines(&blank))])
        }),
    ]))
}

/// Whether BLOCK is a branch of an `if` chain that has an `else`.
fn in_if_else(block: Node<'_>) -> bool {
    let Some(parent) = block.parent() else {
        return false;
    };
    let mut top = match parent.rust_kind() {
        "if_expression" => parent,
        "else_clause" => match parent.parent() {
            Some(owner) => owner,
            None => return false,
        },
        _ => return false,
    };
    while let Some(clause) = top.parent().filter(|clause| clause.rust_kind() == "else_clause") {
        match clause.parent() {
            Some(owner) => top = owner,
            None => break,
        }
    }
    tree::field(top, "alternative").is_some()
}

/// Whether STATEMENT, an empty statement, follows another statement with no
/// comment between them.
fn joins_previous(statement: Node<'_>, comments: &Comments<'_>) -> bool {
    if statement.rust_kind() != "empty_statement" || tree::field(statement, "attributes").is_some() {
        return false;
    }
    let Some(previous) = statement.prev_sibling() else {
        return false;
    };
    previous.is_named()
        && !comments.is_comment(previous)
        && previous.rust_kind() != "label"
        && comments.trailing(previous).next().is_none()
        && comments.leading(statement).next().is_none()
}

/// Whether rustfmt lets BLOCK, whose parent is PARENT, take one line when it
/// holds one expression: not a function's body or a control flow body, and
/// in statement position only after `unsafe`, `async`, `const` or `try`.
fn block_may_take_one_line(block: Node<'_>, parent: Node<'_>, comments: &Comments<'_>) -> bool {
    match parent.rust_kind() {
        "unsafe_block" | "async_block" | "const_block" | "gen_block" | "try_block" => true,
        "function_item" | "if_expression" | "else_clause" | "loop_expression"
        | "while_expression" | "for_expression" | "block_expression_with_attribute" => false,
        _ => !is_statement(block, comments),
    }
}

// ------------------------------------------------------------ let

/// `let pattern: Type = value else { … };`.
fn let_declaration<'a>(node: Node<'a>, f: &mut Formatter<'_, '_, 'a>) -> Option<Doc<'a>> {
    let pattern = tree::field(node, "pattern")?;
    let type_ = tree::field(node, "type");
    let value = tree::field(node, "value");
    let alternative = tree::field(node, "alternative");
    let mut head = Vec::new();
    let mut semicolon = false;
    for part in crate::rust::parts::children(node) {
        match part.rust_kind() {
            "attributes" | "=" | "else" => {}
            "let" | "mutable_specifier" => head.extend([crate::rust::parts::part(part), " ".into()]),
            ":" => head.push(": ".into()),
            ";" => semicolon = true,
            _ if part == pattern => head.push(pattern_doc(pattern, f)),
            _ if Some(part) == type_ => head.push(child(part)),
            _ if Some(part) == value || Some(part) == alternative => {}
            _ => return None,
        }
    }
    if !semicolon {
        return None;
    }
    let mut docs = vec![attributes_before(node), concat(head)];
    if let Some(value) = value {
        let prefix = let_prefix_width(node, f);
        let next_line =
            super::narrow::forced(node) || rhs_on_next_line(node, prefix, value, f);
        docs.push(crate::rust::parts::after_sign(" =".into(), value, next_line));
        if let Some(alternative) = alternative {
            docs.push(if else_on_own_line(node, value, next_line, f) {
                hard_line()
            } else {
                " ".into()
            });
            docs.extend(["else ".into(), child(alternative)]);
        }
    }
    docs.push(";".into());
    Some(concat(docs))
}

/// Whether VALUE goes on the line after ITEM's `=`, whose line before the
/// `=` is PREFIX wide: see [`on_next_line`], [`head_on_next_line`] and
/// [`root_on_next_line`].
pub(super) fn rhs_on_next_line<'a>(
    item: Node<'a>,
    prefix: Option<usize>,
    value: Node<'a>,
    f: &Formatter<'_, '_, 'a>,
) -> bool {
    if SAME_LINE.with(std::cell::Cell::get) {
        return false;
    }
    on_next_line(item, prefix, value, f)
        || head_on_next_line(item, prefix, value, f)
        || root_on_next_line(item, prefix, value, f)
        || overflow_on_next_line(item, prefix, value, f)
}

thread_local! {
    /// Set while [`overflow_on_next_line`] asks how a value lays out after
    /// its `=`.
    static SAME_LINE: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Whether VALUE, a chain whose last link would overflow after ITEM's `=`
/// (its first line ending in a bracket), goes on the next line, where it
/// fits on one line but for a width heuristic, so that it puts its links
/// one to a line rather than overflow (rustfmt's `prefer_next_line`).
fn overflow_on_next_line<'a>(
    item: Node<'a>,
    prefix: Option<usize>,
    value: Node<'a>,
    f: &Formatter<'_, '_, 'a>,
) -> bool {
    if chain_length(value) == 0 || !super::expressions::is_method_call(value) {
        return false;
    }
    // The last link's arguments may take one line (no closure with
    // braces, no struct literal past its heuristic).
    if tree::field(value, "arguments").is_none_or(|arguments| {
        one_line_width(arguments, f).is_none() || !super::expressions::arguments_take_one_line(arguments, f)
    }) {
        return false;
    }
    let (Some(prefix), Some(whole)) = (prefix, width_of(&[value], f)) else {
        return false;
    };
    let (width, unit) = layout_width(f);
    let indent = level(item, false, f) * unit;
    // With its `;`: it would not fit after the `=`, and does on a line of
    // its own.
    if indent + prefix + 3 + whole < width || indent + unit + whole + 1 > width {
        return false;
    }
    SAME_LINE.with(|same| same.set(true));
    let open = super::expressions::last_line_open(value, f);
    SAME_LINE.with(|same| same.set(false));
    !open
}

/// Whether VALUE, a `match`, `if` or closure after ITEM's `=`, goes on the
/// next line: when its head would break after the `=` and fits, with its
/// `{`, on a line of its own (rustfmt's `prefer_next_line`, and for a
/// closure the failed rewrite of its head on the `=`'s line).
fn head_on_next_line<'a>(
    item: Node<'a>,
    prefix: Option<usize>,
    value: Node<'a>,
    f: &Formatter<'_, '_, 'a>,
) -> bool {
    let head = match value.rust_kind() {
        // Only a body in braces starts with a `{` on the head's line; a
        // closure that fits after the `=` stays there.
        "closure_expression" => {
            if super::expressions::closure_braces(value) != Some(true) {
                return false;
            }
            let (width, unit) = layout_width(f);
            let indent = level(item, false, f) * unit;
            if let (Some(prefix), Some(whole)) = (prefix, one_line_width(value, f))
                && indent + prefix + 3 + whole < width
            {
                return false;
            }
            super::expressions::closure_head_width(value, f).map(|head| head - 2)
        }
        // A head that breaks by a width heuristic (a long chain) stays after
        // the `=`.
        "match_expression" | "if_expression" if one_line_width(value, f).is_none() => {
            let heads = ["value", "condition"].into_iter().filter_map(|name| tree::field(value, name));
            if heads.into_iter().any(|head| head.rust_kind() != "let_chain" && one_line_width(head, f).is_none()) {
                return false;
            }
            head_width(value, f)
        }
        _ => return false,
    };
    let (Some(prefix), Some(head)) = (prefix, head) else {
        return false;
    };
    let (width, unit) = layout_width(f);
    let indent = level(item, false, f) * unit;
    // A `match` head that fits after the `=` without its ` {` stays there,
    // the `{` on the next line, as rustfmt leaves no room for the ` {` in
    // a `match` head (an `if` condition breaks instead).
    if value.rust_kind() == "match_expression" && indent + prefix + 3 + head <= width {
        return false;
    }
    // Its head and ` {` do not fit after the `=`, so would break, and fit
    // on a line of its own.
    indent + prefix + 3 + head + 2 > width && indent + unit + head + 2 <= width
}

/// Whether VALUE, a chain that breaks, goes on the line after ITEM's `=`:
/// when its first link, a call, does not fit after the `=`, so would break
/// after its `(`, and fits on a line of its own (rustfmt's
/// `prefer_next_line`).
fn root_on_next_line<'a>(
    item: Node<'a>,
    prefix: Option<usize>,
    value: Node<'a>,
    f: &Formatter<'_, '_, 'a>,
) -> bool {
    if chain_length(value) == 0 {
        return false;
    }
    // A chain that fits after the `=` stays there.
    if let (Some(prefix), Some(whole)) = (prefix, one_line_width(value, f)) {
        let (width, unit) = layout_width(f);
        if level(item, false, f) * unit + prefix + 3 + whole < width {
            return false;
        }
    }
    let mut root = value;
    loop {
        let inner = match root.rust_kind() {
            "try_expression" => crate::rust::parts::named(root).first().copied(),
            "call_expression" => tree::field(root, "function")
                .filter(|function| matches!(function.rust_kind(), "field_expression" | "generic_function")),
            "generic_function" => tree::field(root, "function")
                .filter(|function| function.rust_kind() == "field_expression"),
            "field_expression" => tree::field(root, "value"),
            _ => None,
        };
        match inner {
            Some(inner) => root = inner,
            None => break,
        }
    }
    if root.rust_kind() != "call_expression" {
        return false;
    }
    let (Some(prefix), Some(first)) = (prefix, width_of(&[root], f)) else {
        return false;
    };
    let (width, unit) = layout_width(f);
    let indent = level(item, false, f) * unit;
    indent + prefix + 3 + first > width && indent + unit + first <= width
}

/// PATTERN, held to one line where rustfmt puts it on one, so that what
/// follows it on its line does not break it (`let (a, b) = …`, `Some(x) =>`).
fn pattern_doc<'a>(pattern: Node<'a>, f: &Formatter<'_, '_, 'a>) -> Doc<'a> {
    if pattern_breaks(pattern, f) {
        child(pattern)
    } else {
        doc::force_flat(child(pattern))
    }
}

/// Where VALUE starts when it is a `let`'s value: how far past its line's
/// indent (after the `let` head and ` = `), and whether it goes one level
/// in on the next line instead.
pub(super) fn let_value_offset<'a>(value: Node<'a>, f: &Formatter<'_, '_, 'a>) -> (usize, bool) {
    let Some(item) = value.parent().filter(|parent| parent.rust_kind() == "let_declaration") else {
        return (0, false);
    };
    if tree::field(item, "value") != Some(value) {
        return (0, false);
    }
    let prefix = let_prefix_width(item, f);
    if super::narrow::forced(item) || rhs_on_next_line(item, prefix, value, f) {
        return (0, true);
    }
    (prefix.map_or(0, |prefix| prefix + 3), false)
}

/// How wide the last line of a `let` is before its `=`: `let pattern: Type`,
/// or the end of a pattern that takes more than one line.
fn let_prefix_width<'a>(node: Node<'a>, f: &Formatter<'_, '_, 'a>) -> Option<usize> {
    let pattern = tree::field(node, "pattern")?;
    let (width, unit) = layout_width(f);
    match broken_pattern_last_line(pattern, width, unit, f) {
        Some(last) => {
            let type_ = match tree::field(node, "type") {
                Some(type_) => width_of(&[type_], f)? + 2,
                None => 0,
            };
            Some(last + type_)
        }
        None => {
            let head: Vec<Node<'_>> = let_head(node)
                .into_iter()
                .take_while(|part| part.rust_kind() != "=")
                .collect();
            width_of(&head, f)
        }
    }
}

/// Whether VALUE, a `let` value, takes more than one line however wide the
/// line, so that it starts after the `=`.
fn is_block_like<'a>(value: Node<'a>, f: &Formatter<'_, '_, 'a>) -> bool {
    one_line_width(value, f).is_none()
}

/// How wide NODE is on one line, or `None` when rustfmt never puts it on
/// one: it always breaks (see [`always_breaks`]), or one of rustfmt's width
/// heuristics breaks it (see [`breaks_by_heuristic`]).
pub(super) fn one_line_width<'a>(node: Node<'a>, f: &Formatter<'_, '_, 'a>) -> Option<usize> {
    crate::rust::parts::kept(0, node, || {
        if always_breaks(node, f) || breaks_by_heuristic(node, f) {
            return None;
        }
        width_of(&[node], f)
    })
}

/// Whether one of rustfmt's width heuristics, at the width, breaks NODE or
/// a part of it whatever room the line has: a list of more than one item
/// wider than its limit (an array's `array_width`, a call's or a bracketed
/// macro call's `fn_call_width`), a struct literal's fields wider than
/// `struct_lit_width`, a chain of more than one `.` wider than
/// `chain_width`, or a call or macro call as the last argument of another,
/// wider than `fn_call_width`.
fn breaks_by_heuristic<'a>(node: Node<'a>, f: &Formatter<'_, '_, 'a>) -> bool {
    // The items between the brackets, less a trailing comma.
    let items = |list: Node<'a>| {
        let children = crate::rust::parts::children(list);
        let mut inner = match children.as_slice() {
            [_, inner @ .., _] => inner.to_vec(),
            _ => Vec::new(),
        };
        if inner.last().is_some_and(|last| last.rust_kind() == ",") {
            inner.pop();
        }
        inner
    };
    let inside = |list: Node<'a>| {
        let inner = items(list);
        if inner.is_empty() { Some(0) } else { width_of(&inner, f) }
    };
    let commas = |list: Node<'a>| items(list).iter().filter(|part| part.rust_kind() == ",").count();
    // A list of one item stays on one line while it fits there (rustfmt's
    // `overflow`).
    let over = |list: Option<Node<'a>>, base: usize| {
        list.is_some_and(|list| {
            commas(list) > 0 && inside(list).is_none_or(|width| width > heuristic(f, base))
        })
    };
    // The last argument, when it is a call or a macro call itself.
    let nested_call = |list: Option<Node<'_>>| {
        list.and_then(|list| crate::rust::parts::named(list).last().copied())
            .filter(|last| is_nested_call(*last))
            .is_some_and(|last| width_of(&[last], f).is_none_or(|width| width >= heuristic(f, 60)))
    };
    let breaks = match node.rust_kind() {
        "array_expression" | "tuple_expression" => over(Some(node), 60),
        "call_expression" => {
            let arguments = tree::field(node, "arguments");
            over(arguments, 60) || nested_call(arguments)
        }
        "macro_invocation" => tree::of_kind(node, "token_tree").is_some_and(|tokens| {
            !f.context().text(tokens).starts_with('{') && over(Some(tokens), 60)
        }),
        "struct_expression" => {
            tree::field(node, "body").is_some_and(|body| !super::expressions::struct_fields_fit(body, f))
        }
        _ => false,
    };
    if breaks {
        return true;
    }
    // rustfmt counts the `?`s after a chain's last link twice.
    let mut tries = 0;
    let mut outer = node;
    while outer.rust_kind() == "try_expression"
        && let Some(inner) = crate::rust::parts::named(outer).first().copied()
    {
        tries += 1;
        outer = inner;
    }
    if chain_length(node) > 1
        && width_of(&[node], f).is_none_or(|width| width + tries > heuristic(f, 60))
    {
        return true;
    }
    crate::rust::parts::named(node)
        .into_iter()
        .any(|part| breaks_by_heuristic(part, f))
}

/// How many `.` links a chain has: `a.b().c?` has two.
fn chain_length(node: Node<'_>) -> usize {
    let inner = match node.rust_kind() {
        // `a.parse::<T>()`: the turbofish wraps the link.
        "call_expression" | "generic_function" => tree::field(node, "function"),
        "try_expression" => crate::rust::parts::named(node).first().copied(),
        "field_expression" => {
            return 1 + tree::field(node, "value").map_or(0, chain_length);
        }
        _ => None,
    };
    inner.map_or(0, chain_length)
}

/// Whether a `let`'s `else` goes on a line of its own: when the value went
/// to the line after the `=`, or ` else {` does not fit after it (rustfmt's
/// `same_line_else_kw_and_brace`).
fn else_on_own_line<'a>(
    node: Node<'a>,
    value: Node<'a>,
    next_line: bool,
    f: &Formatter<'_, '_, 'a>,
) -> bool {
    if next_line {
        return true;
    }
    if is_block_like(value, f) {
        // A chain that breaks leaves its last link indented, past the
        // `let`, as an operator leaves its last operand; anything else that
        // breaks ends in brackets at its indent.
        return super::expressions::last_line_open(value, f);
    }
    let (width, unit) = layout_width(f);
    match let_prefix_width(node, f).zip(width_of(&[value], f)) {
        // The value does not fit on the line, so breaks.
        Some((head, own)) if level(node, false, f) * unit + head + 3 + own > width => {
            super::expressions::last_line_open(value, f)
        }
        Some((head, value)) => {
            level(node, false, f) * unit + head + 3 + value + 7 > width.saturating_sub(1)
        }
        None => false,
    }
}

/// The parts of a `let` from `let` to its value.
fn let_head(node: Node<'_>) -> Vec<Node<'_>> {
    let mut parts = Vec::new();
    for part in crate::rust::parts::children(node) {
        if part.rust_kind() == "attributes" {
            continue;
        }
        if part.rust_kind() == "else" || part.rust_kind() == ";" {
            break;
        }
        parts.push(part);
    }
    parts
}

/// Whether the `else` block ELSE of a `let` takes one line at WIDTH with an
/// indent of UNIT a level: the `let` from `let` to the block's `}` and `;`
/// fit in `single_line_let_else_max_width`, the value on the `let`'s line.
fn let_else_fits<'a>(
    node: Node<'a>,
    alternative: Node<'a>,
    width: usize,
    unit: usize,
    f: &Formatter<'_, '_, 'a>,
) -> bool {
    let (Some(head), Some(block)) = (width_of(&let_head(node), f), width_of(&[alternative], f))
    else {
        return false;
    };
    let indent = level(node, width == EDIT_WIDTH && unit == EDIT_INDENT, f) * unit;
    let limit = width.saturating_sub(indent);
    let max = scaled(50, width);
    // The value on the `let`'s line, with room for ` else {`.
    let value_fits = indent + head + 8 <= width;
    // `let … = value else `.
    let used = head + 6;
    let available = limit.min(max).saturating_sub(used);
    value_fits && block < available
}

// ------------------------------------------------------------ control flow

/// `if cond { … } else …`. With an `else` block and one expression in each
/// branch, it stays on one line where rustfmt lets it (see
/// [`if_one_line`]).
fn if_expression<'a>(node: Node<'a>, f: &mut Formatter<'_, '_, 'a>) -> Option<Doc<'a>> {
    if let Some(doc) = if_one_line(node, f) {
        return Some(doc);
    }
    let condition = tree::field(node, "condition")?;
    let consequence = tree::field(node, "consequence")?;
    let mut docs = vec!["if ".into()];
    docs.extend(condition_and_brace(condition, f));
    docs.push(child(consequence));
    if let Some(alternative) = tree::field(node, "alternative") {
        docs.extend([" ".into(), child(alternative)]);
    }
    Some(concat(docs))
}

/// `if cond { a } else { b }` on one line, as a group that breaks as the
/// `if` does otherwise, when rustfmt may write it so: not in statement
/// position, with no comment, an `else` block, one expression in each
/// branch, and at most `single_line_if_else_max_width` wide.
fn if_one_line<'a>(node: Node<'a>, f: &Formatter<'_, '_, 'a>) -> Option<Doc<'a>> {
    let comments = comments(f);
    if is_statement(node, &comments)
        || node.parent().is_some_and(|parent| parent.rust_kind() == "else_clause")
        || contains_comment(node, &comments)
    {
        return None;
    }
    let condition = tree::field(node, "condition")?;
    if condition.rust_kind() == "let_chain" && !let_chain_may_take_one_line(condition, &comments) {
        return None;
    }
    let consequence = tree::field(node, "consequence")?;
    let alternative = tree::field(node, "alternative")?;
    let otherwise = crate::rust::parts::named(alternative).into_iter().next()?;
    if otherwise.rust_kind() != "block" || tree::of_kind(consequence, "label").is_some() {
        return None;
    }
    let only = |block: Node<'a>| match statements(block, &comments).as_slice() {
        [only] if is_tail(*only) => expression_of(*only).map(|_| *only),
        _ => None,
    };
    let (first, second) = (only(consequence)?, only(otherwise)?);
    if width_of(&[node], f)? > heuristic(f, 50) {
        return None;
    }
    let branch = |expression: Node<'a>| {
        concat(vec!["{".into(), indent(vec![line(), child(expression)]), line(), "}".into()])
    };
    Some(group(vec![
        "if ".into(),
        child(condition),
        " ".into(),
        branch(first),
        " else ".into(),
        branch(second),
    ]))
}

/// Whether the value of NODE, a `let` condition, goes on the line below its
/// `=`, as a `let` statement's would: in a `let` chain one condition to a
/// line, for a `let` after the first, which starts its line with `&& ` one
/// level in; and for the `let` that starts an `if` or `while` condition,
/// after its keyword, with room for ` {`. A pattern that breaks keeps the
/// value after its last line.
fn let_value_below<'a>(node: Node<'a>, f: &Formatter<'_, '_, 'a>) -> bool {
    let (Some(pattern), Some(value)) = (tree::field(node, "pattern"), tree::field(node, "value")) else {
        return false;
    };
    if pattern_breaks(pattern, f) {
        return false;
    }
    let comments = comments(f);
    let (_, unit) = layout_width(f);
    let mut owner = node.parent();
    let mut lead = None;
    if let Some(chain) = owner.filter(|chain| chain.rust_kind() == "let_chain") {
        if chain.named_child(0) != Some(node) {
            if !let_chain_may_take_one_line(chain, &comments) {
                lead = Some(unit + 3);
            }
            owner = None;
        } else {
            owner = chain.parent();
        }
    }
    if let Some(owner) = owner {
        let keyword = match owner.rust_kind() {
            "if_expression" => Some(3),
            "while_expression" => Some(6),
            _ => None,
        };
        let label = tree::of_kind(owner, "label")
            .map_or(Some(0), |label| width_of(&[label], f).map(|label| label + 2));
        let after_else = owner.parent().is_some_and(|parent| parent.rust_kind() == "else_clause");
        if let (Some(keyword), Some(label)) = (keyword, label) {
            lead = Some(keyword + label + if after_else { 7 } else { 0 } + 1);
        }
    }
    lead.is_some_and(|lead| {
        let prefix = width_of(&[pattern], f).map(|pattern| lead + 4 + pattern);
        rhs_on_next_line(node, prefix, value, f)
    })
}

/// A condition and what goes before the `{` after it.
fn condition_and_brace<'a>(condition: Node<'a>, f: &mut Formatter<'_, '_, 'a>) -> Vec<Doc<'a>> {
    let owner = condition.parent().unwrap_or(condition);
    if condition.rust_kind() == "let_chain"
        && let Some((chain, id)) = let_chain(condition, f)
    {
        let separator = match id {
            Some(id) => if_break(hard_line(), " ", Some(id)),
            None => hard_line(),
        };
        return vec![chain, separator];
    }
    // In `let pattern = value`, a pattern that breaks leaves `} = value` on
    // the last line; else the value decides.
    let head = match condition.rust_kind() {
        "let_condition" => {
            if tree::field(condition, "pattern").is_some_and(|pattern| pattern_breaks(pattern, f))
                || let_value_below(condition, f)
            {
                return vec![child(condition), hard_line()];
            }
            tree::field(condition, "value").unwrap_or(condition)
        }
        _ => condition,
    };
    with_brace(owner, child(condition), head, f)
}

/// `while cond { … }` and `for pattern in value { … }`, with a label.
fn looping<'a>(node: Node<'a>, f: &mut Formatter<'_, '_, 'a>) -> Option<Doc<'a>> {
    let body = tree::field(node, "body")?;
    let below = value_below_in(node, f);
    let mut docs = Vec::new();
    for part in crate::rust::parts::children(node) {
        match part.rust_kind() {
            "label" => docs.push(child(part)),
            ":" => docs.push(": ".into()),
            "while" => docs.push("while ".into()),
            "for" => docs.push("for ".into()),
            "in" if below => docs.push(" in".into()),
            "in" => docs.push(" in ".into()),
            _ if part == body => {}
            _ if below && Some(part) == tree::field(node, "value") => {
                docs.extend([indent(vec![hard_line(), child(part)]), hard_line()]);
            }
            _ if Some(part) == tree::field(node, "condition") => {
                docs.extend(condition_and_brace(part, f));
            }
            _ if Some(part) == tree::field(node, "pattern") => docs.push(child(part)),
            _ if Some(part) == tree::field(node, "value") => {
                docs.extend(with_brace(node, child(part), part, f));
            }
            _ => return None,
        }
    }
    docs.push(child(body));
    Some(concat(docs))
}

/// Whether the value of NODE, a `for` loop, goes on the line after its
/// `in`, with the `{` on the line after it: when it does not fit on one
/// line after the `in`, and does on a line of its own (rustfmt's
/// `prefer_next_line`, as for a `let` value).
fn value_below_in<'a>(node: Node<'a>, f: &Formatter<'_, '_, 'a>) -> bool {
    let Some(value) = tree::field(node, "value") else {
        return false;
    };
    if has_comment(node, &comments(f)) || tree::field(node, "pattern").is_some_and(|pattern| pattern_breaks(pattern, f)) {
        return false;
    }
    let head: Vec<Node<'a>> = crate::rust::parts::children(node)
        .into_iter()
        .take_while(|part| *part != value)
        .collect();
    let (Some(prefix), Some(own)) = (width_of(&head, f), one_line_width(value, f)) else {
        return false;
    };
    let (width, unit) = layout_width(f);
    let indent = level(node, false, f) * unit;
    indent + prefix + 1 + own > width && indent + unit + own <= width
}

/// The conditions of a `let` chain, `&&` chains among them flattened.
fn chain_operands<'a>(node: Node<'a>, comments: &Comments<'a>, out: &mut Vec<Node<'a>>) -> Option<()> {
    for part in crate::rust::parts::children(node) {
        if comments.is_comment(part) {
            return None;
        }
        if !part.is_named() {
            if part.rust_kind() != "&&" {
                return None;
            }
            continue;
        }
        let is_and = part.rust_kind() == "binary_expression"
            && tree::field(part, "operator").is_some_and(|operator| operator.rust_kind() == "&&");
        if is_and && !has_comment(part, comments) {
            chain_operands(part, comments, out)?;
        } else {
            out.push(part);
        }
    }
    Some(())
}

/// rustfmt's `can_rewrite_let_chain_single_line`: the chain is a name or
/// `true`/`false` (perhaps behind `!`, `&`, `?` or parentheses) and one `let`.
fn let_chain_may_take_one_line(node: Node<'_>, comments: &Comments<'_>) -> bool {
    let mut operands = Vec::new();
    if chain_operands(node, comments, &mut operands).is_none() {
        return false;
    }
    matches!(operands.as_slice(), [first, second] if is_name(*first) && second.rust_kind() == "let_condition")
}

fn is_name(node: Node<'_>) -> bool {
    match node.rust_kind() {
        "identifier" | "self" | "boolean_literal" => true,
        "unary_expression" | "reference_expression" | "parenthesized_expression"
        | "try_expression" => crate::rust::parts::named(node).last().is_some_and(|inner| is_name(*inner)),
        _ => false,
    }
}

/// A `let` chain: one condition to a line, those after the first indented
/// and starting with `&&`, or on one line when rustfmt lets it, in a group
/// whose id it gives.
fn let_chain<'a>(
    node: Node<'a>,
    f: &mut Formatter<'_, '_, 'a>,
) -> Option<(Doc<'a>, Option<ruff_formatter::GroupId>)> {
    let comments = comments(f);
    let mut operands = Vec::new();
    chain_operands(node, &comments, &mut operands)?;
    let (first, rest) = operands.split_first()?;
    let one_line = let_chain_may_take_one_line(node, &comments);
    let separator = if one_line { line() } else { hard_line() };
    // An operand that breaks and ends with a closing bracket takes the next
    // `&&` onto its last line (rustfmt's orphan rule).
    let docs = if operands[..operands.len() - 1]
        .iter()
        .any(|operand| super::expressions::closes_when_broken(*operand, f))
    {
        let operators = vec![Doc::from("&&"); rest.len()];
        vec![super::expressions::orphan_run(operands.clone(), operators, separator, f)]
    } else {
        let mut tail = Vec::with_capacity(rest.len() * 3);
        for &operand in rest {
            tail.extend([separator.clone(), "&& ".into(), child(operand)]);
        }
        vec![child(*first), indent(tail)]
    };
    if one_line {
        let id = f.group_id("let chain");
        Some((group_with_id(id, docs), Some(id)))
    } else {
        Some((concat(docs), None))
    }
}

// ------------------------------------------------------------ match

/// `match value { arms }`.
fn match_expression<'a>(node: Node<'a>, f: &mut Formatter<'_, '_, 'a>) -> Option<Doc<'a>> {
    let value = tree::field(node, "value")?;
    let body = tree::field(node, "body")?;
    match crate::rust::parts::children(node).as_slice() {
        [keyword, _, _] if keyword.rust_kind() == "match" => {}
        _ => return None,
    }
    let mut docs = vec!["match ".into()];
    docs.extend(with_brace(node, child(value), value, f));
    docs.push(child(body));
    Some(concat(docs))
}

/// The arms, one to a line, with a blank line kept where the author left
/// one; `{}` with none.
fn match_block<'a>(node: Node<'a>, f: &Formatter<'_, '_, 'a>) -> Doc<'a> {
    let comments = comments(f);
    let arms: Vec<Node<'a>> = crate::rust::parts::named(node);
    if arms.is_empty() && !comments.has_dangling(node) {
        return "{}".into();
    }
    doc::format(move |f| write!(f, [braced(node, lines(&arms))]))
}

/// Where an arm's body goes.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Placement {
    /// After the `=>`.
    SameLine,
    /// In braces, after the `=>` or on the next line.
    Braced,
}

/// How rustfmt lays out an arm at a width.
#[derive(Clone, Copy, Debug)]
struct ArmPlan {
    /// The pattern takes more than one line.
    pattern_breaks: bool,
    /// The guard goes on a line of its own.
    guard_below: bool,
    /// The guard stays on the pattern's line but takes more than one.
    guard_breaks: bool,
    placement: Placement,
}

/// An arm's parts.
struct Arm<'a> {
    attributes: Option<Node<'a>>,
    pattern: Node<'a>,
    guard: Option<Node<'a>>,
    /// The body as written.
    value: Node<'a>,
    /// The body with braces round one expression taken off, where rustfmt
    /// takes them off (`flatten_arm_body`).
    flat: Node<'a>,
    /// Whether rustfmt lets the body start after the `=>` and break there
    /// (`can_flatten_block_around_this`).
    extend: bool,
}

/// `pattern if guard => body,`, after rustfmt's `rewrite_match_arm` and
/// `rewrite_match_body`. The edits (braces and comma) are decided at width
/// 100; the line breaks at the width.
fn match_arm<'a>(node: Node<'a>, f: &mut Formatter<'_, '_, 'a>) -> Option<Doc<'a>> {
    let arm = arm_parts(node, f)?;
    // `#[rustfmt::skip]` leaves the arm as written.
    let source = f.context().source();
    if arm.attributes.is_some_and(|attributes| {
        crate::rust::parts::named(attributes).into_iter().any(|item| {
            tree::of_kind(item, "attribute").is_some_and(|attribute| {
                super::attributes::is_skip(&source[attribute.byte_range()])
            })
        })
    }) {
        return Some(doc::format(move |f| write!(f, [as_written(node)])));
    }
    let edit = arm_plan(&arm, EDIT_WIDTH, EDIT_INDENT, f)?;
    let (width, unit) = layout_width(f);
    let here = arm_plan(&arm, width, unit, f)?;

    let mut docs = vec![];
    if let Some(attributes) = arm.attributes {
        docs.extend([child(attributes), hard_line()]);
    }
    // The comments of the pattern and guard together, which print round
    // them.
    let whole = tree::of_kind(node, "match_pattern");
    if let Some(whole) = whole {
        docs.push(crate::rust::parts::comments_before(whole));
    }
    docs.push(if here.pattern_breaks {
        child(arm.pattern)
    } else {
        doc::force_flat(child(arm.pattern))
    });
    if let Some(guard) = arm.guard {
        let guard = concat(vec!["if ".into(), child(guard)]);
        docs.push(if here.guard_below {
            indent(vec![hard_line(), guard])
        } else {
            concat(vec![" ".into(), guard])
        });
    }
    match whole {
        // After a line comment, the `=>` starts the next line.
        Some(whole) if comments(f).trailing(whole).any(|comment| comment.is_line() || comment.lines_before > 0) => {
            docs.extend([
                crate::rust::parts::comments_after(whole),
                hard_line(),
                crate::rust::parts::own_line_after(whole),
                "=>".into(),
            ]);
        }
        Some(whole) => docs.extend([crate::rust::parts::comments_after(whole), " =>".into()]),
        None => docs.push(" =>".into()),
    }
    // A comment between the `=>` and the body: the body, as written, on the
    // lines after it, a block at the arm's indent.
    if comments(f).leading(arm.value).next().is_some() {
        if is_block(arm.value) {
            docs.extend([hard_line(), child(arm.value)]);
        } else {
            docs.push(indent(vec![hard_line(), child(arm.value)]));
        }
        if arm.value.rust_kind() != "block" || tree::children(node).iter().any(|part| part.rust_kind() == ",") {
            docs.push(",".into());
        }
        return Some(concat(docs));
    }
    let block_body = is_block(arm.value) && arm.flat == arm.value;
    let empty_block = block_body && is_empty_block(arm.value, f);
    // A body that the guard's line pushes down starts on the next line,
    // braces first, at the arm's indent.
    let before_brace = if (here.guard_below || here.guard_breaks) && !empty_block {
        hard_line()
    } else {
        " ".into()
    };
    if block_body {
        docs.extend([before_brace, child(arm.value)]);
        if arm.value.rust_kind() != "block" {
            docs.push(",".into());
        }
        return Some(concat(docs));
    }
    if edit.placement == Placement::Braced {
        // The braces stay, or come.
        docs.push(before_brace);
        if is_block(arm.value) {
            docs.push(child(arm.value));
        } else {
            // A `return`, `break` or `continue` gets its `;`.
            let semicolon = if is_jump(arm.value) { ";" } else { "" };
            docs.extend([
                "{".into(),
                indent(vec![hard_line(), child(arm.value), semicolon.into()]),
                hard_line(),
                "}".into(),
            ]);
        }
        return Some(concat(docs));
    }
    // No braces at width 100: the body after the `=>`, or on the next line
    // where it does not fit at this width.
    let body = child(arm.flat);
    if here.placement == Placement::SameLine && !here.guard_below {
        docs.extend([" ".into(), body]);
    } else {
        docs.push(indent(vec![hard_line(), body]));
    }
    docs.push(",".into());
    Some(concat(docs))
}

/// Whether BODY, the body of a match arm once its braces are taken off
/// where rustfmt takes them off, starts a line of its own: inside braces,
/// or on the line after the `=>`.
pub(super) fn arm_body_starts_line<'a>(body: Node<'a>, f: &Formatter<'_, '_, 'a>) -> bool {
    let arm = match body.parent() {
        Some(parent) if parent.rust_kind() == "match_arm" => parent,
        Some(parent) if parent.rust_kind() == "block" => match parent.parent() {
            Some(arm) if arm.rust_kind() == "match_arm" => arm,
            _ => return true,
        },
        _ => return false,
    };
    let Some(arm) = arm_parts(arm, f) else {
        // The arm prints as written.
        return body.parent() != Some(arm);
    };
    if arm.flat != body {
        // A block that keeps its braces.
        return true;
    }
    let (Some(edit), Some(here)) = (arm_plan(&arm, EDIT_WIDTH, EDIT_INDENT, f), {
        let (width, unit) = layout_width(f);
        arm_plan(&arm, width, unit, f)
    }) else {
        return false;
    };
    edit.placement == Placement::Braced
        || here.placement != Placement::SameLine
        || here.guard_below
        || here.guard_breaks
}

fn is_block(node: Node<'_>) -> bool {
    matches!(node.rust_kind(), "block" | "unsafe_block")
}

fn is_empty_block(node: Node<'_>, f: &Formatter<'_, '_, '_>) -> bool {
    let comments = comments(f);
    node.rust_kind() == "block"
        && statements(node, &comments).is_empty()
        && tree::of_kind(node, "label").is_none()
        && !contains_comment(node, &comments)
}

fn arm_parts<'a>(node: Node<'a>, f: &Formatter<'_, '_, 'a>) -> Option<Arm<'a>> {
    let comments = comments(f);
    let mut attributes = None;
    let mut pattern = None;
    let mut value = None;
    for part in crate::rust::parts::children(node) {
        match part.rust_kind() {
            "attributes" => attributes = Some(part),
            "match_pattern" => pattern = Some(part),
            "=>" | "," => {}
            _ if Some(part) == tree::field(node, "value") => value = Some(part),
            _ => return None,
        }
    }
    let (pattern, value) = (pattern?, value?);
    if value.rust_kind() == "block_expression_with_attribute" {
        return None;
    }
    let guard = tree::field(pattern, "condition");
    let inner = match crate::rust::parts::children(pattern).as_slice() {
        [inner] => *inner,
        [inner, keyword, _] if keyword.rust_kind() == "if" && guard.is_some() => *inner,
        _ => return None,
    };
    let (flat, extend) = flatten_arm_body(value, &comments);
    Some(Arm {
        attributes,
        pattern: inner,
        guard,
        value,
        flat,
        extend,
    })
}

/// rustfmt's `flatten_arm_body`: a plain block that holds one expression,
/// no macro call and no comment, gives way to the expression. The block
/// stays when the expression is a block itself, as Šanû's check allows
/// taking off only one pair of braces.
fn flatten_arm_body<'a>(value: Node<'a>, comments: &Comments<'a>) -> (Node<'a>, bool) {
    if value.rust_kind() == "block"
        && tree::of_kind(value, "label").is_none()
        && !contains_comment(value, comments)
        && comments.leading(value).next().is_none()
        && comments.trailing(value).next().is_none()
        && !value.parent().is_some_and(|arm| {
            comments.trailing(arm).any(|comment| super::comments::held(comment.start()))
        })
        && let [only] = statements(value, comments).as_slice()
        && is_tail(*only)
        && let Some(expression) = expression_of(*only).map(|_| *only)
        && !super::macros::is_macro(expression)
        && expression.rust_kind() != "block"
        && !(expression.rust_kind() == "expression_statement"
            && crate::rust::parts::named(expression).first().is_some_and(|inner| inner.rust_kind() == "block"))
    {
        let inner = if expression.rust_kind() == "expression_statement" {
            crate::rust::parts::named(expression).into_iter().next().unwrap_or(expression)
        } else {
            expression
        };
        if inner.rust_kind() == "block" {
            return (value, can_extend(value));
        }
        return (expression, can_extend(inner));
    }
    (value, can_extend(value))
}

/// rustfmt's `can_flatten_block_around_this`.
fn can_extend(node: Node<'_>) -> bool {
    match node.rust_kind() {
        "loop_expression" | "match_expression" | "block" | "unsafe_block" | "async_block"
        | "const_block" | "closure_expression" | "array_expression" | "call_expression"
        | "macro_invocation" | "struct_expression" | "tuple_expression" | "unit_expression" => true,
        "reference_expression" | "try_expression" | "unary_expression" | "index_expression"
        | "type_cast_expression" => crate::rust::parts::named(node)
            .into_iter()
            .find(|part| part.rust_kind() != "mutable_specifier")
            .is_some_and(can_extend),
        "expression_statement" => crate::rust::parts::named(node).into_iter().next().is_some_and(can_extend),
        _ => false,
    }
}

/// Whether NODE takes more than one line however wide the line, as rustfmt
/// writes it: it holds a `match` with arms, a block with a statement or more
/// than one, a loop with something in its body, an `if` that may not take
/// one line, or a macro body in braces written over more than one line.
fn always_breaks<'a>(node: Node<'a>, f: &Formatter<'_, '_, 'a>) -> bool {
    let comments = comments(f);
    match node.rust_kind() {
        "match_block" => !crate::rust::parts::named(node).is_empty(),
        "block" => match statements(node, &comments).as_slice() {
            [] => false,
            [only] if is_tail(*only) => always_breaks(*only, f),
            _ => true,
        },
        "if_expression" => {
            if_one_line(node, f).is_none()
                && (tree::field(node, "alternative").is_some()
                    || tree::field(node, "consequence")
                        .is_some_and(|block| !statements(block, &comments).is_empty()))
        }
        "loop_expression" | "while_expression" | "for_expression" => tree::field(node, "body")
            .is_some_and(|block| !statements(block, &comments).is_empty()),
        // A macro call as written keeps its lines.
        "macro_invocation" if f.context().text(node).contains('\n') => true,
        // Braces that rustfmt adds or keeps because the body did not fit.
        "closure_expression" if super::expressions::closure_always_breaks(node) => true,
        // A macro's braced body keeps its lines.
        "token_tree" => {
            let text = f.context().text(node);
            (text.starts_with('{') && text.contains('\n'))
                || crate::rust::parts::named(node).into_iter().any(|part| always_breaks(part, f))
        }
        _ => crate::rust::parts::named(node).into_iter().any(|part| always_breaks(part, f)),
    }
}

/// Whether the pattern rules break PATTERN whatever room the line has at
/// WIDTH: it holds a struct pattern whose fields are wider than
/// `struct_lit_width`, or a slice pattern whose items are wider than
/// `array_width` (see [`super::patterns`]).
fn has_vertical_struct(pattern: Node<'_>, width: usize, f: &Formatter<'_, '_, '_>) -> bool {
    if pattern.rust_kind() == "struct_pattern" {
        let fields: Vec<Node<'_>> = crate::rust::parts::named(pattern)
            .into_iter()
            .filter(|field| {
                Some(*field) != tree::field(pattern, "type")
                    && field.rust_kind() != "remaining_field_pattern"
            })
            .collect();
        let widths: Option<usize> = fields.iter().map(|field| width_of(&[*field], f)).sum();
        // A `..` after the fields counts too (see `patterns::structure`).
        let rest = crate::rust::parts::named(pattern)
            .iter()
            .any(|field| field.rust_kind() == "remaining_field_pattern");
        let rest_width = match (rest, fields.is_empty()) {
            (false, _) => 0,
            (true, true) => 2,
            (true, false) => 4,
        };
        let fields_width = widths.map(|sum| sum + 2 * fields.len().saturating_sub(1) + rest_width);
        if fields_width.is_none_or(|fields| fields > scaled(18, width)) {
            return true;
        }
    }
    if pattern.rust_kind() == "slice_pattern" {
        let items: Vec<Node<'_>> = crate::rust::parts::named(pattern);
        let widths: Option<usize> = items.iter().map(|item| width_of(&[*item], f)).sum();
        let items_width = widths.map(|sum| sum + 2 * items.len().saturating_sub(1));
        if items_width.is_none_or(|items| items > scaled(60, width)) {
            return true;
        }
    }
    crate::rust::parts::named(pattern)
        .into_iter()
        .any(|part| has_vertical_struct(part, width, f))
}

/// Whether PATTERN takes more than one line.
fn pattern_breaks<'a>(pattern: Node<'a>, f: &Formatter<'_, '_, 'a>) -> bool {
    let (width, unit) = layout_width(f);
    let fits = width_of(&[pattern], f)
        .is_some_and(|own| level(pattern, false, f) * unit + own + 5 <= width);
    !fits || has_vertical_struct(pattern, width, f)
}

/// The width of the last line of PATTERN, beyond its indent, when it takes
/// more than one line at WIDTH with an indent of UNIT a level: its closing
/// bracket, or the last alternative of an or-pattern, after `| `. `None`
/// when it takes one line, or the width is past guessing.
fn broken_pattern_last_line<'a>(
    pattern: Node<'a>,
    width: usize,
    unit: usize,
    f: &Formatter<'_, '_, 'a>,
) -> Option<usize> {
    let indent = level(pattern, width == EDIT_WIDTH && unit == EDIT_INDENT, f) * unit;
    let own = width_of(&[pattern], f)?;
    if indent + own + 5 <= width && !has_vertical_struct(pattern, width, f) {
        return None;
    }
    if let Some(last) = super::patterns::filled_last_line(pattern, indent, width, f) {
        return Some(last);
    }
    let mut last = pattern;
    while last.rust_kind() == "or_pattern" {
        last = crate::rust::parts::named(last).last().copied()?;
    }
    let last_width = width_of(&[last], f)?;
    let bracketed = matches!(
        last.rust_kind(),
        "struct_pattern" | "tuple_struct_pattern" | "tuple_pattern" | "slice_pattern"
    );
    if bracketed
        && (last == pattern
            || has_vertical_struct(last, width, f)
            || indent + 2 + last_width + 5 > width)
    {
        return Some(1);
    }
    (last != pattern).then_some(last_width + 2)
}

/// How rustfmt lays out ARM at WIDTH with an indent of UNIT a level.
fn arm_plan<'a>(arm: &Arm<'a>, width: usize, unit: usize, f: &Formatter<'_, '_, 'a>) -> Option<ArmPlan> {
    let indent = level(arm.pattern, width == EDIT_WIDTH && unit == EDIT_INDENT, f) * unit;
    // A pattern with a comment inside breaks round it.
    let commented = contains_comment(arm.pattern, &comments(f));
    let pattern = match commented {
        true => crate::rust::parts::code_width(&[arm.pattern], f.context().source(), f.context().comments())?,
        false => width_of(&[arm.pattern], f)?,
    };
    // A pattern that breaks leaves its last line, which the guard and the
    // body follow.
    let broken = broken_pattern_last_line(arm.pattern, width, unit, f).or(commented.then_some(pattern));
    let last_line = broken.unwrap_or(pattern);
    // ` if ` and the guard, and ` => {`, after the pattern, unless the
    // pattern's last line holds more than a closing bracket (rustfmt's
    // `block_like_pat`).
    // A guard that breaks, by a width heuristic or as too wide for the
    // line, stays after a pattern on one line no wider than an indent, and
    // goes below a wider one (rustfmt's `rewrite_guard`).
    let (guard_below, guard_breaks) = match arm.guard {
        Some(guard) => {
            let breaks = one_line_width(guard, f).is_none();
            let can_break = guard.named_child_count() > 0 && !matches!(guard.rust_kind(), "string_literal" | "raw_string_literal");
            let own = width_of(&[guard], f)?;
            let too_wide = indent + last_line + 4 + own + 5 > width;
            let short = broken.is_none() && last_line <= unit;
            if too_wide && can_break && short {
                (false, true)
            } else {
                let below = broken.is_some_and(|last| last > unit) || too_wide || breaks && last_line > unit;
                (below, breaks && !below)
            }
        }
        None => (false, false),
    };
    let empty = is_block(arm.flat) && arm.flat == arm.value && is_empty_block(arm.value, f);
    let forbid_same_line = (guard_below || guard_breaks) && !empty;
    if is_block(arm.flat) && arm.flat == arm.value {
        return Some(ArmPlan {
            pattern_breaks: broken.is_some(),
            guard_below,
            guard_breaks,
            placement: Placement::SameLine,
        });
    }
    let body = one_line_width(arm.flat, f);
    // The width of the pattern's last line, and the guard's.
    let lhs = match arm.guard {
        Some(guard) if !guard_below => indent + last_line + 4 + width_of(&[guard], f)?,
        _ => indent + last_line,
    };
    // ` => ` and the comma.
    let same_line = !forbid_same_line && body.is_some_and(|body| lhs + 4 + body < width);
    let next_line = body.is_some_and(|body| indent + unit + body <= width);
    // A call that breaks after the `=>` needs its name and `(` there; a
    // chain breaks before its `.`s instead.
    let head_fits = || {
        let callee = match arm.flat.rust_kind() {
            "call_expression" => tree::field(arm.flat, "function")
                .filter(|function| !matches!(function.rust_kind(), "field_expression" | "generic_function")),
            "macro_invocation" => tree::field(arm.flat, "macro"),
            _ => return true,
        };
        let bang = usize::from(arm.flat.rust_kind() == "macro_invocation");
        callee
            .and_then(|callee| width_of(&[callee], f))
            .is_none_or(|callee| lhs + 4 + callee + bang < width)
    };
    let placement = if same_line {
        Placement::SameLine
    } else if next_line || forbid_same_line || !arm.extend || !head_fits() {
        Placement::Braced
    } else {
        Placement::SameLine
    };
    Some(ArmPlan {
        pattern_breaks: broken.is_some(),
        guard_below,
        guard_breaks,
        placement,
    })
}
