//! Narrow widths: what breaks the lines the normal layout leaves over the
//! width.
//!
//! Below width 100 a level of indent is 2 columns (see [`super::indent_at`]),
//! and two more steps follow the normal layout.
//!
//! - **Passes** ([`choose`]): each line still over the width that
//!   [`super::width::overlong`] calls breakable picks the outermost node
//!   that starts on it, holds two or more of its tokens and can break more:
//!   a `let`, `let` condition, item or assignment whose value then goes on
//!   the next line (its rule asks [`forced`]), or a list whose own groups
//!   then break, one item to a line (see [`is_list`]). The next pass lays
//!   the file out again with those nodes forced. A node forced stays
//!   forced, so a line that still runs over picks the next node down; there
//!   are at most [`super::NARROW_PASSES`] passes.
//! - **Breaking between tokens** ([`reflow`]): a line still over the width
//!   breaks where its brackets are least deep and the break reads best,
//!   the lines after the first one level deeper, or less where a part would
//!   not fit there. This is what makes sure no line runs over but for a
//!   string, a name or a comment that cannot break.
//!
//! The formatter never gives up on a whole item: a part that cannot fit
//! stays as long as it must, and everything round it still breaks.
//!
//! Nodes are known by their place and kind in the source, which is the
//! same on every pass. Which source tokens print on which output line comes
//! from the printer's source map (see [`crate::source::map_tokens`]).

use crate::rust::RustKind;
use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet};

use tree_sitter::Node;

use crate::Mapped;

/// A node by its place and kind.
pub type Key = (usize, usize, u16);

fn key(node: Node<'_>) -> Key {
    (node.start_byte(), node.end_byte(), node.kind_id())
}

thread_local! {
    /// Whether a narrow pass is running.
    static ACTIVE: Cell<bool> = const { Cell::new(false) };
    /// The nodes forced to break.
    static FORCED: RefCell<HashSet<Key>> = RefCell::new(HashSet::new());
    /// The nodes whose own document wrote a group in the last pass.
    static GROUPED: RefCell<HashSet<Key>> = RefCell::new(HashSet::new());
    /// The nodes whose rules said in the last pass that forcing them
    /// would break them more (see [`offer`]).
    static OFFERED: RefCell<HashSet<Key>> = RefCell::new(HashSet::new());
    /// How many lines the last [`reflow`] broke between their tokens.
    static BROKEN: Cell<usize> = const { Cell::new(0) };
}

/// How many lines the last [`reflow`] broke between their tokens, and
/// clears the count.
pub(super) fn take_broken() -> usize {
    BROKEN.with(|count| count.replace(0))
}

/// Starts a pass: narrow when NARROW, with the nodes in FORCED forced.
pub(super) fn start(narrow: bool, forced: &HashSet<Key>) {
    ACTIVE.with(|active| active.set(narrow));
    FORCED.with(|set| set.borrow_mut().clone_from(forced));
    GROUPED.with(|set| set.borrow_mut().clear());
    OFFERED.with(|set| set.borrow_mut().clear());
}

/// Says that NODE, laid out in this pass, would break more if forced: a
/// chain whose links share a line, a struct literal's field whose value
/// follows its name, or a closure whose body follows its head. Its rule
/// asks [`forced`].
pub fn offer(node: Node<'_>) {
    if ACTIVE.with(Cell::get) {
        OFFERED.with(|set| set.borrow_mut().insert(key(node)));
    }
}

/// Ends a pass, keeping what it found.
pub(super) fn pause() {
    ACTIVE.with(|active| active.set(false));
}

/// Ends the passes.
pub(super) fn stop() {
    start(false, &HashSet::new());
}

/// Whether NODE must take its most broken layout in this pass.
pub fn forced(node: Node<'_>) -> bool {
    ACTIVE.with(Cell::get) && FORCED.with(|set| set.borrow().contains(&key(node)))
}

/// Starts writing NODE's own document; give the result to [`leave`].
pub(super) fn enter(node: Node<'_>) -> (bool, bool) {
    crate::doc::own_groups(forced(node))
}

/// Ends what [`enter`] started for NODE.
pub(super) fn leave(node: Node<'_>, saved: (bool, bool)) {
    if crate::doc::end_own_groups(saved) && ACTIVE.with(Cell::get) {
        GROUPED.with(|set| set.borrow_mut().insert(key(node)));
    }
}

/// The node kinds whose rules ask [`forced`].
fn asks(kind: &str) -> bool {
    matches!(
        kind,
        "let_declaration"
            | "let_condition"
            | "const_item"
            | "static_item"
            | "type_item"
            | "assignment_expression"
            | "compound_assignment_expr"
    )
}

/// The lists whose groups break when forced: one item to a line. A run of
/// binary operators breaks before each.
fn is_list(kind: &str) -> bool {
    matches!(
        kind,
        "binary_expression"
            | "arguments"
            | "parameters"
            | "closure_parameters"
            | "use_list"
            | "type_arguments"
            | "type_parameters"
            | "field_initializer_list"
            | "tuple_expression"
            | "array_expression"
            | "tuple_pattern"
            | "struct_pattern"
            | "where_clause"
    )
}

/// The nodes to force for the lines of OUTPUT, laid out at WIDTH from the
/// tree and token map in MAPPED, that run over the width and could break:
/// one for each such line, none already forced.
pub(super) fn choose(output: &str, width: u16, mapped: &Mapped) -> HashSet<Key> {
    let mut chosen = HashSet::new();
    let Ok(rows) = super::width::overlong(output, width) else {
        return chosen;
    };
    let mut starts = vec![0];
    starts.extend(output.match_indices('\n').map(|(at, _)| at + 1));
    let forced = FORCED.with(|set| set.borrow().clone());
    let grouped = GROUPED.with(|set| set.borrow().clone());
    let offered = OFFERED.with(|set| set.borrow().clone());
    let root = mapped.tree.root_node();
    let mut parents: HashMap<usize, Option<Node<'_>>> = HashMap::new();
    for row in rows.iter().filter(|row| !row.cause.forced()) {
        let line_start = starts[row.line - 1];
        let line_end = starts.get(row.line).copied().unwrap_or(output.len());
        let first = mapped.tokens.partition_point(|&(_, dest, _)| dest < line_start);
        let on_line: HashSet<usize> = mapped.tokens[first..]
            .iter()
            .take_while(|&&(_, dest, _)| dest < line_end)
            .map(|&(source, ..)| source)
            .collect();
        let (Some(&low), Some(&high)) = (on_line.iter().min(), on_line.iter().max()) else {
            continue;
        };
        // Keywords and punctuation are not in the map, so a node starts on
        // the line when it starts after the last token placed on the lines
        // before (`let` in `if let`).
        let low = mapped.tokens[..first]
            .iter()
            .rev()
            .take(8)
            .map(|&(source, _, length)| source + length)
            .filter(|&end| end <= low)
            .max()
            .unwrap_or(low);
        // How many of the line's tokens each node holds.
        let mut holds: HashMap<Key, (usize, Node<'_>)> = HashMap::new();
        for &start in &on_line {
            let Some(leaf) = root.descendant_for_byte_range(start, start + 1) else {
                continue;
            };
            let mut current = Some(leaf);
            while let Some(node) = current {
                holds.entry(key(node)).or_insert((0, node)).0 += 1;
                // Asking for a parent walks from the root, so each is kept.
                current = *parents.entry(node.id()).or_insert_with(|| node.parent());
            }
        }
        let best = holds
            .values()
            .filter(|(count, node)| {
                *count >= 2
                    && (low..=high).contains(&node.start_byte())
                    && node.parent().is_some()
                    && !forced.contains(&key(*node))
                    && ((grouped.contains(&key(*node)) && is_list(node.rust_kind()))
                        || asks(node.rust_kind())
                        || offered.contains(&key(*node)))
            })
            .max_by_key(|(_, node)| {
                (
                    node.end_byte() - node.start_byte(),
                    std::cmp::Reverse(node.start_byte()),
                    node.kind_id(),
                )
            });
        if let Some((_, node)) = best {
            chosen.insert(key(*node));
        }
    }
    chosen
}

/// Whether TEXT, a comment, is a doc comment.
fn is_doc(text: &str) -> bool {
    text.starts_with("///") || text.starts_with("//!") || text.starts_with("/*!") || (text.starts_with("/**") && !text.starts_with("/**/"))
}

/// LINES, the later lines of a block comment whose first line moved BY
/// columns to a line of INDENT, moved with it: as far left as needed for
/// them to fit within LIMIT, but no further left than INDENT, which the
/// rules read them against.
fn shift_lines(lines: &str, by: i64, indent: u32, limit: u32) -> String {
    use super::width::columns;
    let lead = |line: &str| (line.len() - line.trim_start_matches(' ').len()) as i64;
    let least = lines.split('\n').map(lead).min().unwrap_or(0);
    let room = lines.split('\n').map(|line| i64::from(limit) - i64::from(columns(line))).min().unwrap_or(0);
    let by = by.min(room).max(i64::from(indent) - least);
    lines
        .split('\n')
        .map(|line| {
            let to = (lead(line) + by) as usize;
            format!("{}{}", " ".repeat(to), line.trim_start_matches(' '))
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// When a line broke between its tokens (its parts start where PARTS says,
/// at the columns it gives) and a bracket it opens closes on a later line,
/// the lines up to that one were laid out against the line's old INDENT:
/// how far they move to follow the part the bracket opens in, and where
/// the last of them ends. LINE is the line's number and LINE_END its end.
fn follows_bracket(
    all: &[Piece],
    on_line: &[&Piece],
    parts: &[(usize, u32)],
    (line, line_end): (usize, usize),
    starts: &[usize],
    indent: u32,
) -> Option<(i64, usize)> {
    let mut open = Vec::new();
    for piece in on_line.iter().filter(|piece| piece.end <= line_end) {
        if piece.opens {
            open.push(piece.start);
        } else if piece.closes {
            open.pop();
        }
    }
    let outer = *open.first()?;
    let column = parts.iter().rev().find(|(start, _)| *start <= outer)?.1;
    let by = i64::from(column) - i64::from(indent);
    if by == 0 {
        return None;
    }
    let mut depth = open.len();
    let first = all.partition_point(|piece| piece.start < line_end);
    let close = all[first..].iter().find(|piece| {
        depth = depth + usize::from(piece.opens) - usize::from(piece.closes);
        depth == 0
    })?;
    let last = starts.partition_point(|&start| start <= close.start);
    let to = starts.get(last).map_or(starts.last().copied()?, |next| next - 1);
    (last > line).then_some((by, to.max(line_end + 1)))
}

/// Whether the lines of OUTPUT in FROM..TO may move BY columns: none holds
/// part of a string or comment that runs over lines, or a name the printer
/// left as written, and each still fits within LIMIT.
fn shifts_cleanly(
    output: &str,
    all: &[Piece],
    (from, to): (usize, usize),
    by: i64,
    limit: u32,
    is_placed: &dyn Fn(usize) -> bool,
) -> bool {
    let first = all.partition_point(|piece| piece.end <= from);
    let spans = all[first..].iter().take_while(|piece| piece.start < to).any(|piece| {
        output[piece.start..piece.end].contains('\n')
            || (["identifier", "literal"].iter().any(|kind| piece.kind.contains(kind))
                && !is_placed(piece.start))
    });
    !spans
        && output[from..to].split('\n').all(|line| {
            let lead = (line.len() - line.trim_start_matches(' ').len()) as i64;
            line.is_empty()
                || (lead + by >= 0
                    && i64::from(super::width::columns(line)) + by <= i64::from(limit))
        })
}

/// A token of the output, with what the reflow needs to know of it.
struct Piece {
    start: usize,
    end: usize,
    kind: &'static str,
    /// Whether it is the operator of a binary expression.
    operator: bool,
    /// Whether it opens or closes a list: a bracket, or the angle bracket
    /// of generic arguments or parameters.
    opens: bool,
    closes: bool,
    /// Whether it sits in an attribute, whose paths stay whole: the rules
    /// read `rustfmt::skip` there.
    attribute: bool,
    /// Whether it sits in a macro's tokens, where Šanû's check reads
    /// whether two marks touch.
    in_macro: bool,
    /// Whether it is the `[` of an index.
    index: bool,
    /// Whether it is the `[` of an attribute's own `#[` or `#![`.
    attribute_open: bool,
}

fn pieces(node: Node<'_>, attribute: bool, in_macro: bool, out: &mut Vec<Piece>) {
    let attribute = attribute || matches!(node.rust_kind(), "attribute_item" | "inner_attribute_item");
    let in_macro = in_macro || node.rust_kind() == "token_tree";
    let mut cursor = node.walk();
    for child in node.children(&mut cursor) {
        let kind = child.rust_kind();
        let whole = super::width::is_comment(kind)
            || matches!(kind, "string_literal" | "raw_string_literal" | "char_literal" | "lifetime");
        if !whole && child.child_count() > 0 {
            pieces(child, attribute, in_macro, out);
            continue;
        }
        if child.end_byte() == child.start_byte() {
            continue;
        }
        let generic = matches!(node.rust_kind(), "type_arguments" | "type_parameters");
        out.push(Piece {
            start: child.start_byte(),
            end: child.end_byte(),
            kind,
            operator: !child.is_named()
                && matches!(
                    node.rust_kind(),
                    "binary_expression"
                        | "let_chain"
                        | "assignment_expression"
                        | "compound_assignment_expr"
                        | "or_pattern"
                ),
            opens: matches!(kind, "(" | "[" | "{") || (generic && kind == "<"),
            closes: matches!(kind, ")" | "]" | "}") || (generic && kind == ">"),
            attribute,
            in_macro,
            index: false,
            attribute_open: kind == "[" && matches!(node.rust_kind(), "attribute_item" | "inner_attribute_item"),
        });
    }
}

/// How good a break between LEFT and RIGHT reads, lower better: before
/// `&&` or `||`; after an opening bracket, a comma, `=` or `=>`, or before
/// another operator, a `.` or `->`; at other white space; before a closing
/// bracket. `None` where no break may go. OPEN_HERE says whether a
/// bracket opened earlier on the line is still open. Beside a block
/// comment a line breaks only when COMMENTS (see [`reflow`]).
fn seam_class(
    left: &Piece,
    right: &Piece,
    gap: &str,
    left_text: &str,
    right_text: &str,
    open_here: bool,
    comments: bool,
) -> Option<u8> {
    use super::width::is_comment;
    if !gap.bytes().all(|byte| byte == b' ') {
        return None;
    }
    // The rules place a comment by the code round it, so a break beside
    // one changes the next pass: it may go only at a space beside a plain
    // block comment or after a bracket it touches (not an attribute's
    // `#[`), as Šanû's check reads no line breaks there, and not before
    // what ends a list. A line comment or a doc comment keeps its line.
    if is_comment(left.kind) || is_comment(right.kind) {
        let movable = comments
            && (!gap.is_empty() || (left.opens && !left.attribute_open && !is_comment(left.kind)))
            && [left_text, right_text].iter().all(|text| !text.starts_with("//") && !is_doc(text))
            && !matches!(right_text, "," | ";" | ")" | "]" | "}");
        return movable.then_some(2);
    }
    // A comma or `;` stays with what it ends, and a `.` with what follows.
    // `#[` and `#![` stay whole (`#!` then a line break reads as a
    // shebang), and so does a macro's name with its `!`.
    let bang = right_text == "!" && gap.is_empty() && !matches!(left.kind, "!" | "(" | "[" | "{" | ",");
    let after_bang = left_text == "!" && matches!(right_text, "[" | "(" | "{");
    if matches!(right_text, "," | ";") || bang || after_bang || matches!(left_text, "." | "#" | "'") {
        return None;
    }
    // A path, a name and its brackets, a prefix and a keyword with what
    // follows stay whole (see [`super::width::glued`]); a closing bracket
    // starts a line only when its opening one ended an earlier line.
    let assigns = |text: &str| text.ends_with('=') && !matches!(text, "==" | "!=" | "<=" | ">=");
    let binary = left.operator && !assigns(left_text);
    if (right.closes && open_here) || super::width::glued(left.kind, left_text, right_text, gap, left.index, binary) {
        return None;
    }
    // In an attribute, only after a comma or inside its brackets: the
    // rules read its path (`rustfmt::skip::attributes(…)`).
    if (left.attribute || right.attribute) && !(matches!(left_text, "," | "=") || (left.opens && !left.attribute_open)) {
        return None;
    }
    if right.operator && matches!(right_text, "&&" | "||") {
        return Some(0);
    }
    if left.opens
        || matches!(left_text, "," | ";" | "=>")
        || (left.operator && assigns(left_text))
        || (right.operator && !right_text.ends_with('='))
        || matches!(right_text, "." | "->" | "==" | "!=" | "<=" | ">=")
    {
        return Some(1);
    }
    if !gap.is_empty() {
        return Some(2);
    }
    Some(3)
}

/// OUTPUT, laid out at WIDTH, with each line that still runs over the width
/// and could break broken between its tokens. Each break goes where the
/// line's brackets are least deep and it reads best (see [`seam_class`]),
/// as far along as the line fits; the lines after the first go one level
/// deeper. Only when WRITTEN does a line printed as written break, or a
/// line beside a block comment (see [`seam_class`]); the second value says
/// whether one did, as the next pass then reads different lines.
pub(super) fn reflow(output: &str, width: u16, mapped: &Mapped, written: bool) -> (String, bool) {
    use super::width::{columns, is_comment};
    let unchanged = || (output.to_string(), false);
    let Ok(rows) = super::width::overlong(output, width) else {
        return unchanged();
    };
    let rows: Vec<usize> = rows.iter().filter(|row| !row.cause.forced()).map(|row| row.line).collect();
    if rows.is_empty() {
        return unchanged();
    }
    let Ok(tree) = crate::tree::parse(&super::SPEC, output) else {
        return unchanged();
    };
    let mut touched = false;
    let mut broken = 0;
    let mut all: Vec<Piece> = Vec::new();
    pieces(tree.root_node(), false, false, &mut all);
    for at in 1..all.len() {
        let (before, piece) = (&all[at - 1], &all[at]);
        let text = &output[piece.start..piece.end];
        let index = super::width::opens_index(text, Some(&output[before.start..before.end]), before.end == piece.start);
        // An attribute's tokens hold no index (`#![tt[a b]]`).
        all[at].index = index && !piece.attribute;
    }
    let mut starts = vec![0];
    starts.extend(output.match_indices('\n').map(|(at, _)| at + 1));
    let limit = u32::from(width);
    let step = u32::from(super::indent_at(width));
    // The stretches of the output the printer placed token by token.
    let placed: Vec<(usize, usize)> = mapped.tokens.iter().map(|&(_, dest, length)| (dest, dest + length)).collect();
    let is_placed = |at: usize| {
        let index = placed.partition_point(|&(start, _)| start <= at);
        index > 0 && at < placed[index - 1].1
    };
    let mut result = String::with_capacity(output.len() + output.len() / 8);
    let mut copied = 0;
    for line in rows {
        // A line a comment broken above already moved.
        if starts[line - 1] < copied {
            continue;
        }
        let line_start = starts[line - 1];
        let line_end = starts.get(line).map_or(output.len(), |next| next - 1);
        let text = &output[line_start..line_end];
        let content = line_start + (text.len() - text.trim_start().len());
        let indent = columns(&output[line_start..content]);
        let first = all.partition_point(|piece| piece.end <= line_start);
        let on_line: Vec<&Piece> = all[first..].iter().take_while(|piece| piece.start < line_end).collect();
        // A line printed as written keeps its breaks on the next pass, so
        // breaking it would not settle: only lines whose every name and
        // literal the printer placed break here.
        let is_word = |piece: &Piece| ["identifier", "literal", "lifetime"].iter().any(|kind| piece.kind.contains(kind));
        let as_written = on_line
            .iter()
            .any(|piece| piece.start >= line_start && is_word(piece) && !is_placed(piece.start));
        // The first line of a stretch as written fixes where the others
        // go, so it keeps its place; the lines after it may move left.
        let opens_written = as_written
            && all[..first].iter().rev().find(|piece| is_word(piece)).is_none_or(|piece| is_placed(piece.start));
        // A line too long only for the comment it ends gains nothing from
        // breaking.
        let comment_end = on_line
            .iter()
            .rev()
            .take_while(|piece| is_comment(piece.kind))
            .last()
            .map(|piece| piece.start.max(line_start));
        // A doc comment's lines are its text to Šanû's check, indent and
        // all.
        let doc = |piece: &Piece| is_doc(&output[piece.start..piece.end]);
        // A block comment that starts here and runs onto later lines: the
        // rules print its later lines against the indent of the line it
        // starts on, so they move with that indent (see [`shift_lines`]),
        // and only when every one of them has that indent. Nor does a doc
        // comment move.
        let opens_comment = on_line
            .iter()
            .find(|piece| is_comment(piece.kind) && piece.end > line_end && piece.start >= line_start && !doc(piece))
            .map(|piece| {
                let last = starts.partition_point(|&start| start <= piece.end);
                let end = starts.get(last).map_or(output.len(), |next| next - 1);
                (line_end + 1, end)
            })
            .filter(|&(from, to)| {
                let base = &output[line_start..content];
                written && output[from..to].split('\n').all(|later| later.len() > base.len() && later.starts_with(base))
            });
        let spans_lines = on_line.iter().any(|piece| {
            is_comment(piece.kind) && piece.end > line_end && (piece.start >= line_start || doc(piece))
        }) && opens_comment.is_none();
        let fits_without_comment = comment_end
            .is_some_and(|start| start > content && columns(output[line_start..start].trim_end()) <= limit);
        if (as_written && !written) || spans_lines || fits_without_comment {
            continue;
        }
        // (end of the text before, start of the text after, depth, class).
        let mut seams = Vec::new();
        let mut depth: i32 = 0;
        for pair in on_line.windows(2) {
            let (left, right) = (pair[0], pair[1]);
            depth += i32::from(left.opens) - i32::from(left.closes);
            if left.end < content || right.start >= line_end || left.end > line_end {
                continue;
            }
            let gap = &output[left.end..right.start];
            let left_text = &output[left.start..left.end];
            let right_text = &output[right.start..right.end];
            // In a macro's tokens, marks that touch must go on touching.
            // (`_` alone reads as a mark there.)
            let mark = |text: &str| {
                text == "_"
                    || !text.starts_with(|c: char| c.is_alphanumeric() || matches!(c, '_' | '"' | '(' | ')' | '[' | ']' | '{' | '}'))
            };
            if left.in_macro && gap.is_empty() && mark(left_text) && mark(right_text) {
                continue;
            }
            // A chain's root of four columns or fewer keeps the link after
            // it on its line, as rustfmt keeps it.
            if super::width::short_root(left.start == content, left_text, right_text) {
                continue;
            }
            if let Some(class) = seam_class(left, right, gap, left_text, right_text, depth > 0, written) {
                // A closing bracket at the start of a line belongs with the
                // depth outside it.
                let depth = depth - i32::from(right.closes);
                let beside = is_comment(left.kind) || is_comment(right.kind);
                seams.push((left.end, right.start, depth, class, beside));
            }
        }
        let mut wrapped = String::new();
        let mut cursor = content;
        let mut column = indent;
        let mut seams = seams.as_slice();
        let mut moves_comment = false;
        // Where each part of the line starts, and its column.
        let mut parts = Vec::new();
        loop {
            // Where the first part would not fit at the line's indent, it
            // moves left so that it does (the indent was deeper than the
            // layout needs); the parts after it go one step deeper.
            let next_end = seams.first().map_or(line_end, |seam| seam.0);
            if cursor == content && !opens_written {
                column = column.min(limit.saturating_sub(columns(&output[cursor..next_end])));
            }
            wrapped.push_str(&" ".repeat(column as usize));
            parts.push((cursor, column));
            if column + columns(&output[cursor..line_end]) <= limit || seams.is_empty() {
                wrapped.push_str(&output[cursor..line_end]);
                break;
            }
            let fits = seams
                .iter()
                .take_while(|seam| column + columns(&output[cursor..seam.0]) <= limit)
                .count()
                .max(1);
            // The least deep, best reading break that fits, the last of
            // those; the first break when none fits.
            let best = seams[..fits].iter().map(|seam| (seam.2, seam.3)).min().unwrap_or((0, 0));
            let take = seams[..fits].iter().rposition(|seam| (seam.2, seam.3) == best).map_or(1, |at| at + 1);
            let (before, after, _, _, beside) = seams[take - 1];
            moves_comment |= beside;
            wrapped.push_str(&output[cursor..before]);
            wrapped.push('\n');
            cursor = after;
            column = indent + step;
            seams = &seams[take..];
        }
        if wrapped != text {
            touched |= as_written || moves_comment || opens_comment.is_some();
            broken += 1;
            result.push_str(&output[copied..line_start]);
            result.push_str(&wrapped);
            copied = line_end;
            let follow = (opens_comment.is_none())
                .then(|| follows_bracket(&all, &on_line, &parts, (line, line_end), &starts, indent))
                .flatten()
                .filter(|&(by, to)| {
                    shifts_cleanly(output, &all, (line_end + 1, to), by, limit, &is_placed)
                });
            if let Some((by, to)) = follow {
                result.push('\n');
                let moved = output[line_end + 1..to].split('\n').map(|line| match by {
                    _ if line.is_empty() => line.to_string(),
                    by if by > 0 => format!("{}{line}", " ".repeat(by as usize)),
                    by => line[by.unsigned_abs() as usize..].to_string(),
                });
                result.push_str(&moved.collect::<Vec<_>>().join("\n"));
                copied = to;
                continue;
            }
            if let Some((from, to)) = opens_comment {
                result.push('\n');
                result.push_str(&shift_lines(&output[from..to], i64::from(column) - i64::from(indent), column, limit));
                copied = to;
            }
        }
    }
    result.push_str(&output[copied..]);
    BROKEN.with(|count| count.set(broken));
    (result, touched)
}
