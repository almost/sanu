//! Finds code that moved to another place in the file. It runs after any matcher, and
//! changes the matches so that the two ends of a move match each other.
//!
//! `blocks` finds whole blocks that went elsewhere, also when they changed on the way,
//! and `runs` the small statements that went together. This file joins them, compares
//! their two ends token by token, and keeps those that went past other code.

mod blocks;
mod candidate;
mod indentation;
mod order;
mod runs;
mod side;
mod trim;

use crate::language::Plugin;
use crate::marks::Link;
use crate::matcher::{Matches, STEPS_TO_PAIR_UNITS, starts_line};
use crate::source::{Kind, Source};
use candidate::{Candidate, forget};
use side::{Claims, Side};
use std::ops::Range;
use trim::trim;

/// What the declaration step shares with the move finder: how much a token weighs, and
/// how to put the matches of two parts compared on their own back into the whole.
pub(crate) use candidate::put_side as put_part;
pub(crate) use side::weight_of as weight;

/// A move has at least this many lines, as `Side::lines` counts them.
const FEWEST_LINES: usize = 3;

/// And this much to read. A name weighs 4, a keyword 2 and a sign 1.
const LEAST_WEIGHT: usize = 40;

/// How much of both ends must be the same, in hundredths of what they hold.
const LEAST_SHARED: usize = 60;

/// The two ends of a move, in tokens.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Move {
    pub old: Range<usize>,
    pub new: Range<usize>,
}

impl Move {
    pub fn bytes(&self, old: &Source, new: &Source) -> Link {
        let bytes = |source: &Source, tokens: &Range<usize>| {
            source.tokens[tokens.start].range.start..source.tokens[tokens.end - 1].range.end
        };
        Link {
            old: bytes(old, &self.old),
            new: bytes(new, &self.new),
        }
    }
}

/// Tokens on each side that no move may hold, such as the signatures of two functions
/// that `declarations::keep_paired` paired by their names.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Pinned {
    pub old: Vec<Range<usize>>,
    pub new: Vec<Range<usize>>,
}

/// The moves, in the order of the old text. Within a move, the matches are those of its
/// two ends, and none of them leads out of it.
pub fn find(plugin: &dyn Plugin, old: &Source, new: &Source, matches: &mut Matches) -> Vec<Move> {
    find_around(plugin, old, new, matches, &Pinned::default())
}

/// `find`, where no move holds a pinned token.
pub fn find_around(
    plugin: &dyn Plugin,
    old: &Source,
    new: &Source,
    matches: &mut Matches,
    pinned: &Pinned,
) -> Vec<Move> {
    let tables = plugin.table_moves();
    let least_weight = if tables { 1 } else { LEAST_WEIGHT };
    let changed_enough = |source, matches| side::changed(source, matches) >= least_weight;
    let mut moves = match changed_enough(old, &matches.old) && changed_enough(new, &matches.new) {
        true => went_past_others(old, new, matches, tables, pinned),
        false => vec![],
    };
    moves.extend(indentation::find(plugin, old, new, matches, &moves, pinned));
    moves.sort_unstable_by_key(|it| it.old.start);
    moves
}

/// Also puts in the matches of what stayed where it was, when the matcher missed it.
fn went_past_others(
    old: &Source,
    new: &Source,
    matches: &mut Matches,
    tables: bool,
    pinned: &Pinned,
) -> Vec<Move> {
    let (old_side, new_side) = side::both(old, new, matches, tables, pinned);
    let mut claims = [Claims::default(), Claims::default()];
    let mut steps = STEPS_TO_PAIR_UNITS;
    let mut found = blocks::find(&old_side, &new_side, &mut claims, &mut steps);
    found.extend(runs::find(&old_side, &new_side, &mut claims));
    found.sort_unstable_by_key(|it| it.old.start);

    let found = join(&old_side, &new_side, found).into_iter();
    let candidates = found.filter_map(|ends| {
        let candidate = Candidate::new(&old_side, &new_side, ends, &mut steps);
        let trimmed = Move {
            old: trim(&old_side, &candidate.ends.old, &candidate.matches.old),
            new: trim(&new_side, &candidate.ends.new, &candidate.matches.new),
        };
        let ends = with_comments(&old_side, &new_side, trimmed, &claims);
        if old_side.is_small(&ends.old) || new_side.is_small(&ends.new) {
            return None;
        }
        let candidate = match ends == candidate.ends {
            true => candidate,
            false => Candidate::new(&old_side, &new_side, ends, &mut steps),
        };
        candidate.is_good(&old_side, &new_side).then_some(candidate)
    });
    let sorted = order::sort(candidates.collect(), matches, &old_side);
    for token in sorted.in_the_way {
        forget(&(token..token + 1), &mut matches.old, &mut matches.new);
    }
    for candidate in sorted.stayed.iter().chain(&sorted.moved) {
        candidate.put_in(old, new, matches);
    }
    sorted.moved.into_iter().map(|it| it.ends).collect()
}

/// The matcher can have found partners by chance for some of a block. They have to go, so
/// they must weigh little against what the two ends share.
fn is_worth_it(lost: usize, shared: usize) -> bool {
    lost * 2 <= shared
}

/// Makes one of two that follow each other on both sides, when there is little between
/// them, such as a statement that also changed.
fn join(old: &Side, new: &Side, found: Vec<Move>) -> Vec<Move> {
    let mut taken = Claims::default();
    for one in &found {
        taken.add(&one.new);
    }
    let mut joined: Vec<Move> = vec![];
    for next in found {
        let Some(last) = joined.last_mut() else {
            joined.push(next);
            continue;
        };
        let gaps = (last.old.end..next.old.start, last.new.end..next.new.start);
        let in_order = gaps.0.start <= gaps.0.end && gaps.1.start <= gaps.1.end;
        let is_together = in_order
            && !old.is_pinned(&gaps.0)
            && !new.is_pinned(&gaps.1)
            && old.parent_of(last.old.start) == old.parent_of(next.old.start)
            && new.parent_of(last.new.start) == new.parent_of(next.new.start)
            && !taken.overlaps(&gaps.1)
            && old.is_whole(&gaps.0)
            && new.is_whole(&gaps.1);
        let is_near = |side: &Side, gap: &Range<usize>, one: &Range<usize>, two: &Range<usize>| {
            let gap = side.weight(gap) + side.kept(gap) * 3;
            gap * 4 <= side.weight(one) + side.weight(two)
        };
        if is_together
            && is_near(old, &gaps.0, &last.old, &next.old)
            && is_near(new, &gaps.1, &last.new, &next.new)
        {
            last.old.end = next.old.end;
            last.new.end = next.new.end;
        } else {
            joined.push(next);
        }
    }
    joined
}

/// A comment above a block moves with it, and so does one at the end of its last line.
fn with_comments(old: &Side, new: &Side, mut ends: Move, claims: &[Claims; 2]) -> Move {
    let is_pair = |a: usize, b: usize, starts: bool| {
        let is_free = |side: &Side, token: usize, claims: &Claims| {
            side.source.tokens[token].kind == Kind::Comment
                && starts_line(side.source, token) == starts
                && side.kept(&(token..token + 1)) == 0
                && !claims.overlaps(&(token..token + 1))
        };
        is_free(old, a, &claims[0]) && is_free(new, b, &claims[1]) && old.keys[a] == new.keys[b]
    };
    while ends.old.start > 0
        && ends.new.start > 0
        && is_pair(ends.old.start - 1, ends.new.start - 1, true)
    {
        ends.old.start -= 1;
        ends.new.start -= 1;
    }
    if ends.old.end < old.keys.len()
        && ends.new.end < new.keys.len()
        && is_pair(ends.old.end, ends.new.end, false)
    {
        ends.old.end += 1;
        ends.new.end += 1;
    }
    ends
}
