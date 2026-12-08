use super::side::Side;
use super::{LEAST_SHARED, Move, is_worth_it};
use crate::matcher::{Match, Matches, compare_plainly};
use crate::source::Source;
use std::ops::Range;

/// Two ends that can be a move, with what they share.
pub struct Candidate {
    pub ends: Move,
    /// Made by comparing the two ends on their own, so it counts their tokens from 0.
    pub matches: Matches,
    /// The weight of what they share.
    pub shared: usize,
}

impl Candidate {
    pub fn new(old: &Side, new: &Side, ends: Move, steps: &mut usize) -> Candidate {
        if old.keys[ends.old.clone()] == new.keys[ends.new.clone()] {
            let all: Vec<Match> = (0..ends.old.len()).map(Match::Same).collect();
            return Candidate {
                shared: old.weight(&ends.old),
                matches: Matches {
                    old: all.clone(),
                    new: all,
                },
                ends,
            };
        }
        let old_part = old.source.part(ends.old.clone());
        let new_part = new.source.part(ends.new.clone());
        let matches = compare_plainly(&old_part, &new_part, steps);
        let shared = matches.old.iter().enumerate().map(|(index, found)| {
            let token = ends.old.start + index;
            let weight = old.weight(&(token..token + 1));
            match found {
                Match::Same(_) => weight,
                Match::Changed => 0,
                Match::Partly { changed, .. } => {
                    let length = old_part.tokens[index].range.len();
                    let changed: usize = changed.iter().map(|part| part.len()).sum();
                    weight * (length - changed) / length
                }
            }
        });
        Candidate {
            shared: shared.sum(),
            matches,
            ends,
        }
    }

    /// Whether the two ends share enough for one block that moved.
    pub fn is_good(&self, old: &Side, new: &Side) -> bool {
        let all = old.weight(&self.ends.old) + new.weight(&self.ends.new);
        let lost = old.kept(&self.ends.old) + new.kept(&self.ends.new);
        self.shared * 200 >= all * LEAST_SHARED
            && is_worth_it(lost, self.shared)
            && !old.is_pinned(&self.ends.old)
            && !new.is_pinned(&self.ends.new)
    }

    /// Makes the two ends match each other, and nothing else.
    pub fn put_in(&self, old: &Source, new: &Source, matches: &mut Matches) {
        let Move { old: a, new: b } = &self.ends;
        forget(a, &mut matches.old, &mut matches.new);
        forget(b, &mut matches.new, &mut matches.old);
        put_side(&self.matches.old, a, old, b.start, &mut matches.old);
        put_side(&self.matches.new, b, new, a.start, &mut matches.new);
    }
}

/// Leaves the tokens without a match.
pub fn forget(tokens: &Range<usize>, here: &mut [Match], there: &mut [Match]) {
    for token in tokens.clone() {
        if let Some(other) = here[token].other() {
            here[token] = Match::Changed;
            there[other] = Match::Changed;
        }
    }
}

pub fn put_side(
    found: &[Match],
    tokens: &Range<usize>,
    source: &Source,
    other_start: usize,
    matches: &mut [Match],
) {
    let bytes = source.part_start(tokens);
    for (index, found) in found.iter().enumerate() {
        matches[tokens.start + index] = match found {
            Match::Same(other) => Match::Same(other_start + other),
            Match::Changed => Match::Changed,
            Match::Partly { other, changed } => Match::Partly {
                other: other_start + other,
                changed: changed
                    .iter()
                    .map(|part| part.start + bytes..part.end + bytes)
                    .collect(),
            },
        };
    }
}
