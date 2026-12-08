use super::{Extra, bytes, jsx};
use crate::source::Kind;
use biome_js_syntax::{JsSyntaxKind, JsSyntaxNode, JsSyntaxToken, JsSyntaxTrivia};
use biome_rowan::Direction;
use std::ops::Range;

type Tokens = Vec<(Range<usize>, Kind)>;

pub fn of(root: &JsSyntaxNode, allowed: &[Extra]) -> Tokens {
    let mut tokens = vec![];
    for token in root.descendants_tokens(Direction::Next) {
        add_trivia(&token.leading_trivia(), &mut tokens);
        let range = bytes(token.text_trimmed_range());
        match token.kind() {
            JsSyntaxKind::UNICODE_BOM => {}
            JsSyntaxKind::JSX_TEXT_LITERAL => {
                tokens.extend(
                    jsx::parts(&token)
                        .into_iter()
                        .filter_map(|part| match part {
                            jsx::Part::Word(range) => Some((range, Kind::JsxText)),
                            _ => None,
                        }),
                );
            }
            _ if range.is_empty() => {}
            _ => match jsx_space(&token) {
                // One token for all of `{" "}`, as it comes and goes as a whole.
                Some(space) if space.start == range.start => tokens.push((space, Kind::JsxSpace)),
                Some(_) => {}
                None => tokens.push((range, kind(&token, allowed))),
            },
        }
        add_trivia(&token.trailing_trivia(), &mut tokens);
    }
    tokens
}

/// The comments, and the code that the parser passed over after a syntax error.
fn add_trivia(trivia: &JsSyntaxTrivia, tokens: &mut Tokens) {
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

/// The whole of the `{" "}` that holds this token.
fn jsx_space(token: &JsSyntaxToken) -> Option<Range<usize>> {
    use JsSyntaxKind as K;
    if !matches!(token.kind(), K::L_CURLY | K::R_CURLY | K::JS_STRING_LITERAL) {
        return None;
    }
    let holder = token.ancestors().take(2).find(jsx::is_space)?;
    Some(bytes(holder.text_trimmed_range()))
}

fn kind(token: &JsSyntaxToken, allowed: &[Extra]) -> Kind {
    use JsSyntaxKind as K;
    let parent = || token.parent().map(|parent| parent.kind());
    match token.kind() {
        K::IDENT | K::JS_STRING_LITERAL if is_property(token, allowed) => Kind::Property,
        K::IDENT | K::JSX_IDENT => Kind::Name,
        K::JS_NUMBER_LITERAL | K::JS_BIGINT_LITERAL => Kind::Number,
        K::JS_STRING_LITERAL | K::JSX_STRING_LITERAL => Kind::String,
        K::JS_REGEX_LITERAL => Kind::Regex,
        K::TEMPLATE_CHUNK => Kind::StringText,
        K::BACKTICK if token.next_sibling_or_token().is_some() => Kind::StringStart,
        K::BACKTICK => Kind::StringEnd,
        K::JS_SHEBANG => Kind::Comment,
        K::L_PAREN | K::L_BRACK | K::L_CURLY | K::DOLLAR_CURLY => Kind::Open,
        K::R_PAREN | K::R_BRACK | K::R_CURLY => Kind::Close,
        K::L_ANGLE if parent().is_some_and(has_angle_brackets) => Kind::Open,
        K::R_ANGLE if parent().is_some_and(has_angle_brackets) => Kind::Close,
        K::COMMA => Kind::Comma,
        kind if kind.is_keyword() => Kind::Keyword,
        _ => Kind::Punctuation,
    }
}

/// Whether the formatter may put quotes round this name, or take them off.
fn is_property(token: &JsSyntaxToken, allowed: &[Extra]) -> bool {
    token.parent().is_some_and(|parent| match parent.kind() {
        JsSyntaxKind::JS_LITERAL_MEMBER_NAME | JsSyntaxKind::TS_LITERAL_ENUM_MEMBER_NAME => true,
        // The name in `with { type: "json" }`, but not the value.
        JsSyntaxKind::JS_IMPORT_ASSERTION_ENTRY => {
            token.index() == 0 && allowed.contains(&Extra::ImportQuotes)
        }
        _ => false,
    })
}

fn has_angle_brackets(kind: JsSyntaxKind) -> bool {
    use JsSyntaxKind as K;
    matches!(
        kind,
        K::TS_TYPE_ARGUMENTS
            | K::TS_TYPE_PARAMETERS
            | K::TS_TYPE_ASSERTION_EXPRESSION
            | K::TS_TYPE_ASSERTION_ASSIGNMENT
            | K::JSX_OPENING_ELEMENT
            | K::JSX_CLOSING_ELEMENT
            | K::JSX_SELF_CLOSING_ELEMENT
            | K::JSX_OPENING_FRAGMENT
            | K::JSX_CLOSING_FRAGMENT
    )
}
