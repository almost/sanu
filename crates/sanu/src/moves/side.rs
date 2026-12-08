use super::Pinned;
use crate::matcher::{Keys, Match, Matches, innermost_blocks};
use crate::source::{BlockKind, Kind, Source};
use std::collections::{BTreeMap, HashMap};
use std::ops::Range;

/// How long a line is, for `Side::lines`.
const LINE: usize = 70;

/// One of the two texts. Each list of sums has the sum of all tokens before an index, so
/// that a question about a range takes one step.
pub struct Side<'a> {
    pub source: &'a Source,
    /// Two tokens with the same number are the same, on both sides.
    pub keys: Vec<u32>,
    tables: bool,
    weights: Vec<usize>,
    kept: Vec<usize>,
    /// How many tokens before each are pinned, so that no move may hold them.
    pinned: Vec<usize>,
    /// The length of the code, without imports and what comes and goes with the layout.
    lengths: Vec<usize>,
    /// How many blocks start here, without imports.
    starts: Vec<usize>,
    hashes: Vec<u64>,
    powers: Vec<u64>,
    /// The innermost block that holds each token.
    pub innermost: Vec<Option<usize>>,
    /// The next block in the same one, and the one before.
    pub next: Vec<Option<usize>>,
    pub before: Vec<Option<usize>>,
    /// How many blocks hold the same tokens, and one of them.
    same: HashMap<u64, (usize, usize)>,
}

pub fn both<'a>(
    old: &'a Source,
    new: &'a Source,
    matches: &Matches,
    tables: bool,
    pinned: &Pinned,
) -> (Side<'a>, Side<'a>) {
    let keys = Keys::new(old, new);
    (
        Side::new(old, keys.old, &matches.old, tables, &pinned.old),
        Side::new(new, keys.new, &matches.new, tables, &pinned.new),
    )
}

/// The weight of what has no match.
pub fn changed(source: &Source, matches: &[Match]) -> usize {
    let changed = matches.iter().enumerate();
    let changed = changed.filter(|(_, found)| found.other().is_none());
    changed.map(|(token, _)| weight_of(source, token)).sum()
}

impl<'a> Side<'a> {
    fn new(
        source: &'a Source,
        keys: Vec<u32>,
        matches: &[Match],
        tables: bool,
        pinned: &[Range<usize>],
    ) -> Side<'a> {
        let count = source.tokens.len();
        let mut is_pinned = vec![false; count];
        for tokens in pinned {
            is_pinned[tokens.clone()].fill(true);
        }
        let mut is_import = vec![false; count];
        let mut starts_here = vec![0; count];
        for block in &source.blocks {
            let start = block.tokens.start;
            if start < count && is_import_at(source, start) {
                is_import[block.tokens.clone()].fill(true);
            } else if start < count {
                starts_here[start] += 1;
            }
        }
        let weight = |token: usize| weight_of(source, token);
        let mut hashes = vec![0_u64];
        let mut powers = vec![1_u64];
        for key in &keys {
            const BASE: u64 = 0x9e37_79b9_7f4a_7c15;
            let last = hashes[hashes.len() - 1];
            hashes.push(last.wrapping_mul(BASE).wrapping_add(mixed(*key)));
            powers.push(powers[powers.len() - 1].wrapping_mul(BASE));
        }
        let mut side = Side {
            tables,
            weights: sums(count, weight),
            pinned: sums(count, |token| usize::from(is_pinned[token])),
            kept: sums(count, |token| match matches[token].other() {
                Some(_) => weight(token),
                None => 0,
            }),
            lengths: sums(count, |token| {
                match is_import[token] || is_loose(source, token) {
                    true => 0,
                    false => 1 + source.tokens[token].range.len(),
                }
            }),
            starts: sums(count, |token| starts_here[token]),
            hashes,
            powers,
            innermost: innermost_blocks(source),
            next: vec![None; source.blocks.len()],
            before: vec![None; source.blocks.len()],
            same: HashMap::new(),
            source,
            keys,
        };
        side.find_neighbours();
        for (index, block) in source.blocks.iter().enumerate() {
            if side.can_move(index) {
                let hash = side.hash(&block.tokens);
                side.same.entry(hash).or_insert((0, index)).0 += 1;
            }
        }
        side
    }

    fn find_neighbours(&mut self) {
        let blocks = &self.source.blocks;
        let mut last: HashMap<Option<usize>, usize> = HashMap::new();
        for (index, block) in blocks.iter().enumerate() {
            let before = last.insert(block.parent, index);
            let Some(before) = before else { continue };
            let end = blocks[before].tokens.end;
            let between = end..block.tokens.start.max(end);
            let mut between = self.source.tokens[between].iter();
            if between.all(|token| matches!(token.kind, Kind::Comment | Kind::JsxSpace)) {
                self.next[before] = Some(index);
                self.before[index] = Some(before);
            }
        }
    }

    /// An `else` cannot move on its own.
    pub fn can_move(&self, block: usize) -> bool {
        let block = &self.source.blocks[block];
        block.kind != BlockKind::Clause && !block.tokens.is_empty()
    }

    /// Whether two blocks can be one that changed. When a `try` goes and its body goes into a
    /// new function, only the body moved.
    pub fn is_like(&self, block: usize, other_side: &Side, other: usize) -> bool {
        let sort = |side: &Side, block: usize| {
            let block = &side.source.blocks[block];
            let has_body = block.header.end < block.tokens.end;
            (block.kind, has_body && block.kind == BlockKind::Statement)
        };
        sort(self, block) == sort(other_side, other)
    }

    pub fn is_import(&self, block: usize) -> bool {
        is_import_at(self.source, self.source.blocks[block].tokens.start)
    }

    pub fn parent_of(&self, token: usize) -> Option<usize> {
        let block = self.innermost[token]?;
        // The block that starts here, and not the one that holds it.
        let chain = std::iter::successors(Some(block), |it| self.source.blocks[*it].parent);
        let mut starts = chain.filter(|it| self.source.blocks[*it].tokens.start == token);
        match starts.next() {
            Some(block) => self.source.blocks[block].parent,
            None => Some(block),
        }
    }

    /// Whether each bracket has its other end in here. Between two elements there can be
    /// half of a `{ready && (`.
    pub fn is_whole(&self, tokens: &Range<usize>) -> bool {
        let mut mates = self.source.tokens[tokens.clone()].iter();
        mates.all(|it| it.mate.is_none_or(|mate| tokens.contains(&mate)))
    }

    pub fn weight(&self, tokens: &Range<usize>) -> usize {
        self.weights[tokens.end] - self.weights[tokens.start]
    }

    /// The weight of what the matcher found on the other side.
    pub fn kept(&self, tokens: &Range<usize>) -> usize {
        self.kept[tokens.end] - self.kept[tokens.start]
    }

    /// Whether the matcher left most of it without a match.
    pub fn is_free(&self, tokens: &Range<usize>) -> bool {
        self.kept(tokens) * 2 < self.weight(tokens) && !self.is_pinned(tokens)
    }

    /// Whether it holds a token that no move may hold.
    pub fn is_pinned(&self, tokens: &Range<usize>) -> bool {
        self.pinned[tokens.end] > self.pinned[tokens.start]
    }

    /// About how many lines this takes. It looks at the code and not at the layout, as
    /// the answer must be the same at every width.
    pub fn lines(&self, tokens: &Range<usize>) -> usize {
        let starts = self.starts[tokens.end] - self.starts[tokens.start];
        let length = self.lengths[tokens.end] - self.lengths[tokens.start];
        starts.max(length.div_ceil(LINE))
    }

    pub fn is_small(&self, tokens: &Range<usize>) -> bool {
        if self.tables {
            let starts = self.starts[tokens.end] - self.starts[tokens.start];
            let blocks = &self.source.blocks;
            let first = blocks.partition_point(|block| block.tokens.start < tokens.start);
            let has_table = blocks[first..]
                .iter()
                .take_while(|block| block.tokens.start < tokens.end)
                .any(|block| {
                    block.tokens.end <= tokens.end
                        && matches!(self.source.token_text(block.tokens.start), "[" | "[[")
                });
            return starts < super::FEWEST_LINES && !has_table;
        }
        self.lines(tokens) < super::FEWEST_LINES || self.weight(tokens) < super::LEAST_WEIGHT
    }

    pub fn hash(&self, tokens: &Range<usize>) -> u64 {
        let before = self.hashes[tokens.start].wrapping_mul(self.powers[tokens.len()]);
        self.hashes[tokens.end].wrapping_sub(before)
    }

    /// The only block with these tokens.
    pub fn only(&self, hash: u64) -> Option<usize> {
        self.same
            .get(&hash)
            .filter(|(count, _)| *count == 1)
            .map(|(_, block)| *block)
    }
}

/// The block on the other side that is the same as this one, when each is the only one
/// of its kind.
pub fn twin(old: &Side, block: usize, new: &Side) -> Option<usize> {
    let tokens = &old.source.blocks[block].tokens;
    let hash = old.hash(tokens);
    old.only(hash)?;
    new.only(hash).filter(|other| {
        let other = &new.source.blocks[*other].tokens;
        old.keys[tokens.clone()] == new.keys[other.clone()]
    })
}

fn sums(count: usize, size: impl Fn(usize) -> usize) -> Vec<usize> {
    let mut sums = Vec::with_capacity(count + 1);
    let mut sum = 0;
    sums.push(0);
    for token in 0..count {
        sum += size(token);
        sums.push(sum);
    }
    sums
}

/// Spreads the bits of a small number, so that sums of them rarely meet.
fn mixed(key: u32) -> u64 {
    let mixed = (u64::from(key) + 1).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    mixed ^ (mixed >> 29)
}

fn is_import_at(source: &Source, token: usize) -> bool {
    source.tokens[token].kind == Kind::Keyword
        && matches!(source.token_text(token), "import" | "from")
}

fn is_loose(source: &Source, token: usize) -> bool {
    matches!(source.token_text(token), "," | ";" | "(" | ")")
        || source.tokens[token].kind == Kind::JsxSpace
}

pub fn weight_of(source: &Source, token: usize) -> usize {
    match source.tokens[token].kind {
        Kind::Open | Kind::Close | Kind::Comma | Kind::Punctuation | Kind::JsxSpace => 1,
        Kind::StringStart | Kind::StringEnd | Kind::Space => 1,
        Kind::Keyword | Kind::JsxText => 2,
        Kind::String | Kind::Docstring | Kind::StringText | Kind::Comment => {
            let words = source
                .token_text(token)
                .split(|c: char| !c.is_alphanumeric());
            1 + 2 * words.filter(|word| !word.is_empty()).count()
        }
        _ => 4,
    }
}

/// Parts of a text that belong to a move. No two overlap.
#[derive(Default)]
pub struct Claims {
    /// The end of each, by its start.
    parts: BTreeMap<usize, usize>,
}

impl Claims {
    pub fn add(&mut self, tokens: &Range<usize>) {
        self.parts.insert(tokens.start, tokens.end);
    }

    pub fn overlaps(&self, tokens: &Range<usize>) -> bool {
        let last = self.parts.range(..tokens.end).next_back();
        last.is_some_and(|(_, end)| *end > tokens.start)
    }
}
