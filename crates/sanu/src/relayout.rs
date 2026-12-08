//! Gives the old side the line breaks of the new one, so that a small edit that
//! pushes a call over the width does not show as a new layout.
//!
//! It works on two formatted texts and on what they share, and only moves what is
//! inside brackets. First `brackets` adds or takes off the round brackets that the
//! formatter puts round a long expression. Then `breaks` goes through each pair of
//! brackets that both sides have. Where the two sides differ, the old side does what
//! the new side does with the code around it.
//!
//! A language takes part by giving its `Rules`. This is for one that breaks lines only
//! inside brackets, as Python does, or one that lets only some brackets take the new
//! side's breaks, as Rust does. TypeScript has its own `relayout`, which shares
//! `partners` and `limit` with this one.

mod brackets;
mod breaks;
mod side;

use crate::marks::Marks;
use crate::source::Source;
use side::Side;
pub use side::partners;
use std::ops::Range;

/// What the old side may gain or lose in this language without a change of meaning.
pub trait Rules {
    /// Where the commas after this word stop being those that part entries, as
    /// in `lambda a, b: c`.
    fn commas_belong_until(&self, word: &str) -> Option<&'static str>;

    /// Whether these brackets mean the same with and without a comma after the
    /// last entry. Commas in `entries` part them.
    fn last_comma_is_free(&self, source: &Source, open: usize, commas: &[usize]) -> bool;

    /// Whether this code means the same with round brackets round it.
    fn can_wrap(&self, source: &Source, place: &Place) -> bool;

    /// How each pair of brackets in this text may be laid out, and which commas part
    /// their entries. By default every pair may take the new side's breaks, none has
    /// a space inside it on one line, and `commas_belong_until` alone settles the commas.
    fn brackets(&self, source: &Source) -> Brackets {
        let count = source.tokens.len();
        Brackets {
            copies: vec![true; count],
            padded: vec![false; count],
            parts: vec![true; count],
        }
    }
}

/// What a language says of the brackets in one text, by token.
pub struct Brackets {
    /// Whether the brackets that open here may take the new side's line breaks.
    pub copies: Vec<bool>,
    /// Whether a space goes just inside the brackets that open here when they are
    /// on one line, as in Rust's `S { a }`.
    pub padded: Vec<bool>,
    /// Whether this comma may part the entries of the brackets round it.
    pub parts: Vec<bool>,
}

/// Code that a bracket could go round, with the code on each side of it in the same
/// statement.
pub struct Place {
    pub before: Option<usize>,
    pub tokens: Range<usize>,
    pub after: Option<usize>,
    /// Without its body, if it has one.
    pub statement: Range<usize>,
}

/// The old text with the new side's line breaks. The marks must be those of these
/// two texts, before `loose::settle`.
pub fn relayout(
    rules: &dyn Rules,
    old: &Source,
    new: &Source,
    marks: &Marks,
    width: u16,
) -> String {
    let limit = limit(width);
    let partners = partners(old, new, &marks.links);
    let old_side = Side::new(rules, old);
    let new_side = Side::new(rules, new);
    let edited = brackets::copy(rules, &old_side, &new_side, &partners, marks, limit);
    breaks::copy(rules, &edited, &new_side, limit)
}

/// How long a line may get when we join it. The old side was on several lines because it
/// did not fit, so some of it has to stick out.
pub fn limit(width: u16) -> usize {
    let width = usize::from(width);
    width + width / 4
}
