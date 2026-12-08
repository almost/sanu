//! Finds whole blocks that moved, from the outside in. One that also changed is found by
//! groups of three tokens that each side has once.

use super::side::{Claims, Side, twin};
use super::{Candidate, Move};
use std::collections::{HashMap, HashSet};
use std::ops::Range;

/// How many tokens to look at, in the whole file, to find blocks that changed. Only blocks
/// deep inside each other that all changed can take so many.
const MOST_TOKENS: usize = 5_000_000;

type Group = [u32; 3];

struct Groups {
    /// For each group that each side has once, its place in the old text and in the new.
    pairs: Vec<(usize, usize)>,
}

pub fn find(old: &Side, new: &Side, claims: &mut [Claims; 2], steps: &mut usize) -> Vec<Move> {
    let groups = Groups::new(old, new);
    let mut tokens_left = MOST_TOKENS;
    let mut found = vec![];
    let mut done = 0;
    for (index, block) in old.source.blocks.iter().enumerate() {
        // It is in the last one that we found.
        if block.tokens.start < done {
            continue;
        }
        if !old.can_move(index) || old.is_small(&block.tokens) || !old.is_free(&block.tokens) {
            continue;
        }
        let is_free = |other: &usize| {
            let tokens = &new.source.blocks[*other].tokens;
            new.is_free(tokens) && !claims[1].overlaps(tokens)
        };
        let same = twin(old, index, new).filter(is_free);
        let other = same.or_else(|| {
            tokens_left = tokens_left.checked_sub(2 * block.tokens.len())?;
            let other = groups.best(old, index, new).filter(is_free)?;
            let ends = Move {
                old: block.tokens.clone(),
                new: new.source.blocks[other].tokens.clone(),
            };
            let candidate = Candidate::new(old, new, ends, steps);
            candidate.is_good(old, new).then_some(other)
        });
        let Some(other) = other else { continue };
        let ends = Move {
            old: block.tokens.clone(),
            new: new.source.blocks[other].tokens.clone(),
        };
        done = ends.old.end;
        claims[0].add(&ends.old);
        claims[1].add(&ends.new);
        found.push(ends);
    }
    found
}

fn group(side: &Side, token: usize) -> Option<Group> {
    side.keys.get(token..token + 3)?.try_into().ok()
}

fn groups<'a>(side: &'a Side, tokens: Range<usize>) -> impl Iterator<Item = (usize, Group)> + 'a {
    tokens.filter_map(|token| Some((token, group(side, token)?)))
}

impl Groups {
    fn new(old: &Side, new: &Side) -> Groups {
        let places = |side: &Side| {
            let mut places: HashMap<Group, Option<usize>> = HashMap::new();
            for (token, group) in groups(side, 0..side.keys.len()) {
                let place = places.entry(group);
                place.and_modify(|it| *it = None).or_insert(Some(token));
            }
            places
        };
        let (old_places, new_places) = (places(old), places(new));
        let pairs = old_places
            .into_iter()
            .filter_map(|(group, place)| Some((place?, (*new_places.get(&group)?)?)));
        let mut pairs: Vec<(usize, usize)> = pairs.collect();
        pairs.sort_unstable();
        Groups { pairs }
    }

    /// The block of the other side that has the most in common with this one.
    fn best(&self, old: &Side, block: usize, new: &Side) -> Option<usize> {
        let tokens = &old.source.blocks[block].tokens;
        let start = self.pairs.partition_point(|(a, _)| *a < tokens.start);
        let end = self.pairs.partition_point(|(a, _)| *a < tokens.end);
        let mut places: Vec<usize> = self.pairs[start..end].iter().map(|(_, b)| *b).collect();
        places.sort_unstable();
        let middle = *places.get(places.len() / 2)?;
        let weight = old.weight(tokens);
        let round =
            std::iter::successors(new.innermost[middle], |it| new.source.blocks[*it].parent);
        let inside = |tokens: &Range<usize>| {
            let first = places.partition_point(|it| *it < tokens.start);
            places.partition_point(|it| *it < tokens.end) - first
        };
        let mut best = (0, None);
        for other in round {
            let there = &new.source.blocks[other].tokens;
            let other_weight = new.weight(there);
            if other_weight > weight * 3 {
                break;
            }
            let score = inside(there) * 1000 / weight.max(other_weight);
            if score > best.0
                && new.can_move(other)
                && old.is_like(block, new, other)
                && !new.is_small(there)
            {
                best = (score, Some(other));
            }
        }
        let other = best.1?;
        // When much of what they share is in other places too, this may be the wrong end.
        let there = &new.source.blocks[other].tokens;
        let here: HashSet<Group> = groups(old, tokens.clone()).map(|(_, it)| it).collect();
        let there_groups: HashSet<Group> = groups(new, there.clone()).map(|(_, it)| it).collect();
        let shared = here.intersection(&there_groups).count();
        (inside(there) * 3 >= shared).then_some(other)
    }
}
