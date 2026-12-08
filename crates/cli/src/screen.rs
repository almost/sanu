//! Writes a diff for a person to read.

use crate::cell::strips;
use crate::files::Change;
use crate::hunks::{
    Line, Piece, Side, first_line, has_moved, one_column, pieces, signs, starts_of_moves,
};
use crate::terminal::{Paint, Style, visible};
use sanu::diff::Diff;
use sanu::language::{Language, Plugin, Problem};
use sanu::layout::Lines;
use sanu::rows::{Cell, Row};
use sanu_json::{Answer, Mode, Same, Status, Texts, why_as_written, why_plain_tokens};
use std::io::{self, Write};

/// With less code than this on each side, one column reads better.
const NARROWEST_SIDE: usize = 56;

/// Longer lines are hard to read, however wide the terminal is.
const WIDEST: usize = 128;

/// Room for the numbers of most files, so that the code starts in the same place in
/// each of them.
const NUMBER: usize = 3;

const BETWEEN: &str = " │ ";

/// What goes where in the width of the terminal.
#[derive(Clone, Copy, Debug)]
pub struct Frame {
    pub code: u16,
    sides: Sides,
    old_number: usize,
    new_number: usize,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Sides {
    Two,
    /// Both files, in one column with both numbers.
    Mixed,
    /// A new or deleted file has only one number for each line.
    Only(Side),
}

impl Frame {
    pub fn choose(texts: &Texts, columns: usize, width: Option<u16>) -> Frame {
        let digits = |text: &str| text.lines().count().to_string().len().max(NUMBER);
        let (old_number, new_number) = (digits(texts.old), digits(texts.new));
        // After a number come a space, a sign and another space.
        let two_margins = old_number + new_number + 2 * 3 + BETWEEN.chars().count();
        let side = columns.saturating_sub(two_margins) / 2;
        let is_split = side >= width.map_or(NARROWEST_SIDE, usize::from);
        let sides = match (texts.old.is_empty(), texts.new.is_empty()) {
            (true, false) => Sides::Only(Side::New),
            (false, true) => Sides::Only(Side::Old),
            _ if is_split => Sides::Two,
            _ => Sides::Mixed,
        };
        let room = match sides {
            Sides::Two => side,
            Sides::Mixed => columns.saturating_sub(old_number + new_number + 4),
            Sides::Only(Side::Old) => columns.saturating_sub(old_number + 3),
            Sides::Only(Side::New) => columns.saturating_sub(new_number + 3),
        };
        // Even a very narrow terminal gets some code on each line.
        let room = room.clamp(10, WIDEST) as u16;
        Frame {
            code: width.unwrap_or(room),
            sides,
            old_number,
            new_number,
        }
    }
}

/// git runs us for each file, so this keeps them apart.
pub fn header(change: &Change, style: Style, out: &mut impl Write) -> io::Result<()> {
    let is_first = std::env::var("GIT_DIFF_PATH_COUNTER").is_ok_and(|count| count == "1");
    if !is_first {
        writeln!(out)?;
    }
    let name = |path: &std::path::Path| visible(&path.to_string_lossy()).into_owned();
    let path = match change.status() {
        Status::Renamed => format!("{} → {}", name(&change.old_path), name(&change.new_path)),
        _ => name(change.path()),
    };
    let mut notes = vec![];
    let modes = [&change.old_mode, &change.new_mode];
    let mode = modes.into_iter().flatten().next();
    let mode = mode.and_then(Mode::name);
    match (change.status(), mode) {
        (Status::Added, Some(mode)) => notes.push(format!("new {mode}")),
        (Status::Added, None) => notes.push("new file".to_string()),
        (Status::Deleted, _) => notes.push("deleted".to_string()),
        (Status::Renamed, _) => notes.push("renamed".to_string()),
        (Status::Changed, _) => {}
    }
    if let Some((old, new)) = change.mode_change() {
        let name = |mode: &Mode| match mode.name() {
            Some(name) => format!("{} ({name})", mode.0),
            None => mode.0.clone(),
        };
        notes.push(format!("mode {} → {}", name(old), name(new)));
    }
    let notes: String = notes.iter().map(|note| format!(", {note}")).collect();
    let path = style.paint(Paint::Bold, &path);
    writeln!(out, "{path}{notes}")
}

/// `frame` is there when the answer is a diff.
pub fn write(
    change: &Change,
    answer: &Answer,
    frame: Option<Frame>,
    style: Style,
    out: &mut impl Write,
) -> io::Result<()> {
    let note = |text: &str, out: &mut dyn Write| {
        let text = visible(text);
        writeln!(out, "{}", style.paint(Paint::Dim, &text))
    };
    let (diff, crashed, same, language) = match answer {
        Answer::NotShown(why) => return note(why, out),
        Answer::Diff {
            diff,
            crashed,
            same,
            language,
        } => (diff, *crashed, *same, *language),
    };
    if same == Same::Bytes {
        // The header has said all there is to say.
        return match change.status() == Status::Renamed || change.mode_change().is_some() {
            true => Ok(()),
            false => note("No changes", out),
        };
    }
    // A multiline string can own its line endings. Show the token if they changed.
    if same == Same::AllButLineEndings
        && (diff.formatting_only
            || !language
                .and_then(Language::plugin)
                .is_some_and(Plugin::keep_crlf))
    {
        return note("Only the line endings changed", out);
    }
    if diff.formatting_only {
        return note("Formatting only", out);
    }
    if let Some(as_written) = &diff.as_written {
        let why = why_as_written(as_written, crashed);
        note(&format!("Shown as written: {why}"), out)?;
    }
    // Difftastic gives up on a syntax error too, and one line is enough to say so.
    let said_already = diff
        .as_written
        .as_ref()
        .is_some_and(|why| why.reason.problem == Problem::Syntax);
    if let Some(why) = why_plain_tokens(diff)
        && !said_already
    {
        note(&format!("Matched by a plain token diff: {why}"), out)?;
    }
    match frame {
        Some(frame) => write_rows(diff, frame, style, out),
        None => Ok(()),
    }
}

fn write_rows(diff: &Diff, frame: Frame, style: Style, out: &mut impl Write) -> io::Result<()> {
    for piece in pieces(&diff.rows) {
        match piece {
            Piece::LeftOut(count) => {
                let text = format!("··· {count} lines with no change");
                writeln!(out, "{}", style.paint(Paint::Dim, &text))?;
            }
            Piece::MovedAway(count) => {
                let text = format!("··· {count} more lines that moved");
                writeln!(out, "{}", style.paint(Paint::Moved, &text))?;
            }
            Piece::Rows(range) => {
                let rows = &diff.rows[range];
                if frame.sides == Sides::Two {
                    let signs = [Side::Old, Side::New].map(|side| signs(rows, side));
                    let starts = [Side::Old, Side::New].map(|side| starts_of_moves(rows, side));
                    for (at, row) in rows.iter().enumerate() {
                        let edges = [0, 1].map(|side| Edge {
                            sign: signs[side][at],
                            start_of_move: starts[side][at],
                        });
                        write_row(row, edges, frame, style, out)?;
                    }
                } else {
                    for line in one_column(rows) {
                        write_line(&line, frame, style, out)?;
                    }
                }
            }
        }
    }
    Ok(())
}

fn write_line(line: &Line, frame: Frame, style: Style, out: &mut impl Write) -> io::Result<()> {
    let old = number(line.old_line, frame.old_number);
    let new = number(line.new_line, frame.new_number);
    let numbers = match frame.sides {
        Sides::Only(Side::Old) => old,
        Sides::Only(Side::New) => new,
        Sides::Two | Sides::Mixed => format!("{old} {new}"),
    };
    let edge = Edge {
        sign: line.sign,
        start_of_move: line.start_of_move,
    };
    let half = Half::new(Some(line.cell), numbers, edge, frame, style);
    for at in 0..half.height() {
        writeln!(out, "{}", half.line(at).text)?;
    }
    Ok(())
}

fn write_row(
    row: &Row,
    [old_edge, new_edge]: [Edge; 2],
    frame: Frame,
    style: Style,
    out: &mut impl Write,
) -> io::Result<()> {
    let half = |cell: Option<&Cell>, edge, digits| {
        let numbers = number(first_line(cell), digits);
        Half::new(cell, numbers, edge, frame, style)
    };
    let old = half(row.old.as_ref(), old_edge, frame.old_number);
    let new = half(row.new.as_ref(), new_edge, frame.new_number);
    let width = frame.old_number + 3 + usize::from(frame.code);
    let between = style.paint(Paint::Dim, BETWEEN.trim_end());
    for at in 0..old.height().max(new.height()) {
        let (left, right) = (old.line(at), new.line(at));
        let space = " ".repeat(width.saturating_sub(left.width));
        let gap = if right.text.is_empty() { "" } else { " " };
        writeln!(out, "{}{space}{between}{gap}{}", left.text, right.text)?;
    }
    Ok(())
}

fn number(line: Option<usize>, digits: usize) -> String {
    match line {
        Some(line) => format!("{line:>digits$}"),
        None => " ".repeat(digits),
    }
}

/// What a line has beside its code.
#[derive(Clone, Copy)]
struct Edge {
    sign: Option<Side>,
    start_of_move: Option<Lines>,
}

/// All the lines on the screen for one line of one side.
struct Half {
    lines: Vec<HalfLine>,
}

#[derive(Clone, Default)]
struct HalfLine {
    text: String,
    width: usize,
}

impl Half {
    fn new(cell: Option<&Cell>, numbers: String, edge: Edge, frame: Frame, style: Style) -> Half {
        let Some(cell) = cell else {
            return Half { lines: vec![] };
        };
        let margin = numbers.len() + 3;
        let mut lines = vec![];
        if let (Some(other), Some(side)) = (edge.start_of_move, edge.sign) {
            let (sign, text) = match side {
                Side::Old => ("<", format!("moved to line {}", other.first)),
                Side::New => (">", format!("moved from line {}", other.first)),
            };
            let text = format!("{:>1$} {sign} {text}", "", numbers.len());
            lines.push(HalfLine {
                width: text.len(),
                text: style.paint(Paint::Moved, &text).into_owned(),
            });
        }
        let edit = match edge.sign {
            None => None,
            Some(Side::Old) if has_moved(cell) => Some(("<", Paint::Moved)),
            Some(Side::New) if has_moved(cell) => Some((">", Paint::Moved)),
            Some(Side::Old) => Some(("-", Paint::Removed)),
            Some(Side::New) => Some(("+", Paint::Added)),
        };
        // An arrow for code that went deeper or shallower in its blocks. It takes the
        // place of the edit sign, or the space after it when the line has both.
        let depth = cell.indent_change.map(|change| match change > 0 {
            true => "→",
            false => "←",
        });
        let (mut start, mut start_width) = match (edit, depth) {
            (None, None) => {
                let numbers = numbers.trim_end();
                (style.paint(Paint::Dim, numbers).into_owned(), numbers.len())
            }
            (Some((sign, paint)), None) => {
                let text = format!("{numbers} {sign}");
                (style.paint(paint, &text).into_owned(), text.len())
            }
            (None, Some(arrow)) => (
                format!(
                    "{}{}",
                    style.paint(Paint::Dim, &numbers),
                    style.paint(Paint::Depth, &format!(" {arrow}"))
                ),
                numbers.len() + 2,
            ),
            (Some((sign, paint)), Some(arrow)) => (
                format!(
                    "{}{}",
                    style.paint(paint, &format!("{numbers} {sign}")),
                    style.paint(Paint::Depth, arrow)
                ),
                numbers.len() + 3,
            ),
        };
        for strip in strips(cell, edge.sign, usize::from(frame.code), style) {
            let gap = margin.saturating_sub(start_width);
            lines.push(match strip.text.is_empty() {
                true => HalfLine {
                    text: start,
                    width: start_width,
                },
                false => HalfLine {
                    text: format!("{start}{:gap$}{}", "", strip.text),
                    width: margin + strip.width,
                },
            });
            // The lines that this one wraps to have no number.
            (start, start_width) = (String::new(), 0);
            if !strip.pointers.is_empty() {
                lines.push(HalfLine {
                    text: format!("{:margin$}{}", "", strip.pointers),
                    width: margin + strip.pointers.len(),
                });
            }
        }
        Half { lines }
    }

    fn height(&self) -> usize {
        self.lines.len()
    }

    fn line(&self, at: usize) -> HalfLine {
        self.lines.get(at).cloned().unwrap_or_default()
    }
}
