//! The parts of `{{ }}`, `{% %}` and `{# #}`, and the bodies of `{% comment %}` and
//! `{% verbatim %}`, which Django leaves alone.

use super::scan::{Reader, is_space};
use crate::source::Kind;
use std::ops::Range;

/// Where a Django construct that starts at this byte ends, after its closing signs.
/// As in Django's own lexer, it ends at the first closing signs, and on the same line.
pub fn django_end(text: &str, at: usize) -> Option<usize> {
    let rest = text.get(at..)?;
    let close = match rest.as_bytes().get(..2)? {
        b"{{" => "}}",
        b"{%" => "%}",
        b"{#" => "#}",
        _ => return None,
    };
    let line = &rest[2..rest.find('\n').unwrap_or(rest.len())];
    Some(at + 2 + line.find(close)? + 2)
}

/// Words that Django's `{% if %}` reads as operators.
const OPERATORS: [&str; 5] = ["and", "or", "not", "in", "is"];

impl Reader<'_> {
    /// The construct that starts here and ends at `end`, and the body after it if it
    /// opens a comment or a verbatim block that is closed.
    pub fn django(&mut self, end: usize) {
        let start = self.at;
        let inside = start + 2..end - 2;
        if self.bytes[start + 1] == b'#' {
            self.push(start..start + 2, Kind::Comment);
            self.at = inside.start;
            while self.at < inside.end {
                self.word(Kind::Comment, inside.end);
            }
            self.push(inside.end..end, Kind::Comment);
            self.at = end;
            return;
        }
        self.push(start..start + 2, Kind::Punctuation);
        self.inside(inside.clone());
        self.push(inside.end..end, Kind::Punctuation);
        self.at = end;
        if self.bytes[start + 1] != b'%' {
            return;
        }
        let content = self.text[inside].trim();
        let (closing, kind) = match content.split_whitespace().next() {
            Some("comment") => ("endcomment".to_string(), Kind::Comment),
            Some("verbatim") => (format!("end{content}"), Kind::Text),
            _ => return,
        };
        let Some(close) = self.block_end(&closing) else {
            return;
        };
        while self.at < close.start {
            self.word(kind, close.start);
        }
        self.django(close.end);
    }

    /// The tokens between the signs of `{{ }}` or `{% %}`.
    fn inside(&mut self, range: Range<usize>) {
        let mut at = range.start;
        while at < range.end {
            let rest = &self.text[at..range.end];
            let byte = rest.as_bytes()[0];
            let is_word = |c: char| c.is_alphanumeric() || c == '_';
            let (end, kind) = if is_space(byte) {
                let length = rest.bytes().take_while(|byte| is_space(*byte)).count();
                (at + length, Kind::Space)
            } else if byte == b'"' || byte == b'\'' {
                match string_end(rest) {
                    Some(length) => (at + length, Kind::String),
                    None => (at + 1, Kind::Punctuation),
                }
            } else if rest.starts_with(is_word) {
                let word = &rest[..rest.find(|c| !is_word(c)).unwrap_or(rest.len())];
                let kind = if word.bytes().all(|byte| byte.is_ascii_digit()) {
                    Kind::Number
                } else if OPERATORS.contains(&word) {
                    Kind::Keyword
                } else {
                    Kind::Name
                };
                (at + word.len(), kind)
            } else if ["==", "!=", "<=", ">="]
                .iter()
                .any(|sign| rest.starts_with(sign))
            {
                (at + 2, Kind::Punctuation)
            } else {
                let length = rest.chars().next().map_or(1, char::len_utf8);
                (at + length, Kind::Punctuation)
            };
            self.push(at..end, kind);
            at = end;
        }
    }

    /// The `{% %}` after here whose words are `closing`, stepping over each construct
    /// on the way as Django's lexer does.
    fn block_end(&self, closing: &str) -> Option<Range<usize>> {
        let mut at = self.at;
        while let Some(found) = self.text[at..].find('{') {
            let start = at + found;
            match django_end(self.text, start) {
                Some(end) => {
                    let is_block = self.bytes[start + 1] == b'%';
                    if is_block && self.text[start + 2..end - 2].trim() == closing {
                        return Some(start..end);
                    }
                    at = end;
                }
                None => at = start + 1,
            }
        }
        None
    }
}

/// How long the quoted string at the start of this text is, with its quotes. A
/// backslash escapes the character after it.
fn string_end(text: &str) -> Option<usize> {
    let quote = text.chars().next()?;
    let mut characters = text.char_indices().skip(1);
    while let Some((at, c)) = characters.next() {
        if c == '\\' {
            characters.next();
        } else if c == quote {
            return Some(at + 1);
        }
    }
    None
}
