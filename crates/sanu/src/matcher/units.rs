use super::tokens::{split, starts_line};
use crate::source::{Kind, Source};
use std::collections::HashMap;
use std::hash::{BuildHasher, BuildHasherDefault, DefaultHasher};
use std::ops::Range;

/// Cuts a text into what a reader takes in as one: a simple statement, the header
/// of a compound one, or a comment on a line of its own.
///
/// With `count_unmated`, an opening bracket that has no other end still counts as a
/// level, so a text that stops early is cut as its complete partner is.
pub fn units(source: &Source, count_unmated: bool) -> Vec<Range<usize>> {
    let blocks = innermost_blocks(source);
    let is_comment =
        |token: usize| source.tokens[token].kind == Kind::Comment && starts_line(source, token);
    let depths = depths(source, count_unmated);
    split(0..source.tokens.len(), |token| {
        token == 0
            || blocks[token] != blocks[token - 1]
            || is_comment(token)
            || is_comment(token - 1)
            // For a text with no blocks, such as one with a syntax error.
            || depths[token] == 0 && starts_line(source, token)
    })
}

/// The innermost block that holds each token.
pub fn innermost_blocks(source: &Source) -> Vec<Option<usize>> {
    let mut inside: Vec<usize> = vec![];
    let mut next = 0;
    let mut found = Vec::with_capacity(source.tokens.len());
    for token in 0..source.tokens.len() {
        while let Some(block) = inside.last()
            && source.blocks[*block].tokens.end <= token
        {
            inside.pop();
        }
        while let Some(block) = source.blocks.get(next)
            && block.tokens.start <= token
        {
            if block.tokens.end > token {
                inside.push(next);
            }
            next += 1;
        }
        found.push(inside.last().copied());
    }
    found
}

/// How many brackets each token is inside. A closing bracket is still inside.
fn depths(source: &Source, count_unmated: bool) -> Vec<usize> {
    let mut depth = 0;
    let tokens = source.tokens.iter();
    tokens
        .map(|token| {
            let here = depth;
            match (token.kind, token.mate) {
                (Kind::Open, Some(_)) => depth += 1,
                (Kind::Open, None) if count_unmated => depth += 1,
                (Kind::Close, Some(_)) => depth -= 1,
                _ => {}
            }
            here
        })
        .collect()
}

/// How much the units of one part of both texts look alike.
pub struct Likeness {
    old: Vec<Bag>,
    new: Vec<Bag>,
}

/// What a unit holds, in order, and how much it weighs.
struct Bag {
    things: Vec<(Thing, u32)>,
    weight: u32,
}

#[derive(PartialEq, Eq, PartialOrd, Ord, Hash, Clone, Copy)]
enum Thing {
    /// By its key.
    Token(u32),
    /// Of a string or a comment, by its hash. Two that share one by chance only
    /// look a little more alike.
    Word(u64),
}

impl Bag {
    fn new(source: &Source, keys: &[u32], unit: Range<usize>) -> Bag {
        let mut weights: HashMap<Thing, u32> = HashMap::new();
        for token in unit {
            let weight = match source.tokens[token].kind {
                Kind::Open | Kind::Close | Kind::Comma | Kind::Punctuation => 1,
                Kind::StringStart | Kind::StringEnd | Kind::Space => 1,
                Kind::String | Kind::Docstring | Kind::StringText | Kind::Comment => {
                    for word in source
                        .token_text(token)
                        .split(|c: char| !c.is_alphanumeric())
                    {
                        if !word.is_empty() {
                            let word = Thing::Word(
                                BuildHasherDefault::<DefaultHasher>::default().hash_one(word),
                            );
                            *weights.entry(word).or_default() += 2;
                        }
                    }
                    1
                }
                Kind::Keyword => 2,
                _ => 4,
            };
            *weights.entry(Thing::Token(keys[token])).or_default() += weight;
        }
        let mut things: Vec<(Thing, u32)> = weights.into_iter().collect();
        things.sort_unstable();
        Bag {
            weight: things.iter().map(|(_, weight)| weight).sum(),
            things,
        }
    }
}

impl Likeness {
    pub fn new(
        (old, old_keys, old_units): (&Source, &[u32], &[Range<usize>]),
        (new, new_keys, new_units): (&Source, &[u32], &[Range<usize>]),
    ) -> Likeness {
        let bags = |source, keys, units: &[Range<usize>]| {
            let units = units.iter();
            units
                .map(|unit| Bag::new(source, keys, unit.clone()))
                .collect()
        };
        Likeness {
            old: bags(old, old_keys, old_units),
            new: bags(new, new_keys, new_units),
        }
    }

    /// How many steps `best_pairs` takes, at most.
    pub fn cost(&self) -> usize {
        let size = |bags: &[Bag]| -> usize { bags.iter().map(|bag| bag.things.len()).sum() };
        size(&self.old) * self.new.len() + size(&self.new) * self.old.len()
    }

    /// 0 when they share too little to read as one unit that changed. Otherwise
    /// more for units that share more.
    fn of(&self, old: usize, new: usize) -> u64 {
        let (a, b) = (&self.old[old], &self.new[new]);
        let mut shared = 0;
        let (mut i, mut j) = (0, 0);
        while let (Some((x, x_weight)), Some((y, y_weight))) = (a.things.get(i), b.things.get(j)) {
            if x == y {
                shared += x_weight.min(y_weight);
            }
            i += usize::from(x <= y);
            j += usize::from(y <= x);
        }
        let (shared, total) = (u64::from(shared), u64::from(a.weight + b.weight));
        // Three tenths of what they hold.
        match shared * 20 >= total * 3 {
            true => 1 + 1000 * shared * shared / total,
            false => 0,
        }
    }

    /// Pairs the units, in order, so that they share as much as they can.
    pub fn best_pairs(&self) -> Vec<(usize, usize)> {
        let width = self.new.len() + 1;
        // At i and j, the best total for the units from there on.
        let mut best = vec![0_u64; (self.old.len() + 1) * width];
        let mut paired = vec![false; best.len()];
        for i in (0..self.old.len()).rev() {
            for j in (0..self.new.len()).rev() {
                let here = i * width + j;
                let apart = best[here + 1].max(best[here + width]);
                let likeness = self.of(i, j);
                let together = likeness + best[here + width + 1];
                paired[here] = likeness > 0 && together > apart;
                best[here] = if paired[here] { together } else { apart };
            }
        }
        let mut pairs = vec![];
        let (mut i, mut j) = (0, 0);
        while i < self.old.len() && j < self.new.len() {
            let here = i * width + j;
            if paired[here] {
                pairs.push((i, j));
                (i, j) = (i + 1, j + 1);
            } else if best[here] == best[here + width] {
                i += 1;
            } else {
                j += 1;
            }
        }
        pairs
    }
}
