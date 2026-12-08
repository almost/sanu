use super::lists::{differences, same_parts};
use super::pairing::Pairing;
use super::tokens::{align, pieces, tokens_of};
use super::units::{Likeness, units};
use super::{GaveUp, Match, Matcher, Matches};
use crate::source::{Kind, Source};

/// How many steps to take, in the whole file, to find the units that look most
/// alike. 20 million take about 40 ms.
pub const MOST_STEPS: usize = 20_000_000;

/// A diff of tokens that knows no syntax but statements and brackets. It always
/// has an answer, and the time grows about as fast as the files.
///
/// It pairs the statements that are the same, then those that look alike, and
/// only then their tokens. So a bracket cannot match one from a stranger.
pub struct PlainTokens;

impl Matcher for PlainTokens {
    fn compare(&self, old: &Source, new: &Source) -> Result<Matches, GaveUp> {
        Ok(compare(old, new))
    }
}

pub fn compare(old: &Source, new: &Source) -> Matches {
    compare_within(old, new, &mut { MOST_STEPS })
}

/// Takes the steps that it needs from those that are left.
pub fn compare_within(old: &Source, new: &Source, steps_left: &mut usize) -> Matches {
    compare_with(old, new, steps_left, false)
}

/// The plain token diff of texts that may stop early, where a bracket with no other
/// end keeps its partner.
pub fn compare_unmated(old: &Source, new: &Source) -> Matches {
    compare_with(old, new, &mut { MOST_STEPS }, true)
}

fn compare_with(old: &Source, new: &Source, steps_left: &mut usize, keep_unmated: bool) -> Matches {
    let mut pairing = Pairing::new(old, new);
    pairing.keep_unmated = keep_unmated;
    let old_units = units(old, keep_unmated);
    let new_units = units(new, keep_unmated);
    let changed = differences(
        &pieces(&pairing.keys.old, &old_units),
        &pieces(&pairing.keys.new, &new_units),
    );
    for (a, b) in same_parts(&changed, old_units.len(), new_units.len()) {
        for (a, b) in tokens_of(&old_units, &a).zip(tokens_of(&new_units, &b)) {
            pairing.pair(a, b);
        }
    }

    for (a, b) in changed {
        let likeness = Likeness::new(
            (old, &pairing.keys.old, &old_units[a.clone()]),
            (new, &pairing.keys.new, &new_units[b.clone()]),
        );
        let steps = likeness.cost();
        if steps > *steps_left {
            let (a, b) = (tokens_of(&old_units, &a), tokens_of(&new_units, &b));
            align(&mut pairing, a, b);
            continue;
        }
        *steps_left -= steps;
        for (i, j) in likeness.best_pairs() {
            let (a, b) = (&old_units[a.start + i], &new_units[b.start + j]);
            align(&mut pairing, a.clone(), b.clone());
        }
    }
    pairing.match_brackets_in_pairs();
    // A new comment inside a statement cuts it in two units, and only one of them can
    // have the old statement as its partner.
    pairing.grow();
    pairing.finish()
}

/// Two changed words with the same space between them read as one change, so
/// that space changes too.
pub fn join_over_spaces(old: &Source, new: &Source, matches: &mut Matches) {
    let between_changes = |source: &Source, matches: &[Match], token: usize| {
        let changed = |token: usize| {
            matches.get(token) == Some(&Match::Changed) && source.token_text(token) != "\n"
        };
        token > 0 && changed(token - 1) && changed(token + 1)
    };
    let spaces: Vec<(usize, usize)> = (0..old.tokens.len())
        .filter(|token| old.tokens[*token].kind == Kind::Space && old.token_text(*token) != "\n")
        .filter_map(|token| Some((token, matches.old[token].other()?)))
        .filter(|(a, b)| {
            between_changes(old, &matches.old, *a) && between_changes(new, &matches.new, *b)
        })
        .collect();
    for (a, b) in spaces {
        matches.old[a] = Match::Changed;
        matches.new[b] = Match::Changed;
    }
}
