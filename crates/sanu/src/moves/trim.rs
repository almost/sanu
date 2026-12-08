//! Takes off what is at the edges of a move and did not move with it: a statement that is
//! on one side only, or the `for` round a loop's body when only the body moved.

use super::side::Side;
use crate::matcher::Match;
use crate::source::{Block, BlockKind, Kind};
use std::ops::Range;

/// The part of one end that has something in common with the other end. `matches` are those
/// of these tokens only.
pub fn trim(side: &Side, tokens: &Range<usize>, matches: &[Match]) -> Range<usize> {
    // How many words are before each token, and how many of them are at the other end too.
    let mut words = vec![(0, 0)];
    for (token, found) in tokens.clone().zip(matches) {
        let is_word = !matches!(
            side.source.tokens[token].kind,
            Kind::Open | Kind::Close | Kind::Comma | Kind::Punctuation | Kind::Comment
        );
        let (all, shared) = words[words.len() - 1];
        let is_shared = is_word && found.other().is_some();
        words.push((all + usize::from(is_word), shared + usize::from(is_shared)));
    }
    let count = |part: &Range<usize>| {
        let [start, end] = [part.start, part.end].map(|it| words[it - tokens.start]);
        (end.0 - start.0, end.1 - start.1)
    };
    let shares = |part: &Range<usize>| count(part).1 > 0;
    // One word of many can be there by chance, unless it is the `def` or the `if`.
    let shares_header = |header: &Range<usize>| {
        let is_keyword = |token: &usize| side.source.tokens[*token].kind == Kind::Keyword;
        let keyword = header.clone().find(is_keyword);
        let shares_keyword = keyword.is_some_and(|token| shares(&(token..token + 1)));
        let (all, shared) = count(header);
        shares_keyword || shared > 0 && shared * 5 >= all * 2
    };

    let mut best = tokens.clone();
    let mut inside = tokens.clone();
    loop {
        let blocks = outermost(side, &inside);
        let first = blocks.iter().position(|it| shares(&it.tokens));
        let last = blocks.iter().rposition(|it| shares(&it.tokens));
        let (Some(first), Some(last)) = (first, last) else {
            return best;
        };
        let shared = &blocks[first..=last];
        // An `else` does not move on its own, nor with what is before it.
        let has_clause = shared.iter().any(|it| it.kind == BlockKind::Clause);
        let found = blocks[first].tokens.start..blocks[last].tokens.end;
        if !has_clause && side.is_whole(&found) {
            best = found;
        }
        match shared {
            [one] if one.header.end < one.tokens.end && !shares_header(&one.header) => {
                inside = one.header.end..one.tokens.end;
            }
            _ => return best,
        }
    }
}

/// The blocks in this range that are in no other one there.
fn outermost<'a>(side: &Side<'a>, tokens: &Range<usize>) -> Vec<&'a Block> {
    let blocks = &side.source.blocks;
    let first = blocks.partition_point(|it| it.tokens.start < tokens.start);
    let mut found: Vec<&Block> = vec![];
    for block in &blocks[first..] {
        if block.tokens.start >= tokens.end {
            break;
        }
        let end = found.last().map_or(tokens.start, |it| it.tokens.end);
        if block.tokens.start >= end && block.tokens.end <= tokens.end {
            found.push(block);
        }
    }
    found
}
