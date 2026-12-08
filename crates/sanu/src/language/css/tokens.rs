use super::bytes;
use crate::source::Kind;
use biome_css_syntax::{CssLanguage, CssSyntaxKind, CssSyntaxNode, CssSyntaxToken};
use biome_rowan::Direction;
use biome_rowan::syntax::SyntaxTrivia;
use std::ops::Range;

type Tokens = Vec<(Range<usize>, Kind)>;

pub fn of(text: &str, root: &CssSyntaxNode) -> Tokens {
    let mut tokens = vec![];
    for token in root.descendants_tokens(Direction::Next) {
        add_trivia(&token.leading_trivia(), &mut tokens);
        let range = bytes(token.text_trimmed_range());
        match token.kind() {
            CssSyntaxKind::UNICODE_BOM => {}
            CssSyntaxKind::CSS_SPACE_LITERAL => {
                tokens.push((space(text, range.start), Kind::Punctuation))
            }
            _ => {
                // `url( a.png )` keeps the space before `)` in its token.
                let text = token.text_trimmed();
                let range = range.start..range.start + text.trim_end().len();
                if !range.is_empty() {
                    tokens.push((range, kind(&token)));
                }
            }
        }
        add_trivia(&token.trailing_trivia(), &mut tokens);
    }
    tokens
}

/// The space of `.card .title`, which is a combinator. The parser makes a token of
/// its first byte and leaves the rest of the run as trivia. We take the last space
/// of the run, so that it reads the same as the formatter's one space where it can,
/// and so that where the formatter breaks the line there, its mark is next to the
/// selector after it and not at the start of the indentation. In a run of line breaks or tabs alone it is the first byte, which
/// the walk takes for the formatter's space (see `Plugin::blank_tokens_match`).
fn space(text: &str, start: usize) -> Range<usize> {
    let run = &text[start..];
    let run = &run[..run.len() - run.trim_start().len()];
    let at = start + run.rfind(' ').unwrap_or(0);
    at..at + 1
}

/// The comments, and the code that the parser passed over after a syntax error.
fn add_trivia(trivia: &SyntaxTrivia<CssLanguage>, tokens: &mut Tokens) {
    for piece in trivia.pieces() {
        let range = bytes(piece.text_range());
        if piece.is_comments() {
            let end = range.start + piece.text().trim_end().len();
            tokens.push((range.start..end, Kind::Comment));
        } else if piece.is_skipped() && !range.is_empty() {
            tokens.push((range, Kind::Punctuation));
        }
    }
}

fn kind(token: &CssSyntaxToken) -> Kind {
    use CssSyntaxKind as K;
    match token.kind() {
        K::CSS_NUMBER_LITERAL => Kind::Number,
        K::CSS_STRING_LITERAL => Kind::String,
        K::L_PAREN | K::L_BRACK | K::L_CURLY => Kind::Open,
        K::R_PAREN | K::R_BRACK | K::R_CURLY => Kind::Close,
        K::COMMA => Kind::Comma,
        kind if kind.is_contextual_keyword() => Kind::Keyword,
        // Names, units, hex colours and the raw text of `url(a.png)`.
        K::IDENT
        | K::CSS_DASHED_IDENTIFIER
        | K::CSS_CUSTOM_IDENTIFIER
        | K::CSS_URL_VALUE_RAW_LITERAL
        | K::CSS_COLOR_LITERAL
        | K::CSS_DIMENSION_VALUE
        | K::CSS_PERCENTAGE_VALUE
        | K::CSS_UNICODE_CODEPOINT_LITERAL
        | K::CSS_UNICODE_RANGE_WILDCARD_LITERAL => Kind::Name,
        _ => Kind::Punctuation,
    }
}
