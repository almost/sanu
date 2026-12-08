//! One pass over a template: the tokens, and the start tags with their gaps.

use super::django::django_end;
use super::{Gap, StartTag};
use crate::source::Kind;
use std::ops::Range;

pub struct Scan {
    pub tokens: Vec<(Range<usize>, Kind)>,
    pub tags: Vec<StartTag>,
}

pub fn scan(text: &str) -> Scan {
    let mut reader = Reader {
        text,
        bytes: text.as_bytes(),
        at: 0,
        tokens: vec![],
        tags: vec![],
    };
    reader.run();
    Scan {
        tokens: reader.tokens,
        tags: reader.tags,
    }
}

/// Elements whose bodies hold no tags for us, and whose bytes must stay as they are.
const RAW: [&str; 4] = ["pre", "textarea", "script", "style"];

pub struct Reader<'a> {
    pub text: &'a str,
    pub bytes: &'a [u8],
    pub at: usize,
    pub tokens: Vec<(Range<usize>, Kind)>,
    tags: Vec<StartTag>,
}

/// HTML's whitespace.
pub fn is_space(byte: u8) -> bool {
    matches!(byte, b' ' | b'\t' | b'\n' | b'\r' | b'\x0c')
}

/// What one attribute, or the tag name, holds.
#[derive(Default)]
struct Item {
    /// The whitespace before it.
    gap: Range<usize>,
    /// A name with a complete value, or none.
    attribute: bool,
    starts_django: bool,
    ends_django: bool,
}

#[derive(Default)]
struct Name {
    has_name: bool,
    starts_django: bool,
    ends_django: bool,
    has_block: bool,
}

impl Reader<'_> {
    pub fn push(&mut self, range: Range<usize>, kind: Kind) {
        if !range.is_empty() {
            self.tokens.push((range, kind));
        }
    }

    fn rest(&self) -> &[u8] {
        &self.bytes[self.at..]
    }

    fn run(&mut self) {
        while self.at < self.bytes.len() {
            let rest = self.rest();
            let letter_at = |at: usize| rest.get(at).is_some_and(u8::is_ascii_alphabetic);
            if let Some(end) = django_end(self.text, self.at) {
                self.django(end);
            } else if rest.starts_with(b"<!--") {
                self.html_comment();
            } else if rest.starts_with(b"</") && letter_at(2) {
                self.end_tag();
            } else if rest.starts_with(b"<") && letter_at(1) {
                self.start_tag();
            } else if rest.starts_with(b"<!") || rest.starts_with(b"<?") {
                self.declaration();
            } else {
                self.word(Kind::Text, self.bytes.len());
            }
        }
    }

    /// One token of text: a line ending, a run of other spaces, an entity, a run of
    /// letters and digits, or one other character. It ends at `limit` at the latest.
    pub fn word(&mut self, kind: Kind, limit: usize) {
        let at = self.at;
        let byte = self.bytes[at];
        let run = |is: &dyn Fn(char) -> bool| {
            let rest = &self.text[at..limit];
            rest.find(|c: char| !is(c)).map_or(limit, |end| at + end)
        };
        let (end, kind) = if byte == b'\n' {
            (at + 1, Kind::Space)
        } else if is_space(byte) {
            (
                run(&|c| c != '\n' && c.is_ascii() && is_space(c as u8)),
                Kind::Space,
            )
        } else if let Some(end) = self.entity_end(limit) {
            (end, kind)
        } else {
            let first = self.text[at..].chars().next().map_or(1, char::len_utf8);
            let is_word = |c: char| c.is_alphanumeric() || c == '_';
            match self.text[at..].starts_with(is_word) {
                true => (run(&is_word), kind),
                false => (at + first, kind),
            }
        };
        let end = end.min(limit).max(at + 1);
        self.push(at..end, kind);
        self.at = end;
    }

    /// `&amp;`, `&#38;` or `&#x26;`.
    fn entity_end(&self, limit: usize) -> Option<usize> {
        let rest = self.bytes.get(self.at..limit)?.strip_prefix(b"&")?;
        let (body, skip) = match rest {
            [b'#', b'x' | b'X', ..] => (&rest[2..], 2),
            [b'#', ..] => (&rest[1..], 1),
            _ => (rest, 0),
        };
        let fits = |byte: u8| match skip {
            0 => byte.is_ascii_alphanumeric(),
            1 => byte.is_ascii_digit(),
            _ => byte.is_ascii_hexdigit(),
        };
        let length = body.iter().take_while(|&&byte| fits(byte)).count();
        let named_starts_well = skip != 0 || body.first().is_some_and(u8::is_ascii_alphabetic);
        let ends = body.get(length) == Some(&b';');
        (length > 0 && named_starts_well && ends).then_some(self.at + 1 + skip + length + 1)
    }

    /// Space tokens for a run of whitespace, with each line ending on its own.
    fn spaces(&mut self, range: Range<usize>) {
        let mut at = range.start;
        while at < range.end {
            let end = match self.bytes[at] {
                b'\n' => at + 1,
                _ => {
                    let rest = &self.bytes[at..range.end];
                    at + rest
                        .iter()
                        .position(|byte| *byte == b'\n')
                        .unwrap_or(rest.len())
                }
            };
            self.push(at..end, Kind::Space);
            at = end;
        }
    }

    fn skip_spaces(&self, from: usize) -> usize {
        let rest = &self.bytes[from..];
        from + rest.iter().take_while(|byte| is_space(**byte)).count()
    }

    fn html_comment(&mut self) {
        let start = self.at;
        self.push(start..start + 4, Kind::Comment);
        self.at = start + 4;
        let rest = &self.text[self.at..];
        let (body_end, end) = if rest.starts_with('>') {
            (self.at, self.at + 1)
        } else if rest.starts_with("->") {
            (self.at, self.at + 2)
        } else {
            match rest.find("-->") {
                Some(found) => (self.at + found, self.at + found + 3),
                None => (self.text.len(), self.text.len()),
            }
        };
        while self.at < body_end {
            self.word(Kind::Comment, body_end);
        }
        self.push(body_end..end, Kind::Comment);
        self.at = end;
    }

    /// `<!DOCTYPE html>`, or `<?xml ... ?>`.
    fn declaration(&mut self) {
        self.push(self.at..self.at + 2, Kind::Punctuation);
        self.at += 2;
        while self.at < self.bytes.len() && self.bytes[self.at] != b'>' {
            self.word(Kind::Text, self.bytes.len());
        }
        self.close_with(b">");
    }

    /// Pushes this sign if it is next.
    fn close_with(&mut self, sign: &[u8]) -> bool {
        let found = self.rest().starts_with(sign);
        if found {
            self.push(self.at..self.at + sign.len(), Kind::Punctuation);
            self.at += sign.len();
        }
        found
    }

    fn end_tag(&mut self) {
        self.push(self.at..self.at + 2, Kind::Punctuation);
        self.at += 2;
        self.name(false);
        while self.at < self.bytes.len() && self.bytes[self.at] != b'>' {
            match django_end(self.text, self.at) {
                Some(end) => self.django(end),
                None => self.word(Kind::Text, self.bytes.len()),
            }
        }
        self.close_with(b">");
    }

    /// A tag or attribute name, which may hold Django constructs, as in
    /// `data-{{ key }}`. It stops at `=` only when `stop_at_equals` and the `=`
    /// is not its first byte.
    fn name(&mut self, stop_at_equals: bool) -> Name {
        let start = self.at;
        let mut name = Name::default();
        let stops = |byte: u8, at: usize| {
            is_space(byte)
                || byte == b'/'
                || byte == b'>'
                || stop_at_equals && byte == b'=' && at > start
        };
        while let Some(&byte) = self.bytes.get(self.at) {
            if let Some(end) = django_end(self.text, self.at) {
                name.starts_django |= self.at == start;
                name.has_block |= self.rest().starts_with(b"{%");
                name.ends_django = true;
                self.django(end);
                continue;
            }
            if stops(byte, self.at) {
                break;
            }
            let mut end = self.at + 1;
            while end < self.bytes.len() && !stops(self.bytes[end], end) && self.bytes[end] != b'{'
            {
                end += 1;
            }
            // A run that stops only at ASCII bytes or the end stops between characters.
            while !self.text.is_char_boundary(end) {
                end += 1;
            }
            self.push(self.at..end, Kind::Name);
            self.at = end;
            name.has_name = true;
            name.ends_django = false;
        }
        name
    }

    fn start_tag(&mut self) {
        let start = self.at;
        self.push(start..start + 1, Kind::Punctuation);
        self.at += 1;
        let name_start = self.at;
        let tag_name = self.name(false);
        let name = name_start..self.at;
        let mut conditional = tag_name.has_block;
        let mut items = vec![Item {
            attribute: true,
            starts_django: tag_name.starts_django,
            ends_django: tag_name.ends_django,
            ..Item::default()
        }];
        let finished = loop {
            let gap = self.at..self.skip_spaces(self.at);
            let next = self.bytes.get(gap.end).copied();
            let ends = match next {
                None | Some(b'<') => true,
                Some(b'>') => true,
                Some(b'/') => self.bytes.get(gap.end + 1) == Some(&b'>'),
                _ => false,
            };
            if ends {
                self.spaces(gap.clone());
                self.at = gap.end;
                break self.close_with(b"/>") || self.close_with(b">");
            }
            self.at = gap.end;
            let mut item = Item {
                gap,
                ..Item::default()
            };
            if next == Some(b'/') {
                self.push(self.at..self.at + 1, Kind::Punctuation);
                self.at += 1;
                items.push(item);
                continue;
            }
            let name = self.name(true);
            conditional |= name.has_block;
            item.starts_django = name.starts_django;
            item.ends_django = name.ends_django;
            item.attribute = name.has_name;
            let equals = self.skip_spaces(self.at);
            if self.bytes.get(equals) == Some(&b'=') {
                self.spaces(self.at..equals);
                self.push(equals..equals + 1, Kind::Punctuation);
                let value = self.skip_spaces(equals + 1);
                self.spaces(equals + 1..value);
                self.at = value;
                let (complete, ends_django) = self.value();
                item.attribute &= complete;
                item.ends_django = ends_django;
            }
            items.push(item);
        };
        let open = finished && !conditional;
        let mut gaps = vec![];
        for index in 1..items.len() {
            let (left, right) = (&items[index - 1], &items[index]);
            if right.gap.is_empty() {
                continue;
            }
            let safe = open
                && left.attribute
                && right.attribute
                && !left.ends_django
                && !right.starts_django;
            gaps.push(Gap {
                range: right.gap.clone(),
                safe,
            });
        }
        self.tags.push(StartTag {
            range: start..self.at,
            name: name.clone(),
            gaps,
            conditional,
            finished,
        });
        let name = self.text[name].to_ascii_lowercase();
        // Browsers ignore the `/` of `<script/>`, so its body is still raw.
        if finished && RAW.contains(&name.as_str()) {
            self.raw_body(&name);
        }
    }

    /// An attribute value, after its `=`. Whether it is complete, and whether it
    /// ends with a Django construct.
    fn value(&mut self) -> (bool, bool) {
        match self.bytes.get(self.at).copied() {
            None | Some(b'>') => (false, false),
            Some(quote @ (b'"' | b'\'')) => {
                self.push(self.at..self.at + 1, Kind::Punctuation);
                self.at += 1;
                while let Some(&byte) = self.bytes.get(self.at) {
                    if byte == quote {
                        self.push(self.at..self.at + 1, Kind::Punctuation);
                        self.at += 1;
                        return (true, false);
                    }
                    match django_end(self.text, self.at) {
                        Some(end) => self.django(end),
                        None => self.word(Kind::Text, self.bytes.len()),
                    }
                }
                (false, false)
            }
            Some(_) => {
                let mut ends_django = false;
                while let Some(&byte) = self.bytes.get(self.at) {
                    if is_space(byte) || byte == b'>' {
                        break;
                    }
                    ends_django = match django_end(self.text, self.at) {
                        Some(end) => {
                            self.django(end);
                            true
                        }
                        None => {
                            self.word(Kind::Text, self.bytes.len());
                            false
                        }
                    };
                }
                (true, ends_django)
            }
        }
    }

    /// The body of `pre`, `textarea`, `script` or `style`, up to its end tag. Its
    /// Django constructs still count, as Django runs first.
    fn raw_body(&mut self, name: &str) {
        while self.at < self.bytes.len() {
            let rest = self.rest();
            let after = rest.get(2 + name.len()).copied();
            if rest.starts_with(b"</")
                && rest
                    .get(2..2 + name.len())
                    .is_some_and(|it| it.eq_ignore_ascii_case(name.as_bytes()))
                && after.is_none_or(|byte| is_space(byte) || byte == b'/' || byte == b'>')
            {
                return;
            }
            match django_end(self.text, self.at) {
                Some(end) => self.django(end),
                None => self.word(Kind::Text, self.bytes.len()),
            }
        }
    }
}
