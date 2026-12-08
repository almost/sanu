//! The round brackets that the formatter puts round a long expression to break it
//! over lines. The old side gets them where the new side has them, and loses those
//! that the new side does not need.

use super::side::Side;
use super::{Place, Rules};
use crate::marks::{Marked, Marks};
use crate::matcher::innermost_blocks;
use crate::source::{Kind, Source};
use std::ops::Range;

/// The old text with other brackets, and its line breaks as they were.
pub struct Edited {
    pub source: Source,
    /// The indentation of each token in the old text, where its line still was.
    pub indents: Vec<usize>,
    /// The new token that each one became.
    pub partners: Vec<Option<usize>>,
}

pub fn copy(
    rules: &dyn Rules,
    old: &Side,
    new: &Side,
    partners: &[Option<usize>],
    marks: &Marks,
    limit: usize,
) -> Edited {
    let mut back = vec![None; new.source.tokens.len()];
    for (token, partner) in partners.iter().enumerate() {
        if let Some(partner) = partner {
            back[*partner] = Some(token);
        }
    }
    let old_brackets = Brackets::new(old, partners, &marks.old);
    let new_brackets = Brackets::new(new, &back, &marks.new);
    let mut edit = Edit {
        old,
        partners: partners.to_vec(),
        dropped: vec![false; partners.len()],
        joined: vec![false; partners.len()],
        opens: vec![None; partners.len()],
        closes: vec![None; partners.len()],
    };
    for open in new_brackets.all() {
        let close = new.ends[open];
        let Some(place) = find_place(&new_brackets, open, &old_brackets, &back) else {
            continue;
        };
        let start = place.tokens.start;
        if old_brackets.is_layout[start] && old.ends[start] + 1 == place.tokens.end {
            edit.partners[start] = Some(open);
            edit.partners[place.tokens.end - 1] = Some(close);
        } else if edit.opens[start].is_none()
            && edit.closes[place.tokens.end - 1].is_none()
            && may_add(rules, old, &place, partners, open..close)
        {
            edit.opens[start] = Some(open);
            edit.closes[place.tokens.end - 1] = Some(close);
        }
    }
    for open in old_brackets.all() {
        if edit.partners[open].is_none()
            && let Some(place) = find_place(&old_brackets, open, &new_brackets, partners)
            && !new_brackets.is_layout[place.tokens.start]
            && edit.fits_without(open, new, limit)
        {
            edit.take_off(open);
        }
    }
    edit.finish()
}

struct Brackets<'a> {
    side: &'a Side<'a>,
    /// Whether only the layout put this bracket here, so that the matcher never saw it.
    is_layout: Vec<bool>,
    /// The tokens of the statement, or of the part before its body, that holds each token.
    statements: Vec<Range<usize>>,
}

impl<'a> Brackets<'a> {
    fn new(side: &'a Side<'a>, partners: &[Option<usize>], marks: &[Marked]) -> Brackets<'a> {
        let source = side.source;
        let blocks = innermost_blocks(source).into_iter().enumerate();
        let statements = blocks.map(|(token, block)| match block {
            Some(block) if source.blocks[block].header.contains(&token) => {
                source.blocks[block].header.clone()
            }
            _ => token..token + 1,
        });
        let is_unknown = |token: usize| {
            let start = source.tokens[token].range.start;
            let mark = marks.partition_point(|marked| marked.range.end <= start);
            partners[token].is_none() && marks.get(mark).is_none_or(|it| it.range.start > start)
        };
        let is_layout = (0..source.tokens.len()).map(|token| {
            source.token_text(token) == "("
                && side.ends[token] > token + 1
                && !side.fixed[token]
                && is_unknown(token)
                && is_unknown(side.ends[token])
        });
        Brackets {
            side,
            is_layout: is_layout.collect(),
            statements: statements.collect(),
        }
    }

    fn all(&self) -> impl Iterator<Item = usize> {
        (0..self.is_layout.len()).filter(|token| self.is_layout[*token])
    }

    fn before(&self, token: usize) -> Option<usize> {
        self.side.before[token].filter(|before| self.statements[token].contains(before))
    }

    fn after(&self, token: usize) -> Option<usize> {
        let next = self.statements[token].end.min(self.is_layout.len());
        let mut rest = token + 1..next;
        rest.find(|token| self.side.source.tokens[*token].kind != Kind::Comment)
    }
}

/// The code on the other side that stands where the code in these brackets stands.
fn find_place(
    from: &Brackets,
    open: usize,
    to: &Brackets,
    partners: &[Option<usize>],
) -> Option<Place> {
    let text = |side: &Brackets, token: Option<usize>| {
        token.map(|token| side.side.source.token_text(token).to_string())
    };
    let before = from.before(open);
    let start = match before.and_then(|before| partners[before]) {
        Some(before) => before + 1,
        // The token before is another one, or there is none. Then go by the first in
        // the brackets.
        None => {
            let first = partners[open + 1]?;
            let has_bracket = first > 0 && to.is_layout[first - 1];
            let first = first - usize::from(has_bracket);
            if text(to, to.before(first)) != text(from, before) {
                return None;
            }
            first
        }
    };
    let statement = to.statements.get(start)?;
    let own_before = to.before(start);
    if before.is_some() != own_before.is_some() {
        return None;
    }

    let after = text(from, from.after(from.side.ends[open]));
    let source = to.side.source;
    let is_end = |token: usize| {
        let kind = source.tokens[token].kind;
        kind == Kind::Close
            || kind == Kind::Comma && to.side.inside[token].is_some()
            || after.as_deref() == Some(source.token_text(token))
    };
    let end = to
        .side
        .direct(start..statement.end)
        .find(|token| is_end(*token));
    let ends_entry = |token: Option<&str>| matches!(token, Some("," | ")" | "]" | "}"));
    let own_after = text(to, end);
    if own_after != after && !(ends_entry(own_after.as_deref()) && ends_entry(after.as_deref())) {
        return None;
    }
    let mut last = end.unwrap_or(statement.end);
    while last > start && source.tokens[last - 1].kind == Kind::Comment {
        last -= 1;
    }
    (start < last).then_some(Place {
        before: own_before,
        tokens: start..last,
        after: end,
        statement: statement.clone(),
    })
}

fn may_add(
    rules: &dyn Rules,
    old: &Side,
    place: &Place,
    partners: &[Option<usize>],
    new: Range<usize>,
) -> bool {
    let tokens = place.tokens.clone();
    // Round code on several lines, they help only if those lines become like the new ones.
    let shares_code = || {
        let is_shared = |token: usize| partners[token].is_some_and(|other| new.contains(&other));
        let shared = tokens.clone().filter(|token| is_shared(*token)).count();
        shared * 2 >= tokens.len() && old.ends[tokens.start] + 1 < tokens.end
    };
    !old.has_comment(tokens.clone())
        && tokens
            .clone()
            .skip(1)
            .all(|token| !old.gap(token).contains('\\'))
        && (!old.is_broken(tokens.clone()) || shares_code())
        && rules.can_wrap(old.source, place)
}

struct Edit<'a> {
    old: &'a Side<'a>,
    partners: Vec<Option<usize>>,
    dropped: Vec<bool>,
    /// Where a line no longer ends before this token.
    joined: Vec<bool>,
    /// The new bracket to add before this token, or after it.
    opens: Vec<Option<usize>>,
    closes: Vec<Option<usize>>,
}

impl Edit<'_> {
    /// Whether the code in these brackets may go on the line where they start.
    fn fits_without(&self, open: usize, new: &Side, limit: usize) -> bool {
        let old = self.old;
        let close = old.ends[open];
        if old.has_comment(open..close + 1) {
            return false;
        }
        // The line ends at the first brackets in there that stay on several lines.
        let mut first_broken = None;
        for token in old.direct(open + 1..close) {
            let stays_broken = match self.partners[token] {
                Some(partner) => new.is_broken(partner..new.ends[partner] + 1),
                // They have no pattern to follow, and would hang off the end of a line.
                None if old.is_broken(token..old.ends[token] + 1) => return false,
                None => false,
            };
            if stays_broken {
                first_broken.get_or_insert(token);
            }
        }
        let (end, rest) = match first_broken {
            Some(token) => (token + 1, 0),
            None => (close, old.rest(close)),
        };
        old.start_column(open) + old.columns(open + 1..end) + rest <= limit
    }

    fn take_off(&mut self, open: usize) {
        let close = self.old.ends[open];
        for token in self.old.direct(open + 1..close + 1) {
            self.joined[token] = true;
        }
        self.dropped[open] = true;
        self.dropped[close] = true;
        // Outside brackets it would be an error, or make a tuple.
        if let Some(comma) = self.old.last_comma[open] {
            self.dropped[comma] = true;
        }
    }

    fn finish(self) -> Edited {
        let old = self.old;
        let mut text = String::with_capacity(old.source.text.len());
        let mut tokens = vec![];
        let mut indents = vec![];
        let mut partners = vec![];
        // The space that a dropped `(` had before it.
        let mut gap_left = None;
        for (index, token) in old.source.tokens.iter().enumerate() {
            let own_gap = match self.joined[index] {
                true => old.joined_gap(index),
                false => old.gap(index),
            };
            let gap = gap_left.take().unwrap_or(own_gap);
            if self.dropped[index] {
                gap_left = (token.kind == Kind::Open).then_some(gap);
                continue;
            }
            text += gap;
            let mut add = |sign: &str, kind: Kind, partner: Option<usize>| {
                tokens.push((text.len()..text.len() + sign.len(), kind));
                text += sign;
                indents.push(old.indents[index]);
                partners.push(partner);
            };
            if self.opens[index].is_some() {
                add("(", Kind::Open, self.opens[index]);
            }
            add(
                old.source.token_text(index),
                token.kind,
                self.partners[index],
            );
            if self.closes[index].is_some() {
                add(")", Kind::Close, self.closes[index]);
            }
        }
        let end = old.source.tokens.last().map_or(0, |last| last.range.end);
        text += &old.source.text[end..];
        Edited {
            source: Source::new(text, tokens),
            indents,
            partners,
        }
    }
}
