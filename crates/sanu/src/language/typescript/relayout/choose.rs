//! Decides for each gap of the old side whether a line ends there.

use super::partners::Gap;
use super::places::{HolderKind, Role, Side, Sign};
use super::plans::{Own, Plan, Plans, ends_alone};
use crate::source::Kind;

pub enum Choice {
    /// As the old side has it.
    Own,
    /// The line goes on. If that makes it too long, this gets its own line breaks back.
    Join(Own),
    /// A line starts here, as at this gap of the new side.
    Break(usize),
    /// The same for the start of an entry, or for the end of its holder.
    Entry,
    /// A line starts here if the next word would go past the width, or past the limit
    /// for lines that follow the new side.
    Fill { follows: bool },
}

impl Plans<'_> {
    pub fn choose(&self, token: usize) -> Choice {
        let old = self.old;
        let place = old.places[token];
        let Some(holder) = place.holder else {
            return Choice::Own;
        };
        let plan = self.holders[holder];
        if let Plan::OneLine(outer) = plan
            && !matches!(place.role, Role::Fixed | Role::Statement)
        {
            return Choice::Join(Own::Holder(outer));
        }
        let is_child = old.holders[holder].kind == HolderKind::Children;
        match place.role {
            Role::Inside => self.inside(token, holder, plan),
            Role::Statement if old.signs[token].is_some() => self.inside(token, holder, plan),
            Role::First | Role::Next | Role::Last if is_child => self.child(token, holder, plan),
            Role::First | Role::Next | Role::Last => self.entry(token, holder, plan),
            _ => Choice::Own,
        }
    }

    fn inside(&self, token: usize, holder: usize, plan: Plan) -> Choice {
        let (old, new) = (self.old, self.new);
        let entry = old.places[token].entry;
        if self.own.contains(&Own::Entry(entry)) || self.hanging.contains(&entry) {
            return Choice::Own;
        }
        let gap = self.partners.inside(token);
        let other = match gap {
            Gap::Breaks(other) | Gap::BreaksLike(other) => Some(other),
            Gap::Joins | Gap::Unknown => None,
        };
        if other.is_some_and(|other| self.holds_lines(token, other)) {
            return Choice::Own;
        }
        // The last bracket of `f((a) =>` with `b,` and `)` below goes with this gap.
        if self.arrows[holder] == Some(token) {
            let is_alone = ends_alone(old, &old.holders[holder]);
            let follows = matches!(plan, Plan::Like(_));
            let other = other.and_then(|other| new.places[other].holder);
            let other_is_alone = other.is_some_and(|it| ends_alone(new, &new.holders[it]));
            if !follows && (is_alone || other_is_alone) {
                return Choice::Own;
            }
            if is_alone && matches!(gap, Gap::Joins) {
                return Choice::Join(Own::Holder(holder));
            }
        }
        let is_value = matches!(old.signs[token], Some(Sign::Value | Sign::Arrow));
        match gap {
            Gap::Breaks(other) => Choice::Break(other),
            Gap::BreaksLike(other) if !old.breaks[token] => Choice::Break(other),
            Gap::Joins if !is_value || !self.operators.contains(&entry) => {
                Choice::Join(Own::Entry(entry))
            }
            _ => Choice::Own,
        }
    }

    fn entry(&self, token: usize, holder: usize, plan: Plan) -> Choice {
        let (old, new) = (self.old, self.new);
        let Plan::Like(like) = plan else {
            return Choice::Own;
        };
        let other = &new.holders[like];
        let gap = match old.places[token].role {
            Role::First => other.entries[0],
            Role::Last => match new.source.token_text(other.close - 1) {
                "/" if other.kind == HolderKind::Tag => other.close - 1,
                _ => other.close,
            },
            // Numbers do not have a line each, so go by the partner if there is one.
            _ => {
                let partner = self.partners.tokens[token].filter(|partner| {
                    let place = new.places[*partner];
                    place.holder == Some(like) && place.role == Role::Next
                });
                partner.unwrap_or(other.entries[0])
            }
        };
        match new.breaks[gap] {
            true => Choice::Entry,
            false => Choice::Join(Own::Holder(holder)),
        }
    }

    /// A part of an element. A line of text ends at the same words on both sides, so that the
    /// lines find each other. A word that only the old side has goes on the line where it
    /// falls, even past the width.
    fn child(&self, token: usize, holder: usize, plan: Plan) -> Choice {
        let (old, new) = (self.old, self.new);
        if self.own.contains(&Own::Holder(holder)) || is_odd(old.gap(token)) {
            return Choice::Own;
        }
        let role = old.places[token].role;
        let is_next = |gap: &usize| {
            let holder = new.places[*gap].holder.map(|it| &new.holders[it]);
            new.places[*gap].role == Role::Next
                && holder.is_some_and(|it| it.kind == HolderKind::Children)
        };
        let before = old.before[token].and_then(|before| self.partners.tokens[before]);
        let after = self.partners.tokens[token];
        let same = after.filter(|after| new.before[*after] == before && is_next(after));
        if let (Role::Next, Some(gap)) = (role, same) {
            // When the space itself is what changed, a line break would turn it into a
            // `{" "}` and the mark would move there.
            let changed = !old.breaks[token] && has_space(old, token) != has_space(new, gap);
            return match new.breaks[gap] {
                true if changed => Choice::Own,
                true => Choice::Entry,
                false => Choice::Fill { follows: true },
            };
        }
        let Plan::Like(like) = plan else {
            return Choice::Own;
        };
        let other = &new.holders[like];
        let end = match role {
            Role::First => Some(other.entries[0]),
            Role::Last => Some(other.close),
            _ => None,
        };
        if let Some(gap) = end {
            return match new.breaks[gap] {
                true => Choice::Entry,
                false => Choice::Join(Own::Holder(holder)),
            };
        }
        let next = before.and_then(|before| new.next_code(before));
        let gaps = [after, next].map(|gap| {
            let is_here = |gap: &usize| is_next(gap) && new.places[*gap].holder == Some(like);
            gap.filter(is_here)
        });
        // Between the two partners there can be words that the new side does not have. They
        // take one line break, and not one at each end.
        let passed = self.partners.passed[token];
        let mut breaks = gaps.iter().flatten().filter(|gap| new.breaks[**gap]);
        let is_text = old.is_word(token) || old.before[token].is_some_and(|it| old.is_word(it));
        let fills = is_text && !old.gap(token).is_empty() && self.partners.shares_words[holder];
        let has_break = match fills {
            true => breaks.any(|gap| Some(*gap) != passed),
            false => breaks.next().is_some(),
        };
        match (has_break, fills) {
            (true, _) => Choice::Entry,
            (false, true) => Choice::Fill {
                follows: gaps != [None, None],
            },
            (false, false) => Choice::Own,
        }
    }
}

/// Whether the reader of the page sees a space before this part of an element.
pub fn has_space(side: &Side, token: usize) -> bool {
    let gap = side.gap(token);
    let is_word = |token: usize| side.source.tokens[token].kind == Kind::JsxText;
    let is_text = is_word(token) && side.before[token].is_some_and(is_word);
    gap.contains('{') || !gap.is_empty() && (is_text || !gap.contains('\n'))
}

/// Whether the reader of the page sees more than one space here. No layout may touch those.
pub fn is_odd(gap: &str) -> bool {
    let rest = gap.replacen("{\" \"}", "", 1);
    let rest = rest.replacen("{' '}", "", usize::from(rest.len() == gap.len()));
    let has_token = rest.len() < gap.len();
    rest.contains('{')
        || !rest.contains('\n') && !matches!(rest.as_str(), "" | " ")
        || has_token && rest == " "
}
