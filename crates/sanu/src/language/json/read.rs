//! Reads JSON by RFC 8259 and nothing more: no comments, no trailing commas.

use crate::language::{Problem, Refusal};
use crate::source::{Kind, Source};
use std::ops::Range;

/// The tokens of a text, with or without a syntax error. A string ends at its
/// closing quote or at the end of its line.
pub fn tokens(text: &str) -> Vec<(Range<usize>, Kind)> {
    let bytes = text.as_bytes();
    let mut found = vec![];
    let mut at = 0;
    while at < bytes.len() {
        let start = at;
        let next = bytes.get(at + 1).copied();
        let kind = match bytes[at] {
            b' ' | b'\t' | b'\n' | b'\r' => {
                at += 1;
                continue;
            }
            b'{' | b'[' => Kind::Open,
            b'}' | b']' => Kind::Close,
            b',' => Kind::Comma,
            b':' => Kind::Punctuation,
            b'"' => {
                at = string_end(bytes, at);
                found.push((start..at, Kind::String));
                continue;
            }
            b'/' if matches!(next, Some(b'/' | b'*')) => {
                at = comment_end(text, at);
                found.push((start..at, Kind::Comment));
                continue;
            }
            byte if starts_number(byte) => {
                at += run(&bytes[at..], in_number);
                found.push((start..at, Kind::Number));
                continue;
            }
            byte if is_word_byte(byte) => {
                at += run(&bytes[at..], is_word_byte);
                let kind = match &text[start..at] {
                    "true" | "false" | "null" => Kind::Keyword,
                    _ => Kind::Name,
                };
                found.push((start..at, kind));
                continue;
            }
            _ => Kind::Punctuation,
        };
        at += text[at..].chars().next().map_or(1, char::len_utf8);
        found.push((start..at, kind));
    }
    found
}

fn starts_number(byte: u8) -> bool {
    matches!(byte, b'0'..=b'9' | b'-' | b'+' | b'.')
}

/// Letters and digits after a number, as in `1e5` or `0x1f`, belong to it.
fn in_number(byte: u8) -> bool {
    starts_number(byte) || is_word_byte(byte)
}

fn is_word_byte(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || byte == b'_'
}

fn run(bytes: &[u8], is_part: fn(u8) -> bool) -> usize {
    bytes.iter().take_while(|byte| is_part(**byte)).count()
}

fn string_end(bytes: &[u8], start: usize) -> usize {
    let mut at = start + 1;
    while at < bytes.len() {
        match bytes[at] {
            b'"' => return at + 1,
            b'\n' => return at,
            b'\\' if bytes.get(at + 1).is_some_and(|byte| *byte != b'\n') => at += 2,
            _ => at += 1,
        }
    }
    bytes.len()
}

fn comment_end(text: &str, start: usize) -> usize {
    let rest = &text[start..];
    let end = if rest.starts_with("//") {
        rest.find('\n')
    } else {
        rest[2..].find("*/").map(|at| at + 4)
    };
    start + end.unwrap_or(rest.len())
}

/// A value as tokens: one token, or a container with its members.
#[derive(Debug)]
pub enum Value {
    Scalar(usize),
    Container {
        open: usize,
        members: Vec<Member>,
        close: usize,
    },
}

/// A member of an object or an element of an array.
#[derive(Debug)]
pub struct Member {
    /// The token of the name. The colon is the token after it.
    pub key: Option<usize>,
    pub value: Value,
    pub comma: Option<usize>,
}

/// The one value of a text, or the first syntax error.
pub fn parse(source: &Source) -> Result<Value, Refusal> {
    let mut parser = Parser { source, next: 0 };
    if source.tokens.is_empty() {
        return Err(syntax("the text is empty", 1));
    }
    let value = parser.value()?;
    match parser.peek() {
        None => Ok(value),
        Some(token) => Err(parser.error_at(token, "more after the value")),
    }
}

fn syntax(detail: &str, line: usize) -> Refusal {
    Refusal {
        problem: Problem::Syntax,
        detail: detail.to_string(),
        from_line: Some(line),
        to_line: None,
    }
}

struct Parser<'a> {
    source: &'a Source,
    next: usize,
}

impl Parser<'_> {
    fn peek(&self) -> Option<usize> {
        (self.next < self.source.tokens.len()).then_some(self.next)
    }

    fn text(&self, token: usize) -> &str {
        self.source.token_text(token)
    }

    fn error_at(&self, token: usize, detail: &str) -> Refusal {
        let start = self.source.tokens[token].range.start;
        syntax(detail, self.source.line_at(start))
    }

    /// The next token, which must be there. A comment never is.
    fn take(&mut self) -> Result<usize, Refusal> {
        let Some(token) = self.peek() else {
            let last = self.source.tokens.len() - 1;
            return Err(self.error_at(last, "the text ends inside a value"));
        };
        if self.source.tokens[token].kind == Kind::Comment {
            return Err(self.error_at(token, "JSON has no comments"));
        }
        self.next += 1;
        Ok(token)
    }

    fn value(&mut self) -> Result<Value, Refusal> {
        let token = self.take()?;
        let detail = match self.source.tokens[token].kind {
            Kind::Open if self.text(token) == "{" => return self.container(token, "}", true),
            Kind::Open => return self.container(token, "]", false),
            Kind::String => check_string(self.text(token)).err(),
            Kind::Number => (!is_number(self.text(token))).then_some("a bad number"),
            Kind::Keyword => None,
            Kind::Name => Some("a bad literal"),
            _ => Some("a value is missing"),
        };
        match detail {
            None => Ok(Value::Scalar(token)),
            Some(detail) => Err(self.error_at(token, detail)),
        }
    }

    fn container(&mut self, open: usize, close: &str, is_object: bool) -> Result<Value, Refusal> {
        let mut members = vec![];
        loop {
            if self.peek().is_some_and(|token| self.text(token) == close) {
                if let Some(comma) = members.last().and_then(|member: &Member| member.comma) {
                    return Err(self.error_at(comma, "a comma before the closing bracket"));
                }
                let close = self.take()?;
                return Ok(Value::Container {
                    open,
                    members,
                    close,
                });
            }
            if members.last().is_some_and(|member| member.comma.is_none()) {
                let token = self.take()?;
                return Err(self.error_at(token, "a comma or closing bracket is missing"));
            }
            let key = if is_object { Some(self.key()?) } else { None };
            let value = self.value()?;
            let comma = self.peek().filter(|token| self.text(*token) == ",");
            self.next += usize::from(comma.is_some());
            members.push(Member { key, value, comma });
        }
    }

    /// A name and its colon.
    fn key(&mut self) -> Result<usize, Refusal> {
        let key = self.take()?;
        if self.source.tokens[key].kind != Kind::String {
            return Err(self.error_at(key, "a name must be a string"));
        }
        if let Err(detail) = check_string(self.text(key)) {
            return Err(self.error_at(key, detail));
        }
        let colon = self.take()?;
        if self.text(colon) != ":" {
            return Err(self.error_at(colon, "a colon is missing after the name"));
        }
        Ok(key)
    }
}

fn check_string(string: &str) -> Result<(), &'static str> {
    let mut chars = string[1..].chars();
    while let Some(char) = chars.next() {
        match char {
            '"' if chars.as_str().is_empty() => return Ok(()),
            '"' => return Err("a quote inside a string"),
            '\\' => match chars.next() {
                Some('"' | '\\' | '/' | 'b' | 'f' | 'n' | 'r' | 't') => {}
                Some('u') => {
                    let digits = chars.by_ref().take(4);
                    if digits.filter(char::is_ascii_hexdigit).count() != 4 {
                        return Err("a bad escape");
                    }
                }
                _ => return Err("a bad escape"),
            },
            '\0'..='\u{1f}' => return Err("a control character in a string"),
            _ => {}
        }
    }
    Err("a string without its closing quote")
}

/// `-? (0 | [1-9][0-9]*) (. [0-9]+)? ([eE] [+-]? [0-9]+)?`
fn is_number(number: &str) -> bool {
    let rest = number.strip_prefix('-').unwrap_or(number);
    let digits = |text: &str| text.bytes().take_while(u8::is_ascii_digit).count();
    let whole = digits(rest);
    if whole == 0 || whole > 1 && rest.starts_with('0') {
        return false;
    }
    let mut rest = &rest[whole..];
    if let Some(fraction) = rest.strip_prefix('.') {
        let count = digits(fraction);
        if count == 0 {
            return false;
        }
        rest = &fraction[count..];
    }
    if let Some(exponent) = rest.strip_prefix(['e', 'E']) {
        let exponent = exponent.strip_prefix(['+', '-']).unwrap_or(exponent);
        let count = digits(exponent);
        if count == 0 {
            return false;
        }
        rest = &exponent[count..];
    }
    rest.is_empty()
}
