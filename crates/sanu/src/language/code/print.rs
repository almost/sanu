//! Keeps each line the author wrote that fits the width, and wraps one that does
//! not at its outermost boundaries that may break, filling each line as far as it
//! goes. Every byte but the spaces at those boundaries stays as written.

use super::read::{ASSIGN, Read};
use crate::source::{Kind, Source};
use crate::walk::docstring::columns;

pub(super) fn print(read: &Read, width: u16, continuation: &str) -> String {
    let source = &read.source;
    let mut printer = Printer {
        source,
        breaks: &read.breaks,
        depths: depths(source),
        width: width.into(),
        continuation,
        before: vec![None; source.tokens.len()],
    };
    for (line, &start) in source.line_starts.iter().enumerate() {
        let end = source
            .line_starts
            .get(line + 1)
            .map_or(source.text.len(), |next| next - 1);
        printer.line(start, end);
    }
    let mut out = String::with_capacity(source.text.len() + source.text.len() / 8);
    let mut at = 0;
    for (token, indent) in printer.before.iter().enumerate() {
        let Some(indent) = indent else { continue };
        out.push_str(&source.text[at..source.tokens[token - 1].range.end]);
        out.push('\n');
        out.push_str(indent);
        at = source.tokens[token].range.start;
    }
    out.push_str(&source.text[at..]);
    out
}

/// How many brackets hold each token. A bracket is outside its own pair.
fn depths(source: &Source) -> Vec<usize> {
    let mut depth = 0_usize;
    let mut found = Vec::with_capacity(source.tokens.len());
    for token in &source.tokens {
        match token.kind {
            Kind::Open if token.mate.is_some() => {
                found.push(depth);
                depth += 1;
            }
            Kind::Close if token.mate.is_some() => {
                depth = depth.saturating_sub(1);
                found.push(depth);
            }
            _ => found.push(depth),
        }
    }
    found
}

struct Printer<'a> {
    source: &'a Source,
    breaks: &'a [Option<u8>],
    depths: Vec<usize>,
    width: usize,
    continuation: &'a str,
    /// The indentation of a new line before each token, where one starts.
    before: Vec<Option<String>>,
}

impl Printer<'_> {
    /// One line of the original, from `start` to its newline at `end`.
    fn line(&mut self, start: usize, end: usize) {
        let s = self.source;
        let line = &s.text[start..end];
        if columns(line) <= self.width {
            return;
        }
        let first = s.token_at(start);
        let last = s.token_at(end);
        if first >= last {
            return;
        }
        // A line that starts inside a text block takes the indentation of the line
        // where the block starts.
        let own = match first.checked_sub(1) {
            Some(before) if s.tokens[before].range.end > start => {
                s.line_starts[s.line_at(s.tokens[before].range.start) - 1]
            }
            _ => start,
        };
        let own = &s.text[own..];
        let indent = &own[..own.len() - own.trim_start_matches([' ', '\t']).len()];
        let lead = columns(&s.text[start..s.tokens[first].range.start]);
        self.wrap(first..last, lead, indent.to_string(), end);
    }

    /// The width of tokens `range` on one line, from where the first starts.
    fn span(&self, first: usize, last: usize, end: usize) -> usize {
        let s = self.source;
        let stop = s.tokens[last].range.end.min(end);
        let text = &s.text[s.tokens[first].range.start..stop];
        let text = text.split('\n').next().unwrap_or("");
        columns(text)
    }

    /// Whether a line may break after this token, which is not the last.
    fn may_break(&self, token: usize) -> bool {
        let s = self.source;
        let next = &s.tokens[token + 1];
        self.breaks[token].is_some()
            && next.kind != Kind::Comment
            && next.kind != Kind::Close
            && !s.text[s.tokens[token].range.end..next.range.start].contains('\n')
    }

    /// Lays out tokens that start a line at column `lead` and must stay before the
    /// byte `end`.
    fn wrap(&mut self, tokens: std::ops::Range<usize>, lead: usize, indent: String, end: usize) {
        let last = tokens.end - 1;
        if lead + self.span(tokens.start, last, end) <= self.width {
            return;
        }
        let candidates: Vec<usize> = (tokens.start..last)
            .filter(|&token| self.may_break(token))
            .collect();
        // The outermost depth first, and at one depth lists, then the `=` of an
        // assignment, then operators, then call chains.
        let key = |token: usize| (self.depths[token + 1], self.breaks[token]);
        let mut candidates = candidates;
        let outermost = loop {
            let Some(outermost) = candidates.iter().map(|&t| key(t)).min() else {
                return;
            };
            // Break after an `=` only when the value cannot start on its line: when
            // no other boundary after it leaves a first line that fits.
            if outermost.1 != Some(ASSIGN) {
                break outermost;
            }
            let first = candidates.iter().find(|&&t| key(t) == outermost);
            let fits = |&t: &usize| {
                key(t) != outermost
                    && first.is_some_and(|&first| t > first)
                    && lead + self.span(tokens.start, t, end) <= self.width
            };
            if !candidates.iter().any(fits) {
                break outermost;
            }
            candidates.retain(|&t| key(t) != outermost);
        };
        let candidates: Vec<usize> = candidates
            .into_iter()
            .filter(|&t| key(t) == outermost)
            .collect();
        let inner = format!("{indent}{}", self.continuation);
        let inner_lead = columns(&inner);
        // Fill each line: break after the last candidate that still fits.
        let mut lines = vec![];
        let (mut from, mut from_lead, mut fitting) = (tokens.start, lead, None);
        let mut index = 0;
        while index < candidates.len() {
            let candidate = candidates[index];
            if from_lead + self.span(from, candidate, end) <= self.width {
                fitting = Some(candidate);
                index += 1;
                continue;
            }
            let at = fitting.unwrap_or(candidate);
            if fitting.is_none() {
                index += 1;
            }
            lines.push((from, at + 1, from_lead));
            (from, from_lead, fitting) = (at + 1, inner_lead, None);
        }
        // What is left may still be too long for the line after the last break.
        if let Some(at) = fitting
            && from_lead + self.span(from, last, end) > self.width
        {
            lines.push((from, at + 1, from_lead));
            from = at + 1;
            from_lead = inner_lead;
        }
        lines.push((from, tokens.end, from_lead));
        for (number, &(start, stop, lead)) in lines.iter().enumerate() {
            let own = if number == 0 {
                indent.clone()
            } else {
                self.before[start] = Some(inner.clone());
                inner.clone()
            };
            if lines.len() > 1 || stop - start < tokens.len() {
                self.wrap(start..stop, lead, own, end);
            }
        }
    }
}
