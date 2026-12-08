//! The rules for Rust, read with the Tree-sitter Rust grammar, after
//! rustfmt's default style at width 100.
//!
//! Each rule builds a [`crate::doc::Doc`] for a node and every child goes
//! through [`crate::node`], so its comments print.
//!
//! - [`literals`]: tokens printed byte for byte: identifiers, keywords,
//!   lifetimes, strings, characters, numbers and booleans.
//! - [`paths`]: paths and generic arguments, in types and in expressions
//!   (`a::b::<T>`, `<T as Trait>::X`).
//! - [`types`]: references, pointers, tuples, arrays, slices, fn pointers,
//!   `impl` and `dyn` bounds.
//! - [`patterns`]: every pattern kind.
//! - [`attributes`]: outer and inner attributes and outer doc comments.
//! - [`uses`]: `use` declarations and their trees.
//! - [`items`]: the file, item bodies and every item but macros.
//! - [`statements`]: blocks, statements, `let`, `if`, loops and `match`.
//! - [`expressions`]: calls, chains, operators, struct literals and
//!   closures.
//! - [`macros`]: macro calls, laid out as calls where their contents read as
//!   expressions, else as written.
//! - [`parts`]: what the rules share: a node's parts, the space between two
//!   tokens, flat widths, bracketed lists and rustfmt's width heuristics.
//!
//! - [`comments`]: where each comment attaches, and which trailing comments
//!   may move above a line too long for the width.
//! - [`narrow`]: below width 100, the passes that break the lines still too
//!   long, and the breaks between tokens after them.
//!
//! Each comment prints with the node it is attached to and keeps its text
//! and line breaks; only the bodies of macro calls that keep their tokens
//! hold comments as written.
//!
//! [`format`] lays a file out: once at width 100 to decide the closures'
//! braces (see [`expressions`]), then at the width asked for, and again with
//! a macro call as written where its layout would change which of its
//! tokens touch (see [`macros`]), or with the trailing comments of lines
//! too long moved above them (see [`comments`]). Below width 100 the indent
//! is 2, and the lines still too long break further (see [`narrow`]): when
//! that breaks a line printed as written, the output is laid out again
//! until it settles, so a second pass gives the same bytes.

mod attributes;
mod comments;
mod expressions;
mod items;
mod literals;
mod macros;
mod narrow;
mod parts;
mod paths;
mod patterns;
mod statements;
mod stub;
mod types;
mod uses;
pub mod width;

use std::collections::{HashMap, HashSet};

use ruff_formatter::prelude::token;
use ruff_formatter::{Buffer, FormatResult, IndentStyle, write};
use tree_sitter::Node;

use crate::comments::CommentSpec;
use crate::doc::Doc;
use crate::{Formatter, Refusal, Spec, tree};

/// A node's kind, from a table of the Rust grammar's names made once:
/// Tree-sitter's own `kind` measures the name and checks its bytes on
/// every call, and the rules ask a node's kind often.
pub(crate) trait RustKind {
    fn rust_kind(&self) -> &'static str;
}

impl RustKind for Node<'_> {
    fn rust_kind(&self) -> &'static str {
        static KINDS: std::sync::OnceLock<Vec<&'static str>> = std::sync::OnceLock::new();
        let id = self.kind_id();
        let kinds = KINDS.get_or_init(|| {
            let language = (SPEC.grammar)();
            (0..language.node_kind_count())
                .map(|id| language.node_kind_for_id(id as u16).unwrap_or(""))
                .collect()
        });
        let kind = match kinds.get(usize::from(id)) {
            Some(kind) => *kind,
            None => self.language().node_kind_for_id(id).unwrap_or(""),
        };
        debug_assert_eq!(kind, self.kind());
        kind
    }
}

/// Lays out SOURCE at WIDTH: see the module comment.
pub fn format(source: &str, width: u16) -> Result<String, Refusal> {
    let source = source.strip_prefix('\u{feff}').unwrap_or(source);
    let source = crate::normalise_line_endings(source);
    // rustfmt gives a file of nothing but white space one line break.
    let out = settle(&source, width).map(|out| if out.is_empty() { "\n".to_string() } else { out });
    narrow::stop();
    comments::set_moved(&HashSet::new());
    comments::set_held(&HashSet::new());
    out
}

/// The most passes that break more at a narrow width (see [`narrow`]).
pub(crate) const NARROW_PASSES: usize = 3;

/// How many times [`settle`] lays out its own output again.
const SETTLE_ROUNDS: usize = 4;

/// SOURCE laid out at WIDTH, as [`format_rounds`] lays it out, in a form
/// that laying it out again gives back. Breaking a line printed as written,
/// or beside a block comment (see [`narrow::reflow`]), changes what the next
/// pass reads, so then the layout is laid out again until it gives back
/// what it reads; when it does not, such lines stay as they are.
fn settle(source: &str, width: u16) -> Result<String, Refusal> {
    narrow::take_broken();
    let (mut out, touched) = format_rounds(source, width, true)?;
    let mut broken = narrow::take_broken();
    let mut rounds = 0;
    if touched {
        loop {
            if rounds == SETTLE_ROUNDS {
                let out = format_rounds(source, width, false).map(|(out, _)| out);
                BROKEN.with(|count| count.set(narrow::take_broken()));
                return out;
            }
            let (again, _) = format_rounds(&out, width, true)?;
            let again_broken = narrow::take_broken();
            if again == out {
                break;
            }
            (out, broken) = (again, again_broken);
            rounds += 1;
        }
    }
    BROKEN.with(|count| count.set(broken));
    Ok(out)
}

thread_local! {
    /// See [`token_breaks`].
    static BROKEN: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// How many lines of the last layout on this thread broke between their
/// tokens, the last resort below width 100 (see [`narrow`]).
pub fn token_breaks() -> usize {
    BROKEN.with(std::cell::Cell::get)
}

/// SOURCE laid out at WIDTH; below width 100, lines still too long break
/// between their tokens, those printed as written too when WRITTEN (see
/// [`narrow::reflow`]). Also whether such a line broke.
fn format_rounds(source: &str, width: u16, written: bool) -> Result<(String, bool), Refusal> {
    let mut keep = HashSet::new();
    let mut moved = HashSet::new();
    let mut stuck = HashSet::new();
    let mut held = HashSet::new();
    let mut forced = HashSet::new();
    let mut passes = 0;
    let mut wide = None;
    comments::set_held(&held);
    // Each round keeps as written the macro calls whose layout changed
    // which tokens touch, and moves the comments that trail lines too
    // long above them. A call kept so cannot change, and a comment that
    // moves stays moved unless it would not land on a line of its own, so
    // the rounds end. At a narrow width, the rounds then force the nodes
    // that lines still too long choose (see [`narrow`]); a node forced
    // stays forced, and the passes are counted.
    loop {
        comments::set_moved(&moved);
        let (out, mapped) = format_keeping(source, width, &keep, (&moved, &held), &forced, &mut wide)?;
        let changed = macros::joint_changes(source, &out, &macros::outer());
        let before = keep.len();
        keep.extend(changed);
        if keep.len() != before {
            continue;
        }
        let comments::Moves { more, lost, held: hold } = comments::moves(source, &out, width, &moved);
        let before = held.len();
        held.extend(hold);
        if held.len() != before {
            comments::set_held(&held);
            continue;
        }
        if !lost.is_empty() {
            for start in lost {
                moved.remove(&start);
                stuck.insert(start);
            }
            continue;
        }
        let before = moved.len();
        moved.extend(more.into_iter().filter(|start| !stuck.contains(start)));
        if moved.len() != before {
            continue;
        }
        let Some(mapped) = mapped.filter(|_| width < 100) else {
            return Ok((out, false));
        };
        let more = if passes < NARROW_PASSES { narrow::choose(&out, width, &mapped) } else { HashSet::new() };
        if more.is_empty() {
            return Ok(narrow::reflow(&out, width, &mapped, written));
        }
        forced.extend(more);
        passes += 1;
    }
}

/// SOURCE laid out at WIDTH, the macro calls that start at KEEP as written
/// and the nodes in FORCED forced to break (see [`narrow`]), with the tree
/// and token map of the pass at WIDTH. WIDE keeps the layout at width 100
/// that decides the closures' braces, with the KEEP it was made with;
/// MOVED and HELD are the comments moved and held (see [`comments`]).
fn format_keeping(
    source: &str,
    width: u16,
    keep: &HashSet<usize>,
    (moved, held): (&HashSet<usize>, &HashSet<usize>),
    forced: &HashSet<narrow::Key>,
    wide: &mut Option<(HashSet<usize>, std::sync::Arc<WideMade>)>,
) -> Result<(String, Option<crate::Mapped>), Refusal> {
    let run = |width: u16| {
        macros::reset(keep);
        parts::forget_run(true);
        expressions::forget_marks();
        narrow::start(width < 100, forced);
        let mapping = crate::source::map_tokens(width < 100);
        let out = crate::format_mapped(&SPEC, source, width, indent_at(width), &macros::reparse);
        crate::source::map_tokens(mapping);
        parts::forget_run(false);
        narrow::pause();
        out
    };
    expressions::discover();
    // Closures need a `|`.
    if !source.contains('|') {
        return run(width);
    }
    if wide.as_ref().is_none_or(|(made_with, _)| made_with != keep) {
        let found = wide_layout(source, keep, moved, held, || {
            let (out, _) = run(100)?;
            let (closures, offered) = (macros::closures(), expressions::offered());
            let chosen = if offered { braces_chosen(&closures, &out) } else { HashMap::new() };
            Ok(WideMade { out, offered, chosen })
        })?;
        *wide = Some((keep.clone(), found));
    }
    let Some((_, found)) = wide.as_ref() else {
        return run(width);
    };
    if !found.offered {
        return if width == 100 { Ok((found.out.clone(), None)) } else { run(width) };
    }
    // Each pass of a layout reads the same layout at width 100.
    expressions::fix(found.chosen.clone());
    let out = run(width);
    expressions::discover();
    out
}

/// What the layout at width 100 decides: its text, whether it offered a
/// closure with braces and without, and whether each such closure, by its
/// start, has braces there (see [`braces_chosen`]).
struct WideMade {
    out: String,
    offered: bool,
    chosen: HashMap<usize, bool>,
}

/// A layout at width 100 kept: the source, the macro calls kept as written,
/// the comments moved and held, and what it decides, once made.
struct Wide {
    text: String,
    keep: HashSet<usize>,
    moved: HashSet<usize>,
    held: HashSet<usize>,
    made: std::sync::Mutex<Option<std::sync::Arc<WideMade>>>,
}

/// How many layouts at width 100 [`wide_layout`] keeps.
const KEPT_WIDE: usize = 8;

/// The last few layouts at width 100, latest last. Šanû lays out each side
/// of a diff at two widths on two threads, and both read the same one.
static WIDE: std::sync::Mutex<Vec<std::sync::Arc<Wide>>> = std::sync::Mutex::new(Vec::new());

/// The layout at width 100 of SOURCE with the macro calls at KEEP as
/// written and the comments MOVED and HELD, as MAKE makes it, made once:
/// the layout at 100 is the same for every width asked for. A thread that
/// asks while another makes it waits for that one. A refusal is not kept.
fn wide_layout(
    source: &str,
    keep: &HashSet<usize>,
    moved: &HashSet<usize>,
    held: &HashSet<usize>,
    make: impl FnOnce() -> Result<WideMade, Refusal>,
) -> Result<std::sync::Arc<WideMade>, Refusal> {
    use std::sync::{Arc, PoisonError};
    let found = {
        let mut kept = WIDE.lock().unwrap_or_else(PoisonError::into_inner);
        let at = kept.iter().position(|wide| {
            wide.text == source && wide.keep == *keep && wide.moved == *moved && wide.held == *held
        });
        let found = match at {
            Some(at) => kept.remove(at),
            None => Arc::new(Wide {
                text: source.to_string(),
                keep: keep.clone(),
                moved: moved.clone(),
                held: held.clone(),
                made: std::sync::Mutex::new(None),
            }),
        };
        if kept.len() == KEPT_WIDE {
            kept.remove(0);
        }
        kept.push(Arc::clone(&found));
        found
    };
    let mut made = found.made.lock().unwrap_or_else(PoisonError::into_inner);
    match &*made {
        Some(made) => Ok(Arc::clone(made)),
        None => Ok(Arc::clone(made.insert(Arc::new(make()?)))),
    }
}

/// The indent of one level at WIDTH: rustfmt's 4 at width 100 and above,
/// 2 below, where the room is short.
pub fn indent_at(width: u16) -> u8 {
    if width < 100 { 2 } else { SPEC.indent_width }
}

/// Whether each closure, by its start in CLOSURES, has braces round its
/// body in WIDE, the same source laid out at width 100: the closures
/// outside macro calls, in source order, are the same in both. Nothing
/// when they are not.
fn braces_chosen(closures: &[usize], wide: &str) -> HashMap<usize, bool> {
    let Ok(parsed) = tree::parse(&SPEC, wide) else {
        return HashMap::new();
    };
    let mut found = Vec::new();
    tree::visit(parsed.root_node(), |node| {
        if node.rust_kind() == "closure_expression" {
            found.push(node);
        }
        true
    });
    if found.len() != closures.len() {
        return HashMap::new();
    }
    closures
        .iter()
        .zip(found)
        .map(|(start, closure)| {
            let braced = tree::field(closure, "body").is_some_and(|body| body.rust_kind() == "block");
            (*start, braced)
        })
        .collect()
}

/// How many nodes of each kind printed through the stub on this thread since
/// the last call: a test reads it to show what the rules do not claim yet.
pub fn stub_counts() -> std::collections::BTreeMap<String, usize> {
    stub::take_counts()
}

pub static SPEC: Spec = Spec {
    name: "Rust",
    grammar: || tree_sitter_rust_orchard::LANGUAGE.into(),
    indent_style: IndentStyle::Space,
    indent_width: 4,
    rules: format_node,
    keep_inside,
    comments: COMMENTS,
    leave_alone: |_| false,
};

/// Rust's comments, with no off switches. A block comment's later lines
/// move with its first, as Šanû's check compares each line without its
/// indent; one at the end of a line stays there (see
/// [`CommentSpec::suffix_block`]); and a comment keeps every byte of its
/// text, spaces at its end too, which the check compares.
pub const COMMENTS: CommentSpec = CommentSpec {
    place: comments::place,
    reindent_block: true,
    suffix_block: true,
    keep_trailing_space: true,
    counts: comments::held,
    ..CommentSpec::kinds(&["line_comment", "block_comment"])
};

fn keep_inside(kind: &str) -> bool {
    matches!(
        kind,
        "line_comment"
            | "block_comment"
            | "string_literal"
            | "raw_string_literal"
            | "char_literal"
    )
}

/// A rule: the document for a node, or `None` when the rule does not claim
/// it.
type DocRule = for<'a> fn(Node<'a>, &mut Formatter<'_, '_, 'a>) -> Option<Doc<'a>>;

/// The rule modules in the order they are asked.
const RULES: &[DocRule] = &[
    literals::doc,
    paths::doc,
    types::doc,
    patterns::doc,
    attributes::doc,
    uses::doc,
    items::doc,
    statements::doc,
    expressions::doc,
];

fn format_node<'a>(node: Node<'a>, f: &mut Formatter<'_, '_, 'a>) -> FormatResult<()> {
    let saved = narrow::enter(node);
    let result = format_own(node, f);
    narrow::leave(node, saved);
    result
}

fn format_own<'a>(node: Node<'a>, f: &mut Formatter<'_, '_, 'a>) -> FormatResult<()> {
    // What the second parse leaves out of a macro call laid out (see
    // [`macros`]).
    if macros::is_arguments(node) {
        write!(f, [token("!")])?;
    } else if let Some(name) = macros::array_name(node) {
        write!(f, [crate::source::token_range(name), token("!")])?;
    }
    let comments = f.context().comments().clone();
    // A token: a name, a literal, punctuation.
    if literals::is_token(node.rust_kind()) || (node.child_count() == 0 && !comments.is_comment(node)) {
        return write!(f, [crate::source::token(node)]);
    }
    if let Some(doc) = items::container(node, f) {
        return write!(f, [doc]);
    }
    if let Some(doc) = statements::container(node, f) {
        return write!(f, [doc]);
    }
    for rule in RULES {
        if let Some(doc) = rule(node, f) {
            return write!(f, [doc]);
        }
    }
    stub::format(node, f)
}
