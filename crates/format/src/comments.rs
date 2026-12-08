//! Where comments go, after Biome's `comments.rs`.
//!
//! Before any rule runs, [`Comments::from_tree`] attaches every comment to one
//! node, as one of:
//!
//! - **leading**: printed before the node, as `// why` above a statement;
//! - **trailing**: printed after it, as `x = 1; // why`;
//! - **dangling**: inside it, with no node to hang on, as in an empty block.
//!
//! [`crate::node`] prints a node's leading and trailing comments around its
//! rule. Dangling comments are the rule's to place, with [`dangling_comments`].
//!
//! The default placement looks at the comment's enclosing node and the named
//! nodes before and after it among the enclosing node's children:
//!
//! - a comment on its own line leads the node after it, or else trails the
//!   node before it;
//! - a comment at the end of a line trails the node before it, or else leads
//!   the node after it;
//! - a comment inside a line (`a /* c */ b`) trails the node before it when
//!   nothing but space comes between them, or else leads the node after it;
//! - with no node either side, it dangles on the enclosing node.
//!
//! A language can override this for some comments through
//! [`CommentSpec::place`].
//!
//! Every comment must reach the output exactly once. Writing a node's source
//! text with [`crate::source::as_written`] or [`crate::source::token`] counts
//! as writing the comments inside it. After formatting, [`Comments::check`]
//! finds a comment that was never written or written twice: debug builds and
//! tests panic, release builds refuse the file rather than lose a comment.
//!
//! Off switches: a comment that names one of [`Off::node`] prints the node it
//! leads as written. Comments naming [`Off::start`] and [`Off::end`] print the
//! items of a list between them as written (see [`crate::shared::lines`]).

use std::cell::Cell;
use std::collections::HashMap;
use std::ops::Range;
use std::rc::Rc;

use ruff_formatter::prelude::*;
use ruff_formatter::{FormatResult, write};
use tree_sitter::Node;

use crate::source::as_written;
use crate::{Context, Formatter, Refusal, Spec};

/// What a language says about its comments.
#[derive(Clone, Copy)]
pub struct CommentSpec {
    /// The node kinds that are comments.
    pub kinds: &'static [&'static str],
    /// Whether a comment, by its text, is a block comment, which can sit
    /// inside a line, rather than a line comment, which runs to the end of
    /// its line.
    pub is_block: fn(&str) -> bool,
    /// The language's own placement, tried before the default. Return
    /// [`Place::Default`] to leave a comment to the default.
    pub place: for<'a> fn(&Decorated<'a>) -> Place<'a>,
    /// The comments that turn formatting off.
    pub off: Off,
    /// Whether a block comment that starts its line and leads code on the
    /// same line is written right before it, with no space: CSharpier's
    /// `/* why */Call();`. Most formatters keep a space.
    pub glue_leading_block: bool,
    /// Move an aligned block comment's continuation lines with its opening.
    pub reindent_block: bool,
    /// Whether a trailing block comment at the end of its line stays at the
    /// end of its line, as a line comment does, so that a comma or other
    /// punctuation after the node goes before it: `a, /* why */`.
    pub suffix_block: bool,
    /// Whether a comment keeps the white space at the end of its lines,
    /// which the layout otherwise drops.
    pub keep_trailing_space: bool,
    /// Whether the trailing line comment that starts at the given byte
    /// counts toward its line's width, so that the layout breaks to fit it.
    pub counts: fn(usize) -> bool,
}

impl CommentSpec {
    /// Comments of KINDS, `/* */` for blocks and anything else for lines,
    /// with the default placement and no off switches.
    pub const fn kinds(kinds: &'static [&'static str]) -> CommentSpec {
        CommentSpec {
            kinds,
            is_block: c_block,
            place: default_place,
            off: Off::NONE,
            glue_leading_block: false,
            reindent_block: false,
            suffix_block: false,
            keep_trailing_space: false,
            counts: |_| false,
        }
    }
}

/// Whether TEXT is a C-style block comment.
pub fn c_block(text: &str) -> bool {
    text.starts_with("/*")
}

/// The placement hook that leaves every comment to the default.
pub fn default_place<'a>(_: &Decorated<'a>) -> Place<'a> {
    Place::Default
}

/// The names of a language's off switches. A comment names a switch when
/// its text, without the comment markers, is the name, or the name followed
/// by a space or colon and a reason: `// csharpier-ignore - generated`.
#[derive(Clone, Copy)]
pub struct Off {
    /// Print the node the comment leads as written.
    pub node: &'static [&'static str],
    /// Print the items from here to an [`Off::end`] comment as written.
    pub start: &'static [&'static str],
    pub end: &'static [&'static str],
}

impl Off {
    pub const NONE: Off = Off {
        node: &[],
        start: &[],
        end: &[],
    };
}

/// Where a comment sits on its line.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Position {
    /// Nothing but space before it on its line: `\n  // c`.
    OwnLine,
    /// Code before it and nothing after it on its line: `a; // c`.
    EndOfLine,
    /// Code before and after it on its line: `a /* c */ b`.
    InLine,
}

/// How a comment attaches to its node.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Placement {
    Leading,
    Trailing,
    Dangling,
}

/// A comment with what surrounds it, given to [`CommentSpec::place`].
pub struct Decorated<'a> {
    pub comment: Node<'a>,
    pub text: &'a str,
    pub position: Position,
    /// The node whose children hold the comment.
    pub enclosing: Node<'a>,
    /// The nearest named child of `enclosing` before the comment, comments
    /// left out.
    pub preceding: Option<Node<'a>>,
    /// The nearest named child of `enclosing` after the comment.
    pub following: Option<Node<'a>>,
}

/// A language's answer for one comment.
pub enum Place<'a> {
    Leading(Node<'a>),
    Trailing(Node<'a>),
    Dangling(Node<'a>),
    /// Leads the node, on a line of its own just before it, though it
    /// trails code in the source: a line comment moved off a line that
    /// would be too long.
    Above(Node<'a>),
    Default,
}

/// One comment, placed.
#[derive(Clone, Copy, Debug)]
pub struct SourceComment<'a> {
    pub node: Node<'a>,
    pub position: Position,
    pub placement: Placement,
    /// The node it is attached to.
    pub owner: Node<'a>,
    /// Line breaks between the comment and the code or comment before it.
    pub lines_before: usize,
    /// Line breaks between the comment and the code or comment after it.
    pub lines_after: usize,
    pub block: bool,
}

impl SourceComment<'_> {
    pub fn start(&self) -> usize {
        self.node.start_byte()
    }

    pub fn end(&self) -> usize {
        self.node.end_byte()
    }

    /// Whether this is a line comment, which nothing may follow on its line.
    pub fn is_line(&self) -> bool {
        !self.block
    }

    /// Whether, trailing its node, it goes at the end of the line: a line
    /// comment, or a block comment at the end of its line when SPEC says so
    /// (see [`CommentSpec::suffix_block`]).
    pub fn ends_line(&self, spec: &CommentSpec) -> bool {
        self.is_line() || (spec.suffix_block && self.position == Position::EndOfLine)
    }
}

/// The comments of one file, attached to nodes. Cloning is cheap: clones
/// share the data and the count of writes.
#[derive(Clone, Default)]
pub struct Comments<'a> {
    data: Rc<Data<'a>>,
}

#[derive(Default)]
struct Data<'a> {
    /// Every comment, in source order.
    list: Vec<SourceComment<'a>>,
    /// The indices into `list` of the comments attached to each node, by the
    /// node's id, in source order.
    by_owner: HashMap<usize, Vec<usize>>,
    /// How many times each comment has been written.
    written: Vec<Cell<u32>>,
    /// The ids of the grammar's node kinds named in the spec's comment
    /// kinds: Tree-sitter's `kind` measures a name on every call.
    comment_ids: Vec<u16>,
    off: Option<&'static Off>,
    /// The end of a trailing line comment just written, after which the
    /// next code must start a new line (see [`crate::doc`]).
    pending_break: Cell<Option<usize>>,
    /// Each node's parent by the node's id (see [`Comments::parent`]).
    parents: crate::tree::IdMap<usize, Node<'a>>,
    /// The id of the root those parents are under.
    root: usize,
}

/// The counts of writes at one moment, from [`Comments::snapshot`].
pub struct Snapshot(Vec<u32>);

/// The parent of every node under ROOT, by the node's id.
fn parents(root: Node<'_>) -> crate::tree::IdMap<usize, Node<'_>> {
    let mut parents = crate::tree::IdMap::default();
    // One cursor walks the tree; ABOVE holds the nodes over the one it is at.
    let mut cursor = root.walk();
    let mut above: Vec<Node<'_>> = Vec::new();
    loop {
        let node = cursor.node();
        if cursor.goto_first_child() {
            parents.insert(cursor.node().id(), node);
            above.push(node);
            continue;
        }
        loop {
            if let Some(&parent) = above.last()
                && cursor.goto_next_sibling()
            {
                parents.insert(cursor.node().id(), parent);
                break;
            }
            if !cursor.goto_parent() {
                return parents;
            }
            above.pop();
        }
    }
}

/// The ids of the node kinds in ROOT's grammar whose names are in KINDS.
fn kind_ids(root: Node<'_>, kinds: &[&str]) -> Vec<u16> {
    let language = root.language();
    (0..language.node_kind_count() as u16)
        .filter(|&id| language.node_kind_for_id(id).is_some_and(|kind| kinds.contains(&kind)))
        .collect()
}

impl<'a> Comments<'a> {
    /// Finds and places every comment under ROOT.
    pub fn from_tree(spec: &'static Spec, source: &'a str, root: Node<'a>) -> Comments<'a> {
        let comment_spec = &spec.comments;
        let comment_ids = kind_ids(root, comment_spec.kinds);
        let is_comment = |node: Node<'_>| comment_ids.contains(&node.kind_id());
        let mut list = Vec::new();
        let mut cursor = root.walk();
        'walk: loop {
            let current = cursor.node();
            if is_comment(current) {
                list.push(decorate(comment_spec, source, current, &is_comment));
            } else if cursor.goto_first_child() {
                continue;
            }
            loop {
                if cursor.goto_next_sibling() {
                    break;
                }
                if !cursor.goto_parent() {
                    break 'walk;
                }
            }
        }
        let mut by_owner: HashMap<usize, Vec<usize>> = HashMap::new();
        for (index, comment) in list.iter().enumerate() {
            by_owner.entry(comment.owner.id()).or_default().push(index);
        }
        let written = list.iter().map(|_| Cell::new(0)).collect();
        Comments {
            data: Rc::new(Data {
                list,
                by_owner,
                written,
                comment_ids,
                off: Some(&comment_spec.off),
                pending_break: Cell::new(None),
                parents: parents(root),
                root: root.id(),
            }),
        }
    }

    /// NODE's parent, NODE in the tree these comments came from: Tree-sitter
    /// finds a parent by walking down from the root, so the parents are
    /// found once.
    pub fn parent(&self, node: Node<'a>) -> Option<Node<'a>> {
        match self.data.parents.get(&node.id()) {
            Some(parent) => Some(*parent),
            None if node.id() == self.data.root => None,
            None => node.parent(),
        }
    }

    /// Every comment in the file, in source order.
    pub fn all(&self) -> &[SourceComment<'a>] {
        &self.data.list
    }

    /// Whether NODE is a comment.
    pub fn is_comment(&self, node: Node<'_>) -> bool {
        self.data.comment_ids.contains(&node.kind_id())
    }

    /// The comments attached to NODE in PLACEMENT, in source order.
    pub fn of(
        &self,
        node: Node<'_>,
        placement: Placement,
    ) -> impl Iterator<Item = &SourceComment<'a>> + '_ {
        self.data
            .by_owner
            .get(&node.id())
            .into_iter()
            .flatten()
            .map(|&index| &self.data.list[index])
            .filter(move |comment| comment.placement == placement)
    }

    pub fn leading(&self, node: Node<'_>) -> impl Iterator<Item = &SourceComment<'a>> + '_ {
        self.of(node, Placement::Leading)
    }

    pub fn trailing(&self, node: Node<'_>) -> impl Iterator<Item = &SourceComment<'a>> + '_ {
        self.of(node, Placement::Trailing)
    }

    pub fn dangling(&self, node: Node<'_>) -> impl Iterator<Item = &SourceComment<'a>> + '_ {
        self.of(node, Placement::Dangling)
    }

    pub fn has_dangling(&self, node: Node<'_>) -> bool {
        self.dangling(node).next().is_some()
    }

    /// Where NODE starts once its leading comments from AFTER on are counted.
    pub fn start_with_leading(&self, node: Node<'_>, after: usize) -> usize {
        self.leading(node)
            .find(|comment| comment.start() >= after)
            .map_or(node.start_byte(), |comment| comment.start())
            .min(node.start_byte())
    }

    /// Where NODE ends once its trailing comments are counted.
    pub fn end_with_trailing(&self, node: Node<'_>) -> usize {
        self.trailing(node)
            .last()
            .map_or(node.end_byte(), |comment| comment.end())
            .max(node.end_byte())
    }

    /// Notes that a trailing line comment ending at END was just written, so
    /// code that comes after it in the source must go on a new line.
    pub fn set_pending_break(&self, end: Option<usize>) {
        self.data.pending_break.set(end);
    }

    /// The end of the trailing line comment whose line has not broken yet.
    pub fn pending_break(&self) -> Option<usize> {
        self.data.pending_break.get()
    }

    /// The placed comment for COMMENT, a comment node.
    pub fn find(&self, comment: Node<'_>) -> Option<&SourceComment<'a>> {
        let list = &self.data.list;
        let at = list.partition_point(|placed| placed.start() < comment.start_byte());
        list.get(at).filter(|placed| placed.node.id() == comment.id())
    }

    /// Whether a comment among NODE's children is attached across one of
    /// NODE's unnamed tokens (a keyword or bracket): it leads a node that
    /// comes after a token that follows the comment, or trails a node that
    /// comes before a token before the comment, other than `,` and `;`
    /// (which a line comment, printed at the end of the line, still
    /// follows). A rule that writes NODE's tokens itself would move such a
    /// comment, as in `extern // why` followed by `alias Name;`.
    pub fn crosses_token(&self, node: Node<'_>) -> bool {
        let children = crate::tree::children(node);
        children.iter().filter(|child| self.is_comment(**child)).any(|&comment| {
            let Some(placed) = self.find(comment) else {
                return false;
            };
            let owner = placed.owner;
            // A leading comment on punctuation prints at that token. A comment
            // after it with another owner could print first.
            if placed.placement == Placement::Leading
                && !owner.is_named()
                && comment.next_sibling().and_then(|n| self.find(n))
                    .is_some_and(|next| next.owner != owner)
            {
                return true;
            }
            let between = |from: usize, to: usize, skip_separators: bool| {
                children.iter().any(|token| {
                    !token.is_named()
                        && token.start_byte() >= from
                        && token.end_byte() <= to
                        && !(skip_separators && matches!(token.kind(), "," | ";"))
                })
            };
            match placed.placement {
                Placement::Leading => between(comment.end_byte(), owner.start_byte(), false),
                Placement::Trailing => between(owner.end_byte(), comment.start_byte(), true),
                Placement::Dangling => false,
            }
        })
    }

    /// Whether a leading comment of NODE turns formatting off for it.
    pub fn is_off(&self, node: Node<'_>, source: &str) -> bool {
        let Some(off) = self.data.off else {
            return false;
        };
        self.leading(node)
            .any(|comment| names(&source[comment.node.byte_range()], off.node))
    }

    /// Whether COMMENT starts or ends an off region.
    pub fn starts_off(&self, comment: &SourceComment<'_>, source: &str) -> bool {
        self.data
            .off
            .is_some_and(|off| names(&source[comment.node.byte_range()], off.start))
    }

    pub fn ends_off(&self, comment: &SourceComment<'_>, source: &str) -> bool {
        self.data
            .off
            .is_some_and(|off| names(&source[comment.node.byte_range()], off.end))
    }

    /// Counts one write of every comment that lies wholly inside RANGE.
    /// Writing source text calls this, so a rule never needs to.
    pub fn mark_written(&self, range: Range<usize>) {
        let list = &self.data.list;
        let first = list.partition_point(|comment| comment.start() < range.start);
        for (index, comment) in list.iter().enumerate().skip(first) {
            if comment.start() >= range.end {
                break;
            }
            if comment.end() <= range.end {
                let count = &self.data.written[index];
                count.set(count.get() + 1);
            }
        }
    }

    /// The counts of writes now. A rule that formats the same node more than
    /// once, as `best_fitting!` does for each of its variants, takes a
    /// snapshot first and restores it before each variant after the first.
    pub fn snapshot(&self) -> Snapshot {
        Snapshot(self.data.written.iter().map(Cell::get).collect())
    }

    pub fn restore(&self, snapshot: &Snapshot) {
        for (count, &value) in self.data.written.iter().zip(&snapshot.0) {
            count.set(value);
        }
    }

    /// Refuses when a comment was never written or written more than once.
    pub fn check(&self) -> Result<(), Refusal> {
        for (comment, count) in self.data.list.iter().zip(&self.data.written) {
            let line = comment.node.start_position().row + 1;
            match count.get() {
                1 => {}
                0 => return Err(Refusal::new("the formatter would lose a comment", line)),
                _ => return Err(Refusal::new("the formatter would repeat a comment", line)),
            }
        }
        Ok(())
    }
}

/// Places COMMENT: the language's hook first, then the default.
fn decorate<'a>(
    spec: &CommentSpec,
    source: &'a str,
    comment: Node<'a>,
    is_comment: &dyn Fn(Node<'_>) -> bool,
) -> SourceComment<'a> {
    let enclosing = comment.parent().unwrap_or(comment);
    let mut preceding = comment.prev_named_sibling();
    while let Some(node) = preceding.filter(|&node| is_comment(node)) {
        preceding = node.prev_named_sibling();
    }
    let mut following = comment.next_named_sibling();
    while let Some(node) = following.filter(|&node| is_comment(node)) {
        following = node.next_named_sibling();
    }
    // Some grammars end a line comment with its line break (Tree-sitter
    // Rust's `//!`); the comment's text and lines stop before it.
    let full = comment.byte_range();
    let range = full.start..full.start + source[full].trim_end_matches(['\n', '\r']).len();
    let text = &source[range.clone()];
    let line_start = source[..range.start].rfind('\n').map_or(0, |at| at + 1);
    let line_end = source[range.end..]
        .find('\n')
        .map_or(source.len(), |at| range.end + at);
    let position = if source[line_start..range.start].trim().is_empty() {
        Position::OwnLine
    } else if source[range.end..line_end].trim().is_empty() {
        Position::EndOfLine
    } else {
        Position::InLine
    };
    let decorated = Decorated {
        comment,
        text,
        position,
        enclosing,
        preceding,
        following,
    };
    let mut lines_before = breaks(source[..range.start].chars().rev());
    let mut lines_after = breaks(source[range.end..].chars());
    let mut position = position;
    let (placement, owner) = match (spec.place)(&decorated) {
        Place::Leading(node) => (Placement::Leading, node),
        Place::Trailing(node) => (Placement::Trailing, node),
        Place::Dangling(node) => (Placement::Dangling, node),
        Place::Above(node) => {
            (position, lines_before, lines_after) = (Position::OwnLine, 1, 1);
            (Placement::Leading, node)
        }
        Place::Default => default_placement(&decorated, is_comment),
    };
    SourceComment {
        node: comment,
        position,
        placement,
        owner,
        lines_before,
        lines_after,
        block: (spec.is_block)(text),
    }
}

fn default_placement<'a>(
    comment: &Decorated<'a>,
    is_comment: &dyn Fn(Node<'_>) -> bool,
) -> (Placement, Node<'a>) {
    let leading = |node| (Placement::Leading, node);
    let trailing = |node| (Placement::Trailing, node);
    match (comment.position, comment.preceding, comment.following) {
        (Position::OwnLine, _, Some(following)) => leading(following),
        (Position::InLine, Some(preceding), Some(following)) => {
            // `a /* c */ b` trails `a`; `a, /* c */ b` leads `b`.
            let mut before = comment.comment.prev_sibling();
            while let Some(node) = before.filter(|&node| is_comment(node)) {
                before = node.prev_sibling();
            }
            if before == Some(preceding) {
                trailing(preceding)
            } else {
                leading(following)
            }
        }
        (_, Some(preceding), _) => trailing(preceding),
        (_, None, Some(following)) => leading(following),
        (_, None, None) => (Placement::Dangling, comment.enclosing),
    }
}

/// How many line breaks come before the first character that is not white
/// space in CHARS.
fn breaks(chars: impl Iterator<Item = char>) -> usize {
    chars
        .take_while(|c| c.is_whitespace())
        .filter(|&c| c == '\n')
        .count()
}

/// Whether the comment TEXT names one of NAMES.
fn names(text: &str, names: &[&str]) -> bool {
    let body = text
        .strip_prefix("//")
        .or_else(|| text.strip_prefix("/*"))
        .or_else(|| text.strip_prefix('#'))
        .unwrap_or(text);
    let body = body.strip_suffix("*/").unwrap_or(body).trim();
    names.iter().any(|name| {
        body.strip_prefix(name)
            .is_some_and(|rest| rest.is_empty() || rest.starts_with([' ', '\t', ':']))
    })
}

/// Writes the leading comments of NODE, each followed by the break its
/// author left: a line break after a line comment or a block comment on its
/// own line, a blank line where there was one, else a space.
pub fn leading_comments(node: Node<'_>) -> FormatLeading<'_> {
    FormatLeading {
        node,
        after: 0,
        before: usize::MAX,
    }
}

pub struct FormatLeading<'a> {
    node: Node<'a>,
    after: usize,
    before: usize,
}

impl FormatLeading<'_> {
    /// Leaves out the comments that start before OFFSET, which something
    /// else has written.
    pub fn after(mut self, offset: usize) -> Self {
        self.after = offset;
        self
    }

    /// Leaves out the comments that start at OFFSET or later.
    pub fn before(mut self, offset: usize) -> Self {
        self.before = offset;
        self
    }
}

impl<'a> Format<Context<'a>> for FormatLeading<'a> {
    fn fmt(&self, f: &mut Formatter<'_, '_, 'a>) -> FormatResult<()> {
        let comments = f.context().comments().clone();
        for comment in comments
            .leading(self.node)
            .filter(|comment| (self.after..self.before).contains(&comment.start()))
        {
            write!(f, [as_written(comment.node)])?;
            match (comment.block, comment.lines_after) {
                (_, 2..) => write!(f, [empty_line()])?,
                (false, _) => write!(f, [hard_line_break()])?,
                (true, 0) if glued(comment, f.context().spec().comments) => {}
                (true, 0) => write!(f, [space()])?,
                (true, _) if comment.lines_before == 0 => write!(f, [soft_line_break_or_space()])?,
                (true, _) => write!(f, [hard_line_break()])?,
            }
        }
        Ok(())
    }
}

/// Whether the leading block COMMENT is written right before the code after
/// it (see [`CommentSpec::glue_leading_block`]). Not in a list after a comma
/// or bracket: there the formatter may have moved the comment to the start
/// of a line, from after the comma, and gluing it on the next run would
/// change the output again.
fn glued(comment: &SourceComment<'_>, spec: CommentSpec) -> bool {
    spec.glue_leading_block
        && comment.position == Position::OwnLine
        && !comment
            .node
            .prev_sibling()
            .is_some_and(|before| matches!(before.kind(), "," | "(" | "[" | "{"))
}

/// Writes the trailing comments of NODE. One at the end of a line goes after
/// the node with a space, as a line suffix, so the group around it can still
/// fit; a line comment breaks that group. One on a line of its own goes on a
/// new line after the node, with a blank line before it if the author left
/// one.
pub fn trailing_comments(node: Node<'_>) -> FormatTrailing<'_> {
    FormatTrailing {
        node,
        after: 0,
        before: usize::MAX,
    }
}

pub struct FormatTrailing<'a> {
    node: Node<'a>,
    after: usize,
    before: usize,
}

impl FormatTrailing<'_> {
    /// Leaves out the comments that start before OFFSET.
    pub fn after(mut self, offset: usize) -> Self {
        self.after = offset;
        self
    }

    /// Leaves out the comments that start at OFFSET or later.
    pub fn before(mut self, offset: usize) -> Self {
        self.before = offset;
        self
    }
}

impl<'a> Format<Context<'a>> for FormatTrailing<'a> {
    fn fmt(&self, f: &mut Formatter<'_, '_, 'a>) -> FormatResult<()> {
        let comments = f.context().comments().clone();
        let mut own_line = false;
        let mut previous: Option<&SourceComment<'_>> = None;
        for comment in comments
            .trailing(self.node)
            .filter(|comment| (self.after..self.before).contains(&comment.start()))
        {
            own_line |= comment.lines_before > 0;
            if own_line {
                let after_line = previous.is_some_and(SourceComment::is_line);
                let content = format_with(|f: &mut Formatter<'_, '_, 'a>| {
                    match comment.lines_before {
                        0 if after_line => write!(f, [hard_line_break()])?,
                        0 => write!(f, [space()])?,
                        1 => write!(f, [hard_line_break()])?,
                        _ => write!(f, [empty_line()])?,
                    }
                    write!(f, [as_written(comment.node)])
                });
                write!(f, [line_suffix(&content, 0), expand_parent()])?;
            } else {
                let content = format_with(|f: &mut Formatter<'_, '_, 'a>| {
                    write!(f, [space(), as_written(comment.node)])
                });
                if comment.ends_line(&f.context().spec().comments) {
                    // A block comment's width counts, as it does inside a
                    // line, so that the layout is the same on the next pass.
                    let text = f.context().text(comment.node);
                    let counts = if comment.is_line() {
                        (f.context().spec().comments.counts)(comment.start())
                    } else {
                        !text.contains('\n')
                    };
                    let reserved = if counts { 1 + text.chars().count() as u32 } else { 0 };
                    write!(f, [line_suffix(&content, reserved), expand_parent()])?;
                } else {
                    write!(f, [content])?;
                }
            }
            previous = Some(comment);
        }
        Ok(())
    }
}

/// Writes the dangling comments of NODE, for its rule to place. By default
/// each goes on its own line, with a blank line between two where the author
/// left one; [`FormatDangling::block_indent`] and
/// [`FormatDangling::soft_block_indent`] indent them, and
/// [`FormatDangling::same_line`] and [`FormatDangling::own_line`] pick some.
pub fn dangling_comments(node: Node<'_>) -> FormatDangling<'_> {
    FormatDangling {
        node,
        indent: DanglingIndent::None,
        which: Which::All,
    }
}

pub struct FormatDangling<'a> {
    node: Node<'a>,
    indent: DanglingIndent,
    which: Which,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum DanglingIndent {
    None,
    Block,
    Soft,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Which {
    All,
    SameLine,
    OwnLine,
}

impl FormatDangling<'_> {
    /// Each comment on its own line, indented one level, between line breaks.
    pub fn block_indent(mut self) -> Self {
        self.indent = DanglingIndent::Block;
        self
    }

    /// Like [`FormatDangling::block_indent`], but block comments stay on the
    /// line when they fit: `(/* none */)`.
    pub fn soft_block_indent(mut self) -> Self {
        self.indent = DanglingIndent::Soft;
        self
    }

    /// Only the comments on the line of the token before them, as after an
    /// opening brace: `{ // why`. They follow it with a space.
    pub fn same_line(mut self) -> Self {
        self.which = Which::SameLine;
        self
    }

    /// Only the comments on lines of their own.
    pub fn own_line(mut self) -> Self {
        self.which = Which::OwnLine;
        self
    }
}

impl<'a> Format<Context<'a>> for FormatDangling<'a> {
    fn fmt(&self, f: &mut Formatter<'_, '_, 'a>) -> FormatResult<()> {
        let comments = f.context().comments().clone();
        // The comments on the token's line are those before the first on a
        // line of its own; a comment after that one stays with it, even on
        // its line (`/**/ //`).
        let all: Vec<&SourceComment<'a>> = comments.dangling(self.node).collect();
        let own = all.iter().position(|comment| comment.lines_before > 0).unwrap_or(all.len());
        let selected: Vec<&SourceComment<'a>> = match self.which {
            Which::All => all,
            Which::SameLine => all[..own].to_vec(),
            Which::OwnLine => all[own..].to_vec(),
        };
        if selected.is_empty() {
            return Ok(());
        }
        if self.which == Which::SameLine {
            for comment in selected {
                let content = format_with(|f: &mut Formatter<'_, '_, 'a>| {
                    write!(f, [space(), as_written(comment.node)])
                });
                if comment.is_line() {
                    write!(f, [line_suffix(&content, 0), expand_parent()])?;
                } else {
                    write!(f, [content])?;
                }
            }
            return Ok(());
        }
        let content = format_with(|f: &mut Formatter<'_, '_, 'a>| {
            let mut previous: Option<&SourceComment<'_>> = None;
            for &comment in &selected {
                if let Some(previous) = previous {
                    match comment.lines_before {
                        0 if previous.block => write!(f, [space()])?,
                        0 | 1 => write!(f, [hard_line_break()])?,
                        _ => write!(f, [empty_line()])?,
                    }
                }
                write!(f, [as_written(comment.node)])?;
                previous = Some(comment);
            }
            if self.indent == DanglingIndent::Soft && previous.is_some_and(SourceComment::is_line) {
                write!(f, [hard_line_break()])?;
            }
            Ok(())
        });
        match self.indent {
            DanglingIndent::None => write!(f, [content]),
            DanglingIndent::Block => write!(f, [block_indent(&content)]),
            DanglingIndent::Soft => write!(f, [group(&soft_block_indent(&content))]),
        }
    }
}
