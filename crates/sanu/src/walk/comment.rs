use super::docstring::columns;
use std::ops::Range;

struct Line {
    /// The line without the spaces round it.
    range: Range<usize>,
    /// How far in the line starts, in columns.
    indent: usize,
}

/// Pairs up two comments like this one line by line, as they move in or out with
/// the code:
///
/// ```text
/// /**
///  * Words.
///  */
/// ```
///
/// The indents are those of the lines where the comments start. Unless `stars_move`,
/// each star must be as far from there on both sides.
pub fn shared(
    a: &str,
    a_indent: usize,
    b: &str,
    b_indent: usize,
    stars_move: bool,
) -> Option<Vec<(Range<usize>, Range<usize>)>> {
    let (a_lines, b_lines) = (lines(a)?, lines(b)?);
    if a_lines.len() != b_lines.len() {
        return None;
    }
    let mut pairs = vec![];
    for (index, (x, y)) in a_lines.into_iter().zip(b_lines).enumerate() {
        let moved = index > 0 && x.indent + b_indent != y.indent + a_indent;
        if a[x.range.clone()] != b[y.range.clone()] || moved && !stars_move {
            return None;
        }
        pairs.push((x.range, y.range));
    }
    Some(pairs)
}

/// The comment as it would be where the code starts at another column. None when
/// a star would have to go past the start of its line.
pub fn moved(comment: &str, from_indent: usize, to_indent: usize) -> Option<String> {
    let mut result = String::new();
    for (index, line) in lines(comment)?.into_iter().enumerate() {
        if index > 0 {
            let indent = (line.indent + to_indent).checked_sub(from_indent)?;
            result += "\n";
            result += &" ".repeat(indent);
        }
        result += &comment[line.range];
    }
    Some(result)
}

/// None for any other comment.
fn lines(comment: &str) -> Option<Vec<Line>> {
    let mut lines = vec![];
    let mut start = 0;
    for line in comment.split('\n') {
        let words = line.trim();
        if !words.starts_with(if start == 0 { "/*" } else { "*" }) {
            return None;
        }
        let before = line.len() - line.trim_start().len();
        lines.push(Line {
            range: start + before..start + before + words.len(),
            indent: columns(&line[..before]),
        });
        start += line.len() + 1;
    }
    Some(lines)
}
