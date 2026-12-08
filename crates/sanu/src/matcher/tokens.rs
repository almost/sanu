use super::lists::{differences, same_parts};
use super::pairing::Pairing;
use crate::source::{Kind, Source};
use std::ops::Range;

/// How many of the next strings a changed string may be compared with.
const STRINGS_TO_TRY: usize = 8;

/// Pairs the tokens of one part of each text, and leaves what is outside alone.
pub fn align(pairing: &mut Pairing, old: Range<usize>, new: Range<usize>) {
    let old_lines = lines(pairing.old, old.clone());
    let new_lines = lines(pairing.new, new.clone());
    // Lines that are the same hold the rest in place. The formatter broke them,
    // so a list that is long on both sides has an entry on each.
    let changed = differences(
        &pieces(&pairing.keys.old, &old_lines),
        &pieces(&pairing.keys.new, &new_lines),
    );
    for (a, b) in same_parts(&changed, old_lines.len(), new_lines.len()) {
        for (a, b) in tokens_of(&old_lines, &a).zip(tokens_of(&new_lines, &b)) {
            pairing.pair(a, b);
        }
    }
    for (a, b) in changed {
        align_tokens(
            pairing,
            tokens_of(&old_lines, &a),
            tokens_of(&new_lines, &b),
        );
    }
}

fn align_tokens(pairing: &mut Pairing, old: Range<usize>, new: Range<usize>) {
    let old_keys = &pairing.keys.old[old.clone()];
    let new_keys = &pairing.keys.new[new.clone()];
    let changed = differences(old_keys, new_keys);
    for (a, b) in same_parts(&changed, old.len(), new.len()) {
        for (a, b) in a.zip(b) {
            pairing.pair(old.start + a, new.start + b);
        }
    }
    for (a, b) in changed {
        pair_strings(
            pairing,
            old.start + a.start..old.start + a.end,
            new.start + b.start..new.start + b.end,
        );
    }
}

/// Pairs strings and comments that differ in part, in order.
fn pair_strings(pairing: &mut Pairing, old: Range<usize>, new: Range<usize>) {
    let has_words = |source: &Source, token: usize| {
        matches!(
            source.tokens[token].kind,
            Kind::String | Kind::Docstring | Kind::StringText | Kind::Comment
        )
    };
    let olds: Vec<usize> = old.filter(|token| has_words(pairing.old, *token)).collect();
    let news: Vec<usize> = new.filter(|token| has_words(pairing.new, *token)).collect();
    let mut next = 0;
    for a in olds {
        let tries = news.iter().enumerate().skip(next).take(STRINGS_TO_TRY);
        for (index, b) in tries {
            if pairing.pair_words(a, *b) {
                next = index + 1;
                break;
            }
        }
    }
}

/// Splits some tokens by the lines they start on.
fn lines(source: &Source, tokens: Range<usize>) -> Vec<Range<usize>> {
    split(tokens, |token| starts_line(source, token))
}

/// Whether there is a line ending between this token and the one before, or the
/// one before is a line ending.
pub fn starts_line(source: &Source, token: usize) -> bool {
    let start = source.tokens[token].range.start;
    token == 0
        || source.text[source.tokens[token - 1].range.end..start].contains('\n')
        || source.token_text(token - 1) == "\n"
}

/// Starts a new part at each token that `starts` says yes to.
pub fn split(tokens: Range<usize>, starts: impl Fn(usize) -> bool) -> Vec<Range<usize>> {
    let mut parts: Vec<Range<usize>> = vec![];
    for token in tokens {
        match parts.last_mut() {
            Some(part) if !starts(token) => part.end = token + 1,
            _ => parts.push(token..token + 1),
        }
    }
    parts
}

/// The keys of the tokens in each part.
pub fn pieces<'a>(keys: &'a [u32], parts: &[Range<usize>]) -> Vec<&'a [u32]> {
    parts.iter().map(|part| &keys[part.clone()]).collect()
}

/// The tokens of some parts that follow each other.
pub fn tokens_of(parts: &[Range<usize>], some: &Range<usize>) -> Range<usize> {
    match some.is_empty() {
        true => 0..0,
        false => parts[some.start].start..parts[some.end - 1].end,
    }
}
