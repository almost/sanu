//! JSX's own rules for white space. Between two words of one text, a line break
//! with the spaces round it is one space. At either end of a text, it is nothing.
//! White space on one line is as many spaces as there are.

use super::bytes;
use biome_js_syntax::{JsSyntaxKind, JsSyntaxNode, JsSyntaxToken};
use biome_rowan::Direction;
use std::ops::Range;

/// Part of a JSX text.
pub enum Part {
    Word(Range<usize>),
    /// One or more spaces that the reader of the page can see.
    Space(Range<usize>),
    /// A line break between two words, which is one space.
    Joint(Range<usize>),
    /// A line break at the start or the end, which is nothing.
    Edge(Range<usize>),
}

pub fn parts(text: &JsSyntaxToken) -> Vec<Part> {
    let place = bytes(text.text_trimmed_range());
    let content = text.text_trimmed();
    let is_space = |c: char| matches!(c, ' ' | '\t' | '\r' | '\n');
    let mut parts = vec![];
    let mut start = 0;
    while let Some(first) = content[start..].chars().next() {
        let in_space = is_space(first);
        let length = content[start..].find(|c| is_space(c) != in_space);
        let end = length.map_or(content.len(), |length| start + length);
        let range = place.start + start..place.start + end;
        parts.push(if !in_space {
            Part::Word(range)
        } else if !content[start..end].contains('\n') {
            Part::Space(range)
        } else if start > 0 && end < content.len() {
            Part::Joint(range)
        } else {
            Part::Edge(range)
        });
        start = end;
    }
    parts
}

/// Whether this is `{" "}`, which stands for a space where a line ends.
pub fn is_space(node: &JsSyntaxNode) -> bool {
    if node.kind() != JsSyntaxKind::JSX_EXPRESSION_CHILD || node.has_comments_descendants() {
        return false;
    }
    let mut tokens = node.descendants_tokens(Direction::Next);
    let texts = [tokens.next(), tokens.next(), tokens.next()];
    let [Some(_), Some(string), Some(_)] = &texts else {
        return false;
    };
    tokens.next().is_none() && matches!(string.text_trimmed(), "\" \"" | "' '")
}
