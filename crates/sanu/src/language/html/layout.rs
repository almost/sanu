//! The restricted layout: it changes only the safe separators of start tags, and
//! the check that two texts differ nowhere else.

use super::{Gap, refused_for_a_test, safe_separators, tags};
use crate::language::{Problem, Refusal};
use crate::source::{Kind, Source, Token};
use std::ops::Range;

/// Puts each start tag whose gaps are all safe on one line when it fits the width
/// from its column. If not, each attribute goes on a line of its own, lined up
/// under the first one. Where that column is past half the width, or deeper than
/// the indent of the tag's source line plus `UNDER_FIRST`, the attributes go at
/// that indent plus 4 instead, the first one too. So a line with many tags does
/// not move further right with each one. A tag with an unsafe gap, such as one
/// with a `{% %}` among its attributes, stays as written, and so does every byte
/// outside a safe separator: a long value or a run of text may still run past the
/// width.
pub fn format(text: &str, width: u16) -> Result<String, Refusal> {
    if let Some(refusal) = refused_for_a_test(text) {
        return Err(refusal);
    }
    let width = usize::from(width);
    let safe = safe_separators(text);
    let mut out = String::with_capacity(text.len());
    let mut copied = 0;
    for tag in tags(text) {
        if tag.gaps.is_empty() || !tag.gaps.iter().all(|gap| gap.safe) {
            continue;
        }
        out += &text[copied..tag.range.start];
        copied = tag.range.end;
        let column = column_at(&out, out.len());
        let parts = parts(text, &tag.range, &tag.gaps);
        let joined = parts.join(" ");
        if fits(&joined, column, width) {
            out += &joined;
            continue;
        }
        let indent = indent_at(text, tag.range.start, &safe);
        let under_first = column + columns(parts[0]) + 1;
        let deep = under_first > (width / 2).min(indent + UNDER_FIRST);
        let (first, at) = match deep && indent + 4 < under_first {
            true => (0, indent + 4),
            false => (1, under_first),
        };
        out += &parts[..=first].join(" ");
        for part in &parts[first + 1..] {
            out.push('\n');
            out += &" ".repeat(at);
            out += part;
        }
    }
    out += &text[copied..];
    Ok(out)
}

/// How much deeper than the indent of its source line a tag's attributes may line
/// up under its first one.
pub const UNDER_FIRST: usize = 12;

/// The indent of the line that holds this place, in columns. A line break in a
/// safe separator does not start a line, so the indent is the same in every layout
/// and a tag after a broken one does not go in further.
pub(super) fn indent_at(text: &str, mut at: usize, safe: &[Range<usize>]) -> usize {
    let start = loop {
        let Some(found) = text[..at].rfind('\n') else {
            break 0;
        };
        let holding = safe.partition_point(|gap| gap.end <= found);
        match safe.get(holding).filter(|gap| gap.start <= found) {
            Some(gap) => at = gap.start,
            None => break found + 1,
        }
    };
    let line = &text[start..];
    columns(&line[..line.len() - line.trim_start_matches([' ', '\t']).len()])
}

/// The column of a place in a text, from the start of its line.
pub(super) fn column_at(text: &str, at: usize) -> usize {
    columns(&text[text[..at].rfind('\n').map_or(0, |line| line + 1)..at])
}

/// Whether the two texts have the same tokens in the same order, and differ only
/// in gaps that are safe separators on both sides. The walk does not look at the
/// gaps between tokens, and lets a comment move, so this looks at both. A gap of a
/// start tag that is not a safe separator holds no token either, so this is what
/// refuses a change to it.
pub fn same_meaning(from: &Source, to: &Source) -> Result<(), Refusal> {
    let refuse = |problem, detail: String, token: usize| Refusal {
        problem,
        detail,
        from_line: Some(from.line_at(start_of(from, token))),
        to_line: Some(to.line_at(start_of(to, token))),
    };
    let count = from.tokens.len().max(to.tokens.len());
    for index in 0..count {
        let (a, b) = (from.tokens.get(index), to.tokens.get(index));
        if let (Some(a), Some(b)) = (a, b)
            && a.kind == b.kind
            && from.text[a.range.clone()] == to.text[b.range.clone()]
        {
            continue;
        }
        let show = |source: &Source, token: Option<&Token>| match token {
            None => "the end".to_string(),
            Some(token) => {
                let start: String = source.text[token.range.clone()].chars().take(40).collect();
                format!("{start:?}")
            }
        };
        let kinds = [a, b].map(|token| token.map(|token| token.kind));
        let problem = if kinds.contains(&Some(Kind::Comment)) {
            Problem::Comment
        } else if kinds.contains(&Some(Kind::String)) {
            Problem::String
        } else {
            Problem::Code
        };
        let detail = format!("{} against {}", show(from, a), show(to, b));
        return Err(refuse(problem, detail, index));
    }
    let (from_safe, to_safe) = (safe_separators(&from.text), safe_separators(&to.text));
    for index in 0..=count {
        let (a, b) = (gap_before(from, index), gap_before(to, index));
        if from.text[a.clone()] == to.text[b.clone()] {
            continue;
        }
        let safe = |all: &[Range<usize>], gap: &Range<usize>| {
            all.binary_search_by_key(&gap.start, |it| it.start)
                .is_ok_and(|found| all[found] == *gap)
        };
        if !(safe(&from_safe, &a) && safe(&to_safe, &b)) {
            let detail = "spaces changed outside a safe separator".to_string();
            return Err(refuse(Problem::Code, detail, index));
        }
    }
    Ok(())
}

/// The tag cut at its gaps: the `<` and name, then each attribute, the last one
/// with whatever comes before the `>` and the `>` itself.
fn parts<'a>(text: &'a str, tag: &Range<usize>, gaps: &[Gap]) -> Vec<&'a str> {
    let mut parts = vec![];
    let mut at = tag.start;
    for gap in gaps {
        parts.push(&text[at..gap.range.start]);
        at = gap.range.end;
    }
    parts.push(&text[at..tag.end]);
    parts
}

/// Whether every line of the tag fits, when its first line starts at `column`. A
/// value can hold a line break.
fn fits(tag: &str, column: usize, width: usize) -> bool {
    let mut lines = tag.split('\n');
    let first = lines.next().unwrap_or_default();
    column + columns(first) <= width && lines.all(|line| columns(line) <= width)
}

/// How wide a piece of one line is, with a tab to the next multiple of 8.
pub(super) fn columns(text: &str) -> usize {
    text.chars().fold(0, |column, c| match c {
        '\t' => (column / 8 + 1) * 8,
        _ => column + 1,
    })
}

/// Where this token starts, or the end of the text.
fn start_of(source: &Source, token: usize) -> usize {
    source
        .tokens
        .get(token)
        .map_or(source.text.len(), |token| token.range.start)
}

/// The bytes between this token and the one before it. For the token after the
/// last, the bytes after the last.
fn gap_before(source: &Source, token: usize) -> Range<usize> {
    let start = token
        .checked_sub(1)
        .map_or(0, |before| source.tokens[before].range.end);
    start..start_of(source, token)
}
