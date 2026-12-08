//! Tells which of the candidates moved. When two functions change places, only one of
//! them did.

use super::side::Side;
use super::{Candidate, Move};
use crate::matcher::Matches;
use std::ops::Range;

/// A block moved when it went past code of at least this weight.
const LEAST_PASSED: usize = 8;

/// The matches that stay whatever we find, in order.
struct Fixed {
    old: Vec<usize>,
    new: Vec<usize>,
    /// The sum of the weights before each.
    weights: Vec<usize>,
}

impl Fixed {
    fn new(candidates: &[Candidate], matches: &Matches, side: &Side) -> Fixed {
        let mut old_ends: Vec<&Range<usize>> = candidates.iter().map(|it| &it.ends.old).collect();
        let mut new_ends: Vec<&Range<usize>> = candidates.iter().map(|it| &it.ends.new).collect();
        for ends in [&mut old_ends, &mut new_ends] {
            ends.sort_unstable_by_key(|it| it.start);
        }
        let is_in = |ends: &[&Range<usize>], token: usize| {
            let next = ends.partition_point(|it| it.end <= token);
            ends.get(next).is_some_and(|it| it.start <= token)
        };
        let mut fixed = Fixed {
            old: vec![],
            new: vec![],
            weights: vec![0],
        };
        for (token, found) in matches.old.iter().enumerate() {
            if let Some(other) = found.other()
                && !is_in(&old_ends, token)
                && !is_in(&new_ends, other)
            {
                fixed.old.push(token);
                fixed.new.push(other);
                let sum = fixed.weights[fixed.weights.len() - 1];
                fixed.weights.push(sum + side.weight(&(token..token + 1)));
            }
        }
        fixed
    }

    /// What is before one end and after the other.
    fn between(&self, ends: &Move) -> Range<usize> {
        let here = self.old.partition_point(|it| *it < ends.old.start);
        let there = self.new.partition_point(|it| *it < ends.new.start);
        here.min(there)..here.max(there)
    }

    /// Whether the matches between the two ends are too few to say that it moved. One end
    /// of a pair of brackets does say so, as the code is then inside them on one side only.
    fn is_still(&self, ends: &Move, side: &Side) -> bool {
        let between = self.between(ends);
        let passed = &self.old[between.clone()];
        let has_mate = |token: &usize| {
            let mate = side.source.tokens[*token].mate;
            mate.is_none_or(|mate| passed.binary_search(&mate).is_ok())
        };
        let weight = self.weights[between.end] - self.weights[between.start];
        weight < LEAST_PASSED && passed.iter().all(has_mate)
    }
}

pub struct Sorted {
    pub moved: Vec<Candidate>,
    /// Code that the matcher missed, though it is where it was: the heaviest that are in
    /// order with each other and with the matches.
    pub stayed: Vec<Candidate>,
    /// The old tokens of the few matches that are in the way of those that stayed.
    pub in_the_way: Vec<usize>,
}

/// The candidates are in the order of the old text, and stay so.
pub fn sort(candidates: Vec<Candidate>, matches: &Matches, old: &Side) -> Sorted {
    let fixed = Fixed::new(&candidates, matches, old);
    let still: Vec<usize> = (0..candidates.len())
        .filter(|it| fixed.is_still(&candidates[*it].ends, old))
        .collect();
    let entries = still.iter().map(|it| {
        let candidate = &candidates[*it];
        (candidate.ends.new.start, candidate.shared)
    });
    let mut has_stayed = vec![false; candidates.len()];
    for index in heaviest_in_order(&entries.collect::<Vec<_>>()) {
        has_stayed[still[index]] = true;
    }
    let mut sorted = Sorted {
        moved: vec![],
        stayed: vec![],
        in_the_way: vec![],
    };
    for (candidate, has_stayed) in candidates.into_iter().zip(has_stayed) {
        if has_stayed {
            let between = fixed.between(&candidate.ends);
            sorted.in_the_way.extend(&fixed.old[between]);
            sorted.stayed.push(candidate);
        } else {
            sorted.moved.push(candidate);
        }
    }
    sorted
}

/// The entries with the most weight whose places are in order.
fn heaviest_in_order(entries: &[(usize, usize)]) -> Vec<usize> {
    let mut places: Vec<usize> = entries.iter().map(|(place, _)| *place).collect();
    places.sort_unstable();
    // A Fenwick tree with the best chain that ends at or before each place.
    let mut tree: Vec<(usize, Option<usize>)> = vec![(0, None); entries.len() + 1];
    let mut before = vec![None; entries.len()];
    let mut best = (0, None);
    for (index, (place, weight)) in entries.iter().enumerate() {
        let rank = places.partition_point(|it| it < place);
        let mut chain = (0, None);
        let mut at = rank;
        while at > 0 {
            chain = chain.max(tree[at]);
            at &= at - 1;
        }
        before[index] = chain.1;
        let own = (chain.0 + weight, Some(index));
        best = best.max(own);
        let mut at = rank + 1;
        while at < tree.len() {
            tree[at] = tree[at].max(own);
            at += at.isolate_lowest_one();
        }
    }
    let chain = std::iter::successors(best.1, |index| before[*index]);
    chain.collect()
}
