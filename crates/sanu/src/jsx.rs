//! Finds the spaces between the parts of a JSX element that only one side has. Such
//! a space has no token of its own, or a `{" "}` that depends on the layout.

use crate::loose::{Side, link_tokens};
use crate::source::{BlockKind, Kind, Source};
use std::collections::HashMap;

/// What is between two parts next to each other in an element.
struct Gap {
    /// The last token of the part before, and the first of the one after.
    before: usize,
    after: usize,
    /// Whether the reader of the page sees a space here.
    is_space: bool,
    /// The `{" "}` that stands for it.
    token: Option<usize>,
}

struct Gaps {
    gaps: Vec<Gap>,
    by_before: HashMap<usize, usize>,
    by_after: HashMap<usize, usize>,
}

pub fn settle_spaces<'a>(old: &mut Side<'a>, new: &mut Side<'a>) {
    let (old_gaps, new_gaps) = (Gaps::new(old.source), Gaps::new(new.source));
    if old_gaps.gaps.is_empty() && new_gaps.gaps.is_empty() {
        return;
    }
    for (side, gaps) in [(&mut *old, &old_gaps), (&mut *new, &new_gaps)] {
        for gap in &gaps.gaps {
            if let Some(token) = gap.token {
                side.loosen(token);
            }
        }
    }
    let mut words = vec![];
    for gap in &old_gaps.gaps {
        let before = old.partner_before(new, gap.before);
        let before = before.and_then(|token| new_gaps.by_before.get(&token));
        let after = old.partner_after(new, gap.after);
        let after = after.and_then(|token| new_gaps.by_after.get(&token));
        let others = [before, after].map(|index| index.map(|index| &new_gaps.gaps[*index]));
        if let Some(token) = gap.token {
            let same = others.into_iter().flatten().find(|other| other.is_space);
            match same.and_then(|other| other.token) {
                Some(other) => link_tokens(old, token, new, other),
                None => old.mark(token, same.is_none()),
            }
        }
        if let (Some(a), Some(b)) = (before, after)
            && a == b
        {
            let other = &new_gaps.gaps[*a];
            if gap.is_space != other.is_space && gap.token.or(other.token).is_none() {
                words.push((gap, other));
            }
        }
    }
    for gap in &new_gaps.gaps {
        let Some(token) = gap.token else { continue };
        let before = new.partner_before(old, gap.before);
        let before = before.and_then(|token| old_gaps.by_before.get(&token));
        let after = new.partner_after(old, gap.after);
        let after = after.and_then(|token| old_gaps.by_after.get(&token));
        let mut others = [before, after].into_iter().flatten();
        let is_same = others.any(|index| old_gaps.gaps[*index].is_space);
        new.mark(token, !is_same);
    }
    for (gap, other) in words {
        let is_word = |token: usize| old.source.tokens[token].kind == Kind::JsxText;
        let (a, b) = match is_word(gap.before) && !is_word(gap.after) {
            true => (gap.before, other.before),
            false => (gap.after, other.after),
        };
        // A `<` alone is easy to miss, so go on to the name of the tag.
        let name = |token: &usize| old.source.tokens[a + token].kind == Kind::Name;
        let length = match old.source.token_text(a) {
            "<" => (1..3).find(name).unwrap_or(0),
            _ => 0,
        };
        for step in 0..=length {
            if old.partner_after(new, a + step) == Some(b + step) {
                old.mark_for_space(a + step);
                new.mark_for_space(b + step);
            }
        }
    }
}

impl Gaps {
    fn new(source: &Source) -> Gaps {
        let elements = source.blocks.iter();
        let elements = elements.filter(|block| block.kind == BlockKind::Element);
        // The outer of two that start at one token comes first, but only one can.
        let ends: HashMap<usize, usize> = elements
            .clone()
            .map(|block| (block.tokens.start, block.tokens.end))
            .collect();
        let mut gaps = vec![];
        for element in elements {
            // The last token closes the closing tag. An element without one has no parts.
            let closing_tag = element.tokens.end.checked_sub(1);
            let closing_tag = closing_tag.and_then(|last| source.tokens[last].mate);
            if let Some(closing_tag) = closing_tag.filter(|tag| *tag >= element.header.end) {
                add_gaps(source, element.header.end, closing_tag, &ends, &mut gaps);
            }
        }
        let index = |token: fn(&Gap) -> usize| {
            let gaps = gaps.iter().enumerate();
            gaps.map(|(index, gap)| (token(gap), index)).collect()
        };
        Gaps {
            by_before: index(|gap| gap.before),
            by_after: index(|gap| gap.after),
            gaps,
        }
    }
}

fn add_gaps(
    source: &Source,
    start: usize,
    closing_tag: usize,
    ends: &HashMap<usize, usize>,
    gaps: &mut Vec<Gap>,
) {
    let mut before = start - 1;
    let mut token = start;
    let mut space = None;
    while token <= closing_tag {
        if source.tokens[token].kind == Kind::JsxSpace {
            space = Some(token);
            token += 1;
            continue;
        }
        let gap = &source.text[source.tokens[before].range.end..source.tokens[token].range.start];
        let is_word = |token: usize| source.tokens[token].kind == Kind::JsxText;
        let is_joint = is_word(before) && is_word(token);
        gaps.push(Gap {
            before,
            after: token,
            is_space: space.is_some() || !gap.is_empty() && (is_joint || !gap.contains('\n')),
            token: space.take(),
        });
        let mate = source.tokens[token].mate.filter(|mate| *mate > token);
        let end = ends.get(&token).copied();
        let end = end.or(mate.map(|mate| mate + 1)).unwrap_or(token + 1);
        // After a syntax error an end can be anywhere.
        before = end.clamp(token + 1, closing_tag + 1) - 1;
        token = before + 1;
    }
}
