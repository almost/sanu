//! Writes rows so that a test can compare them.

use sanu::diff::Diff;
use sanu::marks::Mark;
use sanu::rows::Cell;

/// Each row, with `[ ]` round the marks. A row that is the same on both sides has its
/// text once.
pub fn show(diff: &Diff) -> Vec<String> {
    let rows = diff.rows.iter().map(|row| match (&row.old, &row.new) {
        (Some(old), Some(new)) if old.text == new.text && !old.changed && !new.changed => {
            format!("  {}", old.text)
        }
        (Some(old), Some(new)) => format!("~ {} => {}", with_marks(old), with_marks(new)),
        (Some(old), None) => format!("- {}", with_marks(old)),
        (None, Some(new)) => format!("+ {}", with_marks(new)),
        (None, None) => "an empty row".to_string(),
    });
    rows.collect()
}

fn with_marks(cell: &Cell) -> String {
    let mut text = cell.text.clone();
    for token in cell.tokens.iter().rev() {
        if token.mark != Mark::Unchanged {
            text.insert(token.range.end, ']');
            text.insert(token.range.start, '[');
        }
    }
    text.replace("][", "").replace("] [", " ")
}
