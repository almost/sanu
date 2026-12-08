use super::lists::{differences, same_parts};
use super::pairing::Pairing;
use super::tokens::align;
use super::{GaveUp, Matcher, Matches};
use crate::language::{Language, MatcherKind};
use crate::source::{Kind, Source};
use difftastic_matching::{Fallback, Options, Place, WholeStatus, WholeToken, match_whole_tokens};
use std::collections::{HashMap, HashSet};
use std::ops::Range;

pub struct Difftastic {
    pub language: Language,
    pub limits: Limits,
}

/// When difftastic gives up. None of these is a time, so the same texts always
/// give the same answer. With the defaults, the slowest texts we could write take
/// about a second in release mode.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Limits {
    /// The most bytes in either text. To read two texts of the default length and
    /// find what they share takes about half a second before the search starts.
    pub bytes: usize,
    /// The most steps in the search for the best match, for the whole file. A
    /// million take 0.3 to 0.5 seconds.
    pub steps: usize,
    /// The most levels in either syntax tree. Difftastic goes one call deeper for
    /// each, and an overflow of the stack would end the process. In a debug build,
    /// 800 fit in the 2 MB that Rust gives a thread and 1000 do not.
    pub depth: usize,
}

impl Default for Limits {
    fn default() -> Limits {
        Limits {
            bytes: 500_000,
            steps: 1_000_000,
            depth: 500,
        }
    }
}

impl Matcher for Difftastic {
    fn compare(&self, old: &Source, new: &Source) -> Result<Matches, GaveUp> {
        let mut pairing = Pairing::new(old, new);
        if old.text == new.text {
            for token in 0..old.tokens.len() {
                pairing.pair(token, token);
            }
            return Ok(pairing.finish());
        }
        let (old_tokens, new_tokens) = self.ask(old, new)?;
        let old_side = Side::new(old, old_tokens, new);
        let new_side = Side::new(new, new_tokens, old);
        for (a, b) in partners(&old_side, &new_side) {
            pair(&mut pairing, a, b);
        }
        pairing.keep_order();
        pairing.match_brackets_in_pairs();
        pairing.pair_commas(&old_side.is_new, &new_side.is_new);
        pair_lone_spaces(&mut pairing, &old_side.covered, &new_side.covered);
        pair_jsx_words(&mut pairing);
        Ok(pairing.finish())
    }
}

impl Difftastic {
    fn ask(
        &self,
        old: &Source,
        new: &Source,
    ) -> Result<(Vec<WholeToken>, Vec<WholeToken>), GaveUp> {
        let MatcherKind::Grammar(language) = self.language.entry().matcher else {
            return Err(GaveUp::NoGrammar);
        };
        let options = Options {
            byte_limit: self.limits.bytes,
            graph_limit: usize::MAX,
            total_limit: self.limits.steps,
            depth_limit: self.limits.depth,
            ..Options::default()
        };
        match_whole_tokens(language, &old.text, &new.text, &options).map_err(
            |reason| match reason {
                Fallback::TooLarge { bytes } => GaveUp::TooLong { bytes },
                Fallback::ParseErrors { count, .. } => GaveUp::SyntaxErrors { count },
                Fallback::TooDeep => GaveUp::TooDeep,
                Fallback::GraphLimit | Fallback::TotalLimit => GaveUp::TooManySteps,
                Fallback::PlainText | Fallback::UnsupportedLanguage(_) => GaveUp::NoGrammar,
            },
        )
    }
}

/// A text in JSX is one token to difftastic, so it has no match when a word in it
/// changed. Pairs the other words, when half or more are the same and the text has
/// the same code before or after it.
fn pair_jsx_words(pairing: &mut Pairing) {
    let text_from = |source: &Source, pairs: &[Option<usize>], start: usize| {
        let is_word = |token: &usize| {
            let kind = source.tokens.get(*token).map(|token| token.kind);
            kind == Some(Kind::JsxText) && pairs[*token].is_none()
        };
        start..start + (start..).take_while(is_word).count()
    };
    let mut token = 0;
    while token < pairing.old.tokens.len() {
        let old = text_from(pairing.old, &pairing.old_pairs, token);
        token = old.end + 1;
        if old.is_empty() || old.start == 0 {
            continue;
        }
        let before = pairing.old_pairs[old.start - 1].map(|before| before + 1);
        let after = pairing.old_pairs.get(old.end).copied().flatten();
        let after = after.map(|after| {
            let tokens = pairing.new.tokens[..after].iter().rev();
            let words = tokens.zip(pairing.new_pairs[..after].iter().rev());
            let words = words.take_while(|(it, pair)| it.kind == Kind::JsxText && pair.is_none());
            after - words.count()
        });
        for start in [before, after].into_iter().flatten() {
            let new = text_from(pairing.new, &pairing.new_pairs, start);
            let (a, b) = (
                &pairing.keys.old[old.clone()],
                &pairing.keys.new[new.clone()],
            );
            let differences = differences(a, b);
            let shared = same_parts(&differences, a.len(), b.len());
            let shared: usize = shared.map(|(part, _)| part.len()).sum();
            if shared > 0 && shared * 4 >= a.len() + b.len() {
                align(pairing, old, new);
                break;
            }
        }
    }
}

/// The descendant combinator of CSS, `.a .b`, is a space token of ours that no
/// token of difftastic covers, so it has no say in it. So are signs a grammar
/// hides, such as the dots of a Kotlin import. Pairs such a token when the code
/// on one side of it pairs with the code on the same side of the same sign on
/// the other, so only a sign that came, went or changed keeps its mark.
fn pair_lone_spaces(pairing: &mut Pairing, old_covered: &[bool], new_covered: &[bool]) {
    let is_lone = |source: &Source, covered: &[bool], token: usize| {
        !covered[token] && source.tokens[token].kind == Kind::Punctuation
    };
    for old in 0..pairing.old.tokens.len() {
        if !is_lone(pairing.old, old_covered, old) {
            continue;
        }
        let before = old
            .checked_sub(1)
            .and_then(|before| pairing.old_pairs[before]);
        let after = pairing.old_pairs.get(old + 1).copied().flatten();
        let tries = [
            before.map(|new| new + 1),
            after.and_then(|new| new.checked_sub(1)),
        ];
        let found = tries.into_iter().flatten().find(|&new| {
            new < pairing.new.tokens.len()
                && is_lone(pairing.new, new_covered, new)
                && pairing.new.token_text(new) == pairing.old.token_text(old)
        });
        if let Some(new) = found {
            pairing.pair(old, new);
        }
    }
}

/// What difftastic says of one text, in terms of our tokens.
struct Side {
    tokens: Vec<Theirs>,
    /// Where each of `tokens` is, by its bytes.
    by_bytes: HashMap<Range<usize>, usize>,
    /// Of our tokens, those that it says are only on this side. It says nothing
    /// of some commas.
    is_new: Vec<bool>,
    /// Of our tokens, those that one of its tokens covers.
    covered: Vec<bool>,
}

struct Theirs {
    /// Our tokens that it covers, whole or in part.
    ours: Range<usize>,
    /// The bytes of its partner on the other side.
    partner: Option<Range<usize>>,
}

impl Side {
    fn new(source: &Source, tokens: Vec<WholeToken>, other: &Source) -> Side {
        let mut side = Side {
            tokens: Vec::with_capacity(tokens.len()),
            by_bytes: HashMap::with_capacity(tokens.len()),
            is_new: vec![false; source.tokens.len()],
            covered: vec![false; source.tokens.len()],
        };
        for token in tokens {
            let range = bytes(source, token.place);
            let all = &source.tokens;
            let first = all.partition_point(|ours| ours.range.end <= range.start);
            let end = all.partition_point(|ours| ours.range.start < range.end);
            let ours = first..end.max(first);
            let partner = match token.status {
                WholeStatus::Unchanged(place) | WholeStatus::Replaced(place) => {
                    Some(bytes(other, place))
                }
                WholeStatus::New => None,
            };
            side.is_new[ours.clone()].fill(partner.is_none());
            side.covered[ours.clone()].fill(true);
            side.by_bytes.insert(range, side.tokens.len());
            side.tokens.push(Theirs { ours, partner });
        }
        side
    }

    /// Our tokens that their token covers. None when it is only on this side.
    fn matched(&self, bytes: &Range<usize>) -> Option<Range<usize>> {
        let token = &self.tokens[*self.by_bytes.get(bytes)?];
        token.partner.as_ref().map(|_| token.ours.clone())
    }
}

fn bytes(source: &Source, place: Place) -> Range<usize> {
    let at = |line: u32, column: u32| {
        // A newline at the very end starts no line of ours.
        let start = source.line_starts.get(line as usize);
        let start = start.copied().unwrap_or(source.text.len());
        (start + column as usize).min(source.text.len())
    };
    at(place.first_line, place.start)..at(place.last_line, place.end)
}

/// Our tokens that belong together by what difftastic says. Both sides have a
/// say, as they can name different partners (see `match_whole_tokens`).
fn partners(old: &Side, new: &Side) -> Vec<(Range<usize>, Range<usize>)> {
    let mut found = vec![];
    for token in &old.tokens {
        let partner = token.partner.as_ref().and_then(|bytes| new.matched(bytes));
        found.extend(partner.map(|partner| (token.ours.clone(), partner)));
    }
    for token in &new.tokens {
        let partner = token.partner.as_ref().and_then(|bytes| old.matched(bytes));
        found.extend(partner.map(|partner| (partner, token.ours.clone())));
    }
    let mut seen = HashSet::new();
    found.retain(|pair| seen.insert(pair.clone()));
    found
}

/// Pairs the tokens on both sides that are the same. Where their token is several
/// of ours, such as an f-string, some can differ, so we compare those ourselves.
fn pair(pairing: &mut Pairing, old: Range<usize>, new: Range<usize>) {
    if pairing.keys.old[old.clone()] == pairing.keys.new[new.clone()] {
        for (a, b) in old.zip(new) {
            pairing.pair(a, b);
        }
    } else if old.len() == 1 && new.len() == 1 {
        pairing.pair_words(old.start, new.start);
    } else {
        align(pairing, old, new);
    }
}
