//! Biome puts round brackets round JSX that takes several lines, and round `a ? b : c`
//! in `(x) => (a ? b : c)` when it takes one. The old side gets those that the new
//! side has, and loses those that it does not. They go round a whole expression, so they
//! never change the meaning.

use super::super::TypeScript;
use super::places::{HolderKind, Side};
use crate::language::Plugin;
use crate::marks::{Marked, Marks};
use crate::source::Source;
use biome_js_syntax::JsSyntaxKind;
use std::collections::{BTreeMap, HashMap};

/// The old text with other brackets, and its line breaks as they were.
pub struct Edited {
    pub source: Source,
    /// The new token that each one became.
    pub partners: Vec<Option<usize>>,
    /// By the opening bracket: those that are only there when the code in them is on one
    /// line, or on several.
    pub brackets: HashMap<usize, Wanted>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Wanted {
    OnOneLine,
    OnSeveralLines,
}

pub fn copy(
    plugin: &TypeScript,
    old: &Side,
    new: &Side,
    mut partners: Vec<Option<usize>>,
    marks: &Marks,
) -> Edited {
    let mut back = vec![None; new.source.tokens.len()];
    for (token, partner) in partners.iter().enumerate() {
        if let Some(partner) = partner {
            back[*partner] = Some(token);
        }
    }
    let old_brackets = brackets_of_layout(old, &partners, &marks.old);
    let new_brackets = brackets_of_layout(new, &back, &marks.new);
    let mut wanted = HashMap::new();
    let mut add_at: HashMap<usize, Vec<Add>> = HashMap::new();
    let mut drop = vec![false; partners.len()];
    for (open, close) in new_brackets.iter().map(|(open, close)| (*open, *close)) {
        let Some(start) = place(new, open, old, &back) else {
            continue;
        };
        if let Some(other) = old_brackets.get(&start) {
            partners[start] = Some(open);
            partners[*other] = Some(close);
            continue;
        }
        let Some((last, kind)) = old.expressions.get(&start).copied() else {
            continue;
        };
        if old.has_error(start..last + 1) {
            continue;
        }
        let is_lines = new.breaks[open + 1];
        let is_conditional = kind == JsSyntaxKind::JS_CONDITIONAL_EXPRESSION;
        let shares_code = || {
            let shared = partners[start..last + 1].iter().flatten();
            let shared = shared.filter(|other| (open..close).contains(other)).count();
            shared * 2 > last - start
        };
        let helps = match is_lines {
            true => kind == JsSyntaxKind::JSX_TAG_EXPRESSION || last > start && shares_code(),
            false => is_conditional && (old.breaks[start] || old.is_broken(start..last + 1)),
        };
        if helps {
            let add = |sign, partner| Add {
                sign,
                partner,
                wanted: (!is_lines).then_some(Wanted::OnOneLine),
            };
            add_at.entry(start).or_default().push(add("(", open));
            add_at.entry(last).or_default().push(add(")", close));
        }
    }
    for (open, close) in old_brackets.iter().map(|(open, close)| (*open, *close)) {
        // `() => ({})` needs its brackets.
        let content = old.expressions.get(&(open + 1));
        let is_free = content.is_some_and(|(last, kind)| {
            *last + 1 == close
                && is_of_layout(*kind)
                && !matches!(old.source.token_text(open + 1), "{" | "function" | "class")
        });
        if partners[open].is_some() || !is_free {
            continue;
        }
        let Some(start) = place(old, open, new, &partners) else {
            continue;
        };
        let Some((last, _)) = new.expressions.get(&start) else {
            continue;
        };
        let is_broken = new.is_broken(start..last + 1);
        if !old.breaks[open + 1] && (new.breaks[start] || is_broken) {
            drop[open] = true;
            drop[close] = true;
        } else if old.breaks[open + 1] && !is_broken {
            wanted.insert(open, Wanted::OnSeveralLines);
        }
    }
    edit(plugin, old, partners, wanted, add_at, &drop)
}

/// Whether this is something that Biome puts in brackets for its layout alone.
fn is_of_layout(kind: JsSyntaxKind) -> bool {
    use JsSyntaxKind as K;
    matches!(
        kind,
        K::JSX_TAG_EXPRESSION
            | K::JS_CONDITIONAL_EXPRESSION
            | K::JS_LOGICAL_EXPRESSION
            | K::JS_BINARY_EXPRESSION
    )
}

struct Add {
    sign: &'static str,
    partner: usize,
    wanted: Option<Wanted>,
}

fn edit(
    plugin: &TypeScript,
    old: &Side,
    own_partners: Vec<Option<usize>>,
    own_wanted: HashMap<usize, Wanted>,
    add_at: HashMap<usize, Vec<Add>>,
    drop: &[bool],
) -> Edited {
    let source = old.source;
    if add_at.is_empty() && !drop.contains(&true) {
        return Edited {
            source: source.clone(),
            partners: own_partners,
            brackets: own_wanted,
        };
    }
    let mut text = String::with_capacity(source.text.len());
    let mut partners = vec![];
    let mut brackets = HashMap::new();
    let mut end = 0;
    for (index, token) in source.tokens.iter().enumerate() {
        text += &source.text[end..token.range.start];
        end = token.range.end;
        if drop[index] {
            continue;
        }
        let added = add_at.get(&index).map_or(&[][..], Vec::as_slice);
        for add in added.iter().filter(|add| add.sign == "(") {
            text += add.sign;
            if let Some(wanted) = add.wanted {
                brackets.insert(partners.len(), wanted);
            }
            partners.push(Some(add.partner));
        }
        if let Some(wanted) = own_wanted.get(&index) {
            brackets.insert(partners.len(), *wanted);
        }
        text += source.token_text(index);
        partners.push(own_partners[index]);
        for add in added.iter().filter(|add| add.sign == ")") {
            text += add.sign;
            partners.push(Some(add.partner));
        }
    }
    text += &source.text[end..];
    let source = plugin.read(&text);
    // After a syntax error the parser can read the rest in another way.
    if source.tokens.len() != partners.len() {
        return Edited {
            source: old.source.clone(),
            partners: own_partners,
            brackets: own_wanted,
        };
    }
    Edited {
        source,
        partners,
        brackets,
    }
}

/// The brackets that the matcher never saw, as only this layout has them, with their
/// other ends.
fn brackets_of_layout(
    side: &Side,
    partners: &[Option<usize>],
    marks: &[Marked],
) -> BTreeMap<usize, usize> {
    let source = side.source;
    let is_unknown = |token: usize| {
        let start = source.tokens[token].range.start;
        let mark = marks.partition_point(|marked| marked.range.end <= start);
        partners[token].is_none() && marks.get(mark).is_none_or(|it| it.range.start > start)
    };
    let holders = side.holders.iter();
    let round = holders.filter(|holder| holder.kind == HolderKind::Round);
    let round = round.map(|holder| (holder.open, holder.close));
    round
        .filter(|(open, close)| is_unknown(*open) && is_unknown(*close) && open + 1 < *close)
        .collect()
}

/// Where the code after this bracket starts on the other side: after the same token, or
/// with the same one.
fn place(from: &Side, open: usize, to: &Side, partners: &[Option<usize>]) -> Option<usize> {
    let before = from.before[open]?;
    let text = |side: &Side, token: usize| side.source.token_text(token).to_string();
    if let Some(other) = partners[before]
        && text(to, other) == text(from, before)
    {
        return to.next_code(other);
    }
    let other = partners[open + 1]?;
    // The other side can have a bracket too.
    let has_bracket = other > 0 && to.source.token_text(other - 1) == "(";
    let other = other - usize::from(has_bracket);
    let before_other = to.before[other]?;
    (text(to, before_other) == text(from, before)).then_some(other)
}
