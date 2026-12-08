//! The functions and scopes a file declares, the same for every language, and the
//! step that keeps a function paired with the function of the same name.
//!
//! When a helper goes in just above a function that stays, a matcher can pair the
//! old function's signature with the helper, and the move finder then shows the
//! opening of the function that stayed as moved. So before the move finder runs, we
//! pair clear declarations by their names and keep every match inside one pair or
//! in the same gap between pairs, at every level of nesting.

use crate::language::Plugin;
use crate::matcher::{Match, Matches, STEPS_TO_PAIR_UNITS, compare_plainly};
use crate::moves::{Pinned, put_part, weight};
use crate::source::Source;
use std::collections::HashMap;
use std::ops::Range;

/// Two bodies must share at least this weight to pair two functions, with a name
/// weighing 4, a keyword 2 and a sign 1, as the move finder counts. It takes a short
/// statement, such as `total = order.total` with a sign more, or a few words of a
/// docstring. A shared name with its brackets, or `return None`, weighs less, and
/// says nothing about whether the two bodies are the same function.
const LEAST_SHARED: usize = 12;

/// What a declaration is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Kind {
    /// A function that is not directly inside a class, impl or trait.
    Function,
    /// A function directly inside a class, impl or trait.
    Method,
    Class,
    Impl,
    Trait,
    Module,
    /// An object literal that holds methods.
    Object,
}

impl Kind {
    /// Whether it holds other declarations and has no code of its own to compare.
    pub fn is_scope(self) -> bool {
        !matches!(self, Kind::Function | Kind::Method)
    }
}

/// One function or scope. All ranges are token indices into `Source::tokens`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Declaration {
    pub kind: Kind,
    pub name: String,
    /// Tells scopes of one name apart, such as the target and trait of a Rust
    /// impl. None where the name is enough, as in Python.
    pub key: Option<String>,
    /// The index in the same list of the declaration that holds this one, or
    /// None at top level. A function in a function has that function as parent.
    pub parent: Option<usize>,
    /// The whole declaration. In Python it starts at the first decorator, as
    /// the decorators are part of what the definition is and move with it.
    pub whole: Range<usize>,
    /// The signature: the whole range up to the body, so a Python header holds
    /// the decorators too. Comments between the colon and the body are left out.
    pub header: Range<usize>,
    /// The tokens of the body, without the header.
    pub body: Range<usize>,
}

/// Keeps clear pairs of functions and methods together. Each match must lie inside
/// one pair, or between the same two pairs, and a pair that lost a match is matched
/// again on its own. Does nothing when either side has no declarations.
///
/// Gives the headers of the pairs, which no move may hold: what pairs by its name did
/// not move. The statements in a pair can still move.
pub fn keep_paired(
    plugin: &dyn Plugin,
    old: &Source,
    new: &Source,
    matches: &mut Matches,
) -> Pinned {
    let (old_list, new_list) = (plugin.declarations(old), plugin.declarations(new));
    if old_list.is_empty() || new_list.is_empty() {
        return Pinned::default();
    }
    let mut steps = STEPS_TO_PAIR_UNITS;
    let partners = pair(old, new, &old_list, &new_list, &mut steps);
    let Some(tree) = segment_tree(old, new, &old_list, &new_list, &partners) else {
        return Pinned::default();
    };
    // Parents come first, so a fresh match in a pair must still pass its children's
    // boundaries before the move finder sees it.
    for segment in &tree {
        if segment.children.is_empty() {
            continue;
        }
        let lost = drop_across(old, new, segment, &tree, matches);
        for (&child, lost) in segment.children.iter().zip(lost) {
            if lost {
                let pair = &tree[child];
                match_again(old, new, &pair.old, &pair.new, matches, &mut steps);
            }
        }
    }
    let mut pinned = Pinned::default();
    for (index, partner) in partners.iter().enumerate() {
        if let Some(other) = partner {
            pinned.old.push(old_list[index].header.clone());
            pinned.new.push(new_list[*other].header.clone());
        }
    }
    pinned
}

/// The partner of each old declaration. A pair needs paired parents, or none, and
/// one declaration of its kind and name in that scope on each side.
fn pair(
    old: &Source,
    new: &Source,
    old_list: &[Declaration],
    new_list: &[Declaration],
    steps: &mut usize,
) -> Vec<Option<usize>> {
    let (old_names, new_names) = (names(old_list), names(new_list));
    let mut partners: Vec<Option<usize>> = vec![None; old_list.len()];
    for (index, one) in old_list.iter().enumerate() {
        let parent = match one.parent {
            Some(parent) => match partners[parent] {
                Some(other) => Some(other),
                None => continue,
            },
            None => None,
        };
        let (Some(ours), Some(theirs)) = (
            old_names.get(&name(one, one.parent)),
            new_names.get(&name(one, parent)),
        ) else {
            continue;
        };
        let (&[_], &[other]) = (ours.as_slice(), theirs.as_slice()) else {
            continue;
        };
        let body = &new_list[other].body;
        if one.kind.is_scope() || shares_code(old, new, &one.body, body, steps) {
            partners[index] = Some(other);
        }
    }
    drop_crossing(old_list, new_list, &mut partners);
    partners
}

type Name<'a> = (Option<usize>, Kind, &'a str, Option<&'a str>);

fn name(one: &Declaration, parent: Option<usize>) -> Name<'_> {
    (parent, one.kind, &one.name, one.key.as_deref())
}

/// The declarations of each kind and name in each scope.
fn names(list: &[Declaration]) -> HashMap<Name<'_>, Vec<usize>> {
    let mut names: HashMap<Name, Vec<usize>> = HashMap::new();
    for (index, one) in list.iter().enumerate() {
        names.entry(name(one, one.parent)).or_default().push(index);
    }
    names
}

/// Whether the two bodies share recognisable code, by the plain token diff.
fn shares_code(
    old: &Source,
    new: &Source,
    a: &Range<usize>,
    b: &Range<usize>,
    steps: &mut usize,
) -> bool {
    if a.is_empty() || b.is_empty() {
        return false;
    }
    let (old_part, new_part) = (old.part(a.clone()), new.part(b.clone()));
    let found = compare_plainly(&old_part, &new_part, steps);
    let shared = found.old.iter().enumerate().map(|(index, found)| {
        let all = weight(&old_part, index);
        match found {
            Match::Same(_) => all,
            Match::Changed => 0,
            Match::Partly { changed, .. } => {
                let length = old_part.tokens[index].range.len();
                let changed: usize = changed.iter().map(|part| part.len()).sum();
                all * length.saturating_sub(changed) / length.max(1)
            }
        }
    });
    shared.sum::<usize>() >= LEAST_SHARED
}

/// Drops both of any two pairs in one scope whose order differs between the sides,
/// and then every pair whose parent lost its partner. Pairs in two scopes are in the
/// order of their scopes, so only pairs in one scope can cross.
fn drop_crossing(
    old_list: &[Declaration],
    new_list: &[Declaration],
    partners: &mut [Option<usize>],
) {
    let mut scopes: HashMap<Option<usize>, Vec<usize>> = HashMap::new();
    for (index, partner) in partners.iter().enumerate() {
        if partner.is_some() {
            scopes
                .entry(old_list[index].parent)
                .or_default()
                .push(index);
        }
    }
    let mut crossing = vec![];
    for pairs in scopes.values() {
        // In the order of the old side, as the list is in source order.
        let starts: Vec<usize> = pairs
            .iter()
            .map(|index| new_list[partners[*index].unwrap_or_default()].whole.start)
            .collect();
        let mut least_after = vec![usize::MAX; starts.len() + 1];
        for at in (0..starts.len()).rev() {
            least_after[at] = least_after[at + 1].min(starts[at]);
        }
        let mut most_before = None;
        for (at, start) in starts.iter().enumerate() {
            if most_before.is_some_and(|most| most > *start) || least_after[at + 1] < *start {
                crossing.push(pairs[at]);
            }
            most_before = most_before.max(Some(*start));
        }
    }
    for index in crossing {
        partners[index] = None;
    }
    for index in 0..partners.len() {
        if old_list[index]
            .parent
            .is_some_and(|parent| partners[parent].is_none())
        {
            partners[index] = None;
        }
    }
}

struct Segment {
    old: Range<usize>,
    new: Range<usize>,
    children: Vec<usize>,
}

/// The whole file, then each paired function or method in source order. Classes and
/// other scopes help find partners, but do not split the matches themselves.
fn segment_tree(
    old: &Source,
    new: &Source,
    old_list: &[Declaration],
    new_list: &[Declaration],
    partners: &[Option<usize>],
) -> Option<Vec<Segment>> {
    let mut tree = vec![Segment {
        old: 0..old.tokens.len(),
        new: 0..new.tokens.len(),
        children: vec![],
    }];
    let mut enclosing = vec![0; old_list.len()];
    for (index, one) in old_list.iter().enumerate() {
        let parent = one.parent.map_or(0, |parent| enclosing[parent]);
        enclosing[index] = parent;
        let Some(other) = partners[index].filter(|_| !one.kind.is_scope()) else {
            continue;
        };
        let (a, b) = (&one.whole, &new_list[other].whole);
        let holder = &tree[parent];
        let (old_start, new_start) = holder
            .children
            .last()
            .map_or((holder.old.start, holder.new.start), |&last| {
                (tree[last].old.end, tree[last].new.end)
            });
        if a.start < old_start
            || b.start < new_start
            || a.end > holder.old.end
            || b.end > holder.new.end
        {
            return None;
        }
        let child = tree.len();
        tree[parent].children.push(child);
        tree.push(Segment {
            old: a.clone(),
            new: b.clone(),
            children: vec![],
        });
        enclosing[index] = child;
    }
    (tree.len() > 1).then_some(tree)
}

/// Forgets matches across the child pairs and gaps of this segment. Its enclosing
/// pairs have already been checked, so matches have both ends inside the segment.
fn drop_across(
    old: &Source,
    new: &Source,
    segment: &Segment,
    tree: &[Segment],
    matches: &mut Matches,
) -> Vec<bool> {
    let children = || segment.children.iter().map(|&index| &tree[index]);
    let old_ids = segments(&segment.old, children().map(|it| &it.old));
    let new_ids = segments(&segment.new, children().map(|it| &it.new));
    let old_id = |token: usize| old_ids[token - segment.old.start];
    let new_id = |token: usize| new_ids[token - segment.new.start];
    let mut lost = vec![false; segment.children.len()];
    let mut forget = |token: usize, other: usize, matches: &mut Matches| {
        matches.old[token] = Match::Changed;
        matches.new[other] = Match::Changed;
        for id in [old_id(token), new_id(other)] {
            if id % 2 == 1 {
                lost[id / 2] = true;
            }
        }
    };
    for token in segment.old.clone() {
        if let Some(other) = matches.old[token].other()
            && old_id(token) != new_id(other)
        {
            forget(token, other, matches);
        }
    }
    // A bracket keeps its match only while its mate keeps the match to the other mate.
    let mut again = true;
    while again {
        again = false;
        for token in segment.old.clone() {
            let Some(other) = matches.old[token].other() else {
                continue;
            };
            let mate = old.tokens[token].mate;
            let other_mate = new.tokens[other].mate;
            if mate.map(|mate| matches.old[mate].other()) == other_mate.map(Some) {
                continue;
            }
            forget(token, other, matches);
            if let Some(mate) = mate
                && let Some(its_other) = matches.old[mate].other()
            {
                forget(mate, its_other, matches);
            }
            if let Some(other_mate) = other_mate
                && let Some(its_other) = matches.new[other_mate].other()
            {
                forget(its_other, other_mate, matches);
            }
            again = true;
        }
    }
    lost
}

/// The segment of each token: pair `i` is `2 * i + 1`, and the code before it `2 * i`.
fn segments<'a>(whole: &Range<usize>, pairs: impl Iterator<Item = &'a Range<usize>>) -> Vec<usize> {
    let mut ids = vec![0; whole.len()];
    let (mut at, mut id) = (0, 0);
    for range in pairs {
        let (start, end) = (range.start - whole.start, range.end - whole.start);
        ids[at..start].fill(id);
        ids[start..end].fill(id + 1);
        at = end;
        id += 2;
    }
    ids[at..].fill(id);
    ids
}

/// Matches the two declarations again with the plain token diff, on their own.
fn match_again(
    old: &Source,
    new: &Source,
    a: &Range<usize>,
    b: &Range<usize>,
    matches: &mut Matches,
    steps: &mut usize,
) {
    // After `drop_across`, every match of these tokens stays inside the pair.
    matches.old[a.clone()].fill(Match::Changed);
    matches.new[b.clone()].fill(Match::Changed);
    let found = compare_plainly(&old.part(a.clone()), &new.part(b.clone()), steps);
    put_part(&found.old, a, old, b.start, &mut matches.old);
    put_part(&found.new, b, new, a.start, &mut matches.new);
}
