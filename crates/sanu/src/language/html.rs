//! HTML and Django templates. A template need not be HTML that parses, as a tag can
//! open in one branch of `{% if %}` and close after it, so the reader finds tags,
//! attributes, text and the parts of `{{ }}` and `{% %}` without a full parse, and
//! never fails.
//!
//! The only whitespace without a token is a gap of a start tag: the run between its
//! name and its first attribute, or between two attributes. So a tag has the same
//! tokens whether or not its gaps are safe. A safe separator is a gap between
//! complete attributes that no Django construct touches, in a finished tag with no
//! `{% %}` among its attributes. The formatter in `layout` changes those and nothing
//! else, and `same_meaning` refuses any other change. `relayout` copies the new
//! side's spacing at them to the old side. `Source` does not record gaps, so `tags`
//! works them out again from the text with the same scanner.

mod django;
mod layout;
mod relayout;
mod scan;

pub use layout::UNDER_FIRST;

use super::{Plugin, Problem, Refusal};
use crate::marks::Marks;
use crate::source::Source;
use std::cell::RefCell;
use std::ops::Range;

pub struct Html;

impl Plugin for Html {
    fn read(&self, text: &str) -> Source {
        Source::new(text.to_string(), scan::scan(text).tokens)
    }

    fn format(&self, text: &str, width: u16) -> Result<String, Refusal> {
        layout::format(text, width)
    }

    fn same_meaning(&self, from: &Source, to: &Source) -> Result<(), Refusal> {
        layout::same_meaning(from, to)
    }

    fn optional(&self, _source: &Source, _token: usize) -> bool {
        false
    }

    fn relayout(&self, old: &Source, new: &Source, marks: &Marks, _width: u16) -> Option<String> {
        relayout::relayout(old, new, marks)
    }
}

/// A start tag, from its `<` to its `>`, or to where the reader gave up on it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StartTag {
    pub range: Range<usize>,
    pub name: Range<usize>,
    /// Each run of whitespace after the name and between two attributes, in order.
    /// The one before the `>` is not here.
    pub gaps: Vec<Gap>,
    /// Whether a `{% %}` stands among the attributes, as in
    /// `<input {% if on %}checked{% endif %}>`.
    pub conditional: bool,
    /// Whether it ends with `>` or `/>`. A tag cut off by the end of the text or by
    /// a `<` where an attribute name should be is not.
    pub finished: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Gap {
    pub range: Range<usize>,
    /// Whether it is a safe separator, which the layout may change.
    pub safe: bool,
}

/// Every start tag of a text.
pub fn tags(text: &str) -> Vec<StartTag> {
    scan::scan(text).tags
}

/// The safe separators of a text, in order: whitespace between a tag name and the
/// first attribute, or between two complete attributes, of a finished start tag
/// with no `{% %}` among its attributes, that no Django construct touches.
pub fn safe_separators(text: &str) -> Vec<Range<usize>> {
    let tags = scan::scan(text).tags.into_iter();
    let gaps = tags.flat_map(|tag| tag.gaps);
    gaps.filter(|gap| gap.safe).map(|gap| gap.range).collect()
}

thread_local! {
    static REFUSE: RefCell<Option<String>> = const { RefCell::new(None) };
}

/// Runs `run` with `format` refusing, on this thread, any text that holds `marker`.
/// It is for tests of the as-written path, which no template takes by itself now
/// that a tag with conditional attributes stays as written on its own.
#[doc(hidden)]
pub fn refusing<T>(marker: &str, run: impl FnOnce() -> T) -> T {
    let before = REFUSE.replace(Some(marker.to_string()));
    let result = run();
    REFUSE.set(before);
    result
}

/// The refusal that `refusing` asks for, at the line of its marker.
fn refused_for_a_test(text: &str) -> Option<Refusal> {
    REFUSE.with_borrow(|marker| {
        let at = text.find(marker.as_deref()?)?;
        Some(Refusal {
            problem: Problem::Formatter,
            detail: "refused for a test".to_string(),
            from_line: Some(text[..at].matches('\n').count() + 1),
            to_line: None,
        })
    })
}
