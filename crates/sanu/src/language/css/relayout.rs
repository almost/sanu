//! Gives the old side the line breaks of the new one. Biome starts each rule and
//! declaration on a line of its own, so what can differ between the two sides is
//! where a selector list, a value or the arguments of a function break.
//!
//! We look at each gap between two tokens of the old side. When the tokens on each
//! side of it are the same as on the new side, or one of them is the token that
//! replaced it there, the gap takes the new side's line break or space. Only a gap
//! of spaces may become a line break or the other way round; a gap with nothing in
//! it stays empty, but inside round brackets, where Biome breaks after `(` and
//! before `)`. So the spaces of a combinator or of `calc(a - b)` never go, and the
//! raw text of a custom property and the spaces next to a combinator stay as they
//! are. `diff.rs` checks the result all the same.
//!
//! A line that we join and that gets longer than `limit` keeps the old side's
//! breaks for the rule or declaration that holds it.

use super::{parse, put_back};
use crate::marks::Marks;
use crate::relayout::{limit, partners};
use crate::source::{Kind, Source};
use std::collections::{HashMap, HashSet};
use std::ops::Range;

/// A line that is still too long after so many rounds stays.
const ROUNDS: usize = 20;

pub fn relayout(old: &Source, new: &Source, marks: &Marks, width: u16) -> Option<String> {
    let partners = partners(old, new, &marks.links);
    let mut taken = vec![false; new.tokens.len()];
    for partner in partners.iter().flatten() {
        taken[*partner] = true;
    }
    let raw = raw_values(old);
    let mut changes = vec![];
    for gap in 0..old.tokens.len().saturating_sub(1) {
        if in_any(&raw, old.tokens[gap].range.end) {
            continue;
        }
        if is_combinator(old, gap + 1) {
            changes.extend(combinator_change(old, new, &partners, gap));
            continue;
        }
        let Some(other) = other_gap(&partners, &taken, gap) else {
            continue;
        };
        if let Some(change) = change(old, new, gap, other) {
            changes.push(change);
        }
    }
    let half_joined = half_joined(old, &changes);
    changes.retain(|change| !half_joined.contains(&change.gap.start));
    let mut own = HashSet::new();
    for _ in 0..ROUNDS {
        let kept = changes.iter().filter(|change| !own.contains(&change.block));
        let (text, joins) = write(old, kept);
        let too_long = too_long(&text, &joins, limit(width));
        if too_long.is_empty() {
            return Some(text);
        }
        own.extend(too_long);
    }
    None
}

/// A gap of the old side and what goes in it.
struct Change {
    /// The token before the gap.
    after: usize,
    gap: Range<usize>,
    text: String,
    /// Whether it joins two lines.
    joins: bool,
    /// The innermost rule or declaration that holds it, if any.
    block: Option<usize>,
}

/// The gap of the new side that is in the same place as this one of the old side,
/// between tokens that are the same or that replaced each other.
fn other_gap(partners: &[Option<usize>], taken: &[bool], gap: usize) -> Option<usize> {
    let lone = |token: usize| taken.get(token).is_some_and(|taken| !taken);
    match (partners[gap], partners[gap + 1]) {
        (Some(before), Some(after)) => (before + 1 == after).then_some(before),
        (Some(before), None) => lone(before + 1).then_some(before),
        (None, Some(after)) => after.checked_sub(1).filter(|before| lone(*before)),
        (None, None) => None,
    }
}

fn change(old: &Source, new: &Source, gap: usize, other: usize) -> Option<Change> {
    let spaces = |source: &Source, gap: usize| {
        let range = source.tokens[gap].range.end..source.tokens[gap + 1].range.start;
        let is_space = |token: usize| source.token_text(token).trim().is_empty();
        let comment = |token: usize| source.tokens[token].kind == Kind::Comment;
        let fixed = is_space(gap) || is_space(gap + 1) || comment(gap) || comment(gap + 1);
        let may_be_empty = source.token_text(gap) == "(" || source.token_text(gap + 1) == ")";
        (!fixed).then_some((range, may_be_empty))
    };
    let (range, old_may_be_empty) = spaces(old, gap)?;
    let (other_range, new_may_be_empty) = spaces(new, other)?;
    let (from, to) = (&old.text[range.clone()], &new.text[other_range.clone()]);
    if (from.is_empty() || to.is_empty()) && !(old_may_be_empty && new_may_be_empty) {
        return None;
    }
    fill(old, new, (gap, range), (other, other_range))
}

/// The space of a descendant combinator, `.a .b`, which Biome may turn into a line
/// break. Its token is one of the spaces of its gap, so the whole gap between the
/// tokens on each side of it takes the new side's break or space.
fn is_combinator(source: &Source, token: usize) -> bool {
    source.tokens[token].kind == Kind::Punctuation && source.token_text(token) == " "
}

/// The gap round a combinator that is the same on both sides.
fn combinator_change(
    old: &Source,
    new: &Source,
    partners: &[Option<usize>],
    gap: usize,
) -> Option<Change> {
    let space = partners[gap + 1]?;
    let outside = |source: &Source, before: usize| {
        let after = before + 2;
        let code = |token: usize| {
            source
                .tokens
                .get(token)
                .is_some_and(|it| it.kind != Kind::Comment)
        };
        (code(before) && code(after) && is_combinator(source, before + 1))
            .then(|| source.tokens[before].range.end..source.tokens[after].range.start)
    };
    let range = outside(old, gap)?;
    let other = space.checked_sub(1)?;
    let other_range = outside(new, other)?;
    fill(old, new, (gap, range), (other, other_range))
}

/// What goes in a gap of the old side when it takes the line break or space of a
/// gap of the new side. None when both break or both do not.
fn fill(
    old: &Source,
    new: &Source,
    (gap, range): (usize, Range<usize>),
    (other, other_range): (usize, Range<usize>),
) -> Option<Change> {
    let (from, to) = (&old.text[range.clone()], &new.text[other_range.clone()]);
    if from.contains('\n') == to.contains('\n') && from.is_empty() == to.is_empty() {
        return None;
    }
    let block = innermost(old, gap);
    let text = if to.contains('\n') {
        // As far in from the start of its rule or declaration as on the new side.
        let start = |source: &Source, block: Option<usize>| {
            block.map_or(0, |block| {
                let first = source.tokens[source.blocks[block].tokens.start].range.start;
                source.indent_at(first)
            })
        };
        let indent = new.indent_at(other_range.end);
        let inside = indent.checked_sub(start(new, innermost(new, other)))?;
        format!("\n{}", " ".repeat(start(old, block) + inside))
    } else {
        to.to_string()
    };
    Some(Change {
        after: gap,
        joins: from.contains('\n') && !text.contains('\n'),
        gap: range,
        text,
        block,
    })
}

/// The joins that would leave a line half joined: the gap after the colon of a
/// declaration while a comma of its value still ends a line, as `a: b,` above
/// `  c;`, a gap of a list in round brackets while a comma of it still ends a
/// line, as `:is(.a, .b,` above `  .c)`, and a gap of a selector while another
/// of the same selector, or one in its brackets, still breaks. Biome breaks such
/// a value after the colon and at every comma, such a list after `(`, at every
/// comma and before `)`, and such a selector at every combinator, so the old side
/// keeps its own breaks there. The starts of the gaps.
fn half_joined(old: &Source, changes: &[Change]) -> HashSet<usize> {
    let mut found = in_brackets(old, changes);
    let by_token: HashMap<usize, &Change> = changes
        .iter()
        .filter(|change| !found.contains(&change.gap.start))
        .map(|change| (change.after, change))
        .collect();
    // Whether the gap after this token, and the combinator in it if any, breaks.
    let breaks_after = |token: usize| match by_token.get(&token) {
        Some(change) => change.text.contains('\n'),
        None => {
            let mut next = token + 1;
            while next < old.tokens.len() && is_combinator(old, next) {
                next += 1;
            }
            let end = old
                .tokens
                .get(next)
                .map_or(old.text.len(), |it| it.range.start);
            old.text[old.tokens[token].range.end..end].contains('\n')
        }
    };
    for change in changes.iter().filter(|change| change.joins) {
        let Some(block) = change.block.map(|block| &old.blocks[block]) else {
            continue;
        };
        if block.header == block.tokens {
            let is_colon =
                old.token_text(change.after) == ":" && block.tokens.start + 1 == change.after;
            let mut direct = old.direct(change.after + 1..block.tokens.end);
            if is_colon
                && direct.any(|token| old.tokens[token].kind == Kind::Comma && breaks_after(token))
            {
                found.insert(change.gap.start);
            }
            continue;
        }
        // The selector of a rule, between the commas of its list.
        let header: Vec<usize> = old.direct(block.header.clone()).collect();
        let Some(at) = header.iter().position(|token| *token == change.after) else {
            continue;
        };
        let is_comma = |token: &&usize| old.tokens[**token].kind == Kind::Comma;
        let start = header[..at]
            .iter()
            .rposition(|token| is_comma(&token))
            .map_or(0, |at| at + 1);
        let end = header[at..]
            .iter()
            .position(|token| is_comma(&token))
            .map_or(header.len(), |end| at + end);
        // The last token of the selector is before the `{` or a comma.
        let after_bracket = |token: &usize| {
            old.tokens[*token]
                .mate
                .filter(|mate| mate > token)
                .unwrap_or(*token)
        };
        let gaps: Vec<usize> = header[start..end.saturating_sub(1).max(start)]
            .iter()
            .filter(|token| !is_combinator(old, **token))
            .map(after_bracket)
            .collect();
        // Every gap of the selector, also those in its brackets, but after its
        // last token.
        let last = header.get(end.saturating_sub(1)).map_or(0, after_bracket);
        let mut every = (header[start]..last).filter(|token| !is_combinator(old, *token));
        if every.any(breaks_after) {
            let joined = gaps.iter().filter_map(|token| by_token.get(token));
            found.extend(joined.filter(|it| it.joins).map(|it| it.gap.start));
        }
    }
    found
}

/// The joins in a list in round brackets while a comma of the list still ends a
/// line. The starts of the gaps.
fn in_brackets(old: &Source, changes: &[Change]) -> HashSet<usize> {
    let by_token: HashMap<usize, &Change> = changes
        .iter()
        .map(|change| (change.after, change))
        .collect();
    let breaks_after = |token: usize| match by_token.get(&token) {
        Some(change) => change.text.contains('\n'),
        None => {
            let end = old
                .tokens
                .get(token + 1)
                .map_or(old.text.len(), |it| it.range.start);
            old.text[old.tokens[token].range.end..end].contains('\n')
        }
    };
    let mut seen = HashSet::new();
    let mut found = HashSet::new();
    for change in changes.iter().filter(|change| change.joins) {
        let Some((open, close)) = round_brackets(old, change.after) else {
            continue;
        };
        if !seen.insert(open) {
            continue;
        }
        let commas: Vec<usize> = old
            .direct(open + 1..close)
            .filter(|token| old.tokens[*token].kind == Kind::Comma)
            .collect();
        if commas.iter().any(|comma| breaks_after(*comma)) {
            let gaps = [open].into_iter().chain(commas).chain([close - 1]);
            let joined = gaps.filter_map(|token| by_token.get(&token));
            found.extend(joined.filter(|it| it.joins).map(|it| it.gap.start));
        }
    }
    found
}

/// The innermost brackets that hold the gap after this token, if they are round.
fn round_brackets(source: &Source, token: usize) -> Option<(usize, usize)> {
    let mut at = token;
    loop {
        match source.tokens[at].mate {
            Some(mate) if mate > token => {
                return (source.token_text(at) == "(").then_some((at, mate));
            }
            // A closing bracket before the gap: step over what it closes.
            Some(mate) if mate < at => at = mate,
            _ => {}
        }
        at = at.checked_sub(1)?;
    }
}

/// The last block that starts at or before this token and holds it.
fn innermost(source: &Source, token: usize) -> Option<usize> {
    let blocks = &source.blocks;
    let before = blocks.partition_point(|block| block.tokens.start <= token);
    (0..before)
        .rev()
        .find(|block| blocks[*block].tokens.contains(&(token + 1)))
}

/// The text, and the places in it where we joined two lines, with their blocks.
fn write<'a>(
    old: &Source,
    changes: impl Iterator<Item = &'a Change>,
) -> (String, Vec<(usize, Option<usize>)>) {
    let mut text = String::new();
    let mut joins = vec![];
    let mut at = 0;
    for change in changes {
        text.push_str(&old.text[at..change.gap.start]);
        if change.joins {
            joins.push((text.len(), change.block));
        }
        text.push_str(&change.text);
        at = change.gap.end;
    }
    text.push_str(&old.text[at..]);
    (text, joins)
}

/// The blocks of joins that are on lines longer than `limit`.
fn too_long(text: &str, joins: &[(usize, Option<usize>)], limit: usize) -> Vec<Option<usize>> {
    let mut blocks = vec![];
    for (at, block) in joins {
        let start = text[..*at].rfind('\n').map_or(0, |start| start + 1);
        let end = text[*at..].find('\n').map_or(text.len(), |end| at + end);
        if text[start..end].chars().count() > limit {
            blocks.push(*block);
        }
    }
    blocks
}

/// The raw text of the custom properties, which keeps its spaces: the bytes
/// that one or more values cover, in order and apart, so that `in_any` can
/// search them.
fn raw_values(source: &Source) -> Vec<Range<usize>> {
    let root = parse(&source.text).syntax();
    let properties = root.descendants().filter(put_back::is_custom_property);
    let mut values: Vec<Range<usize>> = properties
        .filter_map(|property| put_back::value(&property))
        .filter(|value| !value.is_empty())
        .collect();
    values.sort_by_key(|value| value.start);
    let mut joined: Vec<Range<usize>> = vec![];
    for value in values {
        match joined.last_mut() {
            Some(last) if value.start <= last.end => last.end = last.end.max(value.end),
            _ => joined.push(value),
        }
    }
    joined
}

/// Whether a byte is in one of these ranges, which are in order and apart.
fn in_any(ranges: &[Range<usize>], byte: usize) -> bool {
    let after = ranges.partition_point(|range| range.start <= byte);
    after > 0 && ranges[after - 1].contains(&byte)
}
