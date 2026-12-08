use super::keys::Keys;
use super::lists::most_in_order;
use super::words::{self, Changes};
use super::{Match, Matches};
use crate::source::{Kind, Source, Token};
use std::collections::{BTreeMap, HashMap};

/// The pairs of tokens found so far. No token has two.
pub struct Pairing<'a> {
    pub old: &'a Source,
    pub new: &'a Source,
    pub keys: Keys,
    pub old_pairs: Vec<Option<usize>>,
    pub new_pairs: Vec<Option<usize>>,
    /// For each old token whose pair differs in part.
    changes: HashMap<usize, Changes>,
    /// Whether a bracket with no other end, in a text that stops early, may keep its
    /// partner. Brackets that both have ends must still have partners with ends.
    pub keep_unmated: bool,
}

impl<'a> Pairing<'a> {
    pub fn new(old: &'a Source, new: &'a Source) -> Pairing<'a> {
        Pairing {
            old,
            new,
            keys: Keys::new(old, new),
            old_pairs: vec![None; old.tokens.len()],
            new_pairs: vec![None; new.tokens.len()],
            changes: HashMap::new(),
            keep_unmated: false,
        }
    }

    pub fn can_match(&self, old: usize, new: usize) -> bool {
        self.keys.old[old] == self.keys.new[new]
            && self.old_pairs[old].is_none()
            && self.new_pairs[new].is_none()
    }

    /// Pairs two tokens if they are the same and free.
    pub fn pair(&mut self, old: usize, new: usize) {
        if self.can_match(old, new) {
            self.old_pairs[old] = Some(new);
            self.new_pairs[new] = Some(old);
        }
    }

    /// Pairs two strings or comments if they are free and share enough words.
    pub fn pair_words(&mut self, old: usize, new: usize) -> bool {
        if self.old_pairs[old].is_some() || self.new_pairs[new].is_some() {
            return false;
        }
        let Some(changes) = words::changes(self.old, old, self.new, new) else {
            return false;
        };
        // None are left when only the indentation of a docstring differs.
        if !(changes.0.is_empty() && changes.1.is_empty()) {
            self.changes.insert(old, changes);
        }
        self.old_pairs[old] = Some(new);
        self.new_pairs[new] = Some(old);
        true
    }

    fn unpair(&mut self, old: usize) {
        if let Some(new) = self.old_pairs[old].take() {
            self.new_pairs[new] = None;
            self.changes.remove(&old);
        }
    }

    /// Breaks up as few pairs as it can, so that no two cross.
    pub fn keep_order(&mut self) {
        let pairs: Vec<(usize, usize)> = self.pairs().collect();
        if pairs.is_sorted_by_key(|(_, new)| *new) {
            return;
        }
        let new: Vec<usize> = pairs.iter().map(|(_, new)| *new).collect();
        let keep = most_in_order(&new);
        for ((old, _), keep) in pairs.into_iter().zip(keep) {
            if !keep {
                self.unpair(old);
            }
        }
    }

    fn pairs(&self) -> impl Iterator<Item = (usize, usize)> + '_ {
        let pairs = self.old_pairs.iter().enumerate();
        pairs.filter_map(|(old, new)| Some((old, (*new)?)))
    }

    /// Sees to it that two brackets match only if their other ends do. Needs the
    /// pairs in order, and keeps them so.
    pub fn match_brackets_in_pairs(&mut self) {
        let mates = |pairing: &Pairing, (old, new): (usize, usize)| {
            (pairing.old.tokens[old].mate, pairing.new.tokens[new].mate)
        };
        let is_wrong = |pairing: &Pairing, pair: (usize, usize)| match mates(pairing, pair) {
            (None, None) => false,
            (Some(old), Some(new)) => pairing.old_pairs[old] != Some(new),
            (Some(_), None) | (None, Some(_)) => !pairing.keep_unmated,
        };
        let wrong: Vec<(usize, usize)> =
            self.pairs().filter(|pair| is_wrong(self, *pair)).collect();
        if wrong.is_empty() {
            return;
        }
        let mut in_order: BTreeMap<usize, usize> = self.pairs().collect();
        // First let a bracket bring in its other end, then break up what is
        // left, and then try those again, as they may have been in each other's way.
        for pair in &wrong {
            if let (Some(old), Some(new)) = mates(self, *pair) {
                self.pair_if_in_order(&mut in_order, old, new);
            }
        }
        let wrong: Vec<(usize, usize)> = wrong
            .into_iter()
            .filter(|pair| is_wrong(self, *pair))
            .collect();
        for (old, _) in &wrong {
            self.unpair(*old);
            in_order.remove(old);
        }
        for (old, new) in wrong {
            let (Some(old_mate), Some(new_mate)) = mates(self, (old, new)) else {
                continue;
            };
            if self.can_match(old, new)
                && self.can_match(old_mate, new_mate)
                && self.pair_if_in_order(&mut in_order, old, new)
                && !self.pair_if_in_order(&mut in_order, old_mate, new_mate)
            {
                self.unpair(old);
                in_order.remove(&old);
            }
        }
    }

    /// Pairs tokens that are the same and stand next to a pair on both sides. Leaves
    /// brackets out, as their other ends would have to match too.
    pub fn grow(&mut self) {
        let count = self.old.tokens.len();
        (0..count).for_each(|token| self.pair_next(token, 1));
        (0..count).rev().for_each(|token| self.pair_next(token, -1));
    }

    fn pair_next(&mut self, old: usize, step: isize) {
        let next = |tokens: &[Token], token: usize| {
            let next = token.checked_add_signed(step)?;
            let kind = tokens.get(next)?.kind;
            (!matches!(kind, Kind::Open | Kind::Close)).then_some(next)
        };
        let new = self.old_pairs[old].and_then(|new| next(&self.new.tokens, new));
        if let (Some(old), Some(new)) = (next(&self.old.tokens, old), new) {
            self.pair(old, new);
        }
    }

    fn pair_if_in_order(
        &mut self,
        in_order: &mut BTreeMap<usize, usize>,
        old: usize,
        new: usize,
    ) -> bool {
        let fits = self.can_match(old, new)
            && in_order
                .range(..old)
                .next_back()
                .is_none_or(|(_, before)| *before < new)
            && in_order
                .range(old..)
                .next()
                .is_none_or(|(_, after)| *after > new);
        if fits {
            self.pair(old, new);
            in_order.insert(old, new);
        }
        fits
    }

    /// Pairs the commas between two tokens that match, or before two closing
    /// brackets that do. Leaves those that difftastic says are new.
    pub fn pair_commas(&mut self, old_is_new: &[bool], new_is_new: &[bool]) {
        for old in 0..self.old.tokens.len() {
            if self.old.tokens[old].kind != Kind::Comma || old_is_new[old] {
                continue;
            }
            let Some(new_after) = self.old_pairs.get(old + 1).copied().flatten() else {
                continue;
            };
            let Some(new) = new_after.checked_sub(1) else {
                continue;
            };
            let closes = self.old.tokens[old + 1].kind == Kind::Close;
            let before = old.checked_sub(1).and_then(|before| self.old_pairs[before]);
            let before_agrees = before.is_some() && before == new.checked_sub(1);
            if (closes || before_agrees) && !new_is_new[new] {
                self.pair(old, new);
            }
        }
    }

    pub fn finish(mut self) -> Matches {
        let mut old = vec![Match::Changed; self.old_pairs.len()];
        let mut new = vec![Match::Changed; self.new_pairs.len()];
        for (index, other) in self.old_pairs.iter().enumerate() {
            let Some(other) = *other else { continue };
            (old[index], new[other]) = match self.changes.remove(&index) {
                None => (Match::Same(other), Match::Same(index)),
                Some((old_changed, new_changed)) => (
                    Match::Partly {
                        other,
                        changed: old_changed,
                    },
                    Match::Partly {
                        other: index,
                        changed: new_changed,
                    },
                ),
            };
        }
        Matches { old, new }
    }
}
