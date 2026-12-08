//! Finds code that moved in or out by its indentation, or a comment that moved to
//! another line. The tokens are then all the same, so the matcher sees no change. When it
//! is long enough to be a move, `moves` takes it from here.

use crate::language::Plugin;
use crate::matcher::{Matches, innermost_blocks, starts_line};
use crate::moves::Move;
use crate::source::{Kind, Source};
use std::collections::BTreeMap;
use std::ops::Range;

/// The matched tokens to mark on both sides, as old and new.
pub fn moved(
    plugin: &dyn Plugin,
    old: &Source,
    new: &Source,
    matches: &Matches,
    moves: &[Move],
) -> Vec<(usize, usize)> {
    let mut found = comments_on_other_lines(old, new, matches);
    if plugin.nests_by_indent() {
        let elsewhere = nested_elsewhere(&Side::new(old), &Side::new(new), matches, moves);
        for (block, _) in &elsewhere.blocks {
            let header = old.blocks[*block].header.clone();
            found.extend(header.filter_map(|token| Some((token, matches.old[token].other()?))));
        }
        found.extend(elsewhere.comments);
    }
    found
}

/// The old and new block of each statement that moved in or out.
pub fn moved_blocks(
    plugin: &dyn Plugin,
    old: &Source,
    new: &Source,
    matches: &Matches,
    moves: &[Move],
) -> Vec<(usize, usize)> {
    match plugin.nests_by_indent() {
        true => nested_elsewhere(&Side::new(old), &Side::new(new), matches, moves).blocks,
        false => vec![],
    }
}

/// What has another block round it, as old and new.
#[derive(Default)]
struct Elsewhere {
    blocks: Vec<(usize, usize)>,
    /// The tokens of comments that stand between statements.
    comments: Vec<(usize, usize)>,
}

/// A comment at the end of a line, against one on a line of its own.
fn comments_on_other_lines(old: &Source, new: &Source, matches: &Matches) -> Vec<(usize, usize)> {
    let is_alone = |source: &Source, token: usize| {
        let end = source.tokens[token].range.end;
        let ends_line = source.text[end..].starts_with('\n') || end == source.text.len();
        ends_line.then(|| starts_line(source, token))
    };
    let comments = (0..old.tokens.len()).filter(|token| old.tokens[*token].kind == Kind::Comment);
    let pairs = comments.filter_map(|token| Some((token, matches.old[token].other()?)));
    pairs
        .filter(|(a, b)| match (is_alone(old, *a), is_alone(new, *b)) {
            (Some(a), Some(b)) => a != b,
            _ => false,
        })
        .collect()
}

struct Side<'a> {
    source: &'a Source,
    /// The block whose header holds each token. None for a comment that stands
    /// between statements.
    headers: Vec<Option<usize>>,
    /// Each comment that stands between statements, with the block it is in.
    comments: BTreeMap<usize, Option<usize>>,
}

impl Side<'_> {
    fn new(source: &Source) -> Side<'_> {
        let blocks = innermost_blocks(source);
        let mut side = Side {
            source,
            headers: vec![None; blocks.len()],
            comments: BTreeMap::new(),
        };
        // The last statement or clause that started before here.
        let mut last = None;
        for (token, block) in blocks.into_iter().enumerate() {
            match block {
                Some(block) if source.blocks[block].header.contains(&token) => {
                    side.headers[token] = Some(block);
                    last = Some(block);
                }
                _ if source.tokens[token].kind == Kind::Comment && starts_line(source, token) => {
                    side.comments
                        .insert(token, side.by_indentation(token, last));
                }
                _ => {}
            }
        }
        side
    }

    fn indent(&self, token: usize) -> usize {
        self.source.indent_at(self.source.tokens[token].range.start)
    }

    /// The block that a comment is in, as Python has no say in it.
    fn by_indentation(&self, comment: usize, mut block: Option<usize>) -> Option<usize> {
        let own = self.indent(comment);
        while let Some(index) = block
            && self.indent(self.source.blocks[index].tokens.start) >= own
        {
            block = self.source.blocks[index].parent;
        }
        block
    }
}

fn nested_elsewhere(old: &Side, new: &Side, matches: &Matches, moves: &[Move]) -> Elsewhere {
    let partners = partners(old, new, matches);
    let mut back = vec![None; new.source.blocks.len()];
    for (block, partner) in partners.iter().enumerate() {
        if let Some(partner) = partner {
            back[*partner] = Some(block);
        }
    }
    let old_holders = matched_holders(old.source, |block| partners[block].is_some());
    let new_holders = matched_holders(new.source, |block| back[block].is_some());
    // Wrapping code in a new `if` is no move: the new `if` has no partner, so both
    // sides look past it. Nor is it one when the indentation stays the same, as when a
    // new `def` cuts a function in two. Then a header above says it all.
    // A move says by itself that its code has another place. So inside it, only what is
    // round it there counts, and how far in it is from where the move starts.
    let is_moved = |(a, b): (usize, usize), old_holder: Option<usize>, new_holder| {
        let index = moves.partition_point(|it| it.old.end <= a);
        let around = moves.get(index).filter(|it| it.old.contains(&a));
        let indents = match around {
            Some(it) => [old.indent(it.old.start), new.indent(it.new.start)],
            None => [0, 0],
        };
        if old.indent(a) + indents[1] == new.indent(b) + indents[0] {
            return false;
        }
        let inside = |side: &Side, holder: Option<usize>, ends: Option<&Range<usize>>| {
            let start = |block: usize| side.source.blocks[block].tokens.start;
            holder.filter(|block| ends.is_none_or(|ends| ends.contains(&start(*block))))
        };
        let old_holder = inside(old, old_holder, around.map(|it| &it.old));
        let new_holder = inside(new, new_holder, around.map(|it| &it.new));
        old_holder.map(|block| partners[block]) != new_holder.map(Some)
    };

    let mut found = Elsewhere::default();
    for (block, partner) in partners.iter().enumerate() {
        let Some(partner) = *partner else { continue };
        let starts = [&old.source.blocks[block], &new.source.blocks[partner]];
        let [a, b] = starts.map(|block| block.tokens.start);
        if is_moved((a, b), old_holders[block], new_holders[partner]) {
            found.blocks.push((block, partner));
        }
    }
    let holder_of_comment = |holders: &[Option<usize>], is_matched: bool, block: Option<usize>| {
        block.and_then(|block| {
            if is_matched {
                Some(block)
            } else {
                holders[block]
            }
        })
    };
    for (token, old_block) in &old.comments {
        let Some(other) = matches.old[*token].other() else {
            continue;
        };
        let Some(new_block) = new.comments.get(&other) else {
            continue;
        };
        let old_matched = old_block.is_some_and(|block| partners[block].is_some());
        let new_matched = new_block.is_some_and(|block| back[block].is_some());
        if is_moved(
            (*token, other),
            holder_of_comment(&old_holders, old_matched, *old_block),
            holder_of_comment(&new_holders, new_matched, *new_block),
        ) {
            found.comments.push((*token, other));
        }
    }
    found
}

/// The new block that each old one became: the two whose headers share the most.
fn partners(old: &Side, new: &Side, matches: &Matches) -> Vec<Option<usize>> {
    let mut shared: BTreeMap<(usize, usize), u32> = BTreeMap::new();
    let has_body = |side: &Side, block: usize| {
        let block = &side.source.blocks[block];
        block.header.end < block.tokens.end
    };
    for (token, found) in matches.old.iter().enumerate() {
        let Some(other) = found.other() else { continue };
        // Code cannot be in a statement that has no body, so only one that has a body can
        // say that its code stayed in it.
        if let (Some(a), Some(b)) = (old.headers[token], new.headers[other])
            && has_body(old, a) == has_body(new, b)
        {
            let weight = match old.source.tokens[token].kind {
                Kind::Open | Kind::Close | Kind::Comma | Kind::Punctuation => 1,
                Kind::Comment => 0,
                _ => 4,
            };
            *shared.entry((a, b)).or_default() += weight;
        }
    }
    // Two statements that share only a colon are not one that changed.
    shared.retain(|_, weight| *weight >= 4);
    let mut best_old = vec![(0, None); old.source.blocks.len()];
    let mut best_new = vec![(0, None); new.source.blocks.len()];
    for ((a, b), weight) in shared {
        if weight > best_old[a].0 {
            best_old[a] = (weight, Some(b));
        }
        if weight > best_new[b].0 {
            best_new[b] = (weight, Some(a));
        }
    }
    let best = best_old.into_iter().enumerate();
    best.map(|(a, (_, b))| b.filter(|b| best_new[*b].1 == Some(a)))
        .collect()
}

/// For each block, the nearest one round it that has a partner.
fn matched_holders(source: &Source, has_partner: impl Fn(usize) -> bool) -> Vec<Option<usize>> {
    let mut holders: Vec<Option<usize>> = Vec::with_capacity(source.blocks.len());
    for block in &source.blocks {
        // A parent comes before its children.
        let holder = block.parent.and_then(|parent| match has_partner(parent) {
            true => Some(parent),
            false => holders[parent],
        });
        holders.push(holder);
    }
    holders
}
