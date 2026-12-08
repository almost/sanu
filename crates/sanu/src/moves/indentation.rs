//! Finds code that only moved in or out by its indentation, such as a method that left the
//! class above it. The matcher sees no change there, and `nesting` does.

use super::side::{Side, both};
use super::{LEAST_SHARED, Move, Pinned};
use crate::language::Plugin;
use crate::matcher::{Match, Matches};
use crate::nesting;
use crate::source::{BlockKind, Source};
use std::ops::Range;

pub fn find(
    plugin: &dyn Plugin,
    old: &Source,
    new: &Source,
    matches: &Matches,
    moves: &[Move],
    pinned: &Pinned,
) -> Vec<Move> {
    let mut blocks = nesting::moved_blocks(plugin, old, new, matches, moves);
    // What moved inside a move is a change in it, and an `else` does not move on its own.
    blocks.retain(|(block, _)| {
        let start = old.blocks[*block].tokens.start;
        let next = moves.partition_point(|it| it.old.end <= start);
        let is_inside = moves.get(next).is_some_and(|it| it.old.start <= start);
        !is_inside && old.blocks[*block].kind != BlockKind::Clause
    });
    match blocks.is_empty() {
        true => vec![],
        false => {
            let (old, new) = both(old, new, matches, false, pinned);
            join(&old, &new, matches, &blocks)
        }
    }
}

/// Joins the statements that moved in or out side by side. Their tokens are in order, so the
/// matches are right as they are.
fn join(old: &Side, new: &Side, matches: &Matches, blocks: &[(usize, usize)]) -> Vec<Move> {
    let mut found: Vec<(Move, usize, usize)> = vec![];
    for (a, b) in blocks {
        let ends = Move {
            old: old.source.blocks[*a].tokens.clone(),
            new: new.source.blocks[*b].tokens.clone(),
        };
        match found.last_mut() {
            // A statement in one that we have.
            Some((last, _, _)) if ends.old.start < last.old.end => {}
            Some((last, last_a, last_b))
                if old.next[*last_a] == Some(*a) && new.next[*last_b] == Some(*b) =>
            {
                last.old.end = ends.old.end;
                last.new.end = ends.new.end;
                (*last_a, *last_b) = (*a, *b);
            }
            _ => found.push((ends, *a, *b)),
        }
    }
    let leads_into = |matches: &[Match], from: &Range<usize>, to: &Range<usize>| {
        let mut others = from.clone().filter_map(|token| matches[token].other());
        others.all(|other| to.contains(&other))
    };
    let found = found.into_iter().map(|(ends, _, _)| ends);
    found
        .filter(|ends| {
            let all = old.weight(&ends.old) + new.weight(&ends.new);
            let kept = |token: &usize| matches.old[*token].other().is_some();
            let shared = ends.old.clone().filter(kept);
            let shared: usize = shared.map(|it| old.weight(&(it..it + 1))).sum();
            !old.is_small(&ends.old)
                && !new.is_small(&ends.new)
                && !old.is_pinned(&ends.old)
                && !new.is_pinned(&ends.new)
                && shared * 200 >= all * LEAST_SHARED
                && leads_into(&matches.old, &ends.old, &ends.new)
                && leads_into(&matches.new, &ends.new, &ends.old)
        })
        .collect()
}
