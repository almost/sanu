//! Decides what each list and each element of the old side does: all of it on one line,
//! as its partner on the new side does, or as it was.

use super::brackets::Wanted;
use super::partners::{Gap, Partners};
use super::places::{Holder, HolderKind, Role, Side, Sign};
use crate::source::Kind;
use std::collections::{HashMap, HashSet};
use std::ops::Range;

/// What a holder does with the gaps round its entries.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Plan {
    Own,
    /// All of it goes on one line, as a part of this holder.
    OneLine(usize),
    /// As this one of the new side.
    Like(usize),
}

/// Something that gets its own line breaks back: a holder, or an entry of one.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Own {
    Holder(usize),
    Entry(usize),
}

pub struct Plans<'a> {
    pub old: &'a Side<'a>,
    pub new: &'a Side<'a>,
    pub partners: &'a Partners<'a>,
    /// Those that are only there for some layouts, by the opening one.
    pub brackets: &'a HashMap<usize, Wanted>,
    pub own: &'a HashSet<Own>,
    pub holders: Vec<Plan>,
    /// The entries with round brackets that keep their own lines, as in `(a ||` with `b)`
    /// below. They read badly when the code before them goes on one line.
    pub hanging: HashSet<usize>,
    /// The entries that keep a line which ends in `&&` or starts with `|`. Such lines have
    /// to line up with the start of the value.
    pub operators: HashSet<usize>,
    /// For each holder, the gap before the body of the function that is its last entry, as
    /// in `f(a, (b) => c)`.
    pub arrows: Vec<Option<usize>>,
}

impl<'a> Plans<'a> {
    pub fn new(
        old: &'a Side<'a>,
        new: &'a Side<'a>,
        partners: &'a Partners<'a>,
        brackets: &'a HashMap<usize, Wanted>,
        own: &'a HashSet<Own>,
    ) -> Plans<'a> {
        let mut plans = Plans {
            old,
            new,
            partners,
            brackets,
            own,
            holders: Vec::with_capacity(old.holders.len()),
            hanging: HashSet::new(),
            operators: HashSet::new(),
            arrows: old.holders.iter().map(|it| arrow(old, it)).collect(),
        };
        for index in 0..old.holders.len() {
            let plan = plans.plan(index);
            plans.holders.push(plan);
        }
        plans.find_lines_that_stay();
        plans
    }

    fn plan(&self, index: usize) -> Plan {
        let (old, new) = (self.old, self.new);
        let holder = &old.holders[index];
        if let Some(parent) = holder.parent
            && let Plan::OneLine(outer) = self.holders[parent]
        {
            return Plan::OneLine(outer);
        }
        let takes_part = !matches!(
            holder.kind,
            HolderKind::Statement | HolderKind::Block | HolderKind::Other
        );
        let has_error = old.has_error(holder.open..holder.close + 1);
        if !takes_part || has_error || self.own.contains(&Own::Holder(index)) {
            return Plan::Own;
        }
        let inside = region(old, holder);
        let is_broken = old.is_broken(inside.clone());
        let one_line = match is_broken && old.can_join(inside.start + 1..inside.end) {
            true => Plan::OneLine(index),
            false => Plan::Own,
        };
        match self.brackets.get(&holder.open) {
            Some(Wanted::OnOneLine) if !is_broken => return Plan::OneLine(index),
            Some(_) => return one_line,
            None => {}
        }
        let Some(other_index) = self.partners.holders[index] else {
            return Plan::Own;
        };
        let other = &new.holders[other_index];
        let (Some(first), Some(other_first)) = (holder.entries.first(), other.entries.first())
        else {
            return Plan::Own;
        };
        if !new.is_broken(region(new, other)) {
            return one_line;
        }
        let is_like = match new.breaks[*other_first] {
            true => self.takes_lines(index, other, *first, *other_first, is_broken),
            false => self.starts_on_the_line(index, other, *first),
        };
        match is_like {
            true => Plan::Like(other_index),
            false => Plan::Own,
        }
    }

    /// Whether each entry gets a line of its own, as on the new side.
    fn takes_lines(
        &self,
        index: usize,
        other: &Holder,
        first: usize,
        other_first: usize,
        is_broken: bool,
    ) -> bool {
        let old = self.old;
        let entries = old.holders[index].entries.len();
        // Several entries that have nothing to do with the new ones would only take more lines.
        let helps = is_broken || entries == 1 || self.partners.shares_words[index];
        // Lines that have nothing to do with the new ones would move in for nothing.
        let is_there = |open: usize| {
            let partner = self.partners.tokens[open];
            partner.is_some_and(|it| (other.open..other.close).contains(&it))
        };
        let moves_in = is_broken && !old.breaks[first] && !self.long_brackets(index).any(is_there);
        // The two brackets of `a={{` stay on a line when the new side has only one.
        let is_double = entries == 1
            && old.breaks.get(first + 1) == Some(&true)
            && self.holds_lines(first, other_first);
        helps && !moves_in && !is_double
    }

    /// Whether the first entry goes on the line of the bracket, as on the new side. That works
    /// only when the entries on several lines have a pattern to follow.
    fn starts_on_the_line(&self, index: usize, other: &Holder, first: usize) -> bool {
        let (old, new) = (self.old, self.new);
        let holder = &old.holders[index];
        let has_pattern = |open: usize| {
            let inner = old.brackets.get(&open);
            inner.is_none_or(|inner| self.partners.holders[*inner].is_some())
        };
        let follows = || {
            holder.entries.len() <= other.entries.len()
                && self.long_brackets(index).all(has_pattern)
        };
        let body = self.arrows[index].map(|gap| self.partners.inside(gap));
        if ends_alone(new, other) {
            matches!(body, Some(Gap::Breaks(_)))
        } else if ends_alone(old, holder) {
            matches!(body, Some(Gap::Joins)) && follows()
        } else {
            old.breaks[first] && follows()
        }
    }

    /// The brackets straight inside a holder that take several lines.
    fn long_brackets(&self, index: usize) -> impl Iterator<Item = usize> {
        let old = self.old;
        let holder = &old.holders[index];
        let inside = old.source.direct(holder.open + 1..holder.close);
        inside.filter(|token| {
            let close = old.source.tokens[*token].mate;
            close.is_some_and(|close| close > *token && old.is_broken(*token..close + 1))
        })
    }

    /// Whether this bracket belongs at the end of a line, as the code in it has lines of its
    /// own. Not when the new side has the same bracket after its gap.
    pub fn holds_lines(&self, token: usize, other: usize) -> bool {
        let old = self.old;
        let Some(holder) = old.brackets.get(&token).map(|it| &old.holders[*it]) else {
            return false;
        };
        let is_same = self.new.source.token_text(other) == old.source.token_text(token);
        let has_lines = old.breaks[token + 1] && !self.leaves_out(token);
        !old.breaks[token]
            && old.signs[token] != Some(Sign::ClassBody)
            && (holder.kind == HolderKind::Block || has_lines && !is_same)
    }

    /// Whether this is a bracket that the layout does not need.
    pub fn leaves_out(&self, token: usize) -> bool {
        let source = self.old.source;
        let open = match source.tokens[token].kind {
            Kind::Open => Some(token),
            Kind::Close => source.tokens[token].mate,
            _ => None,
        };
        let Some((open, wanted)) = open.and_then(|open| Some((open, self.brackets.get(&open)?)))
        else {
            return false;
        };
        let plan = self.old.brackets.get(&open);
        let plan = plan.and_then(|holder| self.holders.get(*holder));
        let is_on_one_line = matches!(plan, Some(Plan::OneLine(_)));
        is_on_one_line == (*wanted == Wanted::OnSeveralLines)
    }

    fn find_lines_that_stay(&mut self) {
        let old = self.old;
        for (holder, plan) in old.holders.iter().zip(&self.holders) {
            if holder.kind == HolderKind::Round
                && *plan == Plan::Own
                && !old.breaks[holder.open + 1]
                && old.is_broken(holder.open..holder.close + 1)
            {
                self.hanging.insert(old.places[holder.open].entry);
            }
        }
        for token in 0..old.source.tokens.len() {
            if old.breaks[token]
                && let Some(Sign::Operator(_) | Sign::Type(_)) = old.signs[token]
                && !matches!(self.partners.inside(token), Gap::Joins)
            {
                self.operators.insert(old.places[token].entry);
            }
        }
    }

    /// The last commas to leave out, and the signs to add after a token.
    pub fn separators(&self) -> (HashSet<usize>, HashMap<usize, String>) {
        let (old, new) = (self.old, self.new);
        let (mut drop, mut add) = (HashSet::new(), HashMap::new());
        for (holder, plan) in old.holders.iter().zip(&self.holders) {
            let is_free = matches!(
                holder.kind,
                HolderKind::List | HolderKind::Object | HolderKind::ObjectType | HolderKind::Types
            );
            let (Some(last), Some(end)) = (holder.entries.last(), old.before[holder.close]) else {
                continue;
            };
            let wanted = match plan {
                _ if !is_free => continue,
                Plan::Own => continue,
                Plan::OneLine(_) => None,
                Plan::Like(other) => new.holders[*other].last_separator,
            };
            match (holder.last_separator, wanted) {
                (Some(comma), None) => {
                    // In `[a, , ]` each comma is an entry.
                    let before = old.before[comma].unwrap_or(holder.open);
                    if before != holder.open && old.source.token_text(before) != "," {
                        drop.insert(comma);
                    }
                }
                // Nothing may follow the `...rest` of a pattern.
                (None, Some(comma)) if old.source.token_text(*last) != "..." => {
                    let inside = old.source.direct(holder.open + 1..holder.close);
                    let mut signs = inside.map(|token| old.source.token_text(token));
                    let sign = signs.find(|sign| matches!(*sign, "," | ";"));
                    let sign = sign.unwrap_or(new.source.token_text(comma));
                    add.insert(end, sign.to_string());
                }
                _ => {}
            }
        }
        (drop, add)
    }
}

/// The tokens of a holder. Those of an element start at the end of its opening tag.
fn region(side: &Side, holder: &Holder) -> Range<usize> {
    let start = match (holder.kind, holder.entries.first()) {
        (HolderKind::Children, Some(first)) => side.before[*first].unwrap_or(holder.open),
        (HolderKind::Children, None) => holder.close,
        _ => holder.open,
    };
    start..holder.close + 1
}

fn arrow(side: &Side, holder: &Holder) -> Option<usize> {
    if !matches!(holder.kind, HolderKind::List | HolderKind::Single) {
        return None;
    }
    let last = *holder.entries.last()?;
    let mut inside = side.source.direct(last..holder.close);
    inside.find(|token| side.signs[*token] == Some(Sign::Arrow))
}

/// Whether only the end of the holder starts a line. That is how it looks when the body
/// of such a function has a line of its own.
pub fn ends_alone(side: &Side, holder: &Holder) -> bool {
    let first = holder.entries.first();
    matches!(holder.kind, HolderKind::List | HolderKind::Single)
        && side.places[holder.close].role == Role::Last
        && side.breaks[holder.close]
        && first.is_some_and(|first| !side.breaks[*first])
}
