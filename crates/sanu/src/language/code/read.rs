//! Reads a side into tokens and blocks from its syntax tree.

use super::{Rules, Spans};
use crate::blocks;
use crate::language::{Problem, Refusal};
use crate::source::{BlockKind, Kind, Source};
use difftastic_matching::tree_sitter::{Node, Parser, Tree};
use std::ops::Range;

pub(crate) fn parse(rules: &Rules, text: &str) -> Tree {
    let mut parser = Parser::new();
    parser
        .set_language(&(rules.grammar)())
        .expect("the vendored grammars match tree-sitter");
    parser.parse(text, None).expect("parsing was not cancelled")
}

/// A side with what the printer and the checks need beside its tokens.
pub(super) struct Read {
    pub source: Source,
    /// For each token, whether a line may break after it, and the sort of break:
    /// `LIST`, `ASSIGN`, `BINARY` or `CHAIN`. At one depth the printer tries the lowest first.
    pub breaks: Vec<Option<u8>>,
}

/// Refuses a text with a syntax error, naming the first, or one the language's own
/// check refuses.
pub(super) fn check(rules: &Rules, text: &str, tree: &Tree) -> Result<(), Refusal> {
    // First, as what it refuses can be what the grammar misreads.
    (rules.check)(text, tree)?;
    if tree.root_node().has_error() {
        let node = first_error(tree);
        let detail = if node.is_missing() || node.byte_range().is_empty() {
            format!("{} expects {:?} here", rules.name, node.kind())
        } else {
            let start: String = text[node.byte_range()].chars().take(20).collect();
            format!("{} cannot read {start:?}", rules.name)
        };
        return Err(Refusal {
            problem: Problem::Syntax,
            detail,
            from_line: Some(node.start_position().row + 1),
            to_line: None,
        });
    }
    Ok(())
}

pub(crate) fn first_error(tree: &Tree) -> Node<'_> {
    let mut cursor = tree.walk();
    loop {
        let node = cursor.node();
        // A leaf can hold an error without being one, as an empty name can.
        let leaf = node.child_count() == 0;
        if node.is_error() || node.is_missing() || leaf && node.has_error() {
            return node;
        }
        if node.has_error() && cursor.goto_first_child() {
            continue;
        }
        while !cursor.goto_next_sibling() {
            if !cursor.goto_parent() {
                return tree.root_node();
            }
        }
    }
}

struct Reader<'a> {
    rules: &'a Rules,
    text: &'a str,
    items: Vec<(Range<usize>, Kind)>,
    /// Where each token after which a line may break starts, with the sort of break.
    break_after: Vec<(usize, u8)>,
    /// Where each token before which a line may break starts.
    break_before: Vec<(usize, u8)>,
    /// The routines and statements, for the moves pass.
    blocks: Vec<blocks::Node>,
    /// The routines we are in, by node id, with their block.
    open: Vec<(usize, usize)>,
    /// `Spans::whole` in text order, with whether each is read yet.
    spans: Vec<(Range<usize>, Kind, bool)>,
    /// Where each node of `Rules::unbroken` starts.
    unbroken: Vec<usize>,
}

pub(super) const LIST: u8 = 0;
pub(super) const ASSIGN: u8 = 1;
pub(super) const BINARY: u8 = 2;
pub(super) const CHAIN: u8 = 3;

pub(super) fn read(rules: &Rules, text: &str, tree: &Tree) -> Read {
    let Spans { mut whole, fixed } = (rules.spans)(text, tree);
    whole.sort_by_key(|(range, _)| range.start);
    let mut reader = Reader {
        rules,
        text,
        items: vec![],
        break_after: vec![],
        break_before: vec![],
        blocks: vec![],
        open: vec![],
        spans: whole
            .into_iter()
            .map(|(range, kind)| (range, kind, false))
            .collect(),
        unbroken: vec![],
    };
    // A loop, not recursion, so that deep nesting cannot use up the stack.
    let mut cursor = tree.walk();
    'tree: loop {
        if reader.visit(cursor.node()) && cursor.goto_first_child() {
            continue;
        }
        loop {
            if cursor.goto_next_sibling() {
                continue 'tree;
            }
            if !cursor.goto_parent() {
                break 'tree;
            }
            let id = cursor.node().id();
            if reader.open.last().is_some_and(|(open, _)| *open == id) {
                reader.open.pop();
            }
        }
    }
    let Reader {
        mut items,
        break_after,
        break_before,
        blocks,
        spans,
        unbroken,
        ..
    } = reader;
    // Nothing else may share a byte with a span read as a token, such as text a
    // parent node's gaps found there.
    let whole: Vec<Range<usize>> = spans
        .into_iter()
        .filter_map(|(range, _, read)| read.then_some(range))
        .collect();
    items.retain(|(range, _)| {
        let after = whole.partition_point(|span| span.end <= range.start);
        whole
            .get(after)
            .is_none_or(|span| span == range || span.start >= range.end)
    });
    // Text that no child covers is read before the children round it.
    items.sort_by_key(|(range, _)| range.start);
    let mut source = Source::new(text.to_owned(), items);
    let mut breaks: Vec<Option<u8>> = vec![None; source.tokens.len()];
    let after = break_after
        .into_iter()
        .map(|(start, sort)| (start, sort, 0));
    let before = break_before
        .into_iter()
        .map(|(start, sort)| (start, sort, 1));
    for (start, sort, back) in after.chain(before) {
        let token = source.token_at(start);
        if source
            .tokens
            .get(token)
            .is_some_and(|t| t.range.start == start)
            && let Some(token) = token.checked_sub(back)
        {
            let old = breaks[token].get_or_insert(sort);
            *old = (*old).min(sort);
        }
    }
    // Never where a line break would put a space where there was none and one
    // means something, as after Swift's `+` in `a+b`.
    for token in 0..breaks.len().saturating_sub(1) {
        if breaks[token].is_some()
            && source.tokens[token].range.end == source.tokens[token + 1].range.start
            && (rules.meaningful_space)(&source, token + 1)
        {
            breaks[token] = None;
        }
    }
    for fixed in &fixed {
        let first = source.token_at(fixed.start);
        let end = source.token_at(fixed.end);
        breaks[first..end.max(first)].fill(None);
    }
    // No break on the line of an unbroken node.
    for start in unbroken {
        let line = source.line_at(start);
        let from = source.line_starts[line - 1];
        let to = source
            .line_starts
            .get(line)
            .map_or(text.len(), |next| next - 1);
        let (first, last) = (source.token_at(from), source.token_at(to));
        for sort in &mut breaks[first..last] {
            *sort = None;
        }
    }
    blocks::build(&mut source, blocks);
    Read { source, breaks }
}

impl Reader<'_> {
    /// Takes in one node. True when its children are still to read.
    fn visit(&mut self, node: Node<'_>) -> bool {
        if node.is_missing() || node.byte_range().is_empty() {
            return false;
        }
        if self.in_span(self.trimmed(node.byte_range())) {
            return false;
        }
        let kind = node.kind();
        if self.rules.unbroken.contains(&kind) {
            self.unbroken.push(node.start_byte());
        }
        if self.rules.comments.contains(&kind) {
            self.push(node.byte_range(), Kind::Comment);
            return false;
        }
        if let Some((_, protected)) = self.rules.protected.iter().find(|(it, _)| *it == kind) {
            let range = node.byte_range();
            if self.rules.protected_spaces {
                // The line break it starts with ends the line before.
                let text = &self.text[range.clone()];
                let skip = text.len()
                    - text
                        .strip_prefix('\n')
                        .or(text.strip_prefix("\r\n"))
                        .unwrap_or(text)
                        .len();
                if !text[skip..].trim().is_empty() {
                    self.items.push((range.start + skip..range.end, *protected));
                }
            } else {
                self.push(range, *protected);
            }
            return false;
        }
        if node.child_count() == 0 {
            let kind = self.leaf(node);
            self.push(node.byte_range(), kind);
            return false;
        }
        self.gaps(node);
        if self.rules.lists.contains(&kind) && !node.has_error() {
            let mut cursor = node.walk();
            for (index, child) in node.children(&mut cursor).enumerate() {
                let opens = index == 0 && matches!(child.kind(), "(" | "[" | "{" | "<");
                if opens || child.kind() == "," {
                    self.break_after.push((child.start_byte(), LIST));
                }
            }
            // A line break before the closing bracket means nothing either. The
            // printer never breaks there, so this only tells the checks.
            let close = node.children(&mut cursor).last();
            if let Some(close) = close.filter(|it| matches!(it.kind(), ")" | "]" | "}")) {
                self.break_before.push((close.start_byte(), LIST));
            }
        }
        if self.rules.binary.contains(&kind) && !node.has_error() {
            let mut cursor = node.walk();
            let operator = node.children(&mut cursor).find(|child| {
                !child.is_named() && !matches!(child.kind(), "(" | ")" | "[" | "]" | "{" | "}")
            });
            if let Some(operator) = operator {
                self.break_after.push((operator.start_byte(), BINARY));
            }
        }
        if self.rules.assignments.contains(&kind) && !node.has_error() {
            let mut cursor = node.walk();
            let equals = node
                .children(&mut cursor)
                .find(|child| matches!(child.kind(), "=" | ":="));
            let operator = node.child_by_field_name("operator").or(equals);
            // A grammar without fields, such as Kotlin's: the node after the `=`.
            let value = node
                .child_by_field_name("value")
                .or_else(|| node.child_by_field_name("right"))
                .or_else(|| operator.and_then(|operator| operator.next_named_sibling()));
            // A list with no bracket of its own, as Go's `expression_list`, has none
            // to break after, so the line may break after the sign instead.
            let listed = value.is_some_and(|value| {
                self.rules.lists.contains(&value.kind())
                    && value
                        .child(0)
                        .is_some_and(|first| matches!(first.kind(), "(" | "[" | "{" | "<"))
            });
            if let Some(operator) = operator.filter(|_| value.is_some() && !listed) {
                self.break_after.push((operator.start_byte(), ASSIGN));
            }
        }
        // Only where a member is taken from another, so that `a.b().c()` breaks
        // before `.c` and `System.out.println` stays whole.
        let suffixes = self.rules.chain_suffixes;
        let object = node
            .child_by_field_name("object")
            .or_else(|| node.child_by_field_name("receiver"))
            .or_else(|| {
                let first = !suffixes.is_empty() || !self.rules.chain_objects.is_empty();
                node.named_child(0).filter(|_| first)
            });
        let objects = match self.rules.chain_objects {
            [] => self.rules.chains,
            objects => objects,
        };
        let chained = object.is_some_and(|object| objects.contains(&object.kind()));
        if chained && self.rules.chains.contains(&kind) && !node.has_error() {
            let mut cursor = node.walk();
            for child in node.children(&mut cursor) {
                let sign = match suffixes.contains(&child.kind()) {
                    true => child.child(0),
                    false => Some(child),
                };
                if let Some(sign) = sign.filter(|it| self.rules.chain_signs.contains(&it.kind())) {
                    self.break_before.push((sign.start_byte(), CHAIN));
                }
            }
        }
        if self.rules.routines.contains(&kind) || self.rules.statements.contains(&kind) {
            let body = body(self.rules, node);
            self.blocks.push(blocks::Node {
                kind: BlockKind::Statement,
                bytes: node.byte_range(),
                body: body.map_or(node.end_byte(), |body| body.start_byte()),
                parent: self.open.last().map(|(_, block)| *block),
            });
            self.open.push((node.id(), self.blocks.len() - 1));
        }
        true
    }

    /// Whether these bytes lie in one of `Rules::spans`, which the first node in it
    /// reads as one token, byte for byte with any spaces at its ends.
    fn in_span(&mut self, range: Range<usize>) -> bool {
        let after = self
            .spans
            .partition_point(|(span, ..)| span.start <= range.start);
        let Some(index) = after.checked_sub(1) else {
            return false;
        };
        let (span, kind, read) = &self.spans[index];
        if range.end > span.end {
            return false;
        }
        if !read {
            let (span, kind) = (span.clone(), *kind);
            self.spans[index].2 = true;
            self.items.push((span, kind));
        }
        true
    }

    /// Text inside a node that no child covers, such as the dots of a Kotlin
    /// import, which its grammar hides. Each run of it between spaces is a token.
    fn gaps(&mut self, node: Node<'_>) {
        let mut at = node.start_byte();
        let mut cursor = node.walk();
        let ends = node.children(&mut cursor).map(|child| child.byte_range());
        let ends = ends.chain(std::iter::once(node.end_byte()..node.end_byte()));
        let mut runs = vec![];
        for child in ends.collect::<Vec<_>>() {
            if child.start > at {
                let mut start = None;
                for (offset, c) in self.text[at..child.start].char_indices() {
                    match (c.is_whitespace(), start) {
                        (false, None) => start = Some(at + offset),
                        (true, Some(from)) => {
                            runs.push(from..at + offset);
                            start = None;
                        }
                        _ => {}
                    }
                }
                if let Some(from) = start {
                    runs.push(from..child.start);
                }
            }
            at = at.max(child.end);
        }
        // Text in one of `Rules::spans` is part of that token.
        for run in runs {
            let inside = self
                .spans
                .iter()
                .any(|(span, ..)| span.contains(&run.start));
            if !inside {
                self.items.push((run, Kind::Punctuation));
            }
        }
    }

    fn leaf(&self, node: Node<'_>) -> Kind {
        let kind = node.kind();
        let text = &self.text[node.byte_range()];
        let in_angles = || {
            node.parent()
                .is_some_and(|parent| self.rules.angle_brackets.contains(&parent.kind()))
        };
        match kind {
            "(" | "[" | "{" => Kind::Open,
            ")" | "]" | "}" => Kind::Close,
            "<" if in_angles() => Kind::Open,
            ">" if in_angles() => Kind::Close,
            "," => Kind::Comma,
            _ if node.is_error() => Kind::Punctuation,
            _ if !node.is_named() => {
                let word = text.starts_with(|c: char| c.is_alphabetic() || c == '_')
                    && text.chars().all(|c| c.is_alphanumeric() || c == '_');
                if word {
                    Kind::Keyword
                } else {
                    Kind::Punctuation
                }
            }
            _ if kind.contains("identifier") => Kind::Name,
            _ if starts_number(text) => Kind::Number,
            _ if text.chars().all(char::is_alphabetic) && kind != "identifier" => {
                // `true`, `null`, `this` and `void` are named leaves of their own kind.
                if kind.contains("name") {
                    Kind::Name
                } else {
                    Kind::Keyword
                }
            }
            _ => Kind::Name,
        }
    }

    /// A leaf may come with spaces round it after an error, and a token has none.
    fn push(&mut self, range: Range<usize>, kind: Kind) {
        let range = self.trimmed(range);
        if !range.is_empty() {
            self.items.push((range, kind));
        }
    }

    /// These bytes without the spaces at their ends.
    fn trimmed(&self, range: Range<usize>) -> Range<usize> {
        let text = &self.text[range.clone()];
        let start = range.start + (text.len() - text.trim_start().len());
        let end = range.end - (text.len() - text.trim_end().len());
        start..end.max(start)
    }
}

/// Where the body of a routine or statement is: its `body` field, or else its
/// first direct child of a kind in `Rules::bodies`.
pub(super) fn body<'a>(rules: &Rules, node: Node<'a>) -> Option<Node<'a>> {
    node.child_by_field_name("body").or_else(|| {
        let mut cursor = node.walk();
        let mut children = node.children(&mut cursor);
        children.find(|child| rules.bodies.contains(&child.kind()))
    })
}

fn starts_number(text: &str) -> bool {
    let mut chars = text.chars();
    match chars.next() {
        Some(c) if c.is_ascii_digit() => true,
        Some('.') => chars.next().is_some_and(|c| c.is_ascii_digit()),
        _ => false,
    }
}
