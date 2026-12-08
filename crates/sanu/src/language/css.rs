//! CSS, read and formatted with Biome.

mod blocks;
mod meaning;
mod plain;
mod put_back;
mod relayout;
mod tokens;

use super::{Plugin, Problem, Refusal};
use crate::marks::Marks;
use crate::source::{Kind, Source};
use biome_css_formatter::{context::CssFormatOptions, format_node};
use biome_css_parser::{CssParserOptions, parse_css};
use biome_css_syntax::CssSyntaxNode;
use biome_formatter::{IndentStyle, IndentWidth, LineWidth};
use biome_languages::CssFileSource;
use biome_rowan::TextRange;
use std::cell::{OnceCell, RefCell};
use std::ops::Range;
use std::rc::Rc;

pub struct Css;

pub static CSS: Css = Css;

/// A text read by Biome, with what we work out from its tree.
struct Parsed {
    root: CssSyntaxNode,
    /// Where the first syntax error starts, when there is one. None inside when the
    /// error has no place.
    error: Option<Option<usize>>,
    unchecked: OnceCell<Option<(usize, String)>>,
    source: OnceCell<Source>,
    plain: OnceCell<String>,
    shape: OnceCell<Vec<meaning::Item>>,
}

impl Parsed {
    fn has_errors(&self) -> bool {
        self.error.is_some()
    }

    fn syntax(&self) -> CssSyntaxNode {
        self.root.clone()
    }

    fn source(&self, text: &str) -> &Source {
        self.source.get_or_init(|| {
            let mut source = Source::new(text.to_string(), tokens::of(text, &self.root));
            blocks::of(&mut source, &self.root);
            source
        })
    }

    fn unchecked(&self) -> Option<(usize, String)> {
        let unchecked = self
            .unchecked
            .get_or_init(|| meaning::unchecked(&self.root));
        unchecked.clone()
    }

    fn shape(&self) -> &[meaning::Item] {
        self.shape.get_or_init(|| meaning::shape(&self.root))
    }
}

/// How many texts we keep parsed. Laying out one side at one width reads four
/// texts (the original, it without line breaks, Biome's output and that with
/// the original spellings put back), and each width reads the first two again.
const KEPT: usize = 12;

thread_local! {
    /// The texts read last, the most recent at the end.
    static PARSED: RefCell<Vec<(String, Rc<Parsed>)>> = const { RefCell::new(Vec::new()) };
}

/// Each width lays out the same texts, and the walk and the meaning check read
/// the same texts again, so we parse each text once and keep what we found.
fn parse(text: &str) -> Rc<Parsed> {
    let found = PARSED.with(|kept| {
        let mut kept = kept.borrow_mut();
        let at = kept.iter().position(|(kept, _)| kept == text)?;
        let entry = kept.remove(at);
        let parsed = entry.1.clone();
        kept.push(entry);
        Some(parsed)
    });
    if let Some(parsed) = found {
        return parsed;
    }
    let parse = parse_css(text, CssFileSource::css(), CssParserOptions::default());
    let error = parse.has_errors().then(|| {
        let diagnostics = parse.diagnostics();
        let first = diagnostics.iter().find(|problem| problem.is_error());
        let start = first.and_then(|problem| problem.span());
        start.map(|span| usize::from(span.start()))
    });
    let parsed = Rc::new(Parsed {
        root: parse.syntax(),
        error,
        unchecked: OnceCell::new(),
        source: OnceCell::new(),
        plain: OnceCell::new(),
        shape: OnceCell::new(),
    });
    PARSED.with(|kept| {
        let mut kept = kept.borrow_mut();
        if kept.len() >= KEPT {
            kept.remove(0);
        }
        kept.push((text.to_string(), parsed.clone()));
    });
    parsed
}

impl Plugin for Css {
    fn read(&self, text: &str) -> Source {
        parse(text).source(text).clone()
    }

    fn format(&self, text: &str, width: u16) -> Result<String, Refusal> {
        let original = parse(text);
        if original.has_errors() {
            return Err(syntax_error(text, &original));
        }
        if let Some(refusal) = unchecked(text, &original) {
            return Err(refusal);
        }
        let options = CssFormatOptions::new(CssFileSource::css())
            .with_indent_style(IndentStyle::Space)
            .with_indent_width(IndentWidth::try_from(2).map_err(failed)?)
            .with_line_width(LineWidth::try_from(width).map_err(failed)?);
        let plain = original
            .plain
            .get_or_init(|| plain::without_layout(text, &original.root));
        let formatted = format_node(options, &parse(plain).root);
        let printed = formatted.map_err(failed)?.print().map_err(failed)?;
        let printed = printed.into_code();
        let printed_root = parse(&printed).syntax();
        Ok(put_back::put_back(
            original.source(text),
            &original.root,
            printed,
            &printed_root,
        ))
    }

    /// The same syntax trees, but for what the formatter may change. See `meaning`.
    fn same_meaning(&self, from: &Source, to: &Source) -> Result<(), Refusal> {
        let (from_tree, to_tree) = (parse(&from.text), parse(&to.text));
        if from_tree.has_errors() {
            return Err(syntax_error(&from.text, &from_tree));
        }
        if to_tree.has_errors() {
            let refusal = syntax_error(&to.text, &to_tree);
            return Err(Refusal {
                from_line: None,
                to_line: refusal.from_line,
                ..refusal
            });
        }
        if let Some(refusal) = unchecked(&from.text, &from_tree) {
            return Err(refusal);
        }
        if let Some(refusal) = unchecked(&to.text, &to_tree) {
            return Err(Refusal {
                from_line: None,
                to_line: refusal.from_line,
                ..refusal
            });
        }
        let Some((x, y)) = meaning::difference(from_tree.shape(), to_tree.shape()) else {
            return Ok(());
        };
        let line =
            |source: &Source, at: Option<usize>| source.line_at(at.unwrap_or(source.text.len()));
        Err(Refusal {
            problem: Problem::Meaning,
            detail: String::new(),
            from_line: Some(line(from, x)),
            to_line: Some(line(to, y)),
        })
    }

    fn relayout(&self, old: &Source, new: &Source, marks: &Marks, width: u16) -> Option<String> {
        relayout::relayout(old, new, marks, width)
    }

    /// The descendant combinator, which may be a line break or a tab as written.
    fn blank_tokens_match(&self) -> bool {
        true
    }

    /// Only the last `;` of a block. Brackets and commas in CSS mean something.
    fn optional(&self, source: &Source, token: usize) -> bool {
        if source.token_text(token) != ";" {
            return false;
        }
        let mut after = source.tokens[token + 1..].iter();
        let next = after.find(|token| token.kind != Kind::Comment);
        next.is_some_and(|next| &source.text[next.range.clone()] == "}")
    }
}

/// Syntax that parses but that we cannot check, such as an unknown at-rule.
fn unchecked(text: &str, parsed: &Parsed) -> Option<Refusal> {
    let (start, detail) = parsed.unchecked()?;
    Some(Refusal {
        problem: Problem::Meaning,
        detail,
        from_line: Some(text[..start.min(text.len())].matches('\n').count() + 1),
        to_line: None,
    })
}

fn syntax_error(text: &str, parsed: &Parsed) -> Refusal {
    let start = parsed.error.flatten();
    let line = start.map(|start| {
        let start = start.min(text.len());
        text[..start].matches('\n').count() + 1
    });
    Refusal {
        problem: Problem::Syntax,
        detail: String::new(),
        from_line: line,
        to_line: None,
    }
}

fn failed(error: impl std::fmt::Display) -> Refusal {
    Refusal {
        problem: Problem::Formatter,
        detail: error.to_string(),
        from_line: None,
        to_line: None,
    }
}

fn bytes(range: TextRange) -> Range<usize> {
    usize::from(range.start())..usize::from(range.end())
}
