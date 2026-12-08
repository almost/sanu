//! What the Rust rules share: a node's parts, the space rustfmt puts between
//! two tokens, the width a node takes on one line, bracketed lists and
//! rustfmt's width heuristics.

use crate::rust::RustKind;
use ruff_formatter::{Buffer, FormatContext, write};
use tree_sitter::Node;

use crate::comments::{Comments, dangling_comments};
use crate::doc::{self, Doc};
use crate::shared::separated;
use crate::{Formatter, tree};

/// Whether a comment sits among NODE's own children.
pub fn has_comment(node: Node<'_>, comments: &Comments<'_>) -> bool {
    let mut cursor = node.walk();
    node.children(&mut cursor).any(|child| comments.is_comment(child))
}

/// A part of a node: a named child, keyword or punctuation, through
/// [`crate::node`], so that a comment attached to a token prints too.
pub fn part(node: Node<'_>) -> Doc<'_> {
    doc::child(node)
}

/// NODE's children one after another, with a space between two where
/// rustfmt puts one (see [`space_between`]), and the comments among them
/// with the parts they are attached to. `None` when an attribute sits among
/// them, which the item rules will place.
pub fn spaced<'a>(node: Node<'a>, f: &Formatter<'_, '_, 'a>) -> Option<Doc<'a>> {
    joined(&children(node), f)
}

/// PARTS, siblings in source order, as [`spaced`] joins a node's children.
pub fn joined<'a>(parts: &[Node<'a>], f: &Formatter<'_, '_, 'a>) -> Option<Doc<'a>> {
    let context = f.context();
    let mut docs = Vec::with_capacity(parts.len() * 2);
    let mut previous: Option<Node<'a>> = None;
    for &current in parts {
        if matches!(current.rust_kind(), "attributes" | "attribute_item") {
            return None;
        }
        // A comment prints with the part it is attached to.
        if is_comment(current) {
            continue;
        }
        if let Some(previous) = previous {
            let gap = previous.end_byte() < current.start_byte();
            if space_between(context.text(previous), context.text(current), gap) {
                docs.push(" ".into());
            }
        }
        docs.push(part(current));
        previous = Some(current);
    }
    Some(doc::concat(docs))
}

/// Whether rustfmt puts a space between a part whose text is PREVIOUS and
/// the part after it, NEXT. GAP says whether the source has white space
/// between them; where joining the two would make one longer token of them
/// (`& &x`, `1. ..`), a space the source has stays.
pub fn space_between(previous: &str, next: &str, gap: bool) -> bool {
    let (Some(last), Some(first)) = (previous.chars().last(), next.chars().next()) else {
        return false;
    };
    // Spaced on both sides: `x @ p`, `-> T`, `N = T`, `A | B`, `A + B`.
    let spaced = |text: &str| matches!(text, "@" | "->" | "=" | "=>" | "|" | "+");
    if spaced(previous) || spaced(next) {
        return true;
    }
    if matches!(previous, "," | ";" | ":") || matches!(previous, "{") {
        return true;
    }
    if matches!(next, "," | ";" | ":") {
        return false;
    }
    if matches!(next, "{" | "}") {
        return true;
    }
    // The tick of a label or lifetime the tree splits: `'a`.
    if previous == "'" {
        return false;
    }
    // `} else`, as after a word or a `>`.
    if (is_word(last) || matches!(last, '>' | '}')) && is_word(first) {
        return true;
    }
    // `&mut (a, b)`, `*const [u8]`, `&'a &T`, `dyn !`: a keyword or a
    // lifetime keeps its space before punctuation, as a name does not
    // (`Some(x)`, `fn(u8)`).
    let lifetime = previous.starts_with('\'') && !previous.ends_with('\'');
    let keyword = matches!(previous, "mut" | "const" | "ref" | "box" | "dyn" | "impl" | "unsafe");
    // `*mut ::std::T`, `pub(in ::a)`: a path from the root after a keyword.
    if (keyword || matches!(previous, "in" | "as")) && next.starts_with("::") {
        return true;
    }
    if (lifetime || keyword) && !matches!(first, ',' | ';' | ':' | '>' | ')' | ']') {
        return true;
    }
    gap && would_merge(last, first) && !(last == '>' && first == '>')
}

/// Whether C can be part of a word-like token: an identifier, keyword,
/// number, lifetime, character or string.
fn is_word(c: char) -> bool {
    c.is_alphanumeric() || matches!(c, '_' | '\'' | '"' | '#')
}

/// Whether punctuation ending in LAST, followed right away by punctuation
/// starting with FIRST, would read as one longer token.
fn would_merge(last: char, first: char) -> bool {
    matches!(
        (last, first),
        ('&', '&' | '=')
            | ('|', '|' | '=')
            | ('<', '<' | '=' | '-')
            | ('>', '>' | '=')
            | ('=', '=' | '>')
            | ('!', '=')
            | ('-', '>' | '=')
            | ('.', '.')
            | (':', ':')
            | ('+' | '*' | '^' | '%', '=')
            | ('/', '/' | '*' | '=')
            | ('*', '/')
    )
}

/// The node kinds that [`flat_width`] measures whole.
fn is_atom(kind: &str) -> bool {
    matches!(
        kind,
        "string_literal" | "raw_string_literal" | "char_literal" | "lifetime"
    )
}

/// How wide NODE is on one line once laid out flat, spaced as
/// [`space_between`] spaces it; `None` when it spans lines or holds a
/// comment, as rustfmt then never puts it on one line.
pub fn flat_width(node: Node<'_>, source: &str, comments: &Comments<'_>) -> Option<usize> {
    flat_width_of(&[node], source, comments)
}

/// [`flat_width`] for NODES, siblings in source order, on one line.
pub fn flat_width_of(nodes: &[Node<'_>], source: &str, comments: &Comments<'_>) -> Option<usize> {
    if nodes.iter().any(|node| source[node.byte_range()].contains('\n')) {
        return None;
    }
    token_width(nodes, source, comments)
}

/// How wide NODES, siblings in source order, would be on one line, whatever
/// their source layout: `None` only when they hold a comment or a token that
/// spans lines (a string), so the answer is the same on every pass.
pub fn token_width(nodes: &[Node<'_>], source: &str, comments: &Comments<'_>) -> Option<usize> {
    width_of_tokens(nodes, source, comments, false)
}

/// [`token_width`] with the comments inside left out, for a rule that
/// breaks round them itself.
pub fn code_width(nodes: &[Node<'_>], source: &str, comments: &Comments<'_>) -> Option<usize> {
    width_of_tokens(nodes, source, comments, true)
}

fn width_of_tokens(
    nodes: &[Node<'_>],
    source: &str,
    comments: &Comments<'_>,
    skip_comments: bool,
) -> Option<usize> {
    // Rules measure the same node many times over, and each measure walks
    // its tokens, so the width of one node is kept for the run.
    if let ([node], true) = (nodes, running()) {
        let key = (node.id(), skip_comments);
        if let Some(width) = WIDTHS.with(|widths| widths.borrow().get(&key).copied()) {
            return width;
        }
        let width = measure_tokens(nodes, source, comments, skip_comments);
        WIDTHS.with(|widths| widths.borrow_mut().insert(key, width));
        return width;
    }
    measure_tokens(nodes, source, comments, skip_comments)
}

fn measure_tokens(
    nodes: &[Node<'_>],
    source: &str,
    comments: &Comments<'_>,
    skip_comments: bool,
) -> Option<usize> {
    let mut tokens = Vec::new();
    for &node in nodes {
        collect_tokens(node, comments, skip_comments, &mut tokens)?;
    }
    if tokens.iter().any(|(token, ..)| source[token.byte_range()].contains('\n')) {
        return None;
    }
    // A comma before a closing bracket goes when the list is on one line,
    // but for a tuple of one.
    let ends_list = |index: usize| {
        let (comma, parent, _) = tokens[index];
        comma.rust_kind() == ","
            && tokens.get(index + 1).is_some_and(|(next, next_parent, _)| {
                matches!(next.rust_kind(), ")" | "]" | "}" | ">") && *next_parent == parent
            })
            && !super::macros::keeps_comma(comma, parent, source)
            && parent.is_none_or(|list| {
                let items = tree::children(list)
                    .into_iter()
                    .filter(|item| {
                        !matches!(item.rust_kind(), "," | "(" | ")") && !comments.is_comment(*item)
                    })
                    .count();
                !list.rust_kind().starts_with("tuple") || items > 1
            })
    };
    let tokens: Vec<Tok<'_>> = (0..tokens.len())
        .filter(|&index| !ends_list(index))
        .map(|index| tokens[index])
        .collect();
    let mut width = 0;
    let mut previous: Option<Tok<'_>> = None;
    for (token, parent, infix) in tokens {
        let text = &source[token.byte_range()];
        // A macro call's `!` or name, which the tree leaves out: the space
        // before the token counts from what prints first.
        let (lead, own) = match super::macros::left_out(token, parent, source) {
            Some((extra, lead)) => (std::borrow::Cow::Owned(lead), extra + text.chars().count()),
            None => (std::borrow::Cow::Borrowed(text), text.chars().count()),
        };
        let current = lead.as_ref();
        if let Some((previous, previous_parent, previous_infix)) = previous {
            let gap = previous.end_byte() < token.start_byte();
            let spaced = previous_infix || infix;
            // A closure's `|x|` holds no space inside its bars.
            let bar = |token: Node<'_>, parent: Option<Node<'_>>| {
                token.rust_kind() == "|" && parent.is_some_and(|parent| parent.rust_kind() == "closure_parameters")
            };
            let inside_bars = (bar(previous, previous_parent) && previous.prev_sibling().is_none())
                || (bar(token, parent) && token.next_sibling().is_none());
            // An opening bar spaces as an opening bracket would: `(|x|`,
            // `move |x|`, `= |x|`.
            let opening = bar(token, parent) && token.prev_sibling().is_none();
            let next = if opening { "(" } else { current };
            width += usize::from(
                !inside_bars
                    && ((spaced && !opening)
                        || space_between(&source[previous.byte_range()], next, gap)),
            );
        }
        width += own;
        previous = Some((token, parent, infix));
    }
    Some(width)
}

/// Whether TOKEN is the operator of a binary expression or an assignment,
/// which rustfmt spaces on both sides: `a > b`, `x += 1`.
fn is_infix(token: Node<'_>, parent: Node<'_>) -> bool {
    !token.is_named()
        && matches!(
            parent.rust_kind(),
            "binary_expression" | "assignment_expression" | "compound_assignment_expr"
        )
        && tree::field(parent, "operator").is_none_or(|operator| operator == token)
        && (parent.rust_kind() != "assignment_expression" || token.rust_kind() == "=")
}

/// A token, its parent and whether it is an infix operator (see [`is_infix`]).
type Tok<'a> = (Node<'a>, Option<Node<'a>>, bool);

fn collect_tokens<'a>(
    node: Node<'a>,
    comments: &Comments<'a>,
    skip_comments: bool,
    out: &mut Vec<Tok<'a>>,
) -> Option<()> {
    if comments.is_comment(node) {
        return skip_comments.then_some(());
    }
    if node.child_count() == 0 || is_atom(node.rust_kind()) {
        let parent = comments.parent(node);
        let infix = parent.is_some_and(|parent| is_infix(node, parent));
        out.push((node, parent, infix));
        return Some(());
    }
    collect_children(node, comments, skip_comments, out)
}

/// [`collect_tokens`] for NODE's children, which knows each token's parent
/// without asking the tree, as asking costs a walk from the root.
fn collect_children<'a>(
    node: Node<'a>,
    comments: &Comments<'_>,
    skip_comments: bool,
    out: &mut Vec<Tok<'a>>,
) -> Option<()> {
    // A closure's body whose braces come off: its named children, but
    // for comments.
    let named_only = super::expressions::drops_braces(node);
    let mut cursor = node.walk();
    let mut more = cursor.goto_first_child();
    while more {
        let child = cursor.node();
        more = cursor.goto_next_sibling();
        if named_only && (!child.is_named() || is_comment(child)) {
            continue;
        }
        if comments.is_comment(child) {
            if skip_comments {
                continue;
            }
            return None;
        }
        if child.child_count() == 0 || is_atom(child.rust_kind()) {
            out.push((child, Some(node), is_infix(child, node)));
        } else {
            collect_children(child, comments, skip_comments, out)?;
        }
    }
    Some(())
}

thread_local! {
    /// [`depth`] by node, for the run under way (see [`forget_run`]).
    static DEPTHS: std::cell::RefCell<tree::IdMap<usize, usize>> =
        std::cell::RefCell::new(tree::IdMap::default());
    /// [`width_of_tokens`] of one node, by the node and whether comments
    /// were left out, for the run under way.
    static RUNNING: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    static WIDTHS: std::cell::RefCell<tree::IdMap<(usize, bool), Option<usize>>> =
        std::cell::RefCell::new(tree::IdMap::default());
    /// Answers about one node kept for the run under way, by what was asked
    /// (see [`kept`]) and the node.
    static KEPT: std::cell::RefCell<tree::IdMap<(u8, usize), Option<usize>>> =
        std::cell::RefCell::new(tree::IdMap::default());
}

/// The answer to question WHAT about NODE, as ASK gives it, asked once a
/// run: rules ask the same of a node many times, and some answers walk all
/// of the node.
pub fn kept<'a>(what: u8, node: Node<'a>, ask: impl FnOnce() -> Option<usize>) -> Option<usize> {
    if !running() {
        return ask();
    }
    let key = (what, node.id());
    if let Some(answer) = KEPT.with(|kept| kept.borrow().get(&key).copied()) {
        return answer;
    }
    let answer = ask();
    KEPT.with(|kept| kept.borrow_mut().insert(key, answer));
    answer
}

/// The answer to question WHAT about the whole tree, as ASK gives it, asked
/// once a run (see [`kept`]).
pub fn kept_for_tree(what: u8, ask: impl FnOnce() -> Option<usize>) -> Option<usize> {
    if !running() {
        return ask();
    }
    // No node has the largest id.
    let key = (what, usize::MAX);
    if let Some(answer) = KEPT.with(|kept| kept.borrow().get(&key).copied()) {
        return answer;
    }
    let answer = ask();
    KEPT.with(|kept| kept.borrow_mut().insert(key, answer));
    answer
}

/// Forgets the depths and widths found, and keeps them from now on only
/// when RUNNING: a run reads its own tree, and may decide the closures'
/// braces anew.
pub fn forget_run(running: bool) {
    RUNNING.with(|flag| flag.set(running));
    DEPTHS.with(|depths| depths.borrow_mut().clear());
    WIDTHS.with(|widths| widths.borrow_mut().clear());
    KEPT.with(|kept| kept.borrow_mut().clear());
    super::expressions::forget_summaries();
}

pub(crate) fn running() -> bool {
    RUNNING.with(std::cell::Cell::get)
}

/// The indent of a line inside NODE's braces, counted in levels: how many
/// braced bodies hold NODE.
pub fn depth<'a>(node: Node<'a>, comments: &Comments<'a>) -> usize {
    // Asking the tree for a node's parent costs a walk from the root, so the
    // comments' map of parents answers, and the depth of each node on the
    // way up is kept.
    let keep = running();
    if keep && let Some(depth) = DEPTHS.with(|depths| depths.borrow().get(&node.id()).copied()) {
        return depth;
    }
    let Some(parent) = comments.parent(node) else {
        return 0;
    };
    let mut depth = depth(parent, comments);
    if matches!(
        parent.rust_kind(),
        "declaration_list" | "block" | "enum_variant_list" | "field_declaration_list" | "match_block"
    ) && !super::expressions::drops_braces(parent)
    {
        depth += 1;
    }
    if parent.rust_kind() == "closure_expression" && super::expressions::adds_braces(parent) {
        depth += 1;
    }
    if keep {
        DEPTHS.with(|depths| depths.borrow_mut().insert(node.id(), depth));
    }
    depth
}

/// The width of ITEMS on one line, joined by `, `.
pub fn flat_list_width(items: &[Node<'_>], source: &str, comments: &Comments<'_>) -> Option<usize> {
    let mut width = 2 * items.len().saturating_sub(1);
    for &item in items {
        width += flat_width(item, source, comments)?;
    }
    Some(width)
}

/// One of rustfmt's width heuristics, BASE at width 100, scaled up as rustfmt
/// scales it for wider lines (never down).
pub fn heuristic(f: &Formatter<'_, '_, '_>, base: usize) -> usize {
    let width = f.context().options().line_width.value() as f32;
    let ratio = if width > 100.0 {
        (width / 100.0 * 10.0).round() / 10.0
    } else {
        1.0
    };
    (base as f32 * ratio).round() as usize
}

/// The `struct_lit_width` heuristic: how wide the fields of a struct literal
/// or pattern may be on one line.
pub fn struct_lit_width(f: &Formatter<'_, '_, '_>) -> usize {
    heuristic(f, 18)
}

/// The `array_width` heuristic: how wide the items of an array or slice may
/// be on one line.
pub fn array_width(f: &Formatter<'_, '_, '_>) -> usize {
    heuristic(f, 60)
}

/// The items of NODE's list between its first OPEN and its last CLOSE token,
/// split at the commas, and whether a comma ends the list. Comments are left
/// out: they print with the items they are attached to.
pub fn items_between<'a>(node: Node<'a>, open: &str, close: &str) -> (Vec<Vec<Node<'a>>>, bool) {
    let children = tree::children(node);
    let start = children
        .iter()
        .position(|child| !child.is_named() && child.rust_kind() == open)
        .map_or(0, |at| at + 1);
    let end = children
        .iter()
        .rposition(|child| !child.is_named() && child.rust_kind() == close)
        .unwrap_or(children.len());
    let mut items: Vec<Vec<Node<'a>>> = Vec::new();
    let mut current = Vec::new();
    let mut trailing = false;
    for &child in children.get(start..end).unwrap_or_default() {
        if is_comment(child) {
            continue;
        }
        if !child.is_named() && child.rust_kind() == "," {
            trailing = true;
            if !current.is_empty() {
                items.push(std::mem::take(&mut current));
            }
        } else {
            trailing = false;
            current.push(child);
        }
    }
    if !current.is_empty() {
        items.push(current);
    }
    (items, trailing)
}

/// One list item: its node, or its loose parts joined as [`joined`] joins
/// them (`Item` and `: Display` in `Iterator<Item: Display>`).
pub fn item<'a>(parts: &[Node<'a>], f: &Formatter<'_, '_, 'a>) -> Option<Doc<'a>> {
    match parts {
        [only] => Some(part(*only)),
        _ => joined(parts, f),
    }
}

/// How a bracketed list lays out.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Layout {
    /// On one line if it fits, else one item to a line.
    Fit,
    /// One item to a line whatever its width.
    Vertical,
}

/// OPEN, ITEMS separated by commas, CLOSE: on one line, or broken with one
/// item to a line, indented, and a comma after the last when TRAILING (as
/// rustfmt adds one to a vertical list, unless its last item may not take
/// one). LIST is the node whose children the items are: a comment after its
/// last item keeps the last comma as written (see [`kept_comma`]), and with
/// no items its comments go between the brackets.
pub fn bracketed<'a>(
    list: Node<'a>,
    open: &'static str,
    close: &'static str,
    items: Vec<Doc<'a>>,
    trailing: bool,
    layout: Layout,
) -> Doc<'a> {
    if items.is_empty() {
        return empty_list(list, open, close);
    }
    let kept = kept_comma(list).filter(|_| trailing);
    let contents = vec![
        open.into(),
        after_opening(list),
        doc::indent(vec![
            doc::soft_line(),
            separated(items, doc::line(), trailing && kept.is_none()),
            if kept == Some(true) { ",".into() } else { Doc::Null },
        ]),
        doc::soft_line(),
        close.into(),
    ];
    match layout {
        Layout::Fit => doc::group(contents),
        Layout::Vertical => doc::expanded_group(contents),
    }
}

/// The comments at the end of the line of LIST's opening bracket, which
/// stay there (see [`super::comments`]).
pub fn after_opening(list: Node<'_>) -> Doc<'_> {
    doc::format(move |f| write!(f, [dangling_comments(list).same_line()]))
}

/// OPEN and CLOSE round LIST's comments, if it has any: `(/* none */)`.
pub fn empty_list<'a>(list: Node<'a>, open: &'static str, close: &'static str) -> Doc<'a> {
    doc::concat(vec![
        open.into(),
        doc::format(move |f| write!(f, [dangling_comments(list).soft_block_indent()])),
        close.into(),
    ])
}

/// SIGN (an `=` and what comes before it) and VALUE after it: on the next
/// line, indented, when NEXT_LINE, else after a space. A comment before
/// VALUE puts it on the next line, the comment staying after SIGN when it
/// was on SIGN's line.
pub fn after_sign<'a>(sign: Doc<'a>, value: Node<'a>, next_line: bool) -> Doc<'a> {
    doc::format(move |f| {
        let comments = f.context().comments().clone();
        let leading = leading_at_start(value, &comments);
        // A block comment inside the line stays there: `= /* why */ value`.
        let inline = leading
            .iter()
            .all(|comment| comment.position == crate::comments::Position::InLine);
        let first = leading.first().copied().filter(|_| !inline);
        let gap = match first {
            Some(comment) if comment.lines_before == 0 => " ".into(),
            Some(_) => doc::hard_line(),
            None if next_line => doc::hard_line(),
            None => return write!(f, [sign, Doc::Token(" "), doc::child(value)]),
        };
        write!(f, [sign, doc::indent(vec![gap, doc::child(value)])])
    })
}

/// NODE's leading comments, for a rule that writes NODE's parts itself
/// rather than NODE through [`crate::node`].
pub fn comments_before(node: Node<'_>) -> Doc<'_> {
    doc::format(move |f| write!(f, [crate::comments::leading_comments(node)]))
}

/// NODE's trailing comments up to the first on a line of its own, for a
/// rule that writes NODE's parts itself, or writes NODE with
/// [`node_without_own_line`]; code after a line comment then starts a new
/// line, as after [`crate::node`]. [`own_line_after`] writes the rest.
pub fn comments_after(node: Node<'_>) -> Doc<'_> {
    doc::format(move |f| {
        let comments = f.context().comments().clone();
        let spec = f.context().spec().comments;
        let Some(end) = same_line_end(node, &comments) else {
            return Ok(());
        };
        write!(f, [crate::comments::trailing_comments(node).before(end)])?;
        if let Some(last) = end_of_line_comments(node, &comments).last()
            && last.ends_line(&spec)
        {
            comments.set_pending_break(Some(last.end()));
        }
        Ok(())
    })
}

/// NODE's trailing comments before the first on a line of its own.
fn end_of_line_comments<'n, 'a>(
    node: Node<'n>,
    comments: &'n Comments<'a>,
) -> impl Iterator<Item = &'n crate::comments::SourceComment<'a>> + 'n {
    comments.trailing(node).take_while(|comment| comment.lines_before == 0)
}

/// Where NODE's trailing comments on its own line stop: the start of the
/// first on a line of its own, or past the end of the file.
fn same_line_end(node: Node<'_>, comments: &Comments<'_>) -> Option<usize> {
    comments.trailing(node).next()?;
    Some(
        comments
            .trailing(node)
            .find(|comment| comment.lines_before > 0)
            .map_or(usize::MAX, |comment| comment.start()),
    )
}

/// NODE's trailing comments from the first on a line of its own on, each on
/// a line of its own and then a line break: they go before what comes after
/// NODE, at its indent.
pub fn own_line_after(node: Node<'_>) -> Doc<'_> {
    doc::format(move |f| {
        let comments = f.context().comments().clone();
        let mut own = false;
        for comment in comments.trailing(node) {
            own |= comment.lines_before > 0;
            if !own {
                continue;
            }
            write!(f, [crate::source::as_written(comment.node)])?;
            if comment.lines_after > 1 {
                write!(f, [ruff_formatter::prelude::empty_line()])?;
            } else {
                write!(f, [ruff_formatter::prelude::hard_line_break()])?;
            }
        }
        Ok(())
    })
}

/// Whether NODE has trailing comments on lines of their own.
pub fn has_own_line_after(node: Node<'_>, comments: &Comments<'_>) -> bool {
    comments.trailing(node).any(|comment| comment.lines_before > 0)
}

/// NODE through its rule with its leading comments and the trailing ones on
/// its last line (see [`comments_after`]), leaving those on lines of their
/// own to [`own_line_after`].
pub fn node_without_own_line(node: Node<'_>) -> Doc<'_> {
    doc::format(move |f| {
        write!(f, [crate::comments::leading_comments(node)])?;
        crate::context::format_contents(node, f)?;
        write!(f, [comments_after(node)])
    })
}

/// Whether NODE has leading or trailing comments.
pub fn has_own_comments(node: Node<'_>, comments: &Comments<'_>) -> bool {
    comments.leading(node).next().is_some() || comments.trailing(node).next().is_some()
}

/// The leading comments of NODE and of the nodes it starts with, which
/// print before it.
pub fn leading_at_start<'a>(node: Node<'a>, comments: &Comments<'a>) -> Vec<crate::comments::SourceComment<'a>> {
    let mut found = Vec::new();
    let mut current = Some(node);
    while let Some(node) = current {
        found.extend(comments.leading(node).copied());
        current = node.child(0).filter(|first| first.start_byte() == node.start_byte());
    }
    found.sort_by_key(|comment| comment.start());
    found
}

/// `{}`, or with LIST's comments inside when it has some, as a block has
/// them.
pub fn empty_braces(list: Node<'_>) -> Doc<'_> {
    doc::format(move |f| {
        if f.context().comments().has_dangling(list) {
            write!(f, [crate::shared::braced(list, crate::shared::lines(&[]))])
        } else {
            write!(f, [ruff_formatter::prelude::token("{}")])
        }
    })
}

/// Whether the last comma of LIST must stay as written, and whether there is
/// one: `Some` when a comment comes after LIST's last item. Šanû's check
/// lets a comma before a closing bracket come or go only when no comment
/// stands next to it, so there the comma stays, or stays out.
pub fn kept_comma(list: Node<'_>) -> Option<bool> {
    let children = tree::children(list);
    let close = children
        .last()
        .filter(|last| !last.is_named() && matches!(last.rust_kind(), ")" | "]" | "}" | ">"));
    let inner = &children[..children.len() - usize::from(close.is_some())];
    let last_item = inner
        .iter()
        .rposition(|child| !is_comment(*child) && child.rust_kind() != ",")?;
    let after = &inner[last_item + 1..];
    after
        .iter()
        .any(|child| is_comment(*child))
        .then(|| after.iter().any(|child| child.rust_kind() == ","))
}

/// Whether ITEM is a closure with a comment before its body's code.
pub fn closure_head_commented(item: Node<'_>, comments: &Comments<'_>) -> bool {
    if item.rust_kind() != "closure_expression" {
        return false;
    }
    let Some(body) = tree::field(item, "body") else {
        return false;
    };
    let all = comments.all();
    let from = all.partition_point(|comment| comment.start() < item.start_byte());
    all[from..].first().is_some_and(|comment| comment.start() < body.start_byte())
        || !leading_at_start(body, comments).is_empty()
}

/// Whether a comment among LIST's children keeps LIST off one line: a line
/// comment, or a block comment with a line break before or after it.
pub fn comment_breaks(list: Node<'_>, comments: &Comments<'_>) -> bool {
    let mut cursor = list.walk();
    list.children(&mut cursor).any(|child| {
        comments.find(child).is_some_and(|comment| {
            comment.is_line() || comment.position != crate::comments::Position::InLine
        })
    })
}

/// NODE's children, comments left out: they print with the nodes they are
/// attached to.
pub fn children(node: Node<'_>) -> Vec<Node<'_>> {
    let mut cursor = node.walk();
    node.children(&mut cursor).filter(|child| !is_comment(*child)).collect()
}

/// NODE's named children, comments left out: they print with the nodes
/// they are attached to.
pub fn named(node: Node<'_>) -> Vec<Node<'_>> {
    let mut cursor = node.walk();
    node.named_children(&mut cursor).filter(|child| !is_comment(*child)).collect()
}

/// Whether NODE is a comment.
pub fn is_comment(node: Node<'_>) -> bool {
    matches!(node.rust_kind(), "line_comment" | "block_comment")
}
