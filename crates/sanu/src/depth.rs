//! Rows whose code went deeper or shallower in the blocks round it, as when an `if`
//! now holds it. Each layout has its own blocks, so this works from the links of
//! whatever layout we show, at every width and for code as its author wrote it.

use crate::language::Plugin;
use crate::marks::{Marked, Marks};
use crate::rows::{DepthChange, Lining};
use crate::source::{Kind, Source};
use std::ops::Range;

/// The paired rows whose matched code all agrees on one change of depth. A line that
/// is part of a move shows that instead. The caller checks that the match is sound.
pub fn changes(
    plugin: &dyn Plugin,
    old: &Source,
    new: &Source,
    marks: &Marks,
    lining: &Lining,
) -> Vec<DepthChange> {
    let (Some(old_depths), Some(new_depths)) = (plugin.suite_depths(old), plugin.suite_depths(new))
    else {
        return vec![];
    };
    let in_place = marks.moved_in_place.iter();
    let moved = marks.moves.iter().map(|it| (&it.old, &it.new));
    let (old_moved, new_moved): (Vec<_>, Vec<_>) =
        moved.chain(in_place.map(|it| (&it.old, &it.new))).unzip();
    let overlaps = |ends: &[&Range<usize>], line: &Range<usize>| {
        ends.iter()
            .any(|end| end.start < line.end && line.start < end.end)
    };
    let mut found = vec![];
    for &(a, b) in &lining.pairs {
        let (old_line, new_line) = (lining.old_line(a), lining.new_line(b));
        if overlaps(&old_moved, &old_line) || overlaps(&new_moved, &new_line) {
            continue;
        }
        let first = marks
            .links
            .partition_point(|it| it.old.start < old_line.start);
        let links = marks.links[first..].iter();
        let links = links.take_while(|it| it.old.start < old_line.end);
        let starts: Vec<(usize, usize)> = links.map(|it| (it.old.start, it.new.start)).collect();
        let depth = |source: &Source, depths: &[Option<u32>], at: usize, line: &Range<usize>| {
            let token = source.tokens.partition_point(|it| it.range.end <= at);
            // Only code that starts on the line counts, and not the rest of a string
            // from a line above.
            let starts = source.tokens.get(token)?.range.start;
            let depth = depths[token]?;
            line.contains(&starts).then_some(i64::from(depth))
        };
        let mut change = None;
        let mut agree = true;
        for (at_old, at_new) in starts {
            let a = depth(old, &old_depths, at_old, &old_line);
            let b = depth(new, &new_depths, at_new, &new_line);
            let Some((a, b)) = a.zip(b) else { continue };
            let here = i32::try_from(b - a).unwrap_or(0);
            agree &= change.is_none_or(|change| change == here);
            change = Some(here);
        }
        if let Some(change) = change.filter(|change| agree && *change != 0) {
            found.push(DepthChange {
                old_line: a,
                new_line: b,
                change,
            });
        }
    }
    found
}

/// Takes the marks off the matched code of rows with a change of depth. There they only
/// said that the code went into or out of a block, which the depth mark now shows. What
/// the matcher left or changed has no link, and keeps its mark. So does a comment, whose
/// mark can say that it moved to another line.
pub fn clear_matched(
    old: &Source,
    new: &Source,
    marks: &mut Marks,
    lining: &Lining,
    changes: &[DepthChange],
) {
    if changes.is_empty() {
        return;
    }
    let is_code = |source: &Source, at: usize| {
        let token = source.tokens.partition_point(|it| it.range.end <= at);
        source
            .tokens
            .get(token)
            .is_some_and(|it| it.kind != Kind::Comment)
    };
    let mut old_cuts = vec![];
    let mut new_cuts = vec![];
    for change in changes {
        let (old_line, new_line) = (
            lining.old_line(change.old_line),
            lining.new_line(change.new_line),
        );
        let first = marks
            .links
            .partition_point(|it| it.old.start < old_line.start);
        let links = marks.links[first..].iter();
        for link in links.take_while(|it| it.old.start < old_line.end) {
            if new_line.contains(&link.new.start)
                && is_code(old, link.old.start)
                && is_code(new, link.new.start)
            {
                old_cuts.push(link.old.clone());
                new_cuts.push(link.new.clone());
            }
        }
    }
    cut(&mut marks.old, old_cuts);
    cut(&mut marks.new, new_cuts);
}

/// Takes some ranges out of marks.
fn cut(marks: &mut Vec<Marked>, mut cuts: Vec<Range<usize>>) {
    cuts.sort_by_key(|it| it.start);
    let mut kept = Vec::with_capacity(marks.len());
    for marked in marks.drain(..) {
        let mut at = marked.range.start;
        let first = cuts.partition_point(|it| it.end <= at);
        for cut in &cuts[first..] {
            if cut.start >= marked.range.end {
                break;
            }
            if cut.start > at {
                kept.push(Marked {
                    range: at..cut.start,
                    mark: marked.mark,
                });
            }
            at = at.max(cut.end);
        }
        if at < marked.range.end {
            kept.push(Marked {
                range: at..marked.range.end,
                mark: marked.mark,
            });
        }
    }
    *marks = kept;
}
