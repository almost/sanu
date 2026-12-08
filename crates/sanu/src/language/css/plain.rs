//! Biome keeps some of the author's line breaks, such as those between the strings of
//! `grid-template-areas`. So we take out every line break that means nothing before
//! Biome sees the text, and width alone decides the layout. We keep those before a
//! rule or a declaration, where Biome starts a line anyway and keeps one blank line.
//! The walk compares what comes out with the original, so a mistake here can make
//! us refuse a file but not show it wrongly.

use super::{blocks, bytes};
use biome_css_syntax::{CssSyntaxKind, CssSyntaxNode, CssSyntaxToken};
use biome_rowan::{Direction, SyntaxTriviaPiece};
use std::collections::HashSet;
use std::ops::Range;

pub fn without_layout(text: &str, root: &CssSyntaxNode) -> String {
    let starts: HashSet<usize> = root
        .descendants()
        .filter(blocks::is_item)
        .map(|item| bytes(item.text_trimmed_range()).start)
        .collect();
    let mut changes = vec![];
    let mut last: Option<CssSyntaxToken> = None;
    for token in root.descendants_tokens(Direction::Next) {
        if let Some(last) = &last
            && token.kind() != CssSyntaxKind::EOF
            && !starts.contains(&bytes(token.text_trimmed_range()).start)
        {
            between(last, &token, &mut changes);
        }
        last = Some(token);
    }
    let mut result = String::with_capacity(text.len());
    let mut end = 0;
    for (place, new) in changes {
        result += &text[end..place.start];
        result += new;
        end = place.end;
    }
    result += &text[end..];
    result
}

type Changes = Vec<(Range<usize>, &'static str)>;

/// Line breaks between two tokens, with or without comments among them.
fn between(last: &CssSyntaxToken, token: &CssSyntaxToken, changes: &mut Changes) {
    let (trailing, leading) = (last.trailing_trivia(), token.leading_trivia());
    let pieces: Vec<_> = trailing.pieces().chain(leading.pieces()).collect();
    if pieces.iter().any(SyntaxTriviaPiece::is_skipped) {
        return;
    }
    // Where a comment stands is the author's choice.
    let new = match pieces.iter().any(SyntaxTriviaPiece::is_comments) {
        true => "\n",
        false => " ",
    };
    for run in pieces.split(SyntaxTriviaPiece::is_comments) {
        let (Some(first), Some(end)) = (run.first(), run.last()) else {
            continue;
        };
        if run.iter().any(SyntaxTriviaPiece::is_newline) {
            let place = bytes(first.text_range()).start..bytes(end.text_range()).end;
            changes.push((place, new));
        }
    }
}
