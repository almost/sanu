use super::words::without_margin;
use crate::source::{Kind, Source};
use std::collections::HashMap;

/// A number for each token of both texts. Two tokens have the same number when
/// one can match the other.
pub struct Keys {
    pub old: Vec<u32>,
    pub new: Vec<u32>,
}

#[derive(PartialEq, Eq, Hash)]
enum Key<'a> {
    Whole(Kind, &'a str),
    /// A docstring or comment over several lines.
    Lines(Kind, Vec<&'a str>),
}

impl Keys {
    pub fn new(old: &Source, new: &Source) -> Keys {
        let mut numbers = HashMap::new();
        Keys {
            old: number(old, &mut numbers),
            new: number(new, &mut numbers),
        }
    }
}

fn number<'a>(source: &'a Source, numbers: &mut HashMap<Key<'a>, u32>) -> Vec<u32> {
    let mut number = |index: usize| {
        let kind = source.tokens[index].kind;
        let key = match without_margin(source, index) {
            lines if lines.len() > 1 => {
                let lines = lines.into_iter().map(|line| &source.text[line]);
                Key::Lines(kind, lines.collect())
            }
            // A string can become a docstring by its place alone.
            _ if kind == Kind::Docstring => Key::Whole(Kind::String, source.token_text(index)),
            _ => Key::Whole(kind, source.token_text(index)),
        };
        let next = numbers.len() as u32;
        *numbers.entry(key).or_insert(next)
    };
    (0..source.tokens.len()).map(&mut number).collect()
}
