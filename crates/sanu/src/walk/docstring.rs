use super::text::{self, Rules, marks, same_prefix};
use std::ops::Range;

struct Line {
    /// The line without the spaces round it.
    range: Range<usize>,
    /// How far in the line starts, in columns.
    indent: usize,
}

/// Pairs up two docstrings line by line. The spaces round a line may change, but
/// all lines must move in or out together.
pub fn shared(
    a: &str,
    b: &str,
    python_literals: bool,
) -> Option<Vec<(Range<usize>, Range<usize>)>> {
    if a == b {
        return Some(vec![(0..a.len(), 0..b.len())]);
    }
    if !same_prefix(a, b, python_literals) {
        return None;
    }
    let (a_open, a_close, rules) = marks(a, python_literals);
    let (b_open, b_close, _) = marks(b, python_literals);
    let a_lines = lines(a, a_open..a.len() - a_close);
    let b_lines = lines(b, b_open..b.len() - b_close);
    // Closing quotes on a line of their own move up to a docstring of one line.
    let one_line = |lines: &[Line]| lines[1..].iter().all(|line| line.range.is_empty());
    if a_lines.len() != b_lines.len() && !(one_line(&a_lines) && one_line(&b_lines)) {
        return None;
    }

    let (a_margin, b_margin) = (margin(&a_lines), margin(&b_lines));
    let count = a_lines.len().min(b_lines.len());
    let mut pairs = vec![(0..a_open, 0..b_open)];
    for (index, (x, y)) in a_lines.iter().zip(&b_lines).enumerate() {
        let moved = x.indent.saturating_sub(a_margin) != y.indent.saturating_sub(b_margin);
        if index > 0 && !x.range.is_empty() && moved {
            return None;
        }
        pairs.extend(same_line(a, x, b, y, rules)?);
        // The line ending stands for the line when it is blank.
        if index + 1 < count {
            let ending = |text: &str, line: &Line| {
                let rest = text[line.range.end..].find('\n');
                let at = line.range.end + rest.unwrap_or_default();
                at..at + 1
            };
            pairs.push((ending(a, x), ending(b, y)));
        }
    }
    pairs.push((a.len() - a_close..a.len(), b.len() - b_close..b.len()));
    Some(pairs)
}

fn same_line(
    a: &str,
    x: &Line,
    b: &str,
    y: &Line,
    rules: Rules,
) -> Option<Vec<(Range<usize>, Range<usize>)>> {
    let shared = text::shared(&a[x.range.clone()], rules, &b[y.range.clone()], rules)?;
    let pairs: Vec<_> = shared
        .into_iter()
        .map(|(i, j)| {
            let (i_start, j_start) = (x.range.start, y.range.start);
            (
                i_start + i.start..i_start + i.end,
                j_start + j.start..j_start + j.end,
            )
        })
        .collect();
    let ends = pairs
        .last()
        .map_or((x.range.start, y.range.start), |(i, j)| (i.end, j.end));
    (ends == (x.range.end, y.range.end)).then_some(pairs)
}

/// The first line has no indentation: it starts after the quotes.
fn lines(text: &str, content: Range<usize>) -> Vec<Line> {
    let mut start = content.start;
    let mut lines = vec![];
    for line in text[content].split('\n') {
        let trimmed = line.trim();
        let before = line.len() - line.trim_start().len();
        let from = if trimmed.is_empty() {
            start
        } else {
            start + before
        };
        lines.push(Line {
            range: from..from + trimmed.len(),
            indent: columns(&line[..before]),
        });
        start += line.len() + 1;
    }
    lines
}

/// How wide the spaces at the start of a line are.
pub fn columns(spaces: &str) -> usize {
    spaces.chars().fold(0, |column, space| match space {
        '\t' => (column / 8 + 1) * 8,
        _ => column + 1,
    })
}

fn margin(lines: &[Line]) -> usize {
    let written = lines[1..].iter().filter(|line| !line.range.is_empty());
    written.map(|line| line.indent).min().unwrap_or(0)
}
