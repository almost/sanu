//! Prettier's document builders, as CSharpier names them, printed through
//! `ruff_formatter`.
//!
//! Most reference formatters (CSharpier, Prettier and its ports) build a tree
//! of documents first and print it after. Porting their rules node by node is
//! simplest when a rule can build the same tree: a [`Doc`] holds text, groups,
//! indents, lines and the rest, and rules can look at and change it before it
//! prints (CSharpier's `RemoveInitialDoubleHardLine`, `ContainsBreak`). A
//! [`Doc`] then writes itself into the `ruff_formatter` buffer, so it mixes
//! with the framework's own pieces (comments, source text) and prints with
//! Ruff's printer.
//!
//! A child node goes in as [`Doc::Node`], which formats it through
//! [`crate::node`] with its comments when the document is written.
//!
//! # Where the printers differ, and how this module bridges them
//!
//! CSharpier's `DocPrinter` and Ruff's printer both follow Prettier, but not
//! to the letter:
//!
//! - **Hard lines.** CSharpier prints a line break for every hard line, so
//!   two in a row leave a blank line. Ruff's printer skips a line break when
//!   the line is still empty, and needs an empty line for a blank one. A
//!   [`Line::Hard`] that follows another line break in the buffer therefore
//!   writes Ruff's `empty_line`, which adds exactly one more break.
//!   CSharpier's `HardLineIfNoPreviousLine` (a "squashed" hard line) is
//!   Ruff's plain hard line, [`Line::HardIfNoPreviousLine`].
//! - **Conditional groups.** CSharpier tries the first option flat; then each
//!   later option in break mode, where every group inside it counts as broken
//!   while it measures up to the first line break, and prints the option in
//!   break mode, so the groups inside decide again. Ruff's `best_fitting`
//!   measures and prints every variant but the last in flat mode. Wrapping
//!   each middle option in a group that must expand gives CSharpier's
//!   behaviour: the measure sees an expanded group, so its lines end the
//!   measure, and the print expands that group and lets the inner ones fit.
//!   The last option prints expanded in both. As Ruff formats each variant,
//!   [`Doc::Conditional`] resets the count of written comments before each
//!   one after the first (see [`crate::comments::Comments::snapshot`]).
//! - **Propagation.** CSharpier's hard lines break their enclosing groups
//!   but stop at a conditional group; Ruff's do the same and stop at
//!   `best_fitting`. CSharpier does not break a group for a hard line that
//!   only follows a leading comment at its start (`HardLineForTrivia`); Ruff
//!   does. The framework writes comments outside this module, so rules should
//!   write a node's leading comments outside the group they want to keep flat.
//!   Multi-line text breaks its groups in Ruff, as a literal line does in
//!   CSharpier.
//! - **Fitting.** Both measure the rest of the document after a group up to
//!   its first line break, and both accept a line exactly as wide as the
//!   limit. CSharpier's fitter says no at the very end of the document when
//!   nothing is left over; Ruff's says yes. Only a last line that fills the
//!   width exactly can differ.
//! - **Trailing white space.** CSharpier trims white space at the end of a
//!   line when it breaks; Ruff prints what it is given. A rule must not put a
//!   space before a line that may break: put it in the flat side
//!   ([`line`] is a space when flat).
//! - **Not bridged.** CSharpier's `Trim` (drop white space back to the start
//!   of the line, for `#if` lines), `AlwaysFits` (text the fitter ignores),
//!   `Region` and directive text that the fitter ignores have no Ruff
//!   counterpart. C# directives use a hard break in a dedent-to-root group. Leading and trailing comments are the framework's (see
//!   [`crate::comments`]), not documents.
//! - **Trailing line comments.** CSharpier prints a `//` comment after the
//!   token before it and starts a new line for the next code; the framework
//!   prints it as a Ruff line suffix, which floats to the end of the line.
//!   The two agree when only punctuation follows (`a, // why`), but not for
//!   `public // why` followed by `static`. After a child whose last trailing
//!   comment is a line comment, the next document that starts with code from
//!   later in the source writes a hard line first (a no-op when the line has
//!   just broken), and a space right after the comment drops, as CSharpier
//!   drops it.
//! - [`Doc::ForceFlat`] writes through Ruff's `RemoveSoftLinesBuffer`, which
//!   drops soft lines and turns lines into spaces, as CSharpier's
//!   `ForceFlat` does; groups inside that hold a hard line still break.

use std::rc::Rc;

use ruff_formatter::prelude as ruff;
use ruff_formatter::prelude::{Format, empty_line, expand_parent, hard_line_break, if_group_breaks, if_group_fits_on_line, indent_if_group_breaks, soft_line_break, soft_line_break_or_space, token};
use ruff_formatter::{
    Argument, Arguments, BestFitting, Buffer, FormatElement, FormatResult, GroupId,
    RemoveSoftLinesBuffer, format_element::LineMode, format_element::tag::Tag, write,
};
use tree_sitter::Node;

use crate::source::token as source_token;
use crate::{Context, Formatter, node};

/// The function behind [`Doc::Format`].
pub type WriteFn<'a> = dyn Fn(&mut Formatter<'_, '_, 'a>) -> FormatResult<()> + 'a;

/// A document: what a rule builds for a node before it prints.
#[derive(Clone)]
pub enum Doc<'a> {
    /// Nothing.
    Null,
    /// Fixed text, such as a keyword or punctuation the rule adds.
    Token(&'static str),
    /// Text the rule made, on one line.
    Text(Rc<str>),
    /// A token from the source, as written (a leaf node with no comments of
    /// its own to place).
    Leaf(Node<'a>),
    /// A child node, formatted through the language's rules with its
    /// comments.
    Node(Node<'a>),
    Concat(Vec<Doc<'a>>),
    Group(Rc<GroupDoc<'a>>),
    Indent(Rc<Doc<'a>>),
    Line(Line),
    /// The first part when the group breaks, the second when it is flat. The
    /// group is the one with the id, or else the enclosing one.
    IfBreak(Rc<(Doc<'a>, Doc<'a>)>, Option<GroupId>),
    /// Indented when the group with the id breaks.
    IndentIfBreak(Rc<Doc<'a>>, GroupId),
    /// CSharpier's `ConditionalGroup`: the first option that fits, else the
    /// last.
    Conditional(Rc<Vec<Doc<'a>>>),
    /// Breaks the enclosing group.
    BreakParent,
    /// The content with soft lines dropped and lines as spaces.
    ForceFlat(Rc<Doc<'a>>),
    /// Anything else the framework can write, such as comments or source
    /// text as written.
    Format(Rc<WriteFn<'a>>),
}

#[derive(Clone)]
pub struct GroupDoc<'a> {
    pub contents: Doc<'a>,
    /// CSharpier's `Break`: the group breaks whatever its width.
    pub expand: bool,
    pub id: Option<GroupId>,
}

/// The kinds of line.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Line {
    /// Nothing when flat, a line break when broken.
    Soft,
    /// A space when flat, a line break when broken.
    Normal,
    /// Always a line break, and a blank line when it follows another.
    Hard,
    /// A line break unless the line is still empty.
    HardIfNoPreviousLine,
    /// A line break with no indent after it.
    Literal,
}

// The fixed documents. Functions rather than constants, as a document's
// lifetime cannot shrink (it may hold a closure over the formatter).
pub fn null<'a>() -> Doc<'a> {
    Doc::Null
}
pub fn line<'a>() -> Doc<'a> {
    Doc::Line(Line::Normal)
}
pub fn soft_line<'a>() -> Doc<'a> {
    Doc::Line(Line::Soft)
}
pub fn hard_line<'a>() -> Doc<'a> {
    Doc::Line(Line::Hard)
}
pub fn hard_line_if_no_previous_line<'a>() -> Doc<'a> {
    Doc::Line(Line::HardIfNoPreviousLine)
}
pub fn literal_line<'a>() -> Doc<'a> {
    Doc::Line(Line::Literal)
}
pub fn break_parent<'a>() -> Doc<'a> {
    Doc::BreakParent
}

impl<'a> From<&'static str> for Doc<'a> {
    fn from(text: &'static str) -> Self {
        if text.is_empty() {
            Doc::Null
        } else {
            Doc::Token(text)
        }
    }
}

impl<'a> From<Vec<Doc<'a>>> for Doc<'a> {
    fn from(docs: Vec<Doc<'a>>) -> Self {
        concat(docs)
    }
}

impl<'a> From<Option<Doc<'a>>> for Doc<'a> {
    fn from(doc: Option<Doc<'a>>) -> Self {
        doc.unwrap_or(Doc::Null)
    }
}

impl Doc<'_> {
    pub fn is_null(&self) -> bool {
        matches!(self, Doc::Null)
    }

    pub fn is_hard_line(&self) -> bool {
        matches!(
            self,
            Doc::Line(Line::Hard | Line::HardIfNoPreviousLine | Line::Literal)
        )
    }
}

/// DOCS one after another. Nulls drop out, and one doc stands for itself.
pub fn concat<'a>(docs: Vec<Doc<'a>>) -> Doc<'a> {
    let mut docs: Vec<Doc<'a>> = docs.into_iter().filter(|doc| !doc.is_null()).collect();
    match docs.len() {
        0 => Doc::Null,
        1 => docs.pop().unwrap_or(Doc::Null),
        _ => Doc::Concat(docs),
    }
}

/// DOCS with SEPARATOR between each two.
pub fn join<'a>(separator: Doc<'a>, docs: impl IntoIterator<Item = Doc<'a>>) -> Doc<'a> {
    let mut out = Vec::new();
    for (index, doc) in docs.into_iter().enumerate() {
        if index > 0 {
            out.push(separator.clone());
        }
        out.push(doc);
    }
    concat(out)
}

pub fn group<'a>(contents: impl Into<Doc<'a>>) -> Doc<'a> {
    Doc::Group(Rc::new(GroupDoc {
        contents: contents.into(),
        expand: false,
        id: None,
    }))
}

pub fn group_with_id<'a>(id: GroupId, contents: impl Into<Doc<'a>>) -> Doc<'a> {
    Doc::Group(Rc::new(GroupDoc {
        contents: contents.into(),
        expand: false,
        id: Some(id),
    }))
}

/// A group that breaks whatever its width.
pub fn expanded_group<'a>(contents: impl Into<Doc<'a>>) -> Doc<'a> {
    Doc::Group(Rc::new(GroupDoc {
        contents: contents.into(),
        expand: true,
        id: None,
    }))
}

pub fn indent<'a>(contents: impl Into<Doc<'a>>) -> Doc<'a> {
    match contents.into() {
        Doc::Null => Doc::Null,
        contents => Doc::Indent(Rc::new(contents)),
    }
}

pub fn indent_if<'a>(condition: bool, contents: impl Into<Doc<'a>>) -> Doc<'a> {
    if condition {
        indent(contents)
    } else {
        contents.into()
    }
}

pub fn if_break<'a>(
    break_contents: impl Into<Doc<'a>>,
    flat_contents: impl Into<Doc<'a>>,
    id: Option<GroupId>,
) -> Doc<'a> {
    Doc::IfBreak(Rc::new((break_contents.into(), flat_contents.into())), id)
}

pub fn indent_if_break<'a>(contents: impl Into<Doc<'a>>, id: GroupId) -> Doc<'a> {
    Doc::IndentIfBreak(Rc::new(contents.into()), id)
}

/// CSharpier's `ConditionalGroup`.
pub fn conditional_group<'a>(options: Vec<Doc<'a>>) -> Doc<'a> {
    Doc::Conditional(Rc::new(options))
}

pub fn force_flat<'a>(contents: impl Into<Doc<'a>>) -> Doc<'a> {
    Doc::ForceFlat(Rc::new(contents.into()))
}

/// Text the rule made. Use [`Doc::Token`] (or a `&'static str`) for fixed text.
pub fn text<'a>(value: impl Into<Rc<str>>) -> Doc<'a> {
    let value = value.into();
    if value.is_empty() {
        Doc::Null
    } else {
        Doc::Text(value)
    }
}

pub fn leaf(node: Node<'_>) -> Doc<'_> {
    Doc::Leaf(node)
}

/// Literal source between two syntax nodes, including whitespace.
pub fn source_range<'a>(range: std::ops::Range<usize>) -> Doc<'a> {
    format(move |f| write!(f, [crate::source::token_range(range.clone())]))
}

pub fn child(node: Node<'_>) -> Doc<'_> {
    Doc::Node(node)
}

/// A child if there is one, else nothing.
pub fn child_or_null(node: Option<Node<'_>>) -> Doc<'_> {
    node.map_or(Doc::Null, Doc::Node)
}

/// Anything the framework can write.
pub fn format<'a>(
    write: impl Fn(&mut Formatter<'_, '_, 'a>) -> FormatResult<()> + 'a,
) -> Doc<'a> {
    Doc::Format(Rc::new(write))
}

/// CSharpier's `DocUtilities.ContainsBreak`: whether DOC holds a hard line,
/// a break parent or a group that must break, outside conditional groups
/// and the broken side of an if-break. A child node counts as no break, as
/// its document is not built yet.
pub fn contains_break(doc: &Doc<'_>) -> bool {
    match doc {
        Doc::Line(line) => *line != Line::Soft && *line != Line::Normal,
        Doc::BreakParent => true,
        Doc::Group(group) => group.expand || contains_break(&group.contents),
        Doc::Indent(contents) | Doc::IndentIfBreak(contents, _) | Doc::ForceFlat(contents) => {
            contains_break(contents)
        }
        Doc::Concat(docs) => docs.iter().any(contains_break),
        Doc::IfBreak(contents, _) => contains_break(&contents.1),
        _ => false,
    }
}

/// CSharpier's `DocUtilities.RemoveInitialDoubleHardLine`: drops the second
/// of two hard lines at the start of DOCS, looking into the first doc that
/// is not a hard line.
pub fn remove_initial_double_hard_line(docs: &mut [Doc<'_>]) {
    let mut seen = false;
    remove_in_list(docs, &mut seen);
}

fn remove_in_list(docs: &mut [Doc<'_>], seen: &mut bool) {
    for doc in docs.iter_mut() {
        if matches!(doc, Doc::Line(Line::Hard)) {
            if *seen {
                *doc = Doc::Null;
                return;
            }
            *seen = true;
        } else if doc.is_null() {
            continue;
        } else {
            remove_in_doc(doc, seen);
            return;
        }
    }
}

fn remove_in_doc(doc: &mut Doc<'_>, seen: &mut bool) {
    match doc {
        Doc::Concat(docs) => remove_in_list(docs, seen),
        Doc::Indent(contents) => {
            let contents = Rc::make_mut(contents);
            if matches!(contents, Doc::Line(Line::Hard)) {
                if *seen {
                    *contents = Doc::Null;
                } else {
                    *seen = true;
                }
            } else {
                remove_in_doc(contents, seen);
            }
        }
        Doc::Group(group) => {
            let group = Rc::make_mut(group);
            if matches!(group.contents, Doc::Line(Line::Hard)) {
                if *seen {
                    group.contents = Doc::Null;
                } else {
                    *seen = true;
                }
            } else {
                remove_in_doc(&mut group.contents, seen);
            }
        }
        _ => {}
    }
}

impl<'a> Format<Context<'a>> for Doc<'a> {
    fn fmt(&self, f: &mut Formatter<'_, '_, 'a>) -> FormatResult<()> {
        if let Some(end) = f.context().comments().pending_break() {
            match self {
                Doc::Null | Doc::BreakParent | Doc::Concat(_) | Doc::Format(_) => {}
                // A line that may print flat breaks here: the comment ends
                // its line.
                Doc::Line(Line::Soft | Line::Normal) => {
                    f.context().comments().set_pending_break(None);
                    return write!(f, [hard_line_break()]);
                }
                Doc::Line(_) => f.context().comments().set_pending_break(None),
                // CSharpier drops a space after a trailing comment.
                Doc::Token(" ") => return Ok(()),
                // Punctuation goes before the comment, unless it came after
                // it in the source.
                Doc::Token("," | ";")
                    if !f.context().source()[end..].trim_start().starts_with([',', ';']) => {}
                Doc::Leaf(node) | Doc::Node(node) if node.start_byte() < end => {}
                Doc::Leaf(_)
                | Doc::Node(_)
                | Doc::Token(_)
                | Doc::Text(_)
                | Doc::Group(_)
                | Doc::Indent(_)
                | Doc::IfBreak(..)
                | Doc::IndentIfBreak(..)
                | Doc::Conditional(_)
                | Doc::ForceFlat(_) => {
                    if starts_with_text(self) {
                        f.context().comments().set_pending_break(None);
                        write!(f, [hard_line_break()])?;
                        // A token that opens with a space (` = `) starts
                        // the new line without it.
                        if let Doc::Token(value) = self
                            && value.starts_with(' ')
                        {
                            return write!(f, [token(value.trim_start())]);
                        }
                    }
                }
            }
        }
        match self {
            Doc::Null => Ok(()),
            Doc::BreakParent => write!(f, [expand_parent()]),
            Doc::Token(value) => write!(f, [token(value)]),
            Doc::Text(value) => write!(f, [ruff::text(value)]),
            Doc::Leaf(leaf) => write!(f, [source_token(*leaf)]),
            Doc::Node(child) => {
                write!(f, [node(*child)])?;
                // CSharpier starts a new line for the code after a trailing
                // line comment, where Ruff's line suffix would carry it on.
                let comments = f.context().comments().clone();
                let own_line = comments.trailing(*child).any(|comment| comment.lines_before > 0);
                if let Some(last) = comments.trailing(*child).last()
                    && (own_line || last.ends_line(&f.context().spec().comments))
                {
                    comments.set_pending_break(Some(last.end()));
                }
                Ok(())
            }
            Doc::Concat(docs) => {
                for doc in docs {
                    doc.fmt(f)?;
                }
                Ok(())
            }
            Doc::Group(group_doc) => {
                let forced = GROUPS.with(|groups| {
                    let (expand, _) = groups.get();
                    groups.set((expand, true));
                    expand
                });
                write!(
                    f,
                    [ruff::group(&group_doc.contents)
                        .with_id(group_doc.id)
                        .should_expand(group_doc.expand || forced)]
                )
            }
            Doc::Indent(contents) => write!(f, [ruff::indent(contents.as_ref())]),
            Doc::Line(line) => write_line(*line, f),
            Doc::IfBreak(contents, id) => write!(
                f,
                [
                    if_group_breaks(&contents.0).with_group_id(*id),
                    if_group_fits_on_line(&contents.1).with_group_id(*id)
                ]
            ),
            Doc::IndentIfBreak(contents, id) => {
                write!(f, [indent_if_group_breaks(contents.as_ref(), *id)])
            }
            Doc::Conditional(options) => write_conditional(options, f),
            Doc::ForceFlat(contents) => {
                let mut buffer = RemoveSoftLinesBuffer::new(f);
                write!(buffer, [contents.as_ref()])
            }
            Doc::Format(write) => write(f),
        }
    }
}

thread_local! {
    /// Whether the groups being written must break, and whether one has
    /// been written, for the node whose own document is being written (see
    /// [`own_groups`]).
    static GROUPS: std::cell::Cell<(bool, bool)> = const { std::cell::Cell::new((false, false)) };
}

/// Starts writing a node's own document: its groups break when EXPAND.
/// Returns what to give [`end_own_groups`] when the document is written.
pub fn own_groups(expand: bool) -> (bool, bool) {
    GROUPS.with(|groups| groups.replace((expand, false)))
}

/// Ends what [`own_groups`] started, given what it returned: whether the
/// node's own document wrote a group.
pub fn end_own_groups(saved: (bool, bool)) -> bool {
    GROUPS.with(|groups| groups.replace(saved)).1
}

/// Whether DOC starts with code rather than a line, so that a trailing line
/// comment before it must end its line first.
fn starts_with_text(doc: &Doc<'_>) -> bool {
    match doc {
        Doc::Token(_) | Doc::Text(_) | Doc::Leaf(_) | Doc::Node(_) => true,
        Doc::Group(group) => starts_with_text(&group.contents),
        Doc::Indent(contents) | Doc::IndentIfBreak(contents, _) | Doc::ForceFlat(contents) => {
            starts_with_text(contents)
        }
        Doc::Concat(docs) => docs
            .iter()
            .find(|doc| !doc.is_null())
            .is_some_and(starts_with_text),
        Doc::Conditional(options) => options.first().is_some_and(starts_with_text),
        Doc::IfBreak(..) | Doc::Line(_) | Doc::BreakParent | Doc::Null | Doc::Format(_) => false,
    }
}

fn write_line(line: Line, f: &mut Formatter<'_, '_, '_>) -> FormatResult<()> {
    match line {
        Line::Soft => write!(f, [soft_line_break()]),
        Line::Normal => write!(f, [soft_line_break_or_space()]),
        Line::HardIfNoPreviousLine => write!(f, [hard_line_break()]),
        Line::Hard => {
            if follows_line_break(f.elements()) {
                write!(f, [empty_line()])
            } else {
                write!(f, [hard_line_break()])
            }
        }
        Line::Literal => write!(f, [ruff::text("\n")]),
    }
}

/// Whether the last thing in ELEMENTS that prints is a hard line break,
/// looking past the starts and ends of groups and indents.
fn follows_line_break(elements: &[FormatElement]) -> bool {
    for element in elements.iter().rev() {
        match element {
            FormatElement::Line(LineMode::Hard | LineMode::Empty) => return true,
            FormatElement::Tag(tag) if is_layout_tag(tag) => continue,
            FormatElement::ExpandParent => continue,
            _ => return false,
        }
    }
    false
}

fn is_layout_tag(tag: &Tag) -> bool {
    matches!(
        tag,
        Tag::StartGroup(_)
            | Tag::EndGroup
            | Tag::StartIndent
            | Tag::EndIndent
            | Tag::StartAlign(_)
            | Tag::EndAlign
            | Tag::StartDedent(_)
            | Tag::EndDedent
            | Tag::StartIndentIfGroupBreaks(_)
            | Tag::EndIndentIfGroupBreaks
    )
}

/// One option of a conditional group, which resets the count of written
/// comments before it formats when it is not the first.
struct Variant<'d, 'a> {
    doc: &'d Doc<'a>,
    restore: Option<Rc<crate::comments::Snapshot>>,
    expand: bool,
}

impl<'a> Format<Context<'a>> for Variant<'_, 'a> {
    fn fmt(&self, f: &mut Formatter<'_, '_, 'a>) -> FormatResult<()> {
        if let Some(snapshot) = &self.restore {
            f.context().comments().restore(snapshot);
        }
        if self.expand {
            write!(f, [ruff::group(self.doc).should_expand(true)])
        } else {
            self.doc.fmt(f)
        }
    }
}

fn write_conditional<'a>(options: &[Doc<'a>], f: &mut Formatter<'_, '_, 'a>) -> FormatResult<()> {
    match options {
        [] => Ok(()),
        [only] => only.fmt(f),
        _ => {
            let snapshot = Rc::new(f.context().comments().snapshot());
            let last = options.len() - 1;
            let variants: Vec<Variant<'_, 'a>> = options
                .iter()
                .enumerate()
                .map(|(index, doc)| Variant {
                    doc,
                    restore: (index > 0).then(|| snapshot.clone()),
                    expand: index > 0 && index < last,
                })
                .collect();
            let arguments: Vec<Argument<'_, Context<'a>>> =
                variants.iter().map(Argument::new).collect();
            write!(
                f,
                [BestFitting::from_arguments_unchecked(Arguments::new(
                    &arguments
                ))]
            )
        }
    }
}
