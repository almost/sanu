//! JSON by RFC 8259, read and printed by our own code. Only the spaces and line
//! breaks between tokens change: every token stays as written.

mod print;
mod read;

use super::{Plugin, Problem, Refusal};
use crate::marks::Marks;
use crate::relayout::partners;
use crate::source::{Kind, Source};

pub struct Json;

pub static JSON: Json = Json;

impl Plugin for Json {
    fn read(&self, text: &str) -> Source {
        Source::new(text.to_string(), read::tokens(text))
    }

    fn format(&self, text: &str, width: u16) -> Result<String, Refusal> {
        let source = self.read(text);
        let value = read::parse(&source)?;
        Ok(print::print(&source, &value, width))
    }

    fn grammar_reads_syntax_errors(&self) -> bool {
        false
    }

    /// The same tokens, kind and spelling, in the same order.
    fn same_meaning(&self, from: &Source, to: &Source) -> Result<(), Refusal> {
        let differs = |index: usize| match (from.tokens.get(index), to.tokens.get(index)) {
            (Some(a), Some(b)) => {
                a.kind != b.kind || from.token_text(index) != to.token_text(index)
            }
            (None, None) => false,
            _ => true,
        };
        let longest = from.tokens.len().max(to.tokens.len());
        let Some(index) = (0..longest).find(|index| differs(*index)) else {
            return Ok(());
        };
        let line = |source: &Source| {
            let token = source.tokens.get(index)?;
            Some(source.line_at(token.range.start))
        };
        Err(Refusal {
            problem: Problem::Code,
            detail: String::new(),
            from_line: line(from),
            to_line: line(to),
        })
    }

    fn optional(&self, _source: &Source, _token: usize) -> bool {
        false
    }

    /// An old container on one line breaks where its partner on the new side
    /// does. The printer then lays out the old text again, so a container with
    /// no partner keeps its layout, and so does one inside a parent that stays
    /// on one line.
    fn relayout(&self, old: &Source, new: &Source, marks: &Marks, width: u16) -> Option<String> {
        let value = read::parse(old).ok()?;
        let partners = partners(old, new, &marks.links);
        let on_one_line = |source: &Source, open: usize| {
            let token = &source.tokens[open];
            let close = token.mate?;
            let line = |token: usize| source.line_at(source.tokens[token].range.start);
            Some(line(open) == line(close))
        };
        let breaks: Vec<bool> = (0..old.tokens.len())
            .map(|open| {
                let mate = old.tokens[open].mate;
                let (Some(to), Some(close)) = (partners[open], mate) else {
                    return false;
                };
                let is_pair = new.tokens[to].kind == Kind::Open
                    && open < close
                    && partners[close] == new.tokens[to].mate;
                is_pair
                    && on_one_line(old, open) == Some(true)
                    && on_one_line(new, to) == Some(false)
            })
            .collect();
        if !breaks.contains(&true) {
            return None;
        }
        let text = print::print_breaking(old, &value, width, &breaks);
        (text != old.text).then_some(text)
    }
}
