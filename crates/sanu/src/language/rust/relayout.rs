//! Which Rust brackets take the new side's line breaks, and which commas mean nothing.
//!
//! Only the arguments of a call and the fields of a struct literal move. The formatter has
//! its own rules for the rest, such as blocks, chains and match arms.

use super::Rust;
use super::syntax::parse;
use crate::relayout::{Brackets, Place, Rules};
use crate::source::{Kind, Source};
use ra_ap_syntax::{SyntaxKind as K, SyntaxNode, TextSize};

impl Rules for Rust {
    fn commas_belong_until(&self, _word: &str) -> Option<&'static str> {
        // The syntax tree says which commas part entries: see `brackets`.
        None
    }

    fn last_comma_is_free(&self, source: &Source, open: usize, _commas: &[usize]) -> bool {
        let Ok(root) = parse(&source.text) else {
            return false;
        };
        let Ok(start) = TextSize::try_from(source.tokens[open].range.start) else {
            return false;
        };
        let list = root
            .token_at_offset(start)
            .right_biased()
            .filter(|token| matches!(token.kind(), K::L_PAREN | K::L_CURLY))
            .and_then(|token| token.parent())
            .filter(|list| {
                list.first_token().map(|token| token.text_range().start()) == Some(start)
            });
        list.is_some_and(|list| takes_last_comma(&list))
    }

    fn can_wrap(&self, _source: &Source, _place: &Place) -> bool {
        // The formatter adds no round brackets to break a line.
        false
    }

    fn brackets(&self, source: &Source) -> Brackets {
        let count = source.tokens.len();
        let mut brackets = Brackets {
            copies: vec![false; count],
            padded: vec![false; count],
            parts: vec![false; count],
        };
        let Ok(root) = parse(&source.text) else {
            return brackets;
        };
        let tokens = root
            .descendants_with_tokens()
            .filter_map(|it| it.into_token());
        for token in tokens {
            let start = usize::from(token.text_range().start());
            let index = source.token_at(start);
            if source
                .tokens
                .get(index)
                .is_none_or(|it| it.range.start != start)
            {
                continue;
            }
            let Some(parent) = token.parent() else {
                continue;
            };
            let opens_parent = parent.first_token().as_ref() == Some(&token);
            match token.kind() {
                // The formatter writes `S { a }` and `use a::{b}`.
                K::L_CURLY => brackets.padded[index] = parent.kind() != K::USE_TREE_LIST,
                // Not those of `|a, b|` or `<A, B>`, which no bracket of their own holds.
                K::COMMA => {
                    brackets.parts[index] = parent.first_token().is_some_and(|first| {
                        matches!(first.kind(), K::L_PAREN | K::L_BRACK | K::L_CURLY)
                    });
                }
                _ => {}
            }
            if opens_parent && matches!(parent.kind(), K::ARG_LIST | K::RECORD_EXPR_FIELD_LIST) {
                // A comment could end up on another side of a sign.
                let close = source.tokens[index].mate.unwrap_or(index);
                let tokens = &source.tokens[index..=close];
                brackets.copies[index] =
                    close > index && tokens.iter().all(|it| it.kind != Kind::Comment);
            }
        }
        brackets
    }
}

/// Whether a list may end with a comma: not when it is empty, nor after `..base`.
fn takes_last_comma(list: &SyntaxNode) -> bool {
    let has_entries = list.children().next().is_some();
    match list.kind() {
        K::ARG_LIST => has_entries,
        K::RECORD_EXPR_FIELD_LIST => {
            let has_base = list.children_with_tokens().any(|it| it.kind() == K::DOT2);
            has_entries && !has_base
        }
        _ => false,
    }
}
