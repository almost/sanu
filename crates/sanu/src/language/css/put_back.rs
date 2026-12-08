//! Biome changes the spelling of some tokens: it writes strings with double quotes and
//! drops escapes it no longer needs, puts quotes round the value of an attribute
//! selector, writes names, units, keywords and hex colours in lower case, and writes
//! numbers its own way (`.5` as `0.5`, `1E3` as `1e3`, `0.50` as `0.5`). It also
//! respaces the value of a custom property, which is raw text. This puts back what
//! the original had. The walk and the meaning check then read the result like any
//! other, so a mistake here can make us refuse a file but not show it wrongly.

use super::{bytes, tokens};
use crate::source::{Kind, Source};
use biome_css_syntax::{CssSyntaxKind, CssSyntaxNode};
use std::ops::Range;

/// `from` is the original read, and `root` its tree.
pub fn put_back(
    from: &Source,
    root: &CssSyntaxNode,
    formatted: String,
    formatted_root: &CssSyntaxNode,
) -> String {
    let text = from.text.as_str();
    let to = Source::new(formatted.clone(), tokens::of(&formatted, formatted_root));
    let (from_fixed, to_fixed) = (fixed(from), fixed(&to));
    // Without the same code there is nothing to go by, and the walk will refuse it.
    if from_fixed.len() != to_fixed.len() {
        return formatted;
    }
    let mut edits = raw_values(text, root, formatted_root);
    let in_raw_value = |place: &Range<usize>| {
        let inside =
            |(raw, _): &(Range<usize>, String)| raw.start <= place.start && place.end <= raw.end;
        edits.iter().any(inside)
    };
    let mut spellings = vec![];
    for (a, b) in from_fixed.into_iter().zip(to_fixed) {
        let (a_text, b_text) = (from.token_text(a), to.token_text(b));
        let place = to.tokens[b].range.clone();
        if a_text != b_text && !in_raw_value(&place) {
            spellings.push((place, a_text.to_string()));
        }
    }
    edits.extend(spellings);
    edits.sort_by_key(|(place, _)| place.start);
    let apart = edits
        .windows(2)
        .all(|pair| pair[0].0.end <= pair[1].0.start);
    if !apart {
        let mut result = formatted;
        for (place, new) in edits.into_iter().rev() {
            result.replace_range(place, &new);
        }
        return result;
    }
    // In one pass, as one edit at a time moves the rest of the text each time.
    let mut result = String::with_capacity(formatted.len());
    let mut end = 0;
    for (place, new) in edits {
        result += &formatted[end..place.start];
        result += &new;
        end = place.end;
    }
    result += &formatted[end..];
    result
}

/// The tokens that both texts have, whatever Biome does: not the comments, the
/// spaces of combinators, or the semicolons, of which Biome adds one at the end of
/// a block.
fn fixed(source: &Source) -> Vec<usize> {
    let is_fixed = |token: &usize| {
        let text = source.token_text(*token);
        source.tokens[*token].kind != Kind::Comment && text != ";" && !text.trim().is_empty()
    };
    (0..source.tokens.len()).filter(is_fixed).collect()
}

/// The value of each custom property in the formatted text, with the original's
/// raw text for it. Both texts have the same custom properties in the same order,
/// or the walk refuses.
fn raw_values(
    text: &str,
    root: &CssSyntaxNode,
    formatted_root: &CssSyntaxNode,
) -> Vec<(Range<usize>, String)> {
    let (from, to) = (values(root), values(formatted_root));
    if from.len() != to.len() {
        return vec![];
    }
    let mut edits = vec![];
    for (a, b) in from.into_iter().zip(to) {
        let raw = text[a].trim_start();
        if !raw.is_empty() {
            edits.push((b, format!(" {raw}")));
        }
    }
    edits
}

/// From the end of the colon to the end of the value, for each custom property.
fn values(root: &CssSyntaxNode) -> Vec<Range<usize>> {
    let properties = root.descendants().filter(is_custom_property);
    properties.filter_map(|property| value(&property)).collect()
}

/// From the end of the colon to the end of the value of a custom property.
pub fn value(property: &CssSyntaxNode) -> Option<Range<usize>> {
    let mut tokens = property.children_with_tokens();
    let colon = tokens.find_map(|child| {
        let token = child.into_token()?;
        (token.kind() == CssSyntaxKind::COLON).then_some(token)
    })?;
    let start = bytes(colon.text_trimmed_range()).end;
    Some(start..bytes(property.text_trimmed_range()).end)
}

/// `--x: a b`.
pub fn is_custom_property(node: &CssSyntaxNode) -> bool {
    node.kind() == CssSyntaxKind::CSS_GENERIC_PROPERTY
        && node
            .first_child()
            .is_some_and(|name| name.kind() == CssSyntaxKind::CSS_DASHED_IDENTIFIER)
}
