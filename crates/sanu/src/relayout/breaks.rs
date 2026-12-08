//! Copies the line breaks inside the brackets that both sides have.

use super::Rules;
use super::brackets::Edited;
use super::side::Side;
use crate::source::Kind;

pub fn copy(rules: &dyn Rules, old: &Edited, new: &Side, limit: usize) -> String {
    let side = Side::new(rules, &old.source);
    let mut writer = Writer {
        rules,
        old: &side,
        own_indents: &old.indents,
        partners: &old.partners,
        new,
        limit,
        text: String::with_capacity(old.source.text.len()),
        column: 0,
        indent: 0,
        open: vec![],
    };
    for token in 0..old.source.tokens.len() {
        writer.token(token);
    }
    let end = old.source.tokens.last().map_or(0, |last| last.range.end);
    writer.text + &old.source.text[end..]
}

struct Writer<'a> {
    rules: &'a dyn Rules,
    old: &'a Side<'a>,
    /// Where the lines of the old text started before brackets came or went.
    own_indents: &'a [usize],
    partners: &'a [Option<usize>],
    new: &'a Side<'a>,
    limit: usize,
    text: String,
    /// How long the last line is.
    column: usize,
    /// The indentation of the last line that the layout started.
    indent: usize,
    /// The brackets we are in.
    open: Vec<Group>,
}

struct Group {
    open: usize,
    close: usize,
    /// The indentation of the line that holds the opening bracket.
    indent: usize,
    how: How,
    drop_comma: Option<usize>,
    /// Takes a comma after it.
    add_comma: Option<usize>,
}

enum How {
    /// As the old side has it, as far from the opening bracket as there.
    Own,
    OneLine,
    Copied(Copied),
}

/// What the old brackets take from the new ones.
struct Copied {
    open: usize,
    /// Whether each entry starts a line.
    parts: bool,
    /// How much further in the entries are than the line with the bracket.
    indent: usize,
    /// What starts a line inside an entry.
    signs: Vec<Sign>,
}

/// What an operator or a word is to the layout. Entries with the same signs break over
/// lines at the same places.
#[derive(PartialEq, Eq)]
struct Sign {
    text: String,
    /// As in `a.b().c()`, where only the second dot can start a line.
    follows_bracket: bool,
}

impl Writer<'_> {
    fn token(&mut self, token: usize) {
        let source = self.old.source;
        if self
            .open
            .last()
            .is_some_and(|group| group.drop_comma == Some(token))
        {
            return;
        }
        self.gap(token);
        let text = source.token_text(token);
        self.write(text);
        if self.open.last().is_some_and(|group| group.close == token) {
            self.open.pop();
        }
        if self.old.ends[token] > token
            && source.tokens[token].kind == Kind::Open
            && !self.old.fixed[token]
        {
            let group = self.group(token);
            self.open.push(group);
        }
        if self
            .open
            .last()
            .is_some_and(|group| group.add_comma == Some(token))
        {
            self.write(",");
        }
    }

    fn write(&mut self, text: &str) {
        self.text += text;
        self.column = match text.rfind('\n') {
            Some(at) => text[at + 1..].chars().count(),
            None => self.column + text.chars().count(),
        };
    }

    fn gap(&mut self, token: usize) {
        let old = self.old;
        let own = old.gap(token);
        let Some(group) = self.open.last().filter(|_| !old.fixed[token]) else {
            if let Some(end) = own.rfind('\n') {
                self.indent = own.len() - end - 1;
            } else if token == 0 {
                self.indent = own.len();
            }
            return self.write(own);
        };
        let own_indent = || {
            let own = self.own_indents[token] + group.indent;
            own.saturating_sub(self.own_indents[group.open])
        };
        let indent = match &group.how {
            How::Own => own.contains('\n').then(own_indent),
            How::OneLine => None,
            How::Copied(copied) if old.source.tokens[token].kind == Kind::Comment => {
                // A comment stays where it is: at the end of a line, or on its own.
                own.contains('\n').then(|| group.indent + copied.indent)
            }
            How::Copied(copied) => {
                let after_comment = token > 0 && old.source.tokens[token - 1].kind == Kind::Comment;
                let copied = self.copied_indent(group, copied, token);
                copied.or_else(|| after_comment.then(own_indent))
            }
        };
        match indent {
            Some(indent) => {
                // Blank lines that were there stay.
                let lines = own.matches('\n').count().max(1);
                self.write(&"\n".repeat(lines));
                self.write(&" ".repeat(indent));
                self.indent = indent;
            }
            None => self.write(old.joined_gap(token)),
        }
    }

    /// The indentation of this token if it starts a line.
    fn copied_indent(&self, group: &Group, copied: &Copied, token: usize) -> Option<usize> {
        let (old, new) = (self.old, self.new);
        let entries = group.indent + copied.indent;
        let new_indent = |other: usize| {
            (group.indent + new.indents[other]).saturating_sub(new.indents[copied.open])
        };
        if token == group.close {
            let close = new.ends[copied.open];
            return new.breaks[close].then(|| new_indent(close));
        }
        let before = old.before[token]?;
        if before == group.open {
            let first = new.next_code(copied.open)?;
            return new.breaks[first].then_some(entries);
        }
        let commas = &old.commas[group.open];
        if commas.binary_search(&before).is_ok() {
            return copied.parts.then_some(entries);
        }
        let own_break = || {
            let indent = self.own_indents[token] + group.indent;
            old.breaks[token].then(|| indent.saturating_sub(self.own_indents[group.open]))
        };
        // A dot that matches a dot with other names round it says nothing.
        let shares_neighbour = |other: usize| {
            self.partners[before] == new.before[other]
                || self.partners.get(token + 1) == Some(&Some(other + 1))
        };
        let partner = self.partners[token].filter(|other| {
            new.inside[*other] == Some(copied.open)
                && !new.starts_entry(copied.open, *other)
                && shares_neighbour(*other)
        });
        match partner {
            Some(other) if new.breaks[other] => Some(new_indent(other)),
            Some(_) => {
                let next = commas.partition_point(|comma| *comma < token);
                let start = match next {
                    0 => group.open + 1,
                    _ => commas[next - 1] + 1,
                };
                let end = commas.get(next).copied().unwrap_or(group.close);
                let fits = entries + old.columns(start..end) <= self.limit;
                if fits { None } else { own_break() }
            }
            None if copied.signs.contains(&Sign::new(old, token)) => Some(entries),
            None => own_break(),
        }
    }

    fn group(&self, open: usize) -> Group {
        let old = self.old;
        let close = old.ends[open];
        let how = self.how(open, close);
        let wants_comma = match &how {
            How::Own => old.last_comma[open].is_some(),
            How::OneLine => false,
            How::Copied(copied) => self.wants_comma(open, copied),
        };
        let (mut drop_comma, mut add_comma) = (None, None);
        if wants_comma != old.last_comma[open].is_some()
            && self
                .rules
                .last_comma_is_free(old.source, open, &old.commas[open])
        {
            match old.last_comma[open] {
                Some(comma) => drop_comma = Some(comma),
                None => add_comma = old.before[close],
            }
        }
        Group {
            open,
            close,
            indent: self.indent,
            how,
            drop_comma,
            add_comma,
        }
    }

    fn how(&self, open: usize, close: usize) -> How {
        let (old, new) = (self.old, self.new);
        if self
            .open
            .last()
            .is_some_and(|it| matches!(it.how, How::OneLine))
        {
            return How::OneLine;
        }
        if !old.brackets.copies[open] {
            return How::Own;
        }
        let Some(other) = self.partners[open].filter(|other| {
            open + 1 < close
                && new.ends[*other] > *other
                && self.partners[close] == Some(new.ends[*other])
        }) else {
            return How::Own;
        };
        let is_broken = old.is_broken(open..close + 1);
        let has_comment = old.has_comment(open..close + 1);
        if !new.is_broken(other..new.ends[other] + 1) {
            // The space just inside the brackets counts too, as `columns` leaves it out.
            let inside = old.joined_gap(open + 1).chars().count();
            let line = self.column + inside + old.columns(open + 1..close + 1) + old.rest(close);
            return match is_broken && !has_comment && line <= self.limit {
                true => How::OneLine,
                false => How::Own,
            };
        }
        // Several entries that have nothing to do with the new ones would only take
        // more lines.
        if !is_broken && !old.commas[open].is_empty() && !self.shares_words(open, other) {
            return How::Own;
        }

        let inside = || new.direct(other + 1..new.ends[other]);
        let mut starts = inside().filter(|token| new.breaks[*token]);
        let Some(first) = starts.next() else {
            return How::Own;
        };
        let indent = new.indents[first].saturating_sub(new.indents[other]);
        let own_parts = parts(old, open);
        let new_parts = match new.commas[other].is_empty() {
            true => new.last_comma[other].is_some(),
            false => parts(new, other),
        };
        if own_parts && !new_parts && has_comment {
            // A comment needs the end of its line.
            return How::Own;
        }
        let fits = self.indent + indent + old.columns(open + 1..close) <= self.limit;
        let signs = inside().filter(|it| new.breaks[*it] && !new.starts_entry(other, *it));
        How::Copied(Copied {
            open: other,
            parts: new_parts || own_parts && (new.commas[other].is_empty() || !fits),
            indent,
            signs: signs.map(|token| Sign::new(new, token)).collect(),
        })
    }

    /// Whether the two pairs of brackets have a name, a string or the like in common.
    fn shares_words(&self, open: usize, other: usize) -> bool {
        let there = other..self.new.ends[other];
        (open + 1..self.old.ends[open]).any(|token| {
            self.partners[token].is_some_and(|partner| there.contains(&partner))
                && !matches!(
                    self.old.source.tokens[token].kind,
                    Kind::Open | Kind::Close | Kind::Comma | Kind::Punctuation
                )
        })
    }

    /// Whether a comma comes after the last entry.
    fn wants_comma(&self, open: usize, copied: &Copied) -> bool {
        let (old, new) = (self.old, self.new);
        if new.last_comma[copied.open].is_some() {
            return true;
        }
        let Some(comma) = old.last_comma[open] else {
            return false;
        };
        // The new side can have this comma with another entry after it. Then it has
        // no mark, so it stays.
        let partner = old.before[comma].and_then(|last| self.partners[last]);
        let next = partner.and_then(|partner| new.next_code(partner));
        copied.parts || next.is_some_and(|next| new.commas[copied.open].contains(&next))
    }
}

/// Whether an entry starts a line, other than the first.
fn parts(side: &Side, open: usize) -> bool {
    let mut next = side.commas[open]
        .iter()
        .filter_map(|comma| side.next_code(*comma));
    next.any(|next| side.breaks[next])
}

impl Sign {
    fn new(side: &Side, token: usize) -> Sign {
        let source = side.source;
        let text = match source.tokens[token].kind {
            Kind::String | Kind::StringStart => "\"",
            _ => match source.token_text(token) {
                "-" => "+",
                text => text,
            },
        };
        Sign {
            text: text.to_string(),
            follows_bracket: side.before[token]
                .is_some_and(|before| source.tokens[before].kind == Kind::Close),
        }
    }
}
