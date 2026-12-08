//! Closures, after rustfmt's `closures.rs`.
//!
//! A closure is its head (`move`, `async`, `|params|`, `-> T`) and its body.
//! rustfmt takes the braces off a body that is a block holding one
//! expression, and puts braces round a body that does not fit on the
//! closure's line, as Šanû's Rust check allows (no return
//! type, and a block with no label, attribute or comment holding one
//! expression):
//!
//! - A block body keeps its braces with a return type, after `static`, when
//!   it holds more than one expression or a comment, or when the expression
//!   inside is a macro call in braces or another block.
//! - Otherwise a `match`, block, loop or struct literal inside goes without
//!   braces, and an `if`, `while`, `for` or `loop` inside braces keeps them
//!   (as the last argument of a call, it goes without where the closure
//!   then fits on one line).
//! - Any other expression goes without braces where the closure then fits on
//!   one line at width 100, and with them where it does not.
//!
//! Which of the last two happens depends on where the closure sits at width
//! 100. [`super::super::format`] finds out by laying the file out at 100
//! with both offered to the printer, and reads the braces back from that
//! layout; every width then prints the braces width 100 chose, so the
//! narrow layouts differ from the wide one only in their line breaks.
//!
//! Inside a macro call the braces stay as written, as rustfmt leaves them
//! there and Šanû's check reads a macro's contents as tokens.

use crate::rust::RustKind;
use std::cell::RefCell;
use std::collections::HashMap;

use ruff_formatter::Buffer;
use tree_sitter::Node;

use super::super::macros;
use super::super::statements;
use super::{choose, one_line, width};
use crate::doc::{self, Doc, child, concat, hard_line, indent};
use crate::{Formatter, tree};

/// How the braces are decided while laying out.
enum Mode {
    /// Offer both to the printer where the width decides, at width 100.
    Discover { offered: bool },
    /// The decisions width 100 made, by the closure's start: whether its
    /// body has braces.
    Fixed(HashMap<usize, bool>),
}

thread_local! {
    static MODE: RefCell<Mode> = const { RefCell::new(Mode::Discover { offered: false }) };
    /// While a layout offered with or without braces formats, which one it
    /// is, by the closure's start.
    static OFFER: RefCell<HashMap<usize, bool>> = RefCell::new(HashMap::new());
}

/// Lay out the next file offering both layouts where the width decides.
pub(in super::super) fn discover() {
    MODE.with(|mode| *mode.borrow_mut() = Mode::Discover { offered: false });
}

/// Whether the layout since [`discover`] met a closure whose braces the
/// width decides.
pub(in super::super) fn offered() -> bool {
    MODE.with(|mode| matches!(*mode.borrow(), Mode::Discover { offered: true }))
}

/// Lay out the next file with the braces DECISIONS gives.
pub(in super::super) fn fix(decisions: HashMap<usize, bool>) {
    MODE.with(|mode| *mode.borrow_mut() = Mode::Fixed(decisions));
}

/// What happens to a closure's braces, judged from its tokens alone.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Braces {
    /// The body prints as it is.
    AsIs,
    /// A block body keeps its braces and breaks, as rustfmt builds a block
    /// round an `if` or a loop.
    Kept,
    /// The braces of a block body come off.
    Off,
    /// Off (or none) where the closure fits on one line at width 100, else
    /// kept (or added).
    Fits,
}

/// A closure's parts.
struct Closure<'a> {
    body: Node<'a>,
    /// The expression the body holds without its braces: the body itself
    /// when it is no block.
    inner: Node<'a>,
    block: bool,
    braces: Braces,
}

fn parts(node: Node<'_>) -> Option<Closure<'_>> {
    if node.rust_kind() != "closure_expression" {
        return None;
    }
    let body = tree::field(node, "body")?;
    if !body.is_named() {
        return None;
    }
    let block = body.rust_kind() == "block";
    let as_is = |inner| {
        Some(Closure {
            body,
            inner,
            block,
            braces: Braces::AsIs,
        })
    };
    if macros::inside(node) {
        return as_is(body);
    }
    let returns = tree::field(node, "return_type").is_some();
    let prefixed = crate::rust::parts::children(node).iter().any(|part| part.rust_kind() == "static");
    let last_argument = is_last_argument(node);
    if block {
        if returns || prefixed {
            return as_is(body);
        }
        let Some(inner) = only_expression(body) else {
            return as_is(body);
        };
        if inner.rust_kind() == "block" {
            return as_is(body);
        }
        // rustfmt reads a macro call in braces there as a statement, and
        // never puts a block with a statement on one line; one in `()` or
        // `[]` is an expression like any other.
        let braced_macro = inner.rust_kind() == "macro_invocation"
            && tree::of_kind(inner, "token_tree")
                .is_some_and(|tokens| opens_with(tokens, '{'));
        if braced_macro {
            return Some(Closure {
                body,
                inner,
                block,
                braces: Braces::Kept,
            });
        }
        let braces = if may_take_lines(inner) {
            Braces::Off
        } else if forces_block(inner) {
            if last_argument { Braces::Fits } else { Braces::Kept }
        } else {
            Braces::Fits
        };
        return Some(Closure {
            body,
            inner,
            block,
            braces,
        });
    }
    if returns || has_comment(body) || body.rust_kind().contains("attribute") {
        return as_is(body);
    }
    let braces = if may_take_lines(body) || block_first(body) {
        Braces::AsIs
    } else {
        Braces::Fits
    };
    Some(Closure {
        body,
        inner: body,
        block,
        braces,
    })
}

/// Whether CLOSURE's body has braces where it prints: `None` where the
/// layout offers both.
pub fn braces(closure: Node<'_>) -> Option<bool> {
    summary(closure)?.resolve()
}

fn resolve(closure: Node<'_>, parts: &Closure<'_>) -> Option<bool> {
    Summary::of(closure, parts).resolve()
}

/// What [`parts`] finds of a closure that the rules ask most often, kept
/// for the run (see [`summary`]).
#[derive(Clone, Copy)]
struct Summary {
    /// The closure's start.
    start: usize,
    /// The id of its body.
    body: usize,
    block: bool,
    braces: Braces,
}

impl Summary {
    fn of(closure: Node<'_>, parts: &Closure<'_>) -> Summary {
        Summary {
            start: closure.start_byte(),
            body: parts.body.id(),
            block: parts.block,
            braces: parts.braces,
        }
    }

    /// Whether the body has braces where it prints: `None` where the layout
    /// offers both.
    fn resolve(self) -> Option<bool> {
        match self.braces {
            Braces::AsIs => Some(self.block),
            Braces::Kept => Some(true),
            Braces::Off => Some(false),
            Braces::Fits => {
                if let Some(offered) = OFFER.with(|offer| offer.borrow().get(&self.start).copied()) {
                    return Some(offered);
                }
                MODE.with(|mode| match &*mode.borrow() {
                    Mode::Discover { .. } => None,
                    Mode::Fixed(decisions) => Some(decisions.get(&self.start).copied().unwrap_or(self.block)),
                })
            }
        }
    }
}

thread_local! {
    /// [`summary`] by the closure's id, and the summary of the closure a
    /// block is the block body of by the block's id, for the run under way.
    static SUMMARIES: RefCell<tree::IdMap<(usize, bool), Option<Summary>>> = RefCell::new(tree::IdMap::default());
}

/// Forgets the summaries kept (see [`crate::rust::parts::forget_run`]).
pub(in super::super) fn forget_summaries() {
    SUMMARIES.with(|kept| kept.borrow_mut().clear());
}

/// [`Summary::of`] CLOSURE, asked once a run: the parts of a closure stay
/// the same through a run, which reads one tree with one set of macro
/// calls laid open.
fn summary(closure: Node<'_>) -> Option<Summary> {
    let find = || parts(closure).map(|parts| Summary::of(closure, &parts));
    if !crate::rust::parts::running() {
        return find();
    }
    let key = (closure.id(), false);
    if let Some(known) = SUMMARIES.with(|kept| kept.borrow().get(&key).copied()) {
        return known;
    }
    let found = find();
    SUMMARIES.with(|kept| kept.borrow_mut().insert(key, found));
    found
}

/// The summary of the closure whose block body BLOCK is, asked once a run,
/// as asking for a parent costs a walk from the root.
fn closure_of_block(block: Node<'_>) -> Option<Summary> {
    let find = || {
        let closure = block.parent().filter(|closure| closure.rust_kind() == "closure_expression")?;
        summary(closure).filter(|summary| summary.block && summary.body == block.id())
    };
    if !crate::rust::parts::running() {
        return find();
    }
    let key = (block.id(), true);
    if let Some(known) = SUMMARIES.with(|kept| kept.borrow().get(&key).copied()) {
        return known;
    }
    let found = find();
    SUMMARIES.with(|kept| kept.borrow_mut().insert(key, found));
    found
}

/// Whether BLOCK, a closure's body, prints without its braces, so that the
/// widths leave them out and its lines take no indent of their own.
pub fn drops_braces(block: Node<'_>) -> bool {
    block.rust_kind() == "block"
        && closure_of_block(block).map(Summary::resolve).is_some_and(|braces| braces != Some(true))
}

/// Whether CLOSURE gets braces round an expression body, so that the body
/// takes an indent.
pub fn adds_braces(closure: Node<'_>) -> bool {
    summary(closure).is_some_and(|summary| !summary.block && summary.resolve() != Some(false))
}

/// Whether CLOSURE takes more than one line whatever the width: braces
/// that rustfmt adds, or keeps because the body did not fit.
pub fn always_breaks(closure: Node<'_>) -> bool {
    summary(closure).is_some_and(|summary| summary.braces != Braces::AsIs && summary.resolve() == Some(true))
}

/// Whether BLOCK, a closure's body that keeps its braces, may take one line
/// (`|| -> u8 { 1 }`): not where its braces stayed because the expression
/// did not fit without them.
pub fn block_may_take_one_line(closure: Node<'_>) -> bool {
    summary(closure).is_none_or(|summary| summary.braces == Braces::AsIs)
}

/// Whether NODE, the expression a closure's body holds, starts its line:
/// inside braces only.
pub fn body_starts_line(node: Node<'_>) -> bool {
    let closure = match node.parent() {
        Some(parent) if parent.rust_kind() == "closure_expression" => parent,
        Some(parent) if parent.rust_kind() == "block" => match parent.parent() {
            Some(closure) if closure.rust_kind() == "closure_expression" => closure,
            _ => return true,
        },
        _ => return false,
    };
    braces(closure) == Some(true)
}

/// A closure: see the module comment.
pub fn closure<'a>(node: Node<'a>, f: &mut Formatter<'_, '_, 'a>) -> Option<Doc<'a>> {
    let parts = parts(node)?;
    let head = head(node, f)?;
    if parts.braces == Braces::Fits {
        MODE.with(|mode| {
            if let Mode::Discover { offered } = &mut *mode.borrow_mut() {
                *offered = true;
            }
        });
    }
    // After a comment on the head's line, a body without braces goes on
    // the next line, indented.
    let commented = crate::rust::parts::closure_head_commented(node, f.context().comments());
    let bare = |head: Doc<'a>| match commented {
        true => concat(vec![head, indent(vec![hard_line(), child(parts.inner)])]),
        false => concat(vec![head, " ".into(), child(parts.inner)]),
    };
    let braced = match resolve(node, &parts) {
        Some(braced) => braced,
        None if commented => return Some(offer(node.start_byte(), false, bare(head))),
        // The body takes more than one line anyway: it gets its braces.
        None if one_line(parts.inner, f).is_none() => {
            let body = braced_body(&parts);
            return Some(offer(node.start_byte(), true, concat(vec![head, " ".into(), body])));
        }
        None => {
            let start = node.start_byte();
            return Some(choose(vec![
                offer(start, false, concat(vec![head.clone(), " ".into(), doc::force_flat(child(parts.inner))])),
                offer(start, true, concat(vec![head, " ".into(), braced_body(&parts)])),
            ]));
        }
    };
    if braced {
        return Some(concat(vec![head, " ".into(), braced_body(&parts)]));
    }
    // At a narrow width, a body without braces that does not fit after the
    // head goes on the next line, indented.
    if !commented {
        if crate::rust::narrow::forced(node) {
            return Some(concat(vec![head, indent(vec![hard_line(), child(parts.inner)])]));
        }
        crate::rust::narrow::offer(node);
    }
    Some(bare(head))
}

/// The closure built with its body in braces, for an overflowing last
/// argument that the width heuristic keeps off the list's line without
/// them (rustfmt's `last_item_shape`), when the layout offers both. `None`
/// where it is not offered.
pub fn broken<'a>(node: Node<'a>, f: &Formatter<'_, '_, 'a>) -> Option<Doc<'a>> {
    let parts = parts(node)?;
    if resolve(node, &parts).is_some() {
        return None;
    }
    Some(offer(
        node.start_byte(),
        true,
        concat(vec![head(node, f)?, " ".into(), braced_body(&parts)]),
    ))
}

/// DOC, one of the layouts offered for the closure that starts at START,
/// formatting as the one with braces (BRACED) or without them, so that the
/// rules for the body know which.
fn offer(start: usize, braced: bool, doc: Doc<'_>) -> Doc<'_> {
    doc::format(move |f| {
        let before = OFFER.with(|offer| offer.borrow_mut().insert(start, braced));
        let written = ruff_formatter::write!(f, [doc]);
        OFFER.with(|offer| {
            let mut offer = offer.borrow_mut();
            match before {
                Some(before) => offer.insert(start, before),
                None => offer.remove(&start),
            }
        });
        written
    })
}

fn braced_body<'a>(parts: &Closure<'a>) -> Doc<'a> {
    if parts.block {
        child(parts.body)
    } else {
        concat(vec![
            "{".into(),
            indent(vec![hard_line(), child(parts.body)]),
            hard_line(),
            "}".into(),
        ])
    }
}

/// How wide the first line of CLOSURE is when it breaks: its head and
/// ` {`, or the first line of a body without braces.
pub fn head_width<'a>(closure: Node<'a>, f: &Formatter<'_, '_, 'a>) -> Option<usize> {
    let parts = parts(closure)?;
    let before: Vec<Node<'a>> = crate::rust::parts::children(closure)
        .into_iter()
        .take_while(|part| *part != parts.body)
        .collect();
    let head = width(&before, f)?;
    match resolve(closure, &parts) {
        Some(false) => Some(head + 1 + super::head_width(parts.inner, f)?),
        _ => Some(head + 2),
    }
}

/// `move |a, b: T| -> R`.
fn head<'a>(node: Node<'a>, f: &Formatter<'_, '_, 'a>) -> Option<Doc<'a>> {
    let body = tree::field(node, "body")?;
    let mut docs = Vec::new();
    for part in crate::rust::parts::children(node) {
        if part == body {
            break;
        }
        match part.rust_kind() {
            // Through the rules, with its comments.
            "closure_parameters" => {
                parameters(part, f)?;
                docs.push(child(part));
            }
            "->" => docs.push(" -> ".into()),
            "move" | "async" | "static" => docs.extend([crate::rust::parts::part(part), " ".into()]),
            _ if Some(part) == tree::field(node, "return_type") => docs.push(child(part)),
            _ => return None,
        }
    }
    Some(concat(docs))
}

/// `|a, b: T|` on one line. A trailing comma stays: Šanû's check lets one
/// come or go only before a closing bracket.
pub(super) fn parameters<'a>(node: Node<'a>, f: &Formatter<'_, '_, 'a>) -> Option<Doc<'a>> {
    let comments = f.context().comments();
    let mut items = Vec::new();
    let mut trailing = false;
    for part in tree::children(node) {
        if comments.is_comment(part) {
            return None;
        }
        match part.rust_kind() {
            "|" => {}
            "," => trailing = true,
            _ if part.is_named() => {
                trailing = false;
                items.push(child(part));
            }
            "_" => {
                trailing = false;
                items.push(crate::rust::parts::part(part));
            }
            _ => return None,
        }
    }
    // At a narrow width, parameters that do not fit on the line go one to
    // a line, the ones after the first indented.
    let list = if items.len() > 1 && crate::rust::narrow::forced(node) {
        indent(doc::join(concat(vec![",".into(), hard_line()]), items))
    } else {
        if items.len() > 1 {
            crate::rust::narrow::offer(node);
        }
        doc::force_flat(doc::join(", ".into(), items))
    };
    Some(concat(vec!["|".into(), list, if trailing { ",".into() } else { Doc::Null }, "|".into()]))
}

/// The one expression BLOCK holds, with no label, attribute or comment.
fn only_expression(block: Node<'_>) -> Option<Node<'_>> {
    if has_comment(block) {
        return None;
    }
    let children = crate::rust::parts::children(block);
    let [open, only, close] = children.as_slice() else {
        return None;
    };
    if open.rust_kind() != "{" || close.rust_kind() != "}" || !only.is_named() {
        return None;
    }
    let expression = statements::expression_of(*only)?;
    let inner = if expression.rust_kind() == "expression_statement" {
        crate::rust::parts::named(expression).into_iter().next()?
    } else {
        expression
    };
    // An attribute on the expression needs the block.
    (!inner.rust_kind().contains("attribute")).then_some(inner)
}

/// Whether a comment sits anywhere inside NODE.
fn has_comment(node: Node<'_>) -> bool {
    tree::any_below(node, |below| matches!(below.rust_kind(), "line_comment" | "block_comment"))
}

/// Whether CLOSURE is the last argument of a call, and the only closure
/// among them (rustfmt's `rewrite_last_closure`).
fn is_last_argument(closure: Node<'_>) -> bool {
    let Some(arguments) = closure.parent().filter(|parent| parent.rust_kind() == "arguments") else {
        return false;
    };
    let items = crate::rust::parts::named(arguments);
    items.last() == Some(&closure)
        && items
            .iter()
            .filter(|item| item.rust_kind() == "closure_expression")
            .count()
            == 1
}

/// The operand under `&`, `?`, `!`, `-` or `as`, for the rules below.
fn operand(node: Node<'_>) -> Option<Node<'_>> {
    match node.rust_kind() {
        "reference_expression" | "try_expression" | "unary_expression" | "type_cast_expression" => {
            crate::rust::parts::named(node)
                .into_iter()
                .find(|part| part.rust_kind() != "mutable_specifier")
        }
        _ => None,
    }
}

/// rustfmt's `is_block_closure_forced`: an `if`, `while`, `for` or `loop`.
fn forces_block(node: Node<'_>) -> bool {
    match node.rust_kind() {
        "if_expression" | "while_expression" | "for_expression" | "loop_expression" => true,
        _ => operand(node).is_some_and(forces_block),
    }
}

/// rustfmt's `allow_multi_line`: a body that may take more than one line
/// without braces.
fn may_take_lines(node: Node<'_>) -> bool {
    match node.rust_kind() {
        "match_expression" | "block" | "unsafe_block" | "async_block" | "gen_block"
        | "try_block" | "loop_expression" | "struct_expression" => true,
        _ => operand(node).is_some_and(may_take_lines),
    }
}

/// Whether braces round NODE would make a statement of its start (rustfmt's
/// `veto_block`): an operator, call or the like whose leftmost part is a
/// block, `if`, `match` or loop.
fn block_first(node: Node<'_>) -> bool {
    let mut current = node;
    let mut moved = false;
    loop {
        let next = match current.rust_kind() {
            "binary_expression" | "assignment_expression" | "compound_assignment_expr" => {
                tree::field(current, "left")
            }
            "call_expression" => tree::field(current, "function"),
            "field_expression" => tree::field(current, "value"),
            "index_expression" | "try_expression" | "await_expression" => {
                crate::rust::parts::named(current).into_iter().next()
            }
            "type_cast_expression" => tree::field(current, "value"),
            "range_expression" if current.child(0).is_some_and(|first| first.is_named()) => {
                current.child(0)
            }
            _ => None,
        };
        match next {
            Some(next) => {
                current = next;
                moved = true;
            }
            None => break,
        }
    }
    moved
        && matches!(
            current.rust_kind(),
            "block" | "if_expression" | "match_expression" | "loop_expression"
                | "while_expression" | "for_expression" | "unsafe_block"
        )
}

/// Whether NODE's text starts with OPEN: a token tree's opening bracket.
fn opens_with(node: Node<'_>, open: char) -> bool {
    node.child(0).is_some_and(|first| first.rust_kind().starts_with(open))
}
