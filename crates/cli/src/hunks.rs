//! Which rows to show, and as what.

use sanu::layout::Lines;
use sanu::marks::Mark;
use sanu::rows::{Cell, Row};
use sanu::source::Kind;
use std::ops::Range;

/// How many rows to show on each side of a change.
const AROUND: usize = 3;

/// How many lines to show of a block that moved away and did not change.
const OF_MOVED: usize = 3;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Side {
    Old,
    New,
}

pub enum Piece {
    Rows(Range<usize>),
    /// Never just one row.
    LeftOut(usize),
    /// The rest of a block that moved away and did not change.
    MovedAway(usize),
}

pub fn pieces(rows: &[Row]) -> Vec<Piece> {
    let mut shown: Vec<Range<usize>> = vec![];
    for at in (0..rows.len()).filter(|at| is_changed(&rows[*at]) || has_depth(&rows[*at])) {
        let near = at.saturating_sub(AROUND)..(at + AROUND + 1).min(rows.len());
        match shown.last_mut() {
            // To say that one line is left out takes a line too.
            Some(last) if near.start <= last.end + 1 => last.end = near.end,
            _ if near.start == 1 => shown.push(0..near.end),
            _ => shown.push(near),
        }
    }
    if let Some(last) = shown.last_mut()
        && last.end + 1 == rows.len()
    {
        last.end = rows.len();
    }
    let mut pieces = vec![];
    let mut at = 0;
    for range in shown {
        if at < range.start {
            pieces.push(Piece::LeftOut(range.start - at));
        }
        at = range.end;
        add_rows(rows, range, &mut pieces);
    }
    if at < rows.len() {
        pieces.push(Piece::LeftOut(rows.len() - at));
    }
    pieces
}

/// The other end has all of a block that did not change, so this end needs only its start.
fn add_rows(rows: &[Row], range: Range<usize>, pieces: &mut Vec<Piece>) {
    let mut from = range.start;
    let mut at = range.start;
    while at < range.end {
        let moved = rows[at].old.as_ref().and_then(|cell| cell.moved);
        let block = rows[at..range.end].iter();
        let block = block.take_while(|row| {
            let old = row.old.as_ref();
            moved.is_some() && row.new.is_none() && old.is_some_and(|it| it.moved == moved)
        });
        let count = block.clone().count();
        let is_same = block.flat_map(|row| &row.old).all(is_same_elsewhere);
        // To say that lines are left out takes a line too.
        if is_same && count > OF_MOVED + 2 {
            pieces.push(Piece::Rows(from..at + OF_MOVED));
            pieces.push(Piece::MovedAway(count - OF_MOVED));
            from = at + count;
        }
        at += count.max(1);
    }
    if from < range.end {
        pieces.push(Piece::Rows(from..range.end));
    }
}

fn is_same_elsewhere(cell: &Cell) -> bool {
    cell.tokens.iter().all(|token| token.mark == Mark::Moved)
}

/// Whether some of this line is the same at the other end of a move. A blank line of a block
/// that moved counts.
pub fn has_moved(cell: &Cell) -> bool {
    let mut marks = cell.tokens.iter().map(|token| token.mark);
    cell.moved.is_some() && (cell.tokens.is_empty() || marks.any(|mark| mark == Mark::Moved))
}

/// For each row, where the block is at its other end that starts there on this side.
pub fn starts_of_moves(rows: &[Row], side: Side) -> Vec<Option<Lines>> {
    let mut last = None;
    let starts = rows.iter().map(|row| {
        let moved = cell(row, side)?.moved;
        let is_start = moved != last;
        last = moved;
        moved.filter(|_| is_start)
    });
    starts.collect()
}

pub fn is_changed(row: &Row) -> bool {
    [&row.old, &row.new]
        .into_iter()
        .flatten()
        .any(|cell| cell.changed)
}

/// Whether the code of this row went deeper or shallower in its blocks.
fn has_depth(row: &Row) -> bool {
    [&row.old, &row.new]
        .into_iter()
        .flatten()
        .any(|cell| cell.indent_change.is_some())
}

/// Whether both sides have this line, apart from its indentation. A line whose only
/// change is its depth counts, so that one column shows it once.
fn is_same(row: &Row) -> bool {
    match (&row.old, &row.new) {
        (Some(old), Some(new)) => {
            !is_changed(row) && (old.text.trim() == new.text.trim() || has_depth(row))
        }
        _ => false,
    }
}

/// A line in one column.
pub struct Line<'a> {
    pub cell: &'a Cell,
    pub old_line: Option<usize>,
    pub new_line: Option<usize>,
    /// Which sign it has, if any.
    pub sign: Option<Side>,
    /// Where the block that starts here is at its other end.
    pub start_of_move: Option<Lines>,
}

/// Lines that changed come in groups, the old ones before the new ones.
pub fn one_column(rows: &[Row]) -> Vec<Line<'_>> {
    let mut lines = vec![];
    for group in rows.chunk_by(|a, b| is_same(a) == is_same(b)) {
        let cells = |side| group.iter().filter_map(move |row| cell(row, side));
        let only_layout = |side| cells(side).all(|cell| !cell.changed);
        let whole_lines = |side| cells(side).all(|cell| !cell.changed || is_whole(cell));
        if is_same(&group[0]) || (only_layout(Side::Old) && whole_lines(Side::New)) {
            // Every old token is in the new lines too, so the old lines would only
            // say it all again with other line breaks.
            lines.extend(one_side(group, Side::New));
        } else if only_layout(Side::New) && whole_lines(Side::Old) {
            lines.extend(one_side(group, Side::Old));
        } else {
            for side in [Side::Old, Side::New] {
                let starts = starts_of_moves(group, side);
                lines.extend(group.iter().zip(starts).filter_map(|(row, start)| {
                    Some(Line {
                        start_of_move: start,
                        ..line(cell(row, side)?, side, Some(side))
                    })
                }));
            }
        }
    }
    lines
}

/// The sign of each row on one side, when that side stands on its own.
pub fn signs(rows: &[Row], side: Side) -> Vec<Option<Side>> {
    let is_signed = |row: &Row| match cell(row, side) {
        // A line that only lost something has no mark of its own.
        Some(cell) => cell.changed || (row.old.is_some() && row.new.is_some() && is_changed(row)),
        None => false,
    };
    let is_blank = |row: &Row| {
        let one_side = row.old.is_none() || row.new.is_none();
        one_side && cell(row, side).is_some_and(|cell| cell.text.trim().is_empty())
    };
    let mut signs: Vec<bool> = rows.iter().map(is_signed).collect();
    // The formatter chooses the blank lines, so they have no marks. Without a sign they
    // would cut a new function into pieces.
    let mut at = 0;
    for blank in rows.chunk_by(|a, b| is_blank(a) == is_blank(b)) {
        let range = at..at + blank.len();
        at = range.end;
        let is_signed = |at: Option<usize>| at.and_then(|at| signs.get(at)) == Some(&true);
        let inside = is_signed(range.start.checked_sub(1)) && is_signed(Some(range.end));
        if is_blank(&blank[0]) && inside {
            signs[range].fill(true);
        }
    }
    signs.into_iter().map(|sign| sign.then_some(side)).collect()
}

fn one_side(rows: &[Row], side: Side) -> impl Iterator<Item = Line<'_>> {
    let signs = signs(rows, side).into_iter();
    let signs = signs.zip(starts_of_moves(rows, side));
    rows.iter()
        .zip(signs)
        .filter_map(move |(row, (sign, start))| {
            let cell = cell(row, side)?;
            Some(Line {
                start_of_move: start,
                old_line: first_line(row.old.as_ref()),
                new_line: first_line(row.new.as_ref()),
                ..line(cell, side, sign)
            })
        })
}

fn line(cell: &Cell, side: Side, sign: Option<Side>) -> Line<'_> {
    let number = first_line(Some(cell));
    Line {
        cell,
        old_line: number.filter(|_| side == Side::Old),
        new_line: number.filter(|_| side == Side::New),
        sign,
        start_of_move: None,
    }
}

pub fn first_line(cell: Option<&Cell>) -> Option<usize> {
    Some(cell?.lines?.first)
}

pub fn cell(row: &Row, side: Side) -> Option<&Cell> {
    match side {
        Side::Old => row.old.as_ref(),
        Side::New => row.new.as_ref(),
    }
}

/// Whether all of this line changed. Brackets and commas may be there for the layout,
/// so they do not count.
pub fn is_whole(cell: &Cell) -> bool {
    cell.tokens.iter().all(|token| {
        token.mark != Mark::Unchanged
            || matches!(
                token.kind,
                Kind::Open | Kind::Close | Kind::Comma | Kind::Space
            )
    })
}
