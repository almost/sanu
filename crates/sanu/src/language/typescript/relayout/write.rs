//! Writes the old text with its new line breaks.

use super::choose::{Choice, has_space, is_odd};
use super::places::{HolderKind, Role, Side, Sign};
use super::plans::{Own, Plans};
use crate::source::Kind;
use crate::walk::comment;
use std::collections::{HashMap, HashSet};

pub struct Written {
    pub text: String,
    /// What we put on one line, where that made the line too long.
    pub too_long: Vec<Own>,
}

/// The limit is for a line that follows the new side.
pub fn write(plans: &Plans, width: usize, limit: usize) -> Written {
    let source = plans.old.source;
    let mut writer = Writer {
        plans,
        old: plans.old,
        width,
        limit,
        text: String::with_capacity(source.text.len()),
        column: 0,
        indents: vec![0; source.tokens.len()],
        indent: 0,
        starts: vec![0; source.tokens.len()],
        start: 0,
        starts_line: true,
        steps: HashMap::new(),
        shifts: HashMap::new(),
        joined: None,
        too_long: vec![],
    };
    let (drop, add) = plans.separators();
    for token in 0..source.tokens.len() {
        writer.token(token, &drop, &add);
    }
    writer.end_line();
    let end = source.tokens.last().map_or(0, |last| last.range.end);
    writer.text += &source.text[end..];
    Written {
        text: writer.text,
        too_long: writer.too_long,
    }
}

struct Writer<'a> {
    plans: &'a Plans<'a>,
    old: &'a Side<'a>,
    width: usize,
    limit: usize,
    text: String,
    /// How long the last line is.
    column: usize,
    /// The indentation that the line of each token now has.
    indents: Vec<usize>,
    indent: usize,
    /// The token that the line of each token now starts with.
    starts: Vec<usize>,
    start: usize,
    /// Whether the layout has started a line and no token is on it yet.
    starts_line: bool,
    /// How far in from its entry we put each line that is like one of the new side, by the gap
    /// there.
    steps: HashMap<usize, isize>,
    /// How much further in the rest of an entry is than it was, as its value now starts
    /// a line or no longer does.
    shifts: HashMap<usize, isize>,
    /// The outermost thing that we put on this line, with its depth.
    joined: Option<(usize, Own)>,
    too_long: Vec<Own>,
}

impl Writer<'_> {
    fn token(&mut self, token: usize, drop: &HashSet<usize>, add: &HashMap<usize, String>) {
        let old = self.old;
        if old.places[token].role == Role::Space || drop.contains(&token) {
            return;
        }
        self.gap(token);
        self.indents[token] = self.indent;
        if std::mem::take(&mut self.starts_line) {
            self.start = token;
        }
        self.starts[token] = self.start;
        let text = old.source.token_text(token);
        if !self.plans.leaves_out(token) {
            let from = old.indents[token];
            let is_comment = old.source.tokens[token].kind == Kind::Comment;
            let moved = match is_comment && text.contains('\n') && from != self.indent {
                true => comment::moved(text, from, self.indent),
                false => None,
            };
            self.write(moved.as_deref().unwrap_or(text));
        }
        if let Some(sign) = add.get(&token) {
            self.write(sign);
        }
    }

    fn write(&mut self, text: &str) {
        let mut lines = text.split('\n');
        let first = lines.next().unwrap_or_default();
        self.text += first;
        self.column += first.chars().count();
        for line in lines {
            self.end_line();
            self.text += "\n";
            self.text += line;
            self.column = line.chars().count();
        }
    }

    fn end_line(&mut self) {
        if let Some((_, own)) = self.joined.take()
            && self.column > self.limit
        {
            self.too_long.push(own);
        }
    }

    fn start_line(&mut self, count: usize, indent: usize) {
        self.write(&"\n".repeat(count));
        self.write(&" ".repeat(indent));
        self.indent = indent;
        self.starts_line = true;
    }

    fn join(&mut self, own: Own) {
        let old = self.old;
        let depth = match own {
            Own::Holder(holder) => old.holders[holder].depth * 2,
            Own::Entry(entry) => old.places[entry]
                .holder
                .map_or(0, |holder| old.holders[holder].depth * 2 + 1),
        };
        if self.joined.is_none_or(|(outer, _)| depth < outer) {
            self.joined = Some((depth, own));
        }
    }

    fn gap(&mut self, token: usize) {
        let old = self.old;
        let place = old.places[token];
        let raw = old.gap(token);
        let is_broken = raw.contains('\n');
        if place.role == Role::Fixed {
            if old.breaks[token] {
                self.indent = old.indents[token];
                self.starts_line = true;
            }
            return self.write(raw);
        }
        let after_comment = token > 0 && old.source.tokens[token - 1].kind == Kind::Comment;
        let is_comment = place.role == Role::Comment;
        let choice = match after_comment || is_comment {
            true => Choice::Own,
            false => self.plans.choose(token),
        };
        let is_child = place
            .holder
            .is_some_and(|holder| old.holders[holder].kind == HolderKind::Children)
            && matches!(place.role, Role::First | Role::Next | Role::Last);
        let indent = match choice {
            Choice::Own if is_broken => Some(self.own_indent(token)),
            Choice::Entry => Some(self.entry_indent(token)),
            Choice::Own => None,
            Choice::Join(own) => {
                if is_broken {
                    self.shift(token, 0);
                    self.join(own);
                }
                None
            }
            Choice::Break(gap) => {
                let step = self.step_like(gap);
                self.shift(token, step);
                let anchor = old.anchor(token).map_or(0, |anchor| self.indents[anchor]);
                Some((anchor as isize + step).max(0) as usize)
            }
            Choice::Fill { .. } if raw.is_empty() => None,
            Choice::Fill { follows } => {
                let end = if follows { self.limit } else { self.width };
                // With what follows it without a space.
                let rest = &old.source.text[old.source.tokens[token].range.start..];
                let word = rest.split_whitespace().next().unwrap_or_default();
                let fits = self.column + 1 + word.chars().count() <= end;
                (!fits).then(|| self.entry_indent(token))
            }
        };
        let lines = raw.matches('\n').count().max(1);
        match indent {
            _ if is_child => self.child_gap(token, raw, indent),
            Some(indent) => self.start_line(lines, indent),
            None if is_broken => self.write(joined(old, token)),
            None => self.write(raw),
        }
    }

    fn own_indent(&self, token: usize) -> usize {
        let old = self.old;
        let next = match old.places[token].role {
            Role::Comment => old.next_code(token).unwrap_or(token),
            _ => token,
        };
        let is_entry = old.places[next].holder.is_some_and(|holder| {
            old.places[next].role != Role::Inside
                && old.holders[holder].kind != HolderKind::Statement
                && old.holders[holder].open < token
        });
        if is_entry {
            return self.entry_indent(token);
        }
        let anchor = old.anchor(next).filter(|anchor| *anchor < token);
        let from = anchor.map_or(0, |anchor| old.indents[anchor]);
        let to = anchor.map_or(0, |anchor| self.indents[anchor]);
        let shift = match old.places[next].role {
            Role::Inside => self.shifts.get(&old.places[next].entry),
            _ => None,
        };
        let indent = (old.indents[token] + to) as isize - from as isize;
        (indent + shift.copied().unwrap_or(0)).max(0) as usize
    }

    /// The indentation of an entry or of the end of its holder. It stays as it was when the
    /// holder still opens on the same line.
    fn entry_indent(&self, token: usize) -> usize {
        let old = self.old;
        let place = old.places[token];
        let open = place.holder.map_or(0, |holder| old.holders[holder].open);
        let to = self.indents[open];
        if let Some(statement) = old.bodies.get(&open) {
            let step = old.indents[token].saturating_sub(old.indents[*statement]);
            return self.indents[*statement] + step;
        }
        if old.gap(token).contains('\n') && old.starts[open] == self.starts[open] {
            return (old.indents[token] + to).saturating_sub(old.indents[open]);
        }
        // What follows `? ` lines up with what comes after it.
        let step = match old.signs[self.starts[open]] {
            Some(Sign::Question | Sign::Colon) => 4,
            _ => 2,
        };
        match place.role {
            Role::Last => to + step - 2,
            _ => to + step,
        }
    }

    /// In JSX a space beside an element or at the end of a line has to be a `{" "}`.
    fn child_gap(&mut self, token: usize, raw: &str, indent: Option<usize>) {
        let old = self.old;
        let is_broken = raw.contains('\n');
        let is_text = old.is_word(token) && old.before[token].is_some_and(|it| old.is_word(it));
        let has_space = has_space(old, token);
        match indent {
            None if !is_broken => self.write(raw),
            Some(indent) if is_odd(raw) => {
                for (index, line) in raw.split('\n').enumerate() {
                    if index > 0 {
                        self.start_line(1, indent);
                    }
                    self.write(line.trim());
                }
            }
            None => self.write(if has_space { " " } else { "" }),
            Some(indent) => {
                if has_space && !is_text {
                    // Before the first word of an element it has a line of its own.
                    if old.places[token].role == Role::First {
                        self.start_line(1, indent);
                    }
                    self.write("{\" \"}");
                }
                let lines = match raw.contains("{") {
                    true => 1,
                    false => raw.matches('\n').count().max(1),
                };
                self.start_line(lines, indent);
            }
        }
    }

    fn shift(&mut self, token: usize, step: isize) {
        let old = self.old;
        if let Some(Sign::Value | Sign::Arrow) = old.signs[token] {
            let own = if old.breaks[token] {
                old.step(token)
            } else {
                0
            };
            *self.shifts.entry(old.places[token].entry).or_default() += step - own;
        }
    }

    /// How far in from its entry the line at this gap of the new side goes here. A line
    /// that it hangs from may not be there.
    fn step_like(&mut self, gap: usize) -> isize {
        let new = self.plans.new;
        let mut step = new.step(gap);
        let mut outer = new.outer[gap];
        while let Some(other) = outer {
            if let Some(here) = self.steps.get(&other) {
                step += here - new.step(other);
                break;
            }
            outer = new.outer[other];
            step -= new.step(other) - outer.map_or(0, |outer| new.step(outer));
        }
        self.steps.insert(gap, step);
        step
    }
}

fn joined(side: &Side, token: usize) -> &'static str {
    let place = side.places[token];
    let kind = place.holder.map(|holder| side.holders[holder].kind);
    let spaced = matches!(kind, Some(HolderKind::Object | HolderKind::ObjectType));
    let text = side.source.token_text(token);
    match place.role {
        Role::First if kind == Some(HolderKind::Tag) => " ",
        Role::Last if kind == Some(HolderKind::Tag) && text == "/" => " ",
        Role::First | Role::Last if !spaced => "",
        Role::Inside if matches!(text, "." | "?.") => "",
        _ => " ",
    }
}
