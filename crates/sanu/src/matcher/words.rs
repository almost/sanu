use super::lists::{Part, differences, same_parts};
use crate::source::{Kind, Source};
use std::ops::Range;

/// The parts of two tokens that only one side has, in bytes into each text.
pub type Changes = (Vec<Range<usize>>, Vec<Range<usize>>);

/// Compares two strings or comments word by word. None when they are not of one
/// kind or share too little to read as one that changed.
pub fn changes(old: &Source, old_token: usize, new: &Source, new_token: usize) -> Option<Changes> {
    let kinds = [old.tokens[old_token].kind, new.tokens[new_token].kind];
    match kinds.map(|kind| {
        if kind == Kind::Docstring {
            Kind::String
        } else {
            kind
        }
    }) {
        [Kind::String, Kind::String]
        | [Kind::StringText, Kind::StringText]
        | [Kind::Comment, Kind::Comment] => {}
        _ => return None,
    }
    let old_words = words(old, old_token);
    let new_words = words(new, new_token);
    let old_texts: Vec<&str> = old_words.iter().map(|word| word.text(old)).collect();
    let new_texts: Vec<&str> = new_words.iter().map(|word| word.text(new)).collect();
    let differences = differences(&old_texts, &new_texts);

    let count = |texts: &[&str]| texts.iter().filter(|text| is_word(text)).count();
    let shared: usize = same_parts(&differences, old_texts.len(), new_texts.len())
        .map(|(part, _)| count(&old_texts[part]))
        .sum();
    // At least half of the words, as difftastic has it.
    if shared == 0 || shared * 4 < count(&old_texts) + count(&new_texts) {
        return None;
    }
    let differences = over_spaces(differences, &old_texts);
    let ranges = |words: &[Word], parts: Vec<Range<usize>>| {
        let parts = parts.into_iter().filter(|part| !part.is_empty());
        parts
            .map(|part| words[part.start].range.start..words[part.end - 1].range.end)
            .collect()
    };
    let (old_parts, new_parts) = differences.into_iter().unzip();
    Some((ranges(&old_words, old_parts), ranges(&new_words, new_parts)))
}

/// Joins two changes with only a space between them, which read as one.
fn over_spaces(differences: Vec<Part>, old_texts: &[&str]) -> Vec<Part> {
    let mut joined: Vec<Part> = vec![];
    for (old, new) in differences {
        if let Some((last_old, last_new)) = joined.last_mut()
            && let between = &old_texts[last_old.end..old.start]
            && between.iter().all(|text| text.trim().is_empty())
        {
            last_old.end = old.end;
            last_new.end = new.end;
        } else {
            joined.push((old, new));
        }
    }
    joined
}

struct Word {
    /// For the end of a line, this goes on over the margin of the next.
    range: Range<usize>,
    ends_line: bool,
}

impl Word {
    fn text<'a>(&self, source: &'a Source) -> &'a str {
        match self.ends_line {
            true => "\n",
            false => &source.text[self.range.clone()],
        }
    }
}

fn is_word(text: &str) -> bool {
    text.starts_with(|c: char| c.is_alphanumeric() || c == '_')
}

/// Runs of letters, runs of spaces, ends of lines, and every other sign alone.
fn words(source: &Source, token: usize) -> Vec<Word> {
    #[derive(PartialEq)]
    enum Sort {
        Letters,
        Spaces,
        Sign,
    }
    let lines = without_margin(source, token);
    let mut words: Vec<Word> = vec![];
    for (index, line) in lines.iter().enumerate() {
        let mut last = Sort::Sign;
        for (at, c) in source.text[line.clone()].char_indices() {
            let start = line.start + at;
            let sort = match c {
                '\n' => Sort::Sign,
                c if c.is_alphanumeric() || c == '_' => Sort::Letters,
                c if c.is_whitespace() => Sort::Spaces,
                _ => Sort::Sign,
            };
            let end = start + c.len_utf8();
            match words.last_mut() {
                Some(word) if at > 0 && sort == last && sort != Sort::Sign => word.range.end = end,
                _ => words.push(Word {
                    range: start..end,
                    ends_line: c == '\n',
                }),
            }
            last = sort;
        }
        if let (Some(word), Some(next)) = (words.last_mut(), lines.get(index + 1)) {
            word.range.end = next.start;
        }
    }
    words
}

/// The token in parts, without the indentation that the formatter chose for it.
/// Each part ends with the end of its line. One part for most tokens.
pub fn without_margin(source: &Source, token: usize) -> Vec<Range<usize>> {
    let range = source.tokens[token].range.clone();
    let text = source.token_text(token);
    let kind = source.tokens[token].kind;
    if !matches!(kind, Kind::Docstring | Kind::Comment) || !text.contains('\n') {
        return vec![range];
    }
    let mut rest = text.split('\n').skip(1);
    // The formatter moves other comments only by their first line.
    if kind == Kind::Comment && !rest.all(|line| line.trim_start().starts_with('*')) {
        return vec![range];
    }
    let indent = |line: &str| line.len() - line.trim_start_matches([' ', '\t']).len();
    let written = text
        .split('\n')
        .skip(1)
        .filter(|line| !line.trim().is_empty());
    let margin = written.map(indent).min().unwrap_or(0);
    let mut start = range.start;
    let mut lines = vec![];
    for (index, line) in text.split('\n').enumerate() {
        let end = (start + line.len() + 1).min(range.end);
        let skip = if index == 0 {
            0
        } else {
            margin.min(indent(line))
        };
        lines.push(start + skip..end);
        start = end;
    }
    lines
}
