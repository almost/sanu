//! Says which tokens of two texts are the same. It knows nothing of layout.

mod difftastic;
mod keys;
mod lists;
mod pairing;
mod plain;
mod tokens;
mod units;
mod words;

use crate::language::{Entry, Language, MatcherKind};
use crate::moves::Move;
use crate::source::{Kind, Source};
pub use difftastic::{Difftastic, Limits};
pub(crate) use keys::Keys;
pub use plain::PlainTokens;
pub(crate) use plain::{MOST_STEPS as STEPS_TO_PAIR_UNITS, compare_within as compare_plainly};
use std::fmt;
use std::ops::Range;
pub(crate) use tokens::starts_line;
pub(crate) use units::innermost_blocks;
/// Compares two strings or comments word by word.
pub use words::{Changes, changes as changed_words};

pub trait Matcher {
    /// The same texts always give the same answer.
    fn compare(&self, old: &Source, new: &Source) -> Result<Matches, GaveUp>;
}

/// What became of each token of both texts.
///
/// Every match has its other end: when an old token is the same as new token 5,
/// new token 5 is the same as that old one. Nothing here says that matches are
/// in order, though both matchers give them in order. Those of moved code are not.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Matches {
    pub old: Vec<Match>,
    pub new: Vec<Match>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Match {
    /// The same as this token on the other side. Only the indentation of a
    /// docstring, or of a comment with a `*` on each line, may differ.
    Same(usize),
    /// Only on this side.
    Changed,
    /// A string or comment that still shares words with this token on the other side.
    Partly {
        other: usize,
        /// What is only on this side, in bytes into `Source::text`. Empty when
        /// the change is all on the other side.
        changed: Vec<Range<usize>>,
    },
}

/// Why a matcher has no answer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GaveUp {
    /// The longer text has this many bytes.
    TooLong {
        bytes: usize,
    },
    /// Difftastic's own parser found this many errors in the two texts.
    SyntaxErrors {
        count: usize,
    },
    TooDeep,
    TooManySteps,
    /// Difftastic has no grammar for the language, or the table names none.
    NoGrammar,
    /// Our own reader found a syntax error that the difftastic grammar accepts.
    ReaderSyntaxError,
}

impl fmt::Display for GaveUp {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            GaveUp::TooLong { bytes } => write!(f, "the file is too long ({bytes} bytes)"),
            GaveUp::SyntaxErrors { count } => write!(f, "difftastic found {count} syntax errors"),
            GaveUp::TooDeep => f.write_str("the code is nested too deeply"),
            GaveUp::TooManySteps => f.write_str("the search took too many steps"),
            GaveUp::NoGrammar => f.write_str("difftastic has no grammar for this language"),
            GaveUp::ReaderSyntaxError => {
                f.write_str("the reader found a syntax error that difftastic's grammar accepts")
            }
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Matched {
    pub matches: Matches,
    pub by: MatchedBy,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MatchedBy {
    Difftastic,
    /// The plain token diff, and why difftastic gave up.
    PlainTokens(GaveUp),
    /// The plain token diff of a language whose table row says `Tokens`.
    Tokens,
    /// The plain token diff of a file that has no plug-in, or of a language whose
    /// table row says `Words`, by its lines and words.
    Words,
}

/// Compares two texts the way the language's table row says. A grammar tries
/// difftastic, and hands over to the plain token diff when it gives up.
pub fn match_sources(language: Language, limits: Limits, old: &Source, new: &Source) -> Matched {
    match_entry(language.entry(), limits, old, new)
}

/// The plain token diff of two texts shown as written because our reader found a
/// syntax error, for a language whose grammar reads such errors differently.
pub fn match_syntax_error(old: &Source, new: &Source) -> Matched {
    Matched {
        matches: plain::compare_unmated(old, new),
        by: MatchedBy::PlainTokens(GaveUp::ReaderSyntaxError),
    }
}

/// `match_sources` for one row of the table, which a test may make up.
pub fn match_entry(entry: &Entry, limits: Limits, old: &Source, new: &Source) -> Matched {
    match entry.matcher {
        MatcherKind::Grammar(_) => match (Difftastic {
            language: entry.language,
            limits,
        })
        .compare(old, new)
        {
            Ok(matches) => Matched {
                matches,
                by: MatchedBy::Difftastic,
            },
            Err(reason) => Matched {
                matches: plain::compare(old, new),
                by: MatchedBy::PlainTokens(reason),
            },
        },
        MatcherKind::Tokens => Matched {
            matches: plain::compare(old, new),
            by: MatchedBy::Tokens,
        },
        MatcherKind::Words => match_words(old, new),
    }
}

/// Compares two files that have no plug-in.
pub fn match_words(old: &Source, new: &Source) -> Matched {
    let mut matches = plain::compare(old, new);
    plain::join_over_spaces(old, new, &mut matches);
    Matched {
        matches,
        by: MatchedBy::Words,
    }
}

impl Matches {
    /// Checks what must be true of every answer, and gives the first thing that
    /// is not: matches have two ends, the two ends hold the same once the changes
    /// are out, they are in order, and brackets match in pairs.
    ///
    /// It shares no code with the matchers, so tests and comparison tools can rely on it.
    pub fn check(&self, old: &Source, new: &Source) -> Result<(), String> {
        self.check_with_moves(old, new, &[])
    }

    /// The same when some code moved: the matches of each move are in order and stay
    /// inside it, and all others are in order too.
    pub fn check_with_moves(
        &self,
        old: &Source,
        new: &Source,
        moves: &[Move],
    ) -> Result<(), String> {
        check_side(old, &self.old, new, &self.new)?;
        check_side(new, &self.new, old, &self.old)?;
        // The move of each token, or one past the last for the others.
        let mut groups = vec![vec![]; moves.len() + 1];
        let holder = |token: usize, side: fn(&Move) -> &Range<usize>| {
            let mut holders = moves.iter().enumerate();
            let holder = holders.find(|(_, it)| side(it).contains(&token));
            holder.map_or(moves.len(), |(index, _)| index)
        };
        for (token, found) in self.old.iter().enumerate() {
            let Some(other) = found.other() else { continue };
            let group = holder(token, |it| &it.old);
            if group != holder(other, |it| &it.new) {
                return Err(format!("token {token} matches across the end of a move"));
            }
            groups[group].push(other);
        }
        match groups.iter().all(|it| it.is_sorted_by(|a, b| a < b)) {
            true => Ok(()),
            false => Err("the matches are out of order".to_string()),
        }
    }
}

impl Match {
    pub fn other(&self) -> Option<usize> {
        match self {
            Match::Same(other) | Match::Partly { other, .. } => Some(*other),
            Match::Changed => None,
        }
    }
}

fn check_side(
    source: &Source,
    matches: &[Match],
    other_source: &Source,
    other_matches: &[Match],
) -> Result<(), String> {
    if matches.len() != source.tokens.len() {
        return Err("a token has no entry".to_string());
    }
    for (index, found) in matches.iter().enumerate() {
        let token = &source.tokens[index];
        let wrong = |problem: &str| {
            let line = source.line_at(token.range.start);
            let text = source.token_text(index);
            Err(format!("{text:?} at line {line} {problem}"))
        };
        let Some(other) = found.other() else { continue };
        let Some(back) = other_matches.get(other) else {
            return wrong("matches a token that is not there");
        };
        let (left, other_left) = match (found, back) {
            (Match::Same(_), Match::Same(back)) if *back == index => (
                source.token_text(index).to_string(),
                other_source.token_text(other).to_string(),
            ),
            (
                Match::Partly { changed, .. },
                Match::Partly {
                    other: back,
                    changed: others,
                },
            ) if *back == index => {
                if changed.is_empty() && others.is_empty() {
                    return wrong("has no change inside");
                }
                let range = other_source.tokens[other].range.clone();
                let left = without(&source.text, token.range.clone(), changed);
                let other_left = without(&other_source.text, range, others);
                let (Some(left), Some(other_left)) = (left, other_left) else {
                    return wrong("has changes outside it or out of order");
                };
                (left, other_left)
            }
            _ => return wrong("has a match that does not point back"),
        };
        let has_margin = matches!(token.kind, Kind::Docstring | Kind::Comment);
        if left != other_left && !(has_margin && same_lines(&left, &other_left)) {
            return wrong(&format!("matches {other_left:?}"));
        }
        let other_mate = other_source.tokens[other].mate;
        let mate_matches = token.mate.map(|mate| matches[mate].other());
        if mate_matches != other_mate.map(Some) {
            return wrong("matches, but its other bracket does not");
        }
    }
    Ok(())
}

fn without(text: &str, range: Range<usize>, changed: &[Range<usize>]) -> Option<String> {
    let mut left = String::new();
    let mut at = range.start;
    for part in changed {
        if part.start < at || part.is_empty() || part.end > range.end {
            return None;
        }
        left += &text[at..part.start];
        at = part.end;
    }
    left += &text[at..range.end];
    Some(left)
}

fn same_lines(a: &str, b: &str) -> bool {
    let trimmed = |text: &str| text.lines().map(|line| line.trim().to_string()).collect();
    let (a, b): (Vec<String>, Vec<String>) = (trimmed(a), trimmed(b));
    a == b
}
