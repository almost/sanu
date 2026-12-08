//! Finds what the lists, elements and gaps of the old side are on the new side.

use super::places::{HolderKind, Role, Side, Sign};
use crate::source::Kind;
use std::collections::HashMap;

pub struct Partners<'a> {
    old: &'a Side<'a>,
    new: &'a Side<'a>,
    /// The new token that each old one became.
    pub tokens: &'a [Option<usize>],
    pub holders: Vec<Option<usize>>,
    /// Whether each holder has a name, a string or the like in common with its partner.
    pub shares_words: Vec<bool>,
    /// For a part of an element that follows one which only the old side has: the gap of
    /// the new side where those that only the old side has would go.
    pub passed: Vec<Option<usize>>,
    /// The new entry that each old one became, by their first tokens.
    entries: HashMap<usize, usize>,
    /// For each sign in an entry of the new side: a token that starts a line there,
    /// or None when the line goes on at all of them.
    signs: HashMap<(usize, Sign), Option<usize>>,
}

/// What the new side does at a gap. The token is the one after the gap.
#[derive(Clone, Copy, Debug)]
pub enum Gap {
    Breaks(usize),
    /// The same, but the code round it is so different that only the break says something.
    BreaksLike(usize),
    /// The line goes on.
    Joins,
    Unknown,
}

impl<'a> Partners<'a> {
    pub fn new(old: &'a Side<'a>, new: &'a Side<'a>, tokens: &'a [Option<usize>]) -> Partners<'a> {
        let mut partners = Partners {
            old,
            new,
            tokens,
            holders: vec![],
            shares_words: vec![],
            passed: vec![None; tokens.len()],
            entries: HashMap::new(),
            signs: HashMap::new(),
        };
        partners.find_holders();
        partners.find_words();
        partners.find_passed();
        partners.find_entries();
        for token in 0..new.source.tokens.len() {
            if let Some(sign) = new.signs[token] {
                let place = (new.places[token].entry, sign);
                let found = partners.signs.entry(place).or_default();
                if found.is_none() && new.breaks[token] {
                    *found = Some(token);
                }
            }
        }
        partners
    }

    fn find_holders(&mut self) {
        let (old, new) = (self.old, self.new);
        let mut taken = vec![false; new.holders.len()];
        let by_brackets = old.holders.iter().map(|holder| {
            let open = self.tokens[holder.open]?;
            let map = match holder.kind {
                HolderKind::Statement => return None,
                HolderKind::Children => &new.elements,
                _ => &new.brackets,
            };
            let other = *map.get(&open)?;
            let is_same = new.holders[other].kind == holder.kind
                && self.tokens[holder.close] == Some(new.holders[other].close);
            taken[other] |= is_same;
            is_same.then_some(other)
        });
        self.holders = by_brackets.collect();
        // The brackets of an element with another name match nothing, but its attributes can.
        for (index, holder) in old.holders.iter().enumerate() {
            if self.holders[index].is_some() || holder.entries.is_empty() {
                continue;
            }
            let mut votes: HashMap<usize, usize> = HashMap::new();
            for entry in &holder.entries {
                if let Some(partner) = self.tokens[*entry]
                    && matches!(new.places[partner].role, Role::First | Role::Next)
                    && let Some(other) = new.places[partner].holder
                    && !taken[other]
                    && new.holders[other].kind == holder.kind
                {
                    *votes.entry(other).or_default() += 1;
                }
            }
            // The first of those with as many, so that the answer is always the same.
            let best = votes
                .into_iter()
                .max_by_key(|(other, votes)| (*votes, std::cmp::Reverse(*other)));
            if let Some((other, votes)) = best
                && votes * 2 >= holder.entries.len().min(new.holders[other].entries.len())
            {
                taken[other] = true;
                self.holders[index] = Some(other);
            }
        }
    }

    fn find_words(&mut self) {
        let is_word = |token: &usize| {
            !matches!(
                self.old.source.tokens[*token].kind,
                Kind::Open | Kind::Close | Kind::Comma | Kind::Punctuation
            )
        };
        let shares = self.old.holders.iter().zip(&self.holders);
        let shares = shares.map(|(holder, other)| {
            let there = other.map_or(0..0, |other| {
                self.new.holders[other].open..self.new.holders[other].close
            });
            let mut words = (holder.open + 1..holder.close).filter(is_word);
            !there.is_empty()
                && words.any(|it| self.tokens[it].is_some_and(|it| there.contains(&it)))
        });
        self.shares_words = shares.collect();
    }

    fn find_passed(&mut self) {
        for holder in &self.old.holders {
            if holder.kind != HolderKind::Children {
                continue;
            }
            let mut last = None;
            for entry in &holder.entries {
                let before = self.old.before[*entry].and_then(|before| self.tokens[before]);
                match before {
                    Some(before) => last = self.new.next_code(before),
                    None => self.passed[*entry] = last,
                }
            }
        }
    }

    fn find_entries(&mut self) {
        let (old, new) = (self.old, self.new);
        let mut votes: HashMap<(usize, usize), usize> = HashMap::new();
        for (token, partner) in self.tokens.iter().enumerate() {
            let is_sign = matches!(
                old.source.tokens[token].kind,
                Kind::Punctuation | Kind::Comma | Kind::Comment | Kind::Close
            );
            if let Some(partner) = partner
                && !is_sign
                && old.places[token].role != Role::Last
                && new.places[*partner].role != Role::Last
            {
                let pair = (old.places[token].entry, new.places[*partner].entry);
                *votes.entry(pair).or_default() += 1;
            }
        }
        let mut best: HashMap<usize, (usize, std::cmp::Reverse<usize>)> = HashMap::new();
        for ((a, b), votes) in votes {
            let vote = (votes, std::cmp::Reverse(b));
            let found = best.entry(a).or_insert(vote);
            *found = vote.max(*found);
        }
        self.entries = best.into_iter().map(|(a, (_, b))| (a, b.0)).collect();
    }

    /// What the new side does at this gap inside an entry.
    pub fn inside(&self, token: usize) -> Gap {
        let (old, new) = (self.old, self.new);
        let (Some(sign), Some(before)) = (old.signs[token], old.before[token]) else {
            return Gap::Unknown;
        };
        let kind = |side: &Side, token: usize| {
            let holder = side.places[token].holder;
            holder.map(|holder| side.holders[holder].kind)
        };
        let answer = |other: usize| match new.breaks[other] {
            true if kind(old, token) == kind(new, other) => Gap::Breaks(other),
            true => Gap::BreaksLike(other),
            false => Gap::Joins,
        };
        let has_sign = |other: &usize| new.signs[*other] == Some(sign);
        let partner = |token: usize| self.tokens.get(token).copied().flatten();
        let after = partner(token).filter(has_sign);
        let from_before = partner(before).and_then(|before| new.next_code(before));
        if let Some(other) = after.filter(|other| new.before[*other] == partner(before)) {
            return answer(other);
        }
        let entry = self.entries.get(&old.places[token].entry).copied();
        let in_entry = |other: &usize| Some(new.places[*other].entry) == entry;
        let found = match sign {
            // A dot says little, but the name after it does.
            Sign::Dot { .. } => partner(token + 1)
                .and_then(|name| new.before[name])
                .filter(|dot| matches!(new.signs[*dot], Some(Sign::Dot { .. }))),
            _ if sign.ends_line() => from_before.filter(has_sign).or(after),
            _ => after.filter(in_entry),
        };
        if let Some(other) = found.filter(|other| kind(old, token) == kind(new, *other)) {
            return answer(other);
        }
        let entry = entry.filter(|entry| kind(old, token) == kind(new, *entry));
        match entry.and_then(|entry| self.signs.get(&(entry, sign))) {
            Some(Some(other)) => Gap::BreaksLike(*other),
            Some(None) => Gap::Joins,
            None => Gap::Unknown,
        }
    }
}
