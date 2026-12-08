use super::{Brackets, Rules};
use crate::marks::Link;
use crate::source::{Kind, Source};
use std::ops::Range;

/// One of the two texts, with what its layout says of each token.
pub struct Side<'a> {
    pub source: &'a Source,
    /// The last token of what starts here: a bracket pair, an f-string, or the token.
    pub ends: Vec<usize>,
    /// The token before this one that is no comment.
    pub before: Vec<Option<usize>>,
    /// Whether a line ends between `before` and this token.
    pub breaks: Vec<bool>,
    /// The indentation of the line that holds each token. A line inside a string
    /// does not count.
    pub indents: Vec<usize>,
    /// Inside an f-string, where nothing may move.
    pub fixed: Vec<bool>,
    /// The opening bracket round each token.
    pub inside: Vec<Option<usize>>,
    /// For each bracket, the commas that part its entries, in order. The comma
    /// after the last entry is not one of them.
    pub commas: Vec<Vec<usize>>,
    /// Has such a last comma, by its opening bracket.
    pub last_comma: Vec<Option<usize>>,
    /// What the language says of each pair of brackets.
    pub brackets: Brackets,
    /// How many line breaks, comments, and columns on one line come before each token.
    breaks_before: Vec<usize>,
    comments_before: Vec<usize>,
    columns_before: Vec<usize>,
    /// The columns after each token on its line.
    rest: Vec<usize>,
}

impl<'a> Side<'a> {
    pub fn new(rules: &dyn Rules, source: &'a Source) -> Side<'a> {
        let count = source.tokens.len();
        let mut side = Side {
            source,
            ends: (0..count).collect(),
            before: vec![None; count],
            breaks: vec![false; count],
            indents: vec![0; count],
            fixed: vec![false; count],
            inside: vec![None; count],
            commas: vec![vec![]; count],
            last_comma: vec![None; count],
            brackets: rules.brackets(source),
            breaks_before: vec![0; count + 1],
            comments_before: vec![0; count + 1],
            columns_before: vec![0; count + 1],
            rest: vec![0; count],
        };
        side.find_ends();
        side.read_layout();
        side.measure();
        side.find_commas(rules);
        side
    }

    fn find_ends(&mut self) {
        let mut strings = vec![];
        for (index, token) in self.source.tokens.iter().enumerate() {
            self.fixed[index] = !strings.is_empty();
            match token.kind {
                Kind::StringStart => strings.push(index),
                Kind::StringEnd => {
                    if let Some(start) = strings.pop() {
                        self.ends[start] = index;
                    }
                }
                Kind::Open => self.ends[index] = token.mate.unwrap_or(index),
                _ => {}
            }
        }
    }

    fn read_layout(&mut self) {
        let (mut before, mut breaks, mut indent) = (None, false, 0);
        let mut open: Vec<usize> = vec![];
        for (index, token) in self.source.tokens.iter().enumerate() {
            let gap = self.gap(index);
            if !self.fixed[index]
                && let Some(end) = gap
                    .rfind('\n')
                    .map(|at| at + 1)
                    .or((index == 0).then_some(0))
            {
                breaks |= index > 0;
                indent = gap.len() - end;
            }
            self.before[index] = before;
            self.breaks[index] = breaks;
            self.indents[index] = indent;
            while open.last().is_some_and(|open| self.ends[*open] < index) {
                open.pop();
            }
            let round = open.iter().rev().find(|open| self.ends[**open] != index);
            self.inside[index] = round.copied();
            if token.kind == Kind::Open && token.mate.is_some() && !self.fixed[index] {
                open.push(index);
            }
            if token.kind != Kind::Comment {
                (before, breaks) = (Some(index), false);
            }
        }
    }

    fn measure(&mut self) {
        for index in 0..self.source.tokens.len() {
            let is_comment = self.source.tokens[index].kind == Kind::Comment;
            let is_break = self.breaks[index] && !is_comment;
            self.breaks_before[index + 1] = self.breaks_before[index] + usize::from(is_break);
            self.comments_before[index + 1] = self.comments_before[index] + usize::from(is_comment);
            let columns = self.joined_gap(index).chars().count() + self.width(index);
            self.columns_before[index + 1] = self.columns_before[index] + columns;
        }
        for index in (1..self.source.tokens.len()).rev() {
            let gap = self.gap(index);
            if !gap.contains('\n') {
                self.rest[index - 1] = self.rest[index] + gap.len() + self.width(index);
            }
        }
    }

    fn find_commas(&mut self, rules: &dyn Rules) {
        for open in 0..self.source.tokens.len() {
            if self.source.tokens[open].kind != Kind::Open || self.fixed[open] {
                continue;
            }
            let mut commas = vec![];
            let mut until = None;
            for token in self.direct(open + 1..self.ends[open]) {
                let text = self.source.token_text(token);
                if until == Some(text) {
                    until = None;
                } else if until.is_none() {
                    until = rules.commas_belong_until(text);
                    if self.source.tokens[token].kind == Kind::Comma && self.brackets.parts[token] {
                        commas.push(token);
                    }
                }
            }
            if let Some(last) = commas.last()
                && self.ends[open] > open
                && self.before[self.ends[open]] == Some(*last)
            {
                self.last_comma[open] = commas.pop();
            }
            self.commas[open] = commas;
        }
    }

    /// The tokens of a range that are in no brackets or f-string of their own.
    pub fn direct(&self, range: Range<usize>) -> impl Iterator<Item = usize> + '_ {
        let mut next = range.start;
        std::iter::from_fn(move || {
            let token = next;
            (token < range.end).then(|| {
                next = self.ends[token] + 1;
                token
            })
        })
    }

    pub fn next_code(&self, token: usize) -> Option<usize> {
        let mut rest = token + 1..self.source.tokens.len();
        rest.find(|token| self.source.tokens[*token].kind != Kind::Comment)
    }

    /// Whether this token is the first of an entry in these brackets.
    pub fn starts_entry(&self, open: usize, token: usize) -> bool {
        self.before[token].is_some_and(|before| {
            before == open || self.commas[open].binary_search(&before).is_ok()
        })
    }

    /// What is between a token and the one before it.
    pub fn gap(&self, token: usize) -> &'a str {
        let start = match token {
            0 => 0,
            _ => self.source.tokens[token - 1].range.end,
        };
        &self.source.text[start..self.source.tokens[token].range.start]
    }

    /// The same, when a line no longer ends there.
    pub fn joined_gap(&self, token: usize) -> &'a str {
        let gap = self.gap(token);
        if !gap.contains('\n') {
            return gap;
        }
        let after_open = token > 0 && self.source.tokens[token - 1].kind == Kind::Open;
        let closes = self.source.tokens[token].kind == Kind::Close;
        let open = match after_open {
            true => Some(token - 1),
            false if closes => self.source.tokens[token].mate,
            false => None,
        };
        // Brackets with nothing in them have no space inside.
        let padded = !(after_open && closes) && open.is_some_and(|open| self.brackets.padded[open]);
        match after_open || closes || matches!(self.source.token_text(token), "." | ",") {
            true if padded => " ",
            true => "",
            false => " ",
        }
    }

    /// The columns of a token. Of a string over several lines, only those of the first.
    fn width(&self, token: usize) -> usize {
        let text = self.source.token_text(token);
        text.lines().next().unwrap_or_default().chars().count()
    }

    /// How long this code would be on one line.
    pub fn columns(&self, tokens: Range<usize>) -> usize {
        if tokens.is_empty() {
            return 0;
        }
        self.columns_before[tokens.end]
            - self.columns_before[tokens.start]
            - self.joined_gap(tokens.start).chars().count()
    }

    /// How far in a token starts.
    pub fn start_column(&self, token: usize) -> usize {
        let text = &self.source.text[..self.source.tokens[token].range.start];
        let line = text.rfind('\n').map_or(0, |at| at + 1);
        text[line..].chars().count()
    }

    pub fn rest(&self, token: usize) -> usize {
        self.rest[token]
    }

    /// Whether a line ends between two of these tokens.
    pub fn is_broken(&self, tokens: Range<usize>) -> bool {
        !tokens.is_empty() && self.breaks_before[tokens.end] > self.breaks_before[tokens.start + 1]
    }

    pub fn has_comment(&self, tokens: Range<usize>) -> bool {
        self.comments_before[tokens.end] > self.comments_before[tokens.start]
    }
}

/// The new token that each old one became.
pub fn partners(old: &Source, new: &Source, links: &[Link]) -> Vec<Option<usize>> {
    let over = |source: &Source, offset| source.tokens.partition_point(|it| it.range.end <= offset);
    let mut partners = vec![None; old.tokens.len()];
    let mut taken = vec![false; new.tokens.len()];
    for link in links {
        let (a, b) = (over(old, link.old.start), over(new, link.new.start));
        if partners[a].is_none() && !taken[b] {
            partners[a] = Some(b);
            taken[b] = true;
        }
    }
    partners
}
