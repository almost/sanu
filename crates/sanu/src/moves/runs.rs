//! Finds statements or elements that moved side by side. One alone may be too small to say
//! anything. At least one of them did not change.

use super::side::{Claims, Side, twin};
use super::{Candidate, Move, is_worth_it};

/// The most that a statement in a run can weigh when it also changed.
const LARGEST_CHANGED: usize = 200;

pub fn find(old: &Side, new: &Side, claims: &mut [Claims; 2]) -> Vec<Move> {
    let mut found = vec![];
    for block in 0..old.source.blocks.len() {
        if !is_free(old, block, &claims[0]) || old.is_import(block) {
            continue;
        }
        let other = twin(old, block, new).filter(|other| is_free(new, *other, &claims[1]));
        let Some(other) = other else { continue };
        let mut sum = Sum::default();
        sum.add(old, new, (block, other));
        let before = (old.before.as_slice(), new.before.as_slice());
        let next = (old.next.as_slice(), new.next.as_slice());
        let mut last_pair = |steps| last_pair(old, new, steps, (block, other), &mut sum, claims);
        let (first, last) = (last_pair(before), last_pair(next));
        let tokens = |side: &Side, first: usize, last: usize| {
            side.source.blocks[first].tokens.start..side.source.blocks[last].tokens.end
        };
        let ends = Move {
            old: tokens(old, first.0, last.0),
            new: tokens(new, first.1, last.1),
        };
        // The claim also keeps us from finding the same run again from its next block.
        claims[0].add(&ends.old);
        claims[1].add(&ends.new);
        found.push(ends);
    }
    found
}

fn is_free(side: &Side, block: usize, claims: &Claims) -> bool {
    let tokens = &side.source.blocks[block].tokens;
    side.can_move(block) && side.is_free(tokens) && !claims.overlaps(tokens)
}

/// What the blocks of a run weigh, and how much of both ends the matcher found elsewhere.
#[derive(Clone, Copy, Default)]
struct Sum {
    weight: usize,
    kept: usize,
}

impl Sum {
    fn add(&mut self, old: &Side, new: &Side, (a, b): (usize, usize)) {
        let [a, b] = [(old, a), (new, b)].map(|(side, it)| &side.source.blocks[it].tokens);
        self.weight += old.weight(a);
        self.kept += old.kept(a) + new.kept(b);
    }
}

/// Goes on from a pair in one direction for as long as both sides have the same, or nearly.
/// `steps` are the next blocks in that direction, of the old side and the new.
fn last_pair(
    old: &Side,
    new: &Side,
    steps: (&[Option<usize>], &[Option<usize>]),
    start: (usize, usize),
    sum: &mut Sum,
    claims: &[Claims; 2],
) -> (usize, usize) {
    let mut last = start;
    while let (Some(a), Some(b)) = (steps.0[last.0], steps.1[last.1]) {
        let mut with_next = *sum;
        with_next.add(old, new, (a, b));
        let can_take = |side: &Side, block: usize, claims: &Claims| {
            let tokens = &side.source.blocks[block].tokens;
            side.can_move(block)
                && side.kept(tokens) < side.weight(tokens)
                && !claims.overlaps(tokens)
        };
        let comments = [(old, last.0, a), (new, last.1, b)].map(|(side, one, two)| {
            let [one, two] = [one, two].map(|block| &side.source.blocks[block].tokens);
            &side.keys[one.end.min(two.end)..one.start.max(two.start)]
        });
        if !can_take(old, a, &claims[0])
            || !can_take(new, b, &claims[1])
            || comments[0] != comments[1]
            || !is_worth_it(with_next.kept, with_next.weight)
            || !is_alike(old, a, new, b)
        {
            break;
        }
        *sum = with_next;
        last = (a, b);
    }
    last
}

fn is_alike(old: &Side, a: usize, new: &Side, b: usize) -> bool {
    let ends = Move {
        old: old.source.blocks[a].tokens.clone(),
        new: new.source.blocks[b].tokens.clone(),
    };
    if old.keys[ends.old.clone()] == new.keys[ends.new.clone()] {
        return true;
    }
    // `blocks` has looked at the larger ones.
    let is_small = old.weight(&ends.old).max(new.weight(&ends.new)) <= LARGEST_CHANGED;
    is_small && old.is_like(a, new, b) && Candidate::new(old, new, ends, &mut 0).is_good(old, new)
}
