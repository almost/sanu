//! Gives the old side the line breaks of the new one. Unlike Python, TypeScript
//! breaks lines outside brackets too, at the dots of a chain, after `&&` and so on, and
//! a function can have statements in the middle of an expression.
//!
//! `places` says what each side's layout does. `brackets` gives the old side the round
//! brackets that the new layout has. `partners` finds what each list, element and gap
//! of the old side is on the new side. `plans` decides what each list and element does,
//! `choose` whether a line ends at each gap, and `write` writes the text. When that makes a
//! line too long, the outermost list or expression on the line gets its own line breaks
//! back, and we start again.
//!
//! Statements always start a line of their own, and nothing inside a template moves. A
//! line breaks only where a `Sign` or a list says that it can, so the text
//! never gets one after `return` or before `++`.

mod brackets;
mod choose;
mod partners;
mod places;
mod plans;
mod write;

use super::TypeScript;
use crate::marks::Marks;
use crate::relayout::{limit, partners as tokens_of_links};
use crate::source::Source;
use partners::Partners;
use places::Side;
use plans::Plans;
use std::collections::HashSet;

/// A line that is still too long after so many rounds stays.
const ROUNDS: usize = 20;

pub fn relayout(
    plugin: &TypeScript,
    old: &Source,
    new: &Source,
    marks: &Marks,
    width: u16,
) -> String {
    let links = tokens_of_links(old, new, &marks.links);
    let new_side = Side::new(plugin, new);
    let old_side = Side::new(plugin, old);
    let edited = brackets::copy(plugin, &old_side, &new_side, links, marks);
    let edited_side = Side::new(plugin, &edited.source);
    let partners = Partners::new(&edited_side, &new_side, &edited.partners);
    let mut own = HashSet::new();
    let mut text = String::new();
    for _ in 0..ROUNDS {
        let plans = Plans::new(&edited_side, &new_side, &partners, &edited.brackets, &own);
        let written = write::write(&plans, usize::from(width), limit(width));
        text = written.text;
        if written.too_long.is_empty() {
            break;
        }
        own.extend(written.too_long);
    }
    text
}
