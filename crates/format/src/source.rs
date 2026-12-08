//! Text taken from the source: one token as written, or a stretch of lines
//! re-indented to where the printer puts them.

use std::ops::Range;

use ruff_formatter::prelude::*;
use ruff_formatter::{FormatResult, write};
use ruff_text_size::{TextRange, TextSize};
use tree_sitter::Node;

use crate::{Context, Formatter};

/// NODE's text as written, counting the comments inside it as written (see
/// [`crate::comments`]). Meant for tokens, which hold no line break; a
/// longer node keeps its inner lines exactly, which [`as_written`] avoids.
pub fn token(node: Node<'_>) -> SourceToken {
    token_range(node.byte_range())
}

/// Copies a source span, keeping any embedded newlines and whitespace.
pub fn token_range(range: Range<usize>) -> SourceToken {
    SourceToken { range }
}

pub struct SourceToken {
    range: Range<usize>,
}

thread_local! {
    static MAP_TOKENS: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    /// The end of each token marked, by its start.
    static MAPPED_ENDS: std::cell::RefCell<std::collections::HashMap<usize, usize>> =
        std::cell::RefCell::new(std::collections::HashMap::new());
}

/// The end of each token marked since the last call, by its start.
pub(crate) fn take_mapped_ends() -> std::collections::HashMap<usize, usize> {
    MAPPED_ENDS.with(|ends| std::mem::take(&mut *ends.borrow_mut()))
}

/// Whether each source token marks where it prints, so that a language can
/// tell which source tokens share an output line; returns the setting it
/// replaces. A mark holds the token's start plus one: offset 0 is what
/// rules use for a mark that stands for nothing.
pub fn map_tokens(on: bool) -> bool {
    MAP_TOKENS.with(|map| map.replace(on))
}

impl Format<Context<'_>> for SourceToken {
    fn fmt(&self, f: &mut Formatter<'_, '_, '_>) -> FormatResult<()> {
        f.context().comments().mark_written(self.range.clone());
        if MAP_TOKENS.with(|map| map.get()) {
            let start = u32::try_from(self.range.start + 1).unwrap_or(u32::MAX);
            source_position(TextSize::new(start)).fmt(f)?;
            MAPPED_ENDS.with(|ends| ends.borrow_mut().insert(self.range.start, self.range.end));
        }
        source_text_slice(text_range(&self.range)).fmt(f)
    }
}

fn text_range(range: &Range<usize>) -> TextRange {
    // Sources over 4 GB do not reach here: Tree-sitter's offsets are u32 too.
    let size = |offset: usize| TextSize::try_from(offset).unwrap_or(TextSize::new(u32::MAX));
    TextRange::new(size(range.start), size(range.end))
}

/// NODE's text, with its lines moved to the printer's indent. A line keeps
/// its indent relative to NODE's first line, and loses white space at its end,
/// unless it starts or ends inside a string or comment that spans lines (see
/// [`crate::Spec::keep_inside`]): those lines stay exactly as written. Runs of
/// blank lines become one, unless [`AsWritten::raw`]. The comments inside count as written (see
/// [`crate::comments`]); the node's own leading and trailing comments lie
/// outside it and are [`crate::node`]'s to write.
pub fn as_written(node: Node<'_>) -> AsWritten<'_> {
    AsWritten {
        node,
        range: node.byte_range(),
        raw: false,
    }
}

/// [`as_written`] for part of NODE: the bytes in RANGE, which must lie inside it.
pub fn as_written_range(node: Node<'_>, range: Range<usize>) -> AsWritten<'_> {
    AsWritten {
        node,
        range,
        raw: false,
    }
}

pub struct AsWritten<'a> {
    node: Node<'a>,
    range: Range<usize>,
    raw: bool,
}

impl AsWritten<'_> {
    /// Writes the lines after the first exactly where they are in the
    /// source, every blank line kept, losing only white space at their ends
    /// (outside strings and comments): how CSharpier prints the code its
    /// off switches cover.
    pub fn raw(mut self) -> Self {
        self.raw = true;
        self
    }
}

impl<'a> Format<Context<'a>> for AsWritten<'a> {
    fn fmt(&self, f: &mut Formatter<'_, '_, 'a>) -> FormatResult<()> {
        let source = f.context().source();
        // The comments inside the range reach the output with it.
        f.context().comments().mark_written(self.range.clone());
        let kept = kept_ranges(f.context().spec().keep_inside, self.node, &self.range);
        // Where a comment that keeps its trailing white space ends.
        let comment_ends = if f.context().spec().comments.keep_trailing_space {
            comment_ends(f.context().spec().comments.kinds, self.node, &self.range)
        } else {
            Vec::new()
        };
        let inside = |offset: usize| {
            kept.iter()
                .any(|range| range.start < offset && offset < range.end)
                || comment_ends.contains(&offset)
        };
        let text = &source[self.range.clone()];
        let line_start = source[..self.range.start]
            .rfind('\n')
            .map_or(0, |at| at + 1);
        let base = indent_of(&source[line_start..]);

        let comments = f.context().spec().comments;
        // Move aligned continuation lines with the opening line. Keep the
        // comment as written when a line is outdented or would become empty,
        // since the printer merges adjacent hard lines on an empty line.
        if !self.raw
            && comments.reindent_block
            && comments.kinds.contains(&self.node.kind())
            && self.range == self.node.byte_range()
            && (comments.is_block)(text)
            && text.contains('\n')
            && text.split('\n').skip(1).all(|line| line.len() > base.len() && line.starts_with(base))
        {
            let mut lines = text.split('\n');
            write_text(f, lines.next().unwrap())?;
            for line in lines {
                write!(f, [hard_line_break()])?;
                write_text(f, line.strip_prefix(base).unwrap())?;
            }
            return Ok(());
        }

        if self.raw {
            let mut offset = self.range.start;
            let mut lines = Vec::new();
            for line in text.split('\n') {
                let end = offset + line.len();
                offset = end + 1;
                lines.push(if inside(end) { line } else { line.trim_end() });
            }
            // Ruff prints the line breaks inside a text as they are, with
            // no indent after them.
            return write_text(f, &lines.join("\n"));
        }

        // The text so far that the printer must not break or indent.
        let mut pending = String::new();
        let mut blank = false;
        let mut offset = self.range.start;
        for (index, line) in text.split('\n').enumerate() {
            let start = offset;
            let end = start + line.len();
            offset = end + 1;
            let line = if inside(end) { line } else { line.trim_end() };
            if index == 0 {
                pending.push_str(line);
            } else if inside(start) {
                pending.push('\n');
                pending.push_str(line);
                blank = false;
            } else if line.is_empty() {
                blank = true;
            } else {
                write_text(f, &pending)?;
                pending.clear();
                if blank {
                    write!(f, [empty_line()])?;
                } else {
                    write!(f, [hard_line_break()])?;
                }
                blank = false;
                pending.push_str(line.strip_prefix(base).unwrap_or_else(|| line.trim_start()));
            }
        }
        write_text(f, &pending)
    }
}

fn write_text(f: &mut Formatter<'_, '_, '_>, value: &str) -> FormatResult<()> {
    if value.is_empty() {
        Ok(())
    } else {
        text(value).fmt(f)
    }
}

/// The spaces and tabs at the start of LINE.
fn indent_of(line: &str) -> &str {
    let rest = line.trim_start_matches([' ', '\t']);
    &line[..line.len() - rest.len()]
}

/// The outermost nodes under NODE, within RANGE, whose inside stays as written
/// and which span lines.
fn kept_ranges(
    keep_inside: fn(&str) -> bool,
    node: Node<'_>,
    range: &Range<usize>,
) -> Vec<Range<usize>> {
    let mut kept = Vec::new();
    let mut cursor = node.walk();
    'walk: loop {
        let current = cursor.node();
        let overlaps = current.start_byte() < range.end && range.start < current.end_byte();
        let keep = overlaps
            && keep_inside(current.kind())
            && current.start_position().row != current.end_position().row;
        if keep {
            kept.push(current.byte_range());
        }
        if overlaps && !keep && cursor.goto_first_child() {
            continue;
        }
        loop {
            if cursor.node() == node {
                break 'walk;
            }
            if cursor.goto_next_sibling() {
                break;
            }
            if !cursor.goto_parent() {
                break 'walk;
            }
        }
    }
    kept
}

/// The ends of the comments under NODE within RANGE, white space at the
/// end of their text left in.
fn comment_ends(kinds: &[&str], node: Node<'_>, range: &Range<usize>) -> Vec<usize> {
    let mut ends = Vec::new();
    let mut cursor = node.walk();
    'walk: loop {
        let current = cursor.node();
        let overlaps = current.start_byte() < range.end && range.start < current.end_byte();
        if overlaps && kinds.contains(&current.kind()) {
            ends.push(current.end_byte());
        } else if overlaps && cursor.goto_first_child() {
            continue;
        }
        loop {
            if cursor.node() == node {
                break 'walk;
            }
            if cursor.goto_next_sibling() {
                break;
            }
            if !cursor.goto_parent() {
                break 'walk;
            }
        }
    }
    ends
}

/// How many line breaks there are between two offsets.
pub fn newlines_between(source: &str, from: usize, to: usize) -> usize {
    source
        .get(from..to)
        .map_or(0, |gap| gap.bytes().filter(|&byte| byte == b'\n').count())
}
