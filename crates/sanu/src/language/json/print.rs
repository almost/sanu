//! Our own printer. It copies every token as written and chooses only the spaces
//! and line breaks between them.

use super::read::{Member, Value};
use crate::source::Source;

/// A container stays on one line when the whole line fits the width. Else it
/// has a member or element on each line, two spaces further in. Widths count
/// characters.
pub fn print(source: &Source, value: &Value, width: u16) -> String {
    print_breaking(source, value, width, &[])
}

/// The same, but a container whose opening bracket is true in `breaks` has a
/// member on each line even when it fits, unless its parent stays on one line.
pub fn print_breaking(source: &Source, value: &Value, width: u16, breaks: &[bool]) -> String {
    let mut printer = Printer {
        source,
        width: usize::from(width),
        breaks,
        out: String::with_capacity(source.text.len()),
    };
    printer.value(value, 0, 0, 0);
    printer.out.push('\n');
    printer.out
}

struct Printer<'a> {
    source: &'a Source,
    width: usize,
    breaks: &'a [bool],
    out: String,
}

impl Printer<'_> {
    fn token(&mut self, token: usize) {
        self.out.push_str(self.source.token_text(token));
    }

    fn length(&self, token: usize) -> usize {
        self.source.token_text(token).chars().count()
    }

    /// `column` is where the value starts, and `after` how much follows it on its line.
    fn value(&mut self, value: &Value, indent: usize, column: usize, after: usize) {
        let Value::Container {
            open,
            members,
            close,
        } = value
        else {
            return self.flat(value);
        };
        let room = self.width.saturating_sub(column + after);
        let forced = self.breaks.get(*open).copied().unwrap_or(false);
        if members.is_empty() || !forced && self.fits(value, room).is_some() {
            return self.flat(value);
        }
        self.token(*open);
        let inner = indent + 2;
        for member in members {
            self.new_line(inner);
            let mut column = inner;
            if let Some(key) = member.key {
                self.key(key);
                column += self.length(key) + 2;
            }
            let after = usize::from(member.comma.is_some());
            self.value(&member.value, inner, column, after);
            self.comma(member);
        }
        self.new_line(indent);
        self.token(*close);
    }

    fn new_line(&mut self, indent: usize) {
        self.out.push('\n');
        self.out.extend(std::iter::repeat_n(' ', indent));
    }

    /// A name, its colon and a space.
    fn key(&mut self, key: usize) {
        self.token(key);
        self.token(key + 1);
        self.out.push(' ');
    }

    fn comma(&mut self, member: &Member) {
        if let Some(comma) = member.comma {
            self.token(comma);
        }
    }

    fn flat(&mut self, value: &Value) {
        match value {
            Value::Scalar(token) => self.token(*token),
            Value::Container {
                open,
                members,
                close,
            } => {
                self.token(*open);
                for member in members {
                    if let Some(key) = member.key {
                        self.key(key);
                    }
                    self.flat(&member.value);
                    self.comma(member);
                    if member.comma.is_some() {
                        self.out.push(' ');
                    }
                }
                self.token(*close);
            }
        }
    }

    /// The length of a value on one line, when it is no more than `room`.
    fn fits(&self, value: &Value, room: usize) -> Option<usize> {
        let length = match value {
            Value::Scalar(token) => self.length(*token),
            Value::Container { members, .. } => {
                let mut length = 2;
                for member in members {
                    if let Some(key) = member.key {
                        length += self.length(key) + 2;
                    }
                    length += self.fits(&member.value, room.checked_sub(length)?)?;
                    length += 2 * usize::from(member.comma.is_some());
                }
                length
            }
        };
        (length <= room).then_some(length)
    }
}
