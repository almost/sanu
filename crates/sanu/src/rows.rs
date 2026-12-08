use crate::layout::{Layout, Lines, Place};
use crate::marks::{Link, Mark, Marked, Marks, Moved};
use crate::source::{BlockKind, Kind, Source};
use std::collections::HashMap;
use std::ops::Range;

/// What stands next to each other. At least one side has a cell.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Row {
    pub old: Option<Cell>,
    pub new: Option<Cell>,
}

/// One line of one side.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Cell {
    /// Without its line ending.
    pub text: String,
    pub tokens: Vec<CellToken>,
    /// The original lines that it came from. None for a blank line that the
    /// formatter put between statements.
    pub lines: Option<Lines>,
    /// Whether the line holds a change. A blank line has no token to say so, but can
    /// be a change in a string or in a file that has no plug-in.
    pub changed: bool,
    /// Shade this row as part of a rewritten Markdown paragraph.
    pub paragraph_changed: bool,
    /// For a line of a block that moved, the original lines of its other end.
    pub moved: Option<Lines>,
    /// How many blocks deeper the code of a paired row now is, the same on both
    /// cells: 1 for one deeper, -2 for two shallower. None when it is as deep, or
    /// when we cannot say.
    pub indent_change: Option<i32>,
}

/// A token, or the part of one that is on this line and has one mark.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CellToken {
    /// In bytes into `Cell::text`.
    pub range: Range<usize>,
    pub kind: Kind,
    pub mark: Mark,
    /// Where it starts in the original text. None for a sign that the formatter
    /// added. A part of a token whose spelling changed has the start of the token.
    pub origin: Option<Place>,
}

pub fn rows(old: &Layout, new: &Layout, marks: &Marks) -> Vec<Row> {
    rows_lined_up(old, new, marks, &line_up(old, new, marks), &[])
}

/// Which lines of the two sides share a row. It depends on the links and moves of
/// `Marks`, and not on the marks of each side, so these can still change.
pub struct Lining {
    old_lines: Vec<Line>,
    new_lines: Vec<Line>,
    old_moves: Vec<Option<MovedLine>>,
    new_moves: Vec<Option<MovedLine>>,
    /// The old and new line of each row that has both, in order.
    pub pairs: Vec<(usize, usize)>,
}

impl Lining {
    /// The bytes of an old line, with its line ending.
    pub fn old_line(&self, line: usize) -> Range<usize> {
        self.old_lines[line].clone()
    }

    /// The bytes of a new line, with its line ending.
    pub fn new_line(&self, line: usize) -> Range<usize> {
        self.new_lines[line].clone()
    }
}

/// A row whose code went deeper or shallower in the blocks round it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DepthChange {
    /// The lines of the row, as in `Lining::pairs`.
    pub old_line: usize,
    pub new_line: usize,
    /// New depth less old.
    pub change: i32,
}

pub fn line_up(old: &Layout, new: &Layout, marks: &Marks) -> Lining {
    let old_lines = lines(&old.source);
    let new_lines = lines(&new.source);
    let old_moves = moves_of(&old.source, &old_lines, &marks.moves, |it| {
        (&it.old, it.new_lines)
    });
    let new_moves = moves_of(&new.source, &new_lines, &marks.moves, |it| {
        (&it.new, it.old_lines)
    });
    let pairs = pair_lines(
        (&old.source, &old_lines, &old_moves),
        (&new.source, &new_lines, &new_moves),
        marks,
    );
    Lining {
        old_lines,
        new_lines,
        old_moves,
        new_moves,
        pairs,
    }
}

/// The rows of a `Lining` made from the same marks. `depth` is in the order of its pairs.
pub fn rows_lined_up(
    old: &Layout,
    new: &Layout,
    marks: &Marks,
    lining: &Lining,
    depth: &[DepthChange],
) -> Vec<Row> {
    let (old_lines, new_lines) = (&lining.old_lines, &lining.new_lines);
    let mut rows = Vec::with_capacity(old_lines.len().max(new_lines.len()));
    let old_cells = cells(old, old_lines, &marks.old, &lining.old_moves);
    let new_cells = cells(new, new_lines, &marks.new, &lining.new_moves);
    let pairs: Vec<_> = lining
        .pairs
        .iter()
        .copied()
        .enumerate()
        .filter_map(|(i, (a, b))| {
            let previous = lining.pairs.get(i.wrapping_sub(1)).copied();
            let next = lining.pairs.get(i + 1).copied();
            let has_depth = || {
                depth
                    .binary_search_by_key(&(a, b), |d| (d.old_line, d.new_line))
                    .is_ok()
            };
            let first_new = previous.map_or(0, |(_, b)| b + 1);
            let end_new = next.map_or(new_cells.len(), |(_, b)| b);
            let splits = splits_removal(&old_cells, a, b, previous, next)
                && line_changed(&new_cells[first_new..end_new], b - first_new);
            (!splits || has_depth()).then_some((a, b))
        })
        .collect();
    let mut old_cells = old_cells.into_iter();
    let mut new_cells = new_cells.into_iter();
    let mut depth = depth.iter().peekable();
    let (mut a, mut b) = (0, 0);
    let end = (old_lines.len(), new_lines.len());
    for (next_a, next_b) in pairs.into_iter().chain([end]) {
        rows.extend(old_cells.by_ref().take(next_a - a).map(|cell| Row {
            old: Some(cell),
            new: None,
        }));
        rows.extend(new_cells.by_ref().take(next_b - b).map(|cell| Row {
            old: None,
            new: Some(cell),
        }));
        if let (Some(mut old), Some(mut new)) = (old_cells.next(), new_cells.next()) {
            let here = |it: &&DepthChange| (it.old_line, it.new_line) == (next_a, next_b);
            if let Some(it) = depth.next_if(here) {
                (old.indent_change, new.indent_change) = (Some(it.change), Some(it.change));
            }
            rows.push(Row {
                old: Some(old),
                new: Some(new),
            });
        }
        (a, b) = (next_a + 1, next_b + 1);
    }
    rows
}

/// A lone match, such as a shared argument, can put the replacement inside
/// the fragments of a removed line. Let the whole removal come first.
fn splits_removal(
    old: &[Cell],
    a: usize,
    b: usize,
    previous: Option<(usize, usize)>,
    next: Option<(usize, usize)>,
) -> bool {
    let Some(here) = old[a].lines else {
        return false;
    };
    let shares_line = |other: usize| old.get(other).is_some_and(|cell| shares_line(cell, here));
    if previous.is_some_and(|(a, _)| shares_line(a)) || next.is_some_and(|(a, _)| shares_line(a)) {
        return false;
    }
    shares_line(a + 1) || (shares_line(a.wrapping_sub(1)) && b > previous.map_or(0, |(_, b)| b + 1))
}

/// The shared fragment can have no marks of its own when the replacement wraps.
fn line_changed(cells: &[Cell], at: usize) -> bool {
    let cell = &cells[at];
    cell.changed
        || cell.lines.is_some_and(|line| {
            let same = |cell: &&Cell| shares_line(cell, line);
            let before = cells[..at].iter().rev().take_while(same);
            let after = cells[at + 1..].iter().take_while(same);
            before.chain(after).any(|cell| cell.changed)
        })
}

fn shares_line(cell: &Cell, line: Lines) -> bool {
    cell.lines
        .is_some_and(|span| span.first <= line.last && line.first <= span.last)
}

/// A line with its line ending, in bytes.
type Line = Range<usize>;

fn lines(source: &Source) -> Vec<Line> {
    let ends = source.line_starts.iter().skip(1).copied();
    let ends = ends.chain([source.text.len()]);
    let starts = source.line_starts.iter().copied();
    let lines = starts.zip(ends).map(|(start, end)| start..end);
    // An empty text has no lines.
    lines.filter(|line| !line.is_empty()).collect()
}

/// The move that a line is part of.
#[derive(Clone, Copy)]
struct MovedLine {
    other_end: Lines,
    /// Nothing else is on the line.
    is_all: bool,
}

/// Finds the first move on each line.
fn moves_of<'a>(
    source: &Source,
    lines: &[Line],
    moves: &'a [Moved],
    side: impl Fn(&'a Moved) -> (&'a Range<usize>, Lines),
) -> Vec<Option<MovedLine>> {
    let mut ends: Vec<(&Range<usize>, Lines)> = moves.iter().map(side).collect();
    ends.sort_unstable_by_key(|(range, _)| range.start);
    let lines = lines.iter().map(|line| {
        let next = ends.partition_point(|(range, _)| range.end <= line.start);
        let (range, other_end) = ends.get(next).filter(|it| it.0.start < line.end)?;
        Some(MovedLine {
            other_end: *other_end,
            is_all: source.text[line.start..range.start.max(line.start)]
                .trim()
                .is_empty()
                && source.text[range.end.min(line.end)..line.end]
                    .trim_matches([' ', '\n', ',', ';'])
                    .is_empty(),
        })
    });
    lines.collect()
}

/// Which lines share a row, in order on both sides. A line that moved stands alone.
fn pair_lines(
    (old, old_lines, old_moves): (&Source, &[Line], &[Option<MovedLine>]),
    (new, new_lines, new_moves): (&Source, &[Line], &[Option<MovedLine>]),
    marks: &Marks,
) -> Vec<(usize, usize)> {
    let mut shared: HashMap<(usize, usize), u32> = HashMap::new();
    let links = marks.links.iter();
    let links = links.filter(|link| {
        let next = marks
            .moves
            .partition_point(|it| it.old.end <= link.old.start);
        let holder = marks.moves.get(next);
        holder.is_none_or(|it| it.old.start > link.old.start)
    });
    for link in links {
        add_shared(old, new, link, &mut shared);
    }
    let sizes = |source: &Source, lines: &[Line]| -> Vec<u32> {
        let sizes = lines.iter();
        sizes.map(|line| size(&source.text[line.clone()])).collect()
    };
    let (old_sizes, new_sizes) = (sizes(old, old_lines), sizes(new, new_lines));
    let mut candidates: Vec<Candidate> = shared
        .into_iter()
        .map(|((old, new), shared)| Candidate { old, new, shared })
        // Two lines with only a bracket in common are not one line that changed.
        .filter(|it| it.shared * 10 >= old_sizes[it.old].min(new_sizes[it.new]) * 3)
        .collect();
    candidates.sort_unstable_by_key(|it| (it.old, it.new));
    let pairs = best_in_order(&candidates, new_lines.len());
    let is_alone = |moves: &[Option<MovedLine>]| -> Vec<bool> {
        let moves = moves.iter();
        moves.map(|it| it.is_some_and(|it| it.is_all)).collect()
    };
    let (old_alone, new_alone) = (is_alone(old_moves), is_alone(new_moves));
    let same = |a: usize, b: usize| {
        let texts = (
            &old.text[old_lines[a].clone()],
            &new.text[new_lines[b].clone()],
        );
        !old_alone[a] && !new_alone[b] && texts.0.trim() == texts.1.trim()
    };
    let pairs = with_neighbours((old_lines.len(), new_lines.len()), same, pairs);
    let goes_on = |source: &Source, lines: &[Line], is_alone: &[bool]| -> Vec<bool> {
        let goes_on = goes_on(source, lines).into_iter().zip(is_alone);
        goes_on
            .map(|(goes_on, is_alone)| goes_on && !is_alone)
            .collect()
    };
    with_lone_entries(
        &goes_on(old, old_lines, &old_alone),
        &goes_on(new, new_lines, &new_alone),
        pairs,
    )
}

/// Whether each line goes on with what is round it: it starts inside brackets, inside a
/// statement or inside a JSX element.
fn goes_on(source: &Source, lines: &[Line]) -> Vec<bool> {
    let mut inside = vec![false; source.tokens.len()];
    for block in &source.blocks {
        let tokens = match block.kind {
            BlockKind::Element => &block.tokens,
            _ => &block.header,
        };
        // A statement in there starts something of its own. It comes later in the list.
        inside[tokens.clone()].fill(true);
        if block.kind != BlockKind::Element {
            inside[block.tokens.start] = false;
        }
    }
    let (mut token, mut end) = (0, 0);
    let lines = lines.iter().map(|line| {
        while let Some(next) = source.tokens.get(token)
            && next.range.start < line.start
        {
            end = end.max(next.mate.unwrap_or(0));
            token += 1;
        }
        let text = &source.text[line.clone()];
        let first = line.start + text.len() - text.trim_start().len();
        // A closing bracket alone says too little.
        let starts_here = source
            .tokens
            .get(token)
            .is_some_and(|it| it.range.start == first && it.kind != Kind::Close);
        !text.trim().is_empty() && (end > token || starts_here && inside[token])
    });
    lines.collect()
}

/// Adds the lines that stand alone between two pairs, such as an argument that became
/// another one. Whole statements have to be alike.
fn with_lone_entries(
    old: &[bool],
    new: &[bool],
    pairs: Vec<(usize, usize)>,
) -> Vec<(usize, usize)> {
    let mut all = Vec::with_capacity(pairs.len());
    let mut last = None;
    for (a, b) in pairs {
        if let Some((last_a, last_b)) = last
            && (last_a + 2, last_b + 2) == (a, b)
            && old[a - 1]
            && new[b - 1]
        {
            all.push((a - 1, b - 1));
        }
        all.push((a, b));
        last = Some((a, b));
    }
    all
}

struct Candidate {
    old: usize,
    new: usize,
    /// How much the two lines have in common.
    shared: u32,
}

/// How much a part of a line counts: a word for more than a sign. A line ending
/// counts a little, so that blank lines of a string can find each other.
fn size(text: &str) -> u32 {
    let mut size = 0;
    let mut in_word = false;
    for c in text.chars() {
        let is_word = c.is_alphanumeric() || c == '_';
        size += match is_word {
            true if in_word => 0,
            true => 4,
            false => u32::from(c == '\n' || !c.is_whitespace()),
        };
        in_word = is_word;
    }
    size
}

fn add_shared(old: &Source, new: &Source, link: &Link, shared: &mut HashMap<(usize, usize), u32>) {
    let text = &old.text[link.old.clone()];
    let same_bytes = text == &new.text[link.new.clone()];
    let mut done = 0;
    for part in text.split_inclusive('\n') {
        let a = old.line_at(link.old.start + done) - 1;
        // Where the bytes differ, the link is a sign or two and is on one line.
        let b = new.line_at(link.new.start + if same_bytes { done } else { 0 }) - 1;
        *shared.entry((a, b)).or_default() += size(part);
        done += part.len();
    }
}

/// The pairs of lines with the most in common, where no two cross and no line has
/// two partners. The candidates are in order.
fn best_in_order(candidates: &[Candidate], new_count: usize) -> Vec<(usize, usize)> {
    // For each candidate, the most that a chain up to it can have, and the one
    // before it in that chain.
    let mut chains: Vec<(u32, Option<usize>)> = Vec::with_capacity(candidates.len());
    let mut best = BestUpTo::new(new_count);
    for group in candidates.chunk_by(|a, b| a.old == b.old) {
        let start = chains.len();
        for candidate in group {
            let (total, before) = best.below(candidate.new);
            chains.push((total + candidate.shared, before));
        }
        for (index, candidate) in group.iter().enumerate() {
            best.add(candidate.new, chains[start + index].0, start + index);
        }
    }
    let mut pairs = vec![];
    let (_, mut next) = best.below(new_count);
    while let Some(index) = next {
        pairs.push((candidates[index].old, candidates[index].new));
        next = chains[index].1;
    }
    pairs.reverse();
    pairs
}

/// The best chain that ends below a new line. A Fenwick tree, so each step takes
/// as long as the number of lines has digits.
struct BestUpTo {
    tree: Vec<(u32, Option<usize>)>,
}

impl BestUpTo {
    fn new(count: usize) -> BestUpTo {
        BestUpTo {
            tree: vec![(0, None); count + 1],
        }
    }

    fn below(&self, line: usize) -> (u32, Option<usize>) {
        let mut best = (0, None);
        let mut at = line;
        while at > 0 {
            if self.tree[at].0 > best.0 {
                best = self.tree[at];
            }
            at &= at - 1;
        }
        best
    }

    fn add(&mut self, line: usize, total: u32, candidate: usize) {
        let mut at = line + 1;
        while at < self.tree.len() {
            if total > self.tree[at].0 {
                self.tree[at] = (total, Some(candidate));
            }
            at += at.isolate_lowest_one();
        }
    }
}

/// Adds the lines next to a pair that are blank or the same on both sides. The
/// second kind have no links when they only left the code round them.
fn with_neighbours(
    end: (usize, usize),
    same: impl Fn(usize, usize) -> bool,
    pairs: Vec<(usize, usize)>,
) -> Vec<(usize, usize)> {
    let mut all = Vec::with_capacity(pairs.len());
    let (mut a, mut b) = (0, 0);
    for (next_a, next_b) in pairs.into_iter().chain([end]) {
        while a < next_a && b < next_b && same(a, b) {
            all.push((a, b));
            (a, b) = (a + 1, b + 1);
        }
        let most = (next_a - a).min(next_b - b);
        let count = (1..=most).take_while(|step| same(next_a - step, next_b - step));
        let count = count.count();
        all.extend((1..=count).rev().map(|step| (next_a - step, next_b - step)));
        if (next_a, next_b) != end {
            all.push((next_a, next_b));
        }
        (a, b) = (next_a + 1, next_b + 1);
    }
    all
}

fn cells(
    layout: &Layout,
    lines: &[Line],
    marks: &[Marked],
    moves: &[Option<MovedLine>],
) -> Vec<Cell> {
    let source = &layout.source;
    let mut origins = Origins::new(layout);
    let (mut token, mut mark) = (0, 0);
    let mut cells = Vec::with_capacity(lines.len());
    for ((range, original), moved) in lines.iter().zip(&layout.lines).zip(moves) {
        let line_text = &source.text[range.clone()];
        let text = line_text
            .strip_suffix("\r\n")
            .or_else(|| line_text.strip_suffix('\n'))
            .unwrap_or(line_text);
        let visible = range.start..range.start + text.len();
        while token < source.tokens.len() && source.tokens[token].range.end <= range.start {
            token += 1;
        }
        while mark < marks.len() && marks[mark].range.end <= range.start {
            mark += 1;
        }
        let here = marks[mark..].iter();
        let here = here.take_while(|marked| marked.range.start < range.end);
        let marks_here = &marks[mark..mark + here.count()];
        let mut tokens = vec![];
        for token in &source.tokens[token..] {
            if token.range.start >= visible.end {
                break;
            }
            add_parts(
                token.range.clone(),
                token.kind,
                &visible,
                source,
                marks_here,
                &mut origins,
                &mut tokens,
            );
        }
        cells.push(Cell {
            text: text.to_string(),
            tokens,
            lines: *original,
            paragraph_changed: false,
            changed: !marks_here.is_empty(),
            moved: moved.map(|it| it.other_end),
            indent_change: None,
        });
    }
    cells
}

/// Cuts the part of a token that is on this line where its mark changes.
fn add_parts(
    token: Range<usize>,
    kind: Kind,
    line: &Range<usize>,
    source: &Source,
    marks: &[Marked],
    origins: &mut Origins,
    parts: &mut Vec<CellToken>,
) {
    let end = token.end.min(line.end);
    let mut at = token.start.max(line.start);
    let mut add = |part: Range<usize>, mark: Mark| {
        let text = &source.text[part.clone()];
        // The margin of a string over several lines is not worth a colour, unless it
        // is all that changed.
        let margin = match part.start == line.start && kind != Kind::Space {
            true if !text.trim().is_empty() => text.len() - text.trim_start().len(),
            _ => 0,
        };
        if !part.is_empty() {
            parts.push(CellToken {
                range: part.start + margin - line.start..part.end - line.start,
                kind,
                mark,
                origin: origins.at(part.start + margin),
            });
        }
    };
    let first = marks.partition_point(|marked| marked.range.end <= at);
    for marked in &marks[first..] {
        if marked.range.start >= end {
            break;
        }
        let start = marked.range.start.max(at);
        let stop = marked.range.end.min(end);
        add(at..start, Mark::Unchanged);
        add(start..stop, marked.mark);
        at = stop;
    }
    add(at..end, Mark::Unchanged);
}

/// Finds where places in a layout come from. Quick when asked for places in order, as
/// inside a long string it counts on from the last place.
struct Origins<'a> {
    layout: &'a Layout,
    piece: usize,
    byte: usize,
    place: Place,
}

impl Origins<'_> {
    fn new(layout: &Layout) -> Origins<'_> {
        Origins {
            layout,
            piece: usize::MAX,
            byte: 0,
            place: Place { line: 1, column: 0 },
        }
    }

    fn at(&mut self, byte: usize) -> Option<Place> {
        let pieces = &self.layout.pieces;
        let index = pieces.partition_point(|piece| piece.to.end <= byte);
        let piece = pieces.get(index).filter(|piece| piece.to.start <= byte)?;
        let origin = self.layout.origins[index];
        if byte == piece.to.start || !origin.same {
            return Some(origin.place);
        }
        if self.piece != index || self.byte > byte {
            (self.piece, self.byte, self.place) = (index, piece.to.start, origin.place);
        }
        for c in self.layout.source.text[self.byte..byte].chars() {
            match c {
                '\n' => {
                    self.place = Place {
                        line: self.place.line + 1,
                        column: 0,
                    }
                }
                _ => self.place.column += c.len_utf16(),
            }
        }
        self.byte = byte;
        Some(self.place)
    }
}
