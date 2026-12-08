use sanu::diff::{AsWritten, Diff, Options, Pair, Present, TextSide, diff, lay_out_ahead};
use sanu::language::{Language, Problem};
use sanu::matcher::MatchedBy;
use std::panic::catch_unwind;

/// The two texts, or why there are none to show, such as a binary file.
pub enum Content {
    Texts {
        old: String,
        new: String,
    },
    /// One line on why there are no rows.
    NotShown(String),
}

pub enum Answer {
    Diff {
        diff: Diff,
        /// None for a file that we show as written in any case.
        language: Option<Language>,
        /// The formatter or the matcher crashed, so we did without them.
        crashed: bool,
        same: Same,
    },
    NotShown(String),
}

/// How much alike the two files are.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Same {
    Bytes,
    AllButLineEndings,
    No,
}

/// Both texts, for a choice of width.
pub struct Texts<'a> {
    pub old: &'a str,
    pub new: &'a str,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Formats {
    Yes,
    /// We tried, and it ended the process.
    No,
}

impl Answer {
    /// Calls `width` only when there are two texts to lay out.
    pub fn new(
        content: &Content,
        language: Option<Language>,
        present: Present,
        formats: Formats,
        width: impl FnOnce(&Texts) -> u16,
    ) -> Answer {
        match content {
            Content::Texts { old, new } => {
                Answer::of_texts(old, new, language, present, formats, width)
            }
            Content::NotShown(why) => Answer::NotShown(why.clone()),
        }
    }

    pub fn of_texts(
        old: &str,
        new: &str,
        language: Option<Language>,
        present: Present,
        formats: Formats,
        width: impl FnOnce(&Texts) -> u16,
    ) -> Answer {
        let width = width(&Texts { old, new });
        let made = match formats {
            Formats::Yes => catch_unwind(|| {
                let options = Options {
                    present,
                    ..Options::default()
                };
                lay_out_ahead(old, new, language, options, &[width]);
                Pair::new(old, new, language, options).at(width)
            })
            .ok(),
            Formats::No => None,
        };
        let crashed = made.is_none();
        Answer::Diff {
            diff: made.unwrap_or_else(|| as_written(old, new, width)),
            language,
            crashed,
            same: Same::of(old, new),
        }
    }
}

/// What we show when the formatter or the matcher crashed.
pub fn as_written(old: &str, new: &str, width: u16) -> Diff {
    diff(old, new, None, width)
}

impl Same {
    pub fn of(old: &str, new: &str) -> Same {
        match old == new {
            true => Same::Bytes,
            false if old.replace("\r\n", "\n") == new.replace("\r\n", "\n") => {
                Same::AllButLineEndings
            }
            false => Same::No,
        }
    }
}

pub fn why_as_written(as_written: &AsWritten, crashed: bool) -> String {
    let why = &as_written.reason;
    if crashed {
        return "the formatter or the matcher crashed".to_string();
    }
    if why.problem == Problem::NoPlugin {
        return why.to_string();
    }
    // Some of the formatters' own messages have several lines.
    let why: Vec<String> = why
        .to_string()
        .split_whitespace()
        .map(String::from)
        .collect();
    format!("{}, {}", side(as_written.side), why.join(" "))
}

fn side(side: TextSide) -> &'static str {
    match side {
        TextSide::Old => "old side",
        TextSide::New => "new side",
    }
}

/// Why difftastic did not do the matching, when it should have.
pub fn why_plain_tokens(diff: &Diff) -> Option<String> {
    match diff.matched_by? {
        MatchedBy::PlainTokens(why) => Some(why.to_string()),
        MatchedBy::Difftastic | MatchedBy::Tokens | MatchedBy::Words => None,
    }
}
