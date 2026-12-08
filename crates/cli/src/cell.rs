//! One line of code as it fits on the screen.

use crate::hunks::{Side, has_moved, is_whole};
use crate::terminal::{Paint, Style, visible};
use sanu::marks::Mark;
use sanu::rows::Cell;
use std::borrow::Cow;
use unicode_segmentation::UnicodeSegmentation;
use unicode_width::UnicodeWidthStr;

/// As terminals have it.
const TAB: usize = 8;

/// What the reader sees as one character.
struct Glyph<'a> {
    text: Cow<'a, str>,
    width: usize,
    paint: Paint,
}

/// A part of a line that fits in the width.
pub struct Strip {
    pub text: String,
    pub width: usize,
    /// Points at what changed, for output without colour. Empty when there is nothing
    /// to point at.
    pub pointers: String,
}

/// Always at least one strip.
pub fn strips(cell: &Cell, sign: Option<Side>, width: usize, style: Style) -> Vec<Strip> {
    let glyphs = glyphs(cell, sign);
    let is_space = |glyph: &Glyph| glyph.text.trim().is_empty();
    let indent: usize = glyphs
        .iter()
        .take_while(|glyph| is_space(glyph))
        .map(|glyph| glyph.width)
        .sum();
    // Deep code must keep some room for the rest of its line.
    let next_indent = (indent + 2).min(width / 2);

    let mut strips = vec![];
    let mut rest = glyphs.as_slice();
    loop {
        let margin = if strips.is_empty() { 0 } else { next_indent };
        let (strip, after) = rest.split_at(fitting(rest, width.saturating_sub(margin)));
        strips.push(write(strip, margin, style));
        rest = after;
        if rest.is_empty() {
            return strips;
        }
    }
}

/// How many glyphs to put on this line. It breaks after a space or a comma if that does not
/// leave the line half empty.
fn fitting(glyphs: &[Glyph], room: usize) -> usize {
    let mut used = 0;
    let mut good = None;
    for (index, glyph) in glyphs.iter().enumerate() {
        // One glyph at least, or we would never end.
        if used + glyph.width > room && index > 0 {
            return good.unwrap_or(index);
        }
        used += glyph.width;
        if matches!(glyph.text.as_ref(), " " | ",") && used * 2 > room {
            good = Some(index + 1);
        }
    }
    glyphs.len()
}

fn glyphs(cell: &Cell, sign: Option<Side>) -> Vec<Glyph<'_>> {
    let mut glyphs = vec![];
    let mut column = 0;
    let mut spans = spans(cell, sign).into_iter().peekable();
    for (at, text) in cell.text.grapheme_indices(true) {
        while spans.next_if(|(end, _)| *end <= at).is_some() {}
        let paint = spans.peek().map_or(Paint::Plain, |(_, paint)| *paint);
        let text = match text {
            "\t" => Cow::Owned(" ".repeat(TAB - column % TAB)),
            _ => visible(text),
        };
        let width = text.width();
        column += width;
        glyphs.push(Glyph { text, width, paint });
    }
    // A quiet band shows how far the code now starts, up to its first character.
    if cell.indent_change.is_some() {
        let indent = glyphs
            .iter_mut()
            .take_while(|glyph| glyph.text.trim().is_empty());
        for glyph in indent.filter(|glyph| glyph.paint == Paint::Plain) {
            glyph.paint = Paint::DepthBand;
        }
    }
    glyphs
}

/// The end of each stretch in bytes, and its paint.
fn spans(cell: &Cell, sign: Option<Side>) -> Vec<(usize, Paint)> {
    let Some(side) = sign else { return vec![] };
    let (whole, part, space) = match side {
        Side::Old => (Paint::Removed, Paint::RemovedPart, Paint::RemovedSpace),
        Side::New => (Paint::Added, Paint::AddedPart, Paint::AddedSpace),
    };
    let has_moved = has_moved(cell);
    if cell.changed && is_whole(cell) && !has_moved && !cell.text.trim().is_empty() {
        return vec![(cell.text.len(), whole)];
    }
    let mut marked: Vec<(std::ops::Range<usize>, bool)> = vec![];
    for token in cell.tokens.iter().filter(|it| it.mark != Mark::Unchanged) {
        let is_moved = token.mark == Mark::Moved;
        match marked.last_mut() {
            // The space between two tokens that changed goes with them.
            Some((last, was_moved))
                if *was_moved == is_moved
                    && cell.text[last.end..token.range.start].trim().is_empty() =>
            {
                last.end = token.range.end;
            }
            _ => marked.push((token.range.clone(), is_moved)),
        }
    }
    let spans = marked.into_iter().flat_map(|(range, is_moved)| {
        let is_space = cell.text[range.clone()].trim().is_empty();
        let paint = match (is_moved, is_space) {
            (true, _) => Paint::Moved,
            (false, true) => space,
            (false, false) => part,
        };
        [(range.start, Paint::Plain), (range.end, paint)]
    });
    spans.collect()
}

fn write(glyphs: &[Glyph], margin: usize, style: Style) -> Strip {
    let mut text = " ".repeat(margin);
    let mut pointers = " ".repeat(margin);
    let mut width = margin;
    for same in glyphs.chunk_by(|a, b| a.paint == b.paint) {
        let paint = same[0].paint;
        let joined: String = same.iter().map(|glyph| glyph.text.as_ref()).collect();
        let columns: usize = same.iter().map(|glyph| glyph.width).sum();
        let is_whole = matches!(
            paint,
            Paint::Plain
                | Paint::Removed
                | Paint::Added
                | Paint::Moved
                | Paint::Depth
                | Paint::DepthBand
        );
        pointers += &if is_whole { " " } else { "^" }.repeat(columns);
        text += &style.paint(paint, &joined);
        width += columns;
    }
    let has_pointers = !style.colour && pointers.contains('^');
    Strip {
        text,
        width,
        pointers: match has_pointers {
            true => pointers.trim_end().to_string(),
            false => String::new(),
        },
    }
}
