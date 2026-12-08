//! Gives the old side the new side's breaks at the safe separators of start tags
//! that both sides share, so that an edit which pushes a tag over the width does
//! not show the whole tag as a new layout.

use super::layout::{column_at, columns, indent_at};
use super::safe_separators;
use super::scan::scan;
use crate::marks::Marks;
use crate::relayout::partners;
use crate::source::Source;
use std::collections::HashMap;
use std::ops::Range;

/// The old text with the new side's break or space at each safe separator whose
/// tokens on both sides are partners, in a start tag whose `<` is a partner too.
/// Nothing else changes. None when nothing does.
pub fn relayout(old: &Source, new: &Source, marks: &Marks) -> Option<String> {
    let partners = partners(old, new, &marks.links);
    let token_at = |source: &Source, offset: usize| {
        source.tokens.partition_point(|it| it.range.start < offset)
    };
    // Each safe separator of the new side, by where it starts, with the `<` of its
    // tag, and that tag's column and indent.
    let new_safe = safe_separators(&new.text);
    let mut new_gaps: HashMap<usize, (Range<usize>, usize, Place)> = HashMap::new();
    for tag in scan(&new.text).tags {
        let open = token_at(new, tag.range.start);
        let place = Place::of(&new.text, tag.range.start, &new_safe);
        for gap in tag.gaps.into_iter().filter(|gap| gap.safe) {
            new_gaps.insert(gap.range.start, (gap.range, open, place));
        }
    }
    let text = &old.text;
    let old_safe = safe_separators(text);
    let mut out = String::with_capacity(text.len());
    let mut copied = 0;
    for tag in scan(text).tags {
        let open = partners[token_at(old, tag.range.start)];
        out += &text[copied..tag.range.start];
        copied = tag.range.start;
        let place = Place {
            column: column_at(&out, out.len()),
            indent: indent_at(text, tag.range.start, &old_safe),
        };
        for gap in tag.gaps.into_iter().filter(|gap| gap.safe) {
            let after = token_at(old, gap.range.end);
            let (Some(a), Some(b)) = (partners[after - 1], partners.get(after).copied().flatten())
            else {
                continue;
            };
            if b != a + 1 {
                continue;
            }
            let start = new.tokens[a].range.end;
            let Some((range, new_open, new_place)) = new_gaps.get(&start) else {
                continue;
            };
            if Some(*new_open) != open || range.end != new.tokens[b].range.start {
                continue;
            }
            let gap_text = &new.text[range.clone()];
            out += &text[copied..gap.range.start];
            copied = gap.range.end;
            match gap_text.rfind('\n') {
                // The same indent from the tag's `<` as on the new side, or from the
                // indent of its line where the new side has it left of the `<`.
                Some(at) => {
                    let new_indent = columns(&gap_text[at + 1..]);
                    let (from, new_from) = match new_indent < new_place.column {
                        true => (place.indent, new_place.indent),
                        false => (place.column, new_place.column),
                    };
                    out.push('\n');
                    out += &" ".repeat((new_indent + from).saturating_sub(new_from));
                }
                None => out += gap_text,
            }
        }
    }
    out += &text[copied..];
    (out != *text).then_some(out)
}

/// Where a tag starts: its column, and the indent of its line.
#[derive(Clone, Copy)]
struct Place {
    column: usize,
    indent: usize,
}

impl Place {
    fn of(text: &str, at: usize, safe: &[Range<usize>]) -> Place {
        Place {
            column: column_at(text, at),
            indent: indent_at(text, at, safe),
        }
    }
}
