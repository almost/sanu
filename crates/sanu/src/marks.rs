use crate::layout::{Layout, Lines};
use crate::matcher::{Match, Matches};
use crate::moves::Move;
use crate::source::Source;
use crate::walk::Piece;
use std::ops::Range;

/// What became of a part of a text.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Mark {
    Unchanged,
    Added,
    Removed,
    /// It is the same at the other end of a move.
    Moved,
}

/// The changes between two texts, by their bytes and not by their tokens, as a
/// token can be one in one layout and several in another.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Marks {
    /// What is in both texts, so that rows can pair up. Code that a mark covers can
    /// have a link too, as when a line only left an `if`.
    pub links: Vec<Link>,
    pub old: Vec<Marked>,
    pub new: Vec<Marked>,
    /// In the order of the old text. Moved code has links like any other, and `old` and
    /// `new` say only what changed in it until `show_moves`.
    pub moves: Vec<Moved>,
    /// Code to show as moved that keeps its rows, see `Given`.
    pub moved_in_place: Vec<Link>,
}

/// The two ends of a move, in bytes and in the lines of the original texts.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Moved {
    pub old: Range<usize>,
    pub new: Range<usize>,
    pub old_lines: Lines,
    pub new_lines: Lines,
}

/// Two parts that hold the same. In `Marks` they are in the order of the old text.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Link {
    pub old: Range<usize>,
    pub new: Range<usize>,
}

/// In `Marks` these are in order, and no two overlap.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Marked {
    pub range: Range<usize>,
    pub mark: Mark,
}

impl Marks {
    pub fn new(old: &Layout, new: &Layout, matches: &Matches, moves: &[Move]) -> Marks {
        let moves = moves.iter().map(|it| Moved::new(old, new, it)).collect();
        let (old, new) = (&old.source, &new.source);
        let mut links = vec![];
        for (token, found) in matches.old.iter().enumerate() {
            let Some(other) = found.other() else { continue };
            let a = old.tokens[token].range.clone();
            let b = new.tokens[other].range.clone();
            if old.text[a.clone()] == new.text[b.clone()] {
                links.push(Link { old: a, new: b });
            } else {
                let a = shared_words(&old.text, a, found);
                let b = shared_words(&new.text, b, &matches.new[other]);
                link_words(&a, &b, &mut links);
            }
        }
        Marks {
            links,
            old: changed(old, &matches.old, Mark::Removed),
            new: changed(new, &matches.new, Mark::Added),
            moves,
            moved_in_place: vec![],
        }
    }

    /// The same marks in another layout of each text.
    pub fn carry(&self, old: &Carry, new: &Carry) -> Marks {
        let mut links = vec![];
        for link in &self.links {
            carry_link(link, old, new, &mut links);
        }
        links.sort_by_key(|link| (link.old.start, link.new.start));
        Marks {
            links,
            old: old.marks(&self.old),
            new: new.marks(&self.new),
            moves: self
                .moves
                .iter()
                .filter_map(|it| {
                    Some(Moved {
                        old: old.range(&it.old)?,
                        new: new.range(&it.new)?,
                        ..*it
                    })
                })
                .collect(),
            moved_in_place: self
                .moved_in_place
                .iter()
                .filter_map(|it| {
                    Some(Link {
                        old: old.range(&it.old)?,
                        new: new.range(&it.new)?,
                    })
                })
                .collect(),
        }
    }

    /// Marks what did not change in moved code as moved.
    pub fn show_moves(&mut self, old: &Source, new: &Source) {
        let in_place = self.moved_in_place.iter().map(|it| (&it.old, &it.new));
        let ends = self.moves.iter().map(|it| (&it.old, &it.new));
        let ends = ends.chain(in_place);
        let (old_ends, new_ends): (Vec<_>, Vec<_>) = ends.unzip();
        for (source, marks, ends) in [
            (old, &mut self.old, old_ends),
            (new, &mut self.new, new_ends),
        ] {
            let mut moved = vec![];
            for range in ends {
                add_unmarked(source, range, marks, &mut moved);
            }
            add(marks, moved);
        }
    }
}

impl Moved {
    fn new(old: &Layout, new: &Layout, ends: &Move) -> Moved {
        let bytes = ends.bytes(&old.source, &new.source);
        let lines = |layout: &Layout, tokens: &Range<usize>| {
            let lines = &layout.token_lines[tokens.clone()];
            Lines {
                first: lines.iter().map(|it| it.first).min().unwrap_or(1),
                last: lines.iter().map(|it| it.last).max().unwrap_or(1),
            }
        };
        Moved {
            old: bytes.old,
            new: bytes.new,
            old_lines: lines(old, &ends.old),
            new_lines: lines(new, &ends.new),
        }
    }
}

/// The parts of the tokens in a range that no mark covers.
fn add_unmarked(
    source: &Source,
    range: &Range<usize>,
    marks: &[Marked],
    unmarked: &mut Vec<Marked>,
) {
    let mut add = |part: Range<usize>| {
        if !part.is_empty() {
            unmarked.push(Marked {
                range: part,
                mark: Mark::Moved,
            });
        }
    };
    let mut next = marks.partition_point(|marked| marked.range.end <= range.start);
    for token in &source.tokens[source.token_at(range.start)..] {
        if token.range.start >= range.end {
            break;
        }
        let mut at = token.range.start;
        while let Some(marked) = marks.get(next)
            && marked.range.start < token.range.end
        {
            add(at..marked.range.start.max(at));
            at = marked.range.end.min(token.range.end).max(at);
            if marked.range.end > token.range.end {
                break;
            }
            next += 1;
        }
        add(at..token.range.end);
    }
}

/// Adds marks, and joins those that overlap.
pub fn add(marks: &mut Vec<Marked>, more: Vec<Marked>) {
    if more.is_empty() {
        return;
    }
    marks.extend(more);
    marks.sort_by_key(|marked| marked.range.start);
    let mut joined: Vec<Marked> = Vec::with_capacity(marks.len());
    for next in marks.drain(..) {
        match joined.last_mut() {
            Some(last) if next.range.start < last.range.end => {
                last.range.end = last.range.end.max(next.range.end);
            }
            _ => joined.push(next),
        }
    }
    *marks = joined;
}

fn changed(source: &Source, matches: &[Match], mark: Mark) -> Vec<Marked> {
    let mut marks = vec![];
    for (token, found) in source.tokens.iter().zip(matches) {
        let ranges = match found {
            Match::Same(_) => continue,
            Match::Changed => std::slice::from_ref(&token.range),
            Match::Partly { changed, .. } => changed,
        };
        marks.extend(ranges.iter().map(|range| Marked {
            range: range.clone(),
            mark,
        }));
    }
    marks
}

/// The parts of a token that did not change, without the spaces, as the margin of
/// a docstring can differ.
fn shared_words(text: &str, token: Range<usize>, found: &Match) -> Vec<Range<usize>> {
    let changed = match found {
        Match::Partly { changed, .. } => changed.as_slice(),
        _ => &[],
    };
    let starts = std::iter::once(token.start).chain(changed.iter().map(|part| part.end));
    let ends = changed.iter().map(|part| part.start);
    let ends = ends.chain(std::iter::once(token.end));
    let mut words = vec![];
    for (start, end) in starts.zip(ends) {
        for word in text[start..end].split_whitespace() {
            // A word is a slice of the text, so this is where it starts.
            let at = word.as_ptr() as usize - text.as_ptr() as usize;
            words.push(at..at + word.len());
        }
    }
    words
}

/// The two lists hold the same letters, but can have them in other shares.
fn link_words(old: &[Range<usize>], new: &[Range<usize>], links: &mut Vec<Link>) {
    let (mut i, mut j) = (0, 0);
    let (mut used_i, mut used_j) = (0, 0);
    while let (Some(a), Some(b)) = (old.get(i), new.get(j)) {
        let (a, b) = (a.start + used_i..a.end, b.start + used_j..b.end);
        let length = a.len().min(b.len());
        links.push(Link {
            old: a.start..a.start + length,
            new: b.start..b.start + length,
        });
        (i, used_i) = match length == a.len() {
            true => (i + 1, 0),
            false => (i, used_i + length),
        };
        (j, used_j) = match length == b.len() {
            true => (j + 1, 0),
            false => (j, used_j + length),
        };
    }
}

/// The way from one layout of a text to another.
pub struct Carry {
    /// In order of where they come from.
    pieces: Vec<Piece>,
    /// Whether both ends of the piece hold the same bytes, so that a part of one is
    /// a part of the other.
    exact: Vec<bool>,
}

impl Carry {
    pub fn new(from: &Source, to: &Source, mut pieces: Vec<Piece>) -> Carry {
        pieces.sort_by_key(|piece| piece.from.start);
        let exact = pieces.iter();
        let exact = exact
            .map(|piece| from.text[piece.from.clone()] == to.text[piece.to.clone()])
            .collect();
        Carry { pieces, exact }
    }

    /// For a text that keeps its layout.
    pub fn nowhere(source: &Source) -> Carry {
        let all = 0..source.text.len();
        Carry {
            pieces: vec![Piece {
                from: all.clone(),
                to: all,
                from_token: 0,
                to_token: 0,
            }],
            exact: vec![true],
        }
    }

    /// The first piece that ends after this byte.
    fn piece_at(&self, offset: usize) -> Option<usize> {
        let index = self
            .pieces
            .partition_point(|piece| piece.from.end <= offset);
        (index < self.pieces.len()).then_some(index)
    }

    /// Where a part of a piece goes: all of the other end when it cannot be split.
    fn part(&self, index: usize, part: Range<usize>) -> Range<usize> {
        let piece = &self.pieces[index];
        match self.exact[index] {
            true => {
                let start = piece.to.start + (part.start - piece.from.start);
                start..start + part.len()
            }
            false => piece.to.clone(),
        }
    }

    /// Where the part of a range goes that is in the first piece it touches.
    fn start_of(&self, range: &Range<usize>) -> Option<Range<usize>> {
        let index = self.piece_at(range.start)?;
        let from = &self.pieces[index].from;
        let part = from.start.max(range.start)..from.end.min(range.end);
        (!part.is_empty()).then(|| self.part(index, part))
    }

    /// From the first to the last place that some of a range goes to.
    fn range(&self, range: &Range<usize>) -> Option<Range<usize>> {
        let mut found: Option<Range<usize>> = None;
        for index in self.piece_at(range.start)?..self.pieces.len() {
            let from = &self.pieces[index].from;
            if from.start >= range.end {
                break;
            }
            let to = self.part(index, from.start.max(range.start)..from.end.min(range.end));
            found = Some(match found {
                Some(found) => found.start.min(to.start)..found.end.max(to.end),
                None => to,
            });
        }
        found
    }

    pub fn marks(&self, marks: &[Marked]) -> Vec<Marked> {
        let mut found = vec![];
        for marked in marks {
            let first = self.piece_at(marked.range.start);
            for index in first.unwrap_or(self.pieces.len())..self.pieces.len() {
                let from = &self.pieces[index].from;
                if from.start >= marked.range.end {
                    break;
                }
                let start = from.start.max(marked.range.start);
                let end = from.end.min(marked.range.end);
                found.push(Marked {
                    range: self.part(index, start..end),
                    mark: marked.mark,
                });
            }
        }
        // Two marks can share a piece that cannot be split.
        let mut all = vec![];
        add(&mut all, found);
        all
    }
}

fn carry_link(link: &Link, old: &Carry, new: &Carry, links: &mut Vec<Link>) {
    // An earlier carry can leave two spellings of one thing, such as `"` and `\"`.
    // Bytes into one say nothing of the other.
    if link.old.len() != link.new.len() {
        if let (Some(old), Some(new)) = (old.start_of(&link.old), new.start_of(&link.new)) {
            links.push(Link { old, new });
        }
        return;
    }
    let length = link.old.len();
    let mut done = 0;
    while done < length {
        let (a, b) = (link.old.start + done, link.new.start + done);
        let (Some(i), Some(j)) = (old.piece_at(a), new.piece_at(b)) else {
            return;
        };
        let (from_a, from_b) = (&old.pieces[i].from, &new.pieces[j].from);
        // Spaces round the lines of a docstring are in no piece.
        let gap = from_a
            .start
            .saturating_sub(a)
            .max(from_b.start.saturating_sub(b));
        if gap > 0 {
            done += gap;
            continue;
        }
        let step = (from_a.end - a).min(from_b.end - b).min(length - done);
        links.push(Link {
            old: old.part(i, a..a + step),
            new: new.part(j, b..b + step),
        });
        done += step;
    }
}
