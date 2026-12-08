//! Layouts that many languages share. Each takes nodes and writes them through
//! [`crate::node`], so the language's own rules still decide each one.

use ruff_formatter::prelude::*;
use ruff_formatter::{FormatResult, write};
use tree_sitter::Node;

use crate::comments::{
    Comments, SourceComment, dangling_comments, leading_comments, trailing_comments,
};
use crate::source::{as_written_range, newlines_between};
use crate::doc::{self, Doc};
use crate::{Context, Formatter, node};

/// ITEMS one to a line, such as the statements of a block or the members of
/// a class, each with its comments. A blank line stays between two items
/// where the author left at least one, and never more than one. Comments
/// among ITEMS are left out, as they are attached to the items.
///
/// An off region, from a comment naming one of [`crate::comments::Off::start`]
/// to one naming one of [`crate::comments::Off::end`] (or to the last item
/// when there is none), prints as written.
pub fn lines<'n, 'a>(items: &'n [Node<'a>]) -> Lines<'n, 'a> {
    Lines {
        items,
        blank: None,
        after: None,
    }
}

/// What goes after an item, given the item and whether it is the last.
pub type AfterItem<'n, 'a> = &'n dyn Fn(Node<'a>, bool) -> Doc<'a>;

/// Decides whether a blank line goes between two items, given whether the
/// author left one.
pub type BlankLine<'n, 'a> = &'n dyn Fn(Node<'a>, Node<'a>, bool) -> bool;

#[derive(Clone, Copy)]
pub struct Lines<'n, 'a> {
    items: &'n [Node<'a>],
    blank: Option<BlankLine<'n, 'a>>,
    after: Option<AfterItem<'n, 'a>>,
}

impl<'n, 'a> Lines<'n, 'a> {
    /// Lets the language decide where blank lines go between two items,
    /// such as CSharpier's blank line before every method. Off regions keep
    /// the author's blank lines.
    pub fn blank_lines(mut self, blank: BlankLine<'n, 'a>) -> Self {
        self.blank = Some(blank);
        self
    }

    /// Writes something after each item and its comments, such as the
    /// comma between enum members.
    pub fn after_each(mut self, after: AfterItem<'n, 'a>) -> Self {
        self.after = Some(after);
        self
    }
}

impl<'a> Format<Context<'a>> for Lines<'_, 'a> {
    fn fmt(&self, f: &mut Formatter<'_, '_, 'a>) -> FormatResult<()> {
        let comments = f.context().comments().clone();
        let source = f.context().source();
        let items: Vec<Node<'a>> = self
            .items
            .iter()
            .copied()
            .filter(|&item| !comments.is_comment(item))
            .collect();
        // The end of what has been written, and the offset before which the
        // next item's leading comments are already written.
        let mut previous_end: Option<usize> = None;
        let mut index = 0;
        let mut after_region = false;
        while index < items.len() {
            let item = items[index];
            let after = previous_end.unwrap_or(0);
            // CSharpier looks for an end switch first: an item whose leading
            // comments end a region starts none, even after a start switch.
            let leading = || comments.leading(item).filter(|comment| comment.start() >= after);
            let start = leading()
                .find(|comment| comments.starts_off(comment, source))
                .filter(|_| !leading().any(|comment| comments.ends_off(comment, source)))
                .copied();
            if let Some(previous_end) = previous_end {
                let start = comments.start_with_leading(item, after);
                // An item may end with its line break (a preprocessor line).
                let previous_end = source[..previous_end].trim_end().len();
                let left = newlines_between(source, previous_end, start) >= 2;
                // Around an off region the author's blank lines stand, as
                // CSharpier adds none of its own there.
                let near_region = after_region || switch_at(&comments, source, item, after);
                let blank = match (self.blank, index) {
                    (Some(blank), 1..) if !near_region => blank(items[index - 1], item, left),
                    _ => left,
                };
                after_region = false;
                if blank {
                    write!(f, [empty_line()])?;
                } else {
                    write!(f, [hard_line_break()])?;
                }
            }
            // A region that holds no item, its start and end both leading
            // the same item, leaves that item and its comments as usual.
            let region = start
                .map(|start| (off_region(&comments, source, &items[index..], &start), start))
                .filter(|(region, _)| region.items > 0);
            let Some((region, start)) = region else {
                write!(f, [node(item).after(after)])?;
                if let Some(after_item) = self.after {
                    write!(f, [after_item(item, index + 1 == items.len())])?;
                }
                previous_end = Some(comments.end_with_trailing(item));
                index += 1;
                continue;
            };

            // An off region: the comments before its start, then the source
            // as written, with every blank line, up to its last item.
            write!(
                f,
                [leading_comments(item).after(after).before(start.start())]
            )?;
            let parent = item.parent().unwrap_or(item);
            let last = items[index + region.items - 1];
            index += region.items;
            match region.rest {
                Rest::Leading => {
                    // The end comment leads the item after the region, which
                    // prints as usual with its comments, as in CSharpier,
                    // where the comment is that item's leading trivia.
                    let end = comments.end_with_trailing(last);
                    write!(f, [as_written_range(parent, start.start()..end).raw()])?;
                    previous_end = Some(end);
                    after_region = true;
                }
                Rest::Trailing => {
                    // The end comment trails the region's last item.
                    write!(
                        f,
                        [
                            as_written_range(parent, start.start()..region.end).raw(),
                            trailing_comments(last).after(region.end)
                        ]
                    )?;
                    previous_end = Some(comments.end_with_trailing(last));
                }
            }
        }
        Ok(())
    }
}

/// Whether a leading comment of ITEM from AFTER on starts or ends an off
/// region.
fn switch_at(comments: &Comments<'_>, source: &str, item: Node<'_>, after: usize) -> bool {
    comments.leading(item).any(|comment| {
        comment.start() >= after
            && (comments.starts_off(comment, source) || comments.ends_off(comment, source))
    })
}

struct Region {
    /// Where the region's text ends.
    end: usize,
    /// How many items it holds whole.
    items: usize,
    rest: Rest,
}

enum Rest {
    /// The region ends inside the leading comments of the item after it.
    Leading,
    /// The region ends inside the trailing comments of its last item.
    Trailing,
}

/// The off region that START, a leading comment of `items[0]`, opens.
fn off_region(
    comments: &Comments<'_>,
    source: &str,
    items: &[Node<'_>],
    start: &SourceComment<'_>,
) -> Region {
    let is_end = |comment: &&SourceComment<'_>| {
        comment.start() > start.start() && comments.ends_off(comment, source)
    };
    for (index, &item) in items.iter().enumerate() {
        if let Some(end) = comments.leading(item).find(is_end) {
            return Region {
                end: end.end(),
                items: index,
                rest: Rest::Leading,
            };
        }
        if let Some(end) = comments.trailing(item).find(is_end) {
            return Region {
                end: end.end(),
                items: index + 1,
                rest: Rest::Trailing,
            };
        }
    }
    // No end: the region runs to the end of the last item.
    let last = items[items.len() - 1];
    Region {
        end: comments.end_with_trailing(last),
        items: items.len(),
        rest: Rest::Trailing,
    }
}

/// [`braced`] for ITEMS with the author's blank lines.
pub fn braced_lines<'n, 'a>(
    block: Node<'a>,
    items: &'n [Node<'a>],
) -> impl Format<Context<'a>> + 'n {
    braced(block, lines(items))
}

/// `{`, then ITEMS one to a line and indented, then `}` on its own line, with
/// BLOCK's dangling comments: one on the line of the `{` stays there, and the
/// others, in an empty block, go inside it. An empty block is `{` and `}` on
/// two lines. The caller writes whatever goes before the `{`, a line break or
/// a space, as the language wants.
pub fn braced<'n, 'a>(block: Node<'a>, items: Lines<'n, 'a>) -> impl Format<Context<'a>> + 'n {
    format_with(move |f: &mut Formatter<'_, '_, 'a>| {
        let comments = f.context().comments().clone();
        let empty = items.items.iter().all(|&item| comments.is_comment(item));
        let own_line = comments
            .dangling(block)
            .any(|comment| comment.lines_before > 0);
        write!(f, [token("{"), dangling_comments(block).same_line()])?;
        if empty && !own_line {
            return write!(f, [hard_line_break(), token("}")]);
        }
        let inside = format_with(|f: &mut Formatter<'_, '_, 'a>| {
            write!(f, [items])?;
            if own_line {
                if !empty {
                    write!(f, [hard_line_break()])?;
                }
                write!(f, [dangling_comments(block).own_line()])?;
            }
            Ok(())
        });
        write!(f, [block_indent(&inside), token("}")])
    })
}

/// CSharpier's `SeparatedSyntaxList.Print`, for a list whose items are
/// already documents: each item but the last followed by a comma and
/// AFTER_SEPARATOR. A trailing comma in the source stays when the group
/// breaks and goes when it is flat.
pub fn separated<'a>(items: Vec<Doc<'a>>, after_separator: Doc<'a>, trailing_comma: bool) -> Doc<'a> {
    let count = items.len();
    let mut docs = Vec::with_capacity(count * 3);
    for (index, item) in items.into_iter().enumerate() {
        docs.push(item);
        if index + 1 < count {
            docs.push(Doc::Token(","));
            docs.push(after_separator.clone());
        } else if trailing_comma {
            docs.push(doc::if_break(",", doc::null(), None));
        }
    }
    doc::concat(docs)
}

/// The items of a bracketed, comma-separated list NODE, such as an argument
/// or parameter list: the nodes between the separators, comments left out
/// (they are attached to the items), and whether a comma ends the list.
/// Most items are one node; some grammars leave an item's parts loose in
/// the list.
pub fn list_items<'a>(node: Node<'a>, comments: &Comments<'a>) -> (Vec<Vec<Node<'a>>>, bool) {
    let mut items: Vec<Vec<Node<'a>>> = Vec::new();
    let mut current: Vec<Node<'a>> = Vec::new();
    let mut trailing = false;
    let children = crate::tree::children(node);
    let last = children.len().saturating_sub(1);
    for (index, child) in children.into_iter().enumerate() {
        let bracket = !child.is_named() && (index == 0 || index == last);
        if bracket || comments.is_comment(child) {
            continue;
        }
        if !child.is_named() && child.kind() == "," {
            trailing = true;
            if !current.is_empty() {
                items.push(std::mem::take(&mut current));
            }
            continue;
        }
        trailing = false;
        current.push(child);
    }
    if !current.is_empty() {
        items.push(current);
    }
    (items, trailing)
}

/// A parenthesized or bracketed list. When it breaks, each item has its
/// own line and the closing delimiter lines up with the opening line.
pub fn argument_list<'a>(
    owner: Node<'a>,
    open: &'static str,
    close: &'static str,
    items: Vec<Doc<'a>>,
    trailing_comma: bool,
) -> Doc<'a> {
    if items.is_empty() {
        return doc::concat(vec![
            open.into(),
            doc::format(move |f| write!(f, [dangling_comments(owner).soft_block_indent()])),
            close.into(),
        ]);
    }
    doc::group(vec![
        open.into(),
        doc::format(move |f| write!(f, [dangling_comments(owner).same_line()])),
        doc::indent(vec![
            doc::soft_line(),
            separated(items, doc::line(), trailing_comma),
        ]),
        doc::soft_line(),
        close.into(),
    ])
}

/// A chain with breaks before its operators. The caller decides which
/// operators share a precedence level and whether the context indents them.
pub fn binary_chain<'a>(first: Doc<'a>, rest: Vec<Doc<'a>>, indent: bool) -> Doc<'a> {
    doc::group(vec![first, doc::indent_if(indent, rest)])
}

/// A member chain. Keep each run of properties with its call, then break
/// before the next run when the whole chain does not fit.
pub fn call_chain<'a>(head: Doc<'a>, groups: Vec<(usize, Doc<'a>)>, separator: Doc<'a>) -> Doc<'a> {
    if groups.is_empty() {
        return doc::group(head);
    }
    let mut rest = Vec::with_capacity(2 * groups.len());
    for (extra_indent, group) in groups {
        let mut line = doc::concat(vec![separator.clone(), doc::group(group)]);
        for _ in 0..extra_indent {
            line = doc::indent(line);
        }
        rest.push(line);
    }
    doc::group(vec![head, doc::indent(rest)])
}

/// ITEMS filling each line: SEPARATOR between two items prints flat while
/// the next item still fits on the line, and breaks the line when it does
/// not, as Prettier's `fill` (rustfmt's "mixed" lists).
pub fn fill<'a>(separator: Doc<'a>, items: Vec<Doc<'a>>) -> Doc<'a> {
    doc::format(move |f| {
        let mut fill = f.fill();
        for item in &items {
            fill.entry(&separator, item);
        }
        fill.finish()
    })
}
