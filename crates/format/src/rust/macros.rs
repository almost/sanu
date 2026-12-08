//! Macro calls, after rustfmt's `macros.rs` and the macro parts of
//! `overflow.rs`.
//!
//! A macro call with `()` or `[]` whose contents read as expressions
//! separated by commas lays out as a call does (an array, for `[]`),
//! breaking at its commas only. To read the contents, [`reparse`] parses the
//! file again, leaving out the `!` of each such call (`format!(a, b)` reads
//! as the call `format(a, b)`) and the name and `!` of a bracketed one
//! (`vec![a, b]` reads as the array `[a, b]`). A call stays in that second
//! tree when its contents then read with no error and the tree round it is
//! the same; the nodes sit at the source's own offsets, so the rules read
//! the second tree as they would the first. The rules print the `!` (see
//! [`is_arguments`]) and the name (see [`array_name`]) the tree leaves out,
//! and add or drop nothing inside: a trailing comma stays as written, but
//! for that of a `vec!` call inside no other (see [`vec_comma_free`]).
//!
//! Šanû's check reads a macro's contents as tokens, and marks punctuation
//! that touches the punctuation before it as joint. [`joint_changes`] finds
//! the calls whose layout changed that, and [`super::format`] lays the file
//! out again with those calls as written.
//!
//! Every other macro call (in braces, with contents that do not read as
//! expressions, or with a comment inside) keeps its tokens and line breaks,
//! re-indented as a block, as `macro_rules!` does.

use crate::rust::RustKind;
use std::cell::RefCell;
use std::rc::Rc;
use std::collections::{HashMap, HashSet};
use std::ops::Range;

use tree_sitter::{Node, Parser, Point, Tree};

use crate::doc::{self, Doc};
use crate::source::as_written;
use crate::tree;

/// What the rules need to know about the macro calls of the file they lay
/// out.
#[derive(Default, Clone)]
struct Macros {
    /// The calls, by their start in the source, that stay as written.
    keep: HashSet<usize>,
    /// The `!` of each call that lays out as a call, by the start of its
    /// arguments.
    calls: HashMap<usize, Range<usize>>,
    /// The name of each call that lays out as an array, by the start of its
    /// `[`.
    arrays: HashMap<usize, Range<usize>>,
    /// The start of each call laid out that is not inside another.
    outer: Vec<usize>,
    /// The contents of each call laid out, with their brackets, by start.
    contents: Vec<Range<usize>>,
    /// The starts of the closures that sit outside every macro call, in
    /// source order.
    closures: Vec<usize>,
}

thread_local! {
    static MACROS: RefCell<Macros> = RefCell::new(Macros::default());
    /// The last few [`reparse`]s: the source, what each found and the tree
    /// it made, latest last, as each pass of a layout reads the same source
    /// again, and Šanû lays out each side at two widths in turn.
    static REPARSED: RefCell<Vec<(String, Macros, Tree)>> = const { RefCell::new(Vec::new()) };
}

/// A source, the calls kept as written and what [`shadows_vec`] answered.
type Shadows = (String, HashSet<usize>, bool);

thread_local! {
    /// The last answer of [`shadows_vec`] in a layout.
    static SHADOWS: RefCell<Option<Shadows>> = const { RefCell::new(None) };
}

/// How many [`reparse`]s are kept.
const KEPT_REPARSES: usize = 8;

/// Forgets what [`reparse`] found and keeps the calls that start at KEEP
/// as written.
pub(super) fn reset(keep: &HashSet<usize>) {
    MACROS.with(|macros| {
        *macros.borrow_mut() = Macros {
            keep: keep.clone(),
            ..Macros::default()
        };
    });
}

/// The starts of the calls laid out that sit inside no other.
pub(super) fn outer() -> Vec<usize> {
    MACROS.with(|macros| macros.borrow().outer.clone())
}

/// The starts of the closures outside every macro call laid out, in source
/// order.
pub(super) fn closures() -> Vec<usize> {
    MACROS.with(|macros| macros.borrow().closures.clone())
}

/// Whether NODE is the arguments of a macro call that lays out as a call,
/// so that a `!` goes before them.
pub fn is_arguments(node: Node<'_>) -> bool {
    node.rust_kind() == "arguments"
        && MACROS.with(|macros| macros.borrow().calls.contains_key(&node.start_byte()))
}

/// The name before NODE, an array that stands for a macro call with `[]`.
pub fn array_name(node: Node<'_>) -> Option<Range<usize>> {
    if node.rust_kind() != "array_expression" {
        return None;
    }
    MACROS.with(|macros| macros.borrow().arrays.get(&node.start_byte()).cloned())
}

/// Whether NODE is a macro call: as written, or laid out as a call or an
/// array.
pub fn is_macro(node: Node<'_>) -> bool {
    match node.rust_kind() {
        "macro_invocation" => true,
        "call_expression" => tree::field(node, "arguments").is_some_and(is_arguments),
        "array_expression" => array_name(node).is_some(),
        _ => false,
    }
}

/// The name a macro call laid out goes by, with its `!` (`format!`), as
/// rustfmt matches it against its special cases.
pub fn name(node: Node<'_>, source: &str) -> Option<String> {
    match node.rust_kind() {
        "call_expression" if is_macro(node) => {
            let function = tree::field(node, "function")?;
            Some(format!("{}!", &source[function.byte_range()]))
        }
        "array_expression" => array_name(node).map(|name| format!("{}!", &source[name])),
        _ => None,
    }
}

/// Whether NODE sits inside the contents of a macro call laid out.
pub fn inside(node: Node<'_>) -> bool {
    // The node of a call's contents is the only one with their range: the
    // node round it holds the name, and the nodes in it lie inside the
    // brackets or are the brackets.
    let (start, end) = (node.start_byte(), node.end_byte());
    MACROS.with(|macros| {
        let macros = macros.borrow();
        let before = macros.contents.partition_point(|range| range.start <= start);
        macros.contents[..before]
            .iter()
            .any(|range| end <= range.end && (range.start, range.end) != (start, end))
    })
}

/// The width the rules leave out of a token when they measure it: the `!`
/// before a macro call's `(`, the name and `!` before its `[`. Also the
/// text the width counts the space before the token from.
pub fn left_out(token: Node<'_>, parent: Option<Node<'_>>, source: &str) -> Option<(usize, String)> {
    if !matches!(token.rust_kind(), "(" | "[") {
        return None;
    }
    let parent = parent?;
    if parent.start_byte() != token.start_byte() {
        return None;
    }
    match token.rust_kind() {
        "(" if is_arguments(parent) => Some((1, "(".to_string())),
        "[" => {
            let name = array_name(parent)?;
            let text = &source[name];
            Some((text.chars().count() + 1, text.to_string()))
        }
        _ => None,
    }
}

/// Whether NODE, an array that stands for a `vec!` call inside no other
/// macro call, may take or drop its trailing comma as rustfmt's does.
/// Šanû's check allows that edit there (its `Optional::in_tree`), unless
/// the file defines or imports a name that may make `vec` another macro.
pub fn vec_comma_free(node: Node<'_>, source: &str) -> bool {
    let Some(name) = array_name(node) else {
        return false;
    };
    if &source[name] != "vec" || inside(node) {
        return false;
    }
    // The answer is the same for every node of the tree, so a run asks
    // once, and climbs to the root only then.
    // The tree is the source read with the calls laid open that KEEP does
    // not keep, so the answer stays the same for the same two.
    let shadows = || {
        let keep = MACROS.with(|macros| macros.borrow().keep.clone());
        let known = SHADOWS.with(|known| {
            let known = known.borrow();
            let (text, kept, answer) = known.as_ref()?;
            (text == source && *kept == keep).then_some(*answer)
        });
        let answer = known.unwrap_or_else(|| {
            let mut root = node;
            while let Some(parent) = root.parent() {
                root = parent;
            }
            let answer = shadows_vec(root, source);
            SHADOWS.with(|known| *known.borrow_mut() = Some((source.to_string(), keep, answer)));
            answer
        });
        Some(usize::from(answer))
    };
    super::parts::kept_for_tree(1, shadows) == Some(0)
}

/// Whether a macro definition or `use` under ROOT holds the name `vec`, or
/// a `use` holds a `*`, as Šanû's check asks.
fn shadows_vec(root: Node<'_>, source: &str) -> bool {
    let mut found = false;
    tree::visit(root, |node| {
        if found {
            return false;
        }
        let is_use = node.rust_kind() == "use_declaration";
        if is_use || node.rust_kind() == "macro_definition" {
            let mut leaves = Vec::new();
            collect_leaves(node, &mut leaves);
            found = leaves.iter().any(|leaf| {
                matches!(&source[leaf.byte_range()], "vec" | "r#vec") || (is_use && &source[leaf.byte_range()] == "*")
            });
            return false;
        }
        true
    });
    found
}

/// Whether TOKEN, a comma in LIST, stays where it is whatever the layout:
/// inside a macro call laid out, but for one that ends a `vec!` call's
/// list (see [`vec_comma_free`]).
pub fn keeps_comma(token: Node<'_>, list: Option<Node<'_>>, source: &str) -> bool {
    inside(token) && !list.is_some_and(|list| vec_comma_free(list, source))
}

/// A macro call that stays as written: its tokens and line breaks,
/// re-indented as a block.
pub fn as_is(node: Node<'_>) -> Doc<'_> {
    doc::format(move |f| {
        use ruff_formatter::Buffer;
        ruff_formatter::write!(f, [as_written(node)])
    })
}

/// One call the second parse leaves a part out of.
#[derive(Clone)]
struct Cut {
    /// The call, its start and end.
    call: Range<usize>,
    /// What the second parse leaves out.
    left_out: Range<usize>,
    /// Whether the contents are in brackets, `[]`.
    bracket: bool,
    /// The name before the `!`.
    name: Range<usize>,
    /// The contents with their brackets.
    tokens: Range<usize>,
}

/// TREE, the parse of SOURCE, read again with the macro calls whose
/// contents read as expressions laid open: see the module comment. It
/// records what the rules need to know about them.
pub(super) fn reparse(source: &str, tree: Tree) -> Tree {
    let keep = MACROS.with(|macros| macros.borrow().keep.clone());
    let kept = REPARSED.with(|reparsed| {
        let mut reparsed = reparsed.borrow_mut();
        let at = reparsed.iter().position(|(text, found, _)| text == source && found.keep == keep)?;
        let hit = reparsed.remove(at);
        let kept = (hit.1.clone(), hit.2.clone());
        reparsed.push(hit);
        Some(kept)
    });
    if let Some((found, tree)) = kept {
        MACROS.with(|macros| *macros.borrow_mut() = found);
        return tree;
    }
    let tree = reparse_anew(source, tree);
    let found = MACROS.with(|macros| macros.borrow().clone());
    REPARSED.with(|reparsed| {
        let mut reparsed = reparsed.borrow_mut();
        if reparsed.len() == KEPT_REPARSES {
            reparsed.remove(0);
        }
        reparsed.push((source.to_string(), found, tree.clone()));
    });
    tree
}

fn reparse_anew(source: &str, tree: Tree) -> Tree {
    let keep = MACROS.with(|macros| macros.borrow().keep.clone());
    let lines = LineStarts::new(source);
    let mut accepted: Vec<Cut> = Vec::new();
    let mut current = tree;
    let mut outer = Vec::new();
    // The last parse, which the next reads again where its ranges are the
    // same.
    let mut last: Option<Tree> = None;
    // Each round lays open the calls the round before found inside the
    // contents it laid open.
    for round in 0..8 {
        let mut trying: Vec<Cut> = Vec::new();
        candidates(current.root_node(), source, &keep, &mut trying);
        let mut next = None;
        for _ in 0..8 {
            if trying.is_empty() {
                break;
            }
            let mut cuts = accepted.clone();
            cuts.extend(trying.iter().cloned());
            let Some(parsed) = parse_without(source, &cuts, &lines, last.as_ref()) else {
                trying.clear();
                break;
            };
            last = Some(parsed.clone());
            let by_start: HashMap<usize, &Cut> = trying.iter().map(|cut| (cut.call.start, cut)).collect();
            let mut failed = Vec::new();
            if let Err(range) = compare(current.root_node(), parsed.root_node(), &by_start, &mut failed) {
                let inside: Vec<usize> = trying
                    .iter()
                    .filter(|cut| range.start <= cut.call.start && cut.call.end <= range.end)
                    .map(|cut| cut.call.start)
                    .collect();
                if inside.is_empty() {
                    trying.clear();
                } else {
                    failed.extend(inside);
                }
            }
            if failed.is_empty() && !trying.is_empty() {
                next = Some(parsed);
                break;
            }
            trying.retain(|cut| !failed.contains(&cut.call.start));
        }
        let Some(parsed) = next else {
            break;
        };
        if round == 0 {
            outer = trying.iter().map(|cut| cut.call.start).collect();
        }
        accepted.extend(trying);
        current = parsed;
    }
    let mut closures = Vec::new();
    let root = current.root_node();
    MACROS.with(|macros| {
        let mut macros = macros.borrow_mut();
        for cut in &accepted {
            macros.contents.push(cut.tokens.clone());
            if cut.bracket {
                macros.arrays.insert(cut.tokens.start, cut.name.clone());
            } else {
                macros.calls.insert(cut.tokens.start, cut.left_out.clone());
            }
        }
        macros.outer = outer;
        macros.contents.sort_by_key(|range| range.start);
    });
    every_closure(root, &mut closures);
    MACROS.with(|macros| macros.borrow_mut().closures = closures);
    current
}

/// The closures under NODE outside every macro call laid out.
fn every_closure(node: Node<'_>, out: &mut Vec<usize>) {
    if is_arguments(node) || array_name(node).is_some() {
        return;
    }
    if node.rust_kind() == "closure_expression" {
        out.push(node.start_byte());
    }
    for child in tree::children(node) {
        every_closure(child, out);
    }
}

/// The macro calls under NODE that the next round may lay open.
fn candidates(node: Node<'_>, source: &str, keep: &HashSet<usize>, out: &mut Vec<Cut>) {
    if node.rust_kind() == "macro_invocation" {
        if let Some(cut) = candidate(node, source, keep) {
            out.push(cut);
        }
        return;
    }
    for child in tree::children(node) {
        candidates(child, source, keep, out);
    }
}

fn candidate(node: Node<'_>, source: &str, keep: &HashSet<usize>) -> Option<Cut> {
    if keep.contains(&node.start_byte()) || has_comment(node) {
        return None;
    }
    let name = tree::field(node, "macro")?;
    let children = tree::children(node);
    let bang = children.iter().find(|part| part.rust_kind() == "!")?;
    let tokens = *children.last()?;
    if tokens.rust_kind() != "token_tree" {
        return None;
    }
    let bracket = match tokens.child(0)?.rust_kind() {
        "(" => false,
        "[" => true,
        _ => return None,
    };
    // A bracketed call that starts the node it sits in would leave its
    // name outside that node in the second tree, where printing the node as
    // written would lose it.
    if bracket && node.parent().is_none_or(|parent| parent.start_byte() == node.start_byte()) {
        return None;
    }
    let left_out = if bracket {
        node.start_byte()..tokens.start_byte()
    } else {
        bang.byte_range()
    };
    // `name !(…)` would read as something else with the space kept.
    if !bracket && source[name.end_byte()..tokens.start_byte()].trim() != "!" {
        return None;
    }
    Some(Cut {
        call: node.byte_range(),
        left_out,
        bracket,
        name: name.byte_range(),
        tokens: tokens.byte_range(),
    })
}

/// Whether a comment sits anywhere inside NODE.
fn has_comment(node: Node<'_>) -> bool {
    tree::any_below(node, |below| matches!(below.rust_kind(), "line_comment" | "block_comment"))
}

/// Where each line of a source starts, to turn offsets into points.
struct LineStarts(Vec<usize>);

impl LineStarts {
    fn new(source: &str) -> Self {
        let mut starts = vec![0];
        starts.extend(source.match_indices('\n').map(|(at, _)| at + 1));
        LineStarts(starts)
    }

    fn point(&self, offset: usize) -> Point {
        let row = self.0.partition_point(|start| *start <= offset) - 1;
        Point::new(row, offset - self.0[row])
    }
}

/// SOURCE parsed with the parts CUTS name left out.
fn parse_without(source: &str, cuts: &[Cut], lines: &LineStarts, old: Option<&Tree>) -> Option<Tree> {
    let mut gaps: Vec<Range<usize>> = cuts.iter().map(|cut| cut.left_out.clone()).collect();
    gaps.sort_by_key(|gap| gap.start);
    let mut ranges = Vec::with_capacity(gaps.len() + 1);
    let mut at = 0;
    for gap in gaps {
        if gap.start < at {
            return None;
        }
        if at < gap.start {
            ranges.push(range(at, gap.start, lines));
        }
        at = gap.end;
    }
    if at < source.len() {
        ranges.push(range(at, source.len(), lines));
    }
    let mut parser = Parser::new();
    parser.set_language(&tree_sitter_rust_orchard::LANGUAGE.into()).ok()?;
    parser.set_included_ranges(&ranges).ok()?;
    parser.parse(source, old)
}

fn range(start: usize, end: usize, lines: &LineStarts) -> tree_sitter::Range {
    tree_sitter::Range {
        start_byte: start,
        end_byte: end,
        start_point: lines.point(start),
        end_point: lines.point(end),
    }
}

/// Walks BEFORE and AFTER, two parses of one source, side by side. A call
/// in TRYING must stand as a call or an array in AFTER, with no error
/// inside, or it goes in FAILED. Anything else must be the same in both;
/// where it is not, the error is the range in BEFORE that differs.
fn compare(
    before: Node<'_>,
    after: Node<'_>,
    trying: &HashMap<usize, &Cut>,
    failed: &mut Vec<usize>,
) -> Result<(), Range<usize>> {
    compare_at(&mut before.walk(), &mut after.walk(), trying, failed)
}

/// [`compare`] for the nodes at ONE and OTHER, two cursors that walk the
/// trees side by side, and the nodes under them.
fn compare_at(
    one: &mut tree_sitter::TreeCursor<'_>,
    other: &mut tree_sitter::TreeCursor<'_>,
    trying: &HashMap<usize, &Cut>,
    failed: &mut Vec<usize>,
) -> Result<(), Range<usize>> {
    let (before, after) = (one.node(), other.node());
    if before.rust_kind() == "macro_invocation"
        && let Some(cut) = trying.get(&before.start_byte())
    {
        if !stands_in(cut, after) {
            failed.push(cut.call.start);
        }
        return Ok(());
    }
    // A part the parse took over unchanged from the one before is the same
    // (each tree compared is free of errors).
    if before.id() == after.id() && before.byte_range() == after.byte_range() {
        return Ok(());
    }
    if before.rust_kind() != after.rust_kind()
        || before.byte_range() != after.byte_range()
        || before.child_count() != after.child_count()
        || after.is_error()
        || after.is_missing()
    {
        return Err(before.byte_range());
    }
    if one.goto_first_child() {
        other.goto_first_child();
        loop {
            compare_at(one, other, trying, failed)?;
            if !one.goto_next_sibling() {
                break;
            }
            other.goto_next_sibling();
        }
        one.goto_parent();
        other.goto_parent();
    }
    Ok(())
}

/// Whether NODE in the second parse reads CUT's contents as a call or an
/// array, with no error.
fn stands_in(cut: &Cut, node: Node<'_>) -> bool {
    if node.has_error() {
        return false;
    }
    if cut.bracket {
        return node.rust_kind() == "array_expression" && node.byte_range() == cut.tokens;
    }
    node.rust_kind() == "call_expression"
        && node.byte_range() == cut.call
        && tree::field(node, "function").is_some_and(|function| function.byte_range() == cut.name)
        && tree::field(node, "arguments").is_some_and(|arguments| arguments.byte_range() == cut.tokens)
}

/// The starts in SOURCE of the calls in OUTER whose tokens, or which of
/// them touch the punctuation before them, differ in OUTPUT: the calls
/// Šanû's check would refuse. Every call in OUTER when the two do not have
/// the same macro calls.
pub(super) fn joint_changes(source: &str, output: &str, outer: &[usize]) -> Vec<usize> {
    if outer.is_empty() {
        return Vec::new();
    }
    let (Some(one), Ok(after)) = (source_calls(source), tree::parse(&super::SPEC, output)) else {
        return outer.to_vec();
    };
    let mut other = Vec::new();
    every_call(after.root_node(), &mut other);
    if one.len() != other.len() {
        return outer.to_vec();
    }
    let wanted: HashSet<usize> = outer.iter().copied().collect();
    let same = |was: &[(String, bool)], now: Vec<(&str, bool)>| {
        was.len() == now.len() && was.iter().zip(now).all(|((text, joint), (again, joint_again))| text == again && *joint == joint_again)
    };
    one.iter()
        .zip(other)
        .filter(|((start, _), _)| wanted.contains(start))
        .filter(|((_, was), again)| !same(was, tokens(*again, output)))
        .map(|((start, _), _)| *start)
        .collect()
}

/// A macro call's start and its [`tokens`], owned.
type Call = (usize, Vec<(String, bool)>);

/// A source and what [`source_calls`] found in it.
type SourceCalls = (String, Rc<Vec<Call>>);

thread_local! {
    /// The last [`source_calls`].
    static SOURCE_CALLS: RefCell<Option<SourceCalls>> = const { RefCell::new(None) };
}

/// Each macro call of SOURCE as written, by its start, with its
/// [`tokens`]: each pass of a layout asks this of the same source.
fn source_calls(source: &str) -> Option<Rc<Vec<Call>>> {
    let known = SOURCE_CALLS.with(|known| {
        let known = known.borrow();
        let (text, found) = known.as_ref()?;
        (text == source).then(|| found.clone())
    });
    if known.is_some() {
        return known;
    }
    let tree = tree::parse(&super::SPEC, source).ok()?;
    let mut calls = Vec::new();
    every_call(tree.root_node(), &mut calls);
    let found: Rc<Vec<Call>> = Rc::new(
        calls
            .into_iter()
            .map(|call| {
                let owned = tokens(call, source).into_iter().map(|(text, joint)| (text.to_string(), joint)).collect();
                (call.start_byte(), owned)
            })
            .collect(),
    );
    SOURCE_CALLS.with(|known| *known.borrow_mut() = Some((source.to_string(), found.clone())));
    Some(found)
}

fn every_call<'a>(node: Node<'a>, out: &mut Vec<Node<'a>>) {
    tree::visit(node, |node| {
        if node.rust_kind() == "macro_invocation" {
            out.push(node);
            return false;
        }
        true
    });
}

/// The tokens of a macro call's contents, each with whether it is
/// punctuation that touches punctuation before it.
fn tokens<'a>(call: Node<'_>, source: &'a str) -> Vec<(&'a str, bool)> {
    let mut leaves = Vec::new();
    if let Some(contents) = tree::children(call).last() {
        collect_leaves(*contents, &mut leaves);
    }
    let punctuation = |leaf: Node<'_>| {
        let text = &source[leaf.byte_range()];
        !leaf.is_named()
            && !matches!(text, "(" | ")" | "[" | "]" | "{" | "}")
            && text.chars().all(|c| c.is_ascii_punctuation())
    };
    // A `vec!` call's trailing comma may come or go (see
    // [`vec_comma_free`]).
    let vec = tree::children(call).first().is_some_and(|name| &source[name.byte_range()] == "vec")
        && leaves.first().is_some_and(|open| open.rust_kind() == "[");
    if vec && let [.., comma, close] = leaves.as_slice()
        && comma.rust_kind() == ","
        && close.rust_kind() == "]"
    {
        leaves.remove(leaves.len() - 2);
    }
    let mut out = Vec::with_capacity(leaves.len());
    let mut previous: Option<Node<'_>> = None;
    for leaf in leaves {
        let joint = previous.is_some_and(|previous| {
            punctuation(previous) && punctuation(leaf) && previous.end_byte() == leaf.start_byte()
        });
        out.push((&source[leaf.byte_range()], joint));
        previous = Some(leaf);
    }
    out
}

fn collect_leaves<'a>(node: Node<'a>, out: &mut Vec<Node<'a>>) {
    if node.child_count() == 0
        || matches!(
            node.rust_kind(),
            "string_literal" | "raw_string_literal" | "char_literal" | "line_comment" | "block_comment"
        )
    {
        out.push(node);
        return;
    }
    for child in tree::children(node) {
        collect_leaves(child, out);
    }
}
