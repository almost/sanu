use super::text::{Rules, marks};
use crate::language::Plugin;
use crate::source::{Kind, Source};
use std::ops::Range;

/// One of the two layouts, sorted into what must be the same in both, what may
/// come and go, and the comments.
pub struct Side<'a> {
    pub source: &'a Source,
    pub elements: Vec<Element>,
    /// Each optional token, with the element that comes after it.
    pub optional: Vec<(usize, usize)>,
    pub comments: Vec<Element>,
    /// For each element, and for the end, how many pairs came before it. Optional
    /// tokens of the two sides are in the same place when this is the same.
    pub places: Vec<usize>,
}

/// A token, or a part of a string, as `"a" "b"` may become `"ab"`.
pub struct Element {
    pub token: usize,
    pub range: Range<usize>,
    pub part: Part,
}

#[derive(Clone, Copy)]
pub enum Part {
    Code(Kind),
    Docstring,
    Property,
    /// The prefix and the quotes that start a string.
    Opening,
    Text(Rules),
    /// The quotes that end it. When `joined`, the next element opens another
    /// part of the same string.
    Closing {
        joined: bool,
    },
}

impl<'a> Side<'a> {
    pub fn new(plugin: &dyn Plugin, source: &'a Source) -> Side<'a> {
        let mut side = Side {
            source,
            elements: Vec::with_capacity(source.tokens.len()),
            optional: vec![],
            comments: vec![],
            places: vec![],
        };
        let joins = plugin.joins_strings();
        let python_literals = plugin.python_literals();
        // The rules of each f-string or template we are inside.
        let mut inside = vec![];
        for (index, token) in source.tokens.iter().enumerate() {
            let range = token.range.clone();
            let text = source.token_text(index);
            match token.kind {
                Kind::Comment => side.comments.push(Element {
                    token: index,
                    range,
                    part: Part::Code(Kind::Comment),
                }),
                Kind::String => {
                    let (opening, closing, rules) = marks(text, python_literals);
                    let content = range.start + opening..range.end - closing;
                    side.open(index, range.start..content.start, joins);
                    if !content.is_empty() {
                        side.push(index, content.clone(), Part::Text(rules));
                    }
                    side.push(index, content.end..range.end, CLOSING);
                }
                Kind::StringStart => {
                    inside.push(marks(text, python_literals).2);
                    side.open(index, range, joins);
                }
                Kind::StringText => {
                    let rules = inside.last().copied().unwrap_or_default();
                    side.push(index, range, Part::Text(rules));
                }
                Kind::StringEnd => {
                    inside.pop();
                    side.push(index, range, CLOSING);
                }
                Kind::Docstring => side.push(index, range, Part::Docstring),
                Kind::Property => side.push(index, range, Part::Property),
                _ if plugin.optional(source, index) => {
                    side.optional.push((index, side.elements.len()));
                }
                kind => side.push(index, range, Part::Code(kind)),
            }
        }
        side.places = vec![0; side.elements.len() + 1];
        side
    }

    fn push(&mut self, token: usize, range: Range<usize>, part: Part) {
        self.elements.push(Element { token, range, part });
    }

    fn open(&mut self, token: usize, range: Range<usize>, joins: bool) {
        let here = self.elements.len();
        let optional_between = self.optional.last().is_some_and(|(_, next)| *next == here);
        if joins
            && !optional_between
            && let Some(last) = self.elements.last_mut()
            && let Part::Closing { joined } = &mut last.part
            // A semicolon can become a newline between two string statements.
            && self.source.blocks.binary_search_by_key(&token, |block| block.tokens.start).is_err()
        {
            *joined = true;
        }
        self.push(token, range, Part::Opening);
    }
}

const CLOSING: Part = Part::Closing { joined: false };
