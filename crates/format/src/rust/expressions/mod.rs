//! Expressions, after rustfmt's `expr.rs`, `chains.rs`, `overflow.rs` and
//! `pairs.rs`.
//!
//! - [`calls`]: argument lists, tuples and arrays, which rustfmt lays out
//!   alike: on one line within a width heuristic, else with the last item
//!   overflowing the brackets, else one item to a line (or filling the
//!   lines, for short simple items).
//! - [`chains`]: method calls, field access, `?` and `.await`.
//! - [`operators`]: binary expressions, assignments, casts, ranges, unary
//!   and reference expressions, indexing and parentheses.
//! - [`structs`]: struct literals.
//! - [`closures`]: closures, and the braces round their bodies.
//!
//! Macro calls lay out as calls and arrays (see [`super::macros`]), or as
//! written. The edits are a trailing comma, added to a list that breaks and
//! dropped from one that does not, as rustfmt does (a tuple of one keeps its
//! comma, a struct literal with `..base` gets none, and a macro call keeps
//! what it has), and a closure's braces.

mod calls;
mod chains;
mod closures;
mod operators;
mod structs;

use crate::rust::RustKind;
use std::rc::Rc;

use ruff_formatter::prelude::{FormatElements, MemoizeFormat, source_position};
use ruff_text_size::TextSize;
use ruff_formatter::{Buffer, FormatResult, write};
use tree_sitter::Node;

use super::parts::{has_comment, token_width};
use crate::doc::{self, Doc};
use super::statements;
use crate::{Formatter, tree};

/// Whether the fields of BODY, a struct literal's, may share a line by
/// `struct_lit_width`.
pub fn struct_fields_fit<'a>(body: Node<'a>, f: &Formatter<'_, '_, 'a>) -> bool {
    structs::fields_fit(body, f)
}

/// Whether NODE, when it breaks, leaves more than closing brackets on its
/// last line, or brackets further in than its first: a binary expression,
/// a range or a cast, in parentheses too; a chain whose links go one to a
/// line.
pub fn last_line_open<'a>(node: Node<'a>, f: &Formatter<'_, '_, 'a>) -> bool {
    match node.rust_kind() {
        "binary_expression" | "range_expression" | "type_cast_expression" => true,
        "field_expression" | "await_expression" | "try_expression" => chains::last_line_open(node, f),
        "call_expression" => chains::is_method_call(node) && chains::last_line_open(node, f),
        "reference_expression" | "unary_expression" | "parenthesized_expression" => crate::rust::parts::named(node)
            .into_iter()
            .rfind(|part| part.rust_kind() != "mutable_specifier")
            .is_some_and(|inner| last_line_open(inner, f)),
        _ => false,
    }
}

pub use calls::is_nested_call;
pub(crate) use calls::may_take_one_line as arguments_take_one_line;
pub use chains::is_method_call;
pub use closures::{
    adds_braces, always_breaks as closure_always_breaks,
    block_may_take_one_line as closure_block_may_take_one_line, braces as closure_braces,
    drops_braces, head_width as closure_head_width,
};
pub(super) use closures::{discover, fix, forget_summaries, offered};
pub(crate) use operators::{closes_when_broken, forget_marks, last_operand, mark, orphan_run};

pub fn doc<'a>(node: Node<'a>, f: &mut Formatter<'_, '_, 'a>) -> Option<Doc<'a>> {
    match node.rust_kind() {
        "call_expression" => calls::call(node, f),
        "arguments" => calls::arguments(node, f),
        "tuple_expression" => calls::tuple(node, f),
        "array_expression" => calls::array(node, f),
        "field_expression" | "await_expression" | "try_expression" => chains::chain(node, f),
        "struct_expression" => structs::structure(node),
        "field_initializer_list" => structs::fields(node, f, false),
        "field_initializer" | "shorthand_field_initializer" | "base_field_initializer" => {
            structs::field(node, f)
        }
        "binary_expression" => operators::binary(node, f),
        "assignment_expression" | "compound_assignment_expr" => operators::assignment(node, f),
        "type_cast_expression" => operators::cast(node),
        "range_expression" => operators::range(node, f),
        "unary_expression" | "reference_expression" => operators::prefix(node, f),
        "index_expression" => operators::index(node),
        "parenthesized_expression" => operators::parenthesized(node),
        "unit_expression" => Some("()".into()),
        "closure_expression" => closures::closure(node, f),
        "closure_parameters" => closures::parameters(node, f),
        "macro_invocation" => Some(super::macros::as_is(node)),
        _ => None,
    }
}

/// How wide NODES are on one line, whatever their layout in the source.
fn width(nodes: &[Node<'_>], f: &Formatter<'_, '_, '_>) -> Option<usize> {
    token_width(nodes, f.context().source(), f.context().comments())
}

/// How wide NODE is on one line, or `None` when rustfmt never puts it on one.
fn one_line<'a>(node: Node<'a>, f: &Formatter<'_, '_, 'a>) -> Option<usize> {
    super::statements::one_line_width(node, f)
}

/// Whether NODE prints as written over more than one line: a macro call
/// whose contents do not lay out.
fn written_over_lines(node: Node<'_>, f: &Formatter<'_, '_, '_>) -> bool {
    node.rust_kind() == "macro_invocation" && f.context().text(node).contains('\n')
}

/// Whether NODE's own rule may be skipped for a document built here, or
/// formatted more than once: no comment sits before, after or anywhere
/// inside it.
fn plain(node: Node<'_>, f: &Formatter<'_, '_, '_>) -> bool {
    let comments = f.context().comments();
    let all = comments.all();
    let inside = all
        .get(all.partition_point(|comment| comment.start() < node.start_byte()))
        .is_some_and(|comment| comment.start() < node.end_byte());
    !inside
        && comments.leading(node).next().is_none()
        && comments.trailing(node).next().is_none()
        && !has_comment(node, comments)
}

/// How wide the first line of NODE is when it breaks as rustfmt lets an
/// overflowing argument break: up to its first bracket or brace.
fn head_width<'a>(node: Node<'a>, f: &Formatter<'_, '_, 'a>) -> Option<usize> {
    if written_over_lines(node, f) {
        let text = f.context().text(node);
        return Some(text.split('\n').next().unwrap_or(text).trim_end().chars().count());
    }
    let before = |body: Node<'_>| {
        let parts: Vec<Node<'_>> = crate::rust::parts::children(node)
            .into_iter()
            .take_while(|part| *part != body)
            .collect();
        if parts.is_empty() {
            Some(1)
        } else {
            width(&parts, f).map(|width| width + 2)
        }
    };
    match node.rust_kind() {
        "closure_expression" => closures::head_width(node, f),
        "block" => Some(1),
        "unsafe_block" | "async_block" | "gen_block" | "const_block" | "loop_expression" => {
            before(crate::rust::parts::named(node).into_iter().last()?)
        }
        "struct_expression" => before(tree::field(node, "body")?),
        "match_expression" => before(tree::field(node, "body")?),
        "if_expression" => before(tree::field(node, "consequence")?),
        "while_expression" | "for_expression" => before(tree::field(node, "body")?),
        "call_expression" => {
            let function = tree::field(node, "function")?;
            if chains::is_method_call(node) {
                // A chain's first line, as far as rustfmt lets it overflow.
                return chains::overflow_head_width(node, f).or_else(|| width(&[node], f));
            }
            let bang = usize::from(super::macros::is_macro(node));
            width(&[function], f).map(|width| width + 1 + bang)
        }
        "array_expression" => Some(
            super::macros::array_name(node).map_or(0, |name| name.len() + 1) + 1,
        ),
        "tuple_expression" => Some(1),
        "reference_expression" | "unary_expression" | "try_expression" | "type_cast_expression" => {
            let inner = crate::rust::parts::named(node)
                .into_iter()
                .find(|part| part.rust_kind() != "mutable_specifier")?;
            let prefix = width(&[node], f)?.checked_sub(width(&[inner], f)?)?;
            let inner_head = head_width(inner, f)?;
            Some(if node.start_byte() < inner.start_byte() {
                prefix + inner_head
            } else {
                inner_head
            })
        }
        _ => width(&[node], f),
    }
}

/// DOC formatted once and written wherever the result is used, so that a
/// document offered in more than one layout formats its children once.
fn memo<'a>(value: Doc<'a>, f: &mut Formatter<'_, '_, 'a>) -> FormatResult<(Doc<'a>, bool)> {
    let memo = Rc::new(value.memoized());
    let breaks = memo.inspect(f)?.will_break();
    Ok((
        doc::format(move |f| write!(f, [memo.as_ref(), queue_end()])),
        breaks,
    ))
}

/// Something that prints nothing, to follow an element that the printer
/// expands into a run of its own (an interned document or a conditional
/// group): the printer's queue stops early when such an element ends the
/// run it sits in and its own run ends too.
fn queue_end() -> ruff_formatter::prelude::SourcePosition {
    source_position(TextSize::default())
}

/// The first of OPTIONS that fits, as [`doc::conditional_group`] picks it.
fn choose<'a>(options: Vec<Doc<'a>>) -> Doc<'a> {
    let options = doc::conditional_group(options);
    doc::format(move |f| write!(f, [options, queue_end()]))
}

/// Whether NODE starts its line, as far as rustfmt's chain rules care: a
/// statement, a block's value or an item of a list that breaks.
fn starts_line<'a>(node: Node<'a>, f: &Formatter<'_, '_, 'a>) -> bool {
    let Some(parent) = f.context().comments().parent(node) else {
        return false;
    };
    let in_arm = |block: Node<'_>| block.parent().is_some_and(|arm| arm.rust_kind() == "match_arm");
    match parent.rust_kind() {
        "match_arm" => statements::arm_body_starts_line(node, f),
        "block" if in_arm(parent) => statements::arm_body_starts_line(node, f),
        "block" => closures::body_starts_line(node),
        "expression_statement" => parent.child(0) == Some(node),
        "arguments" => !calls::combines_with_callee(parent, f),
        "array_expression" | "tuple_expression" => true,
        "binary_expression" => tree::field(parent, "left") == Some(node) && starts_line(parent, f),
        "closure_expression" => closures::body_starts_line(node),
        _ => false,
    }
}
