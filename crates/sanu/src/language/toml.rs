mod format;

use super::{Plugin, Problem, Refusal};
use crate::marks::Marks;
use crate::matcher::{Match, Matches};
use crate::source::{Block, BlockKind, Kind, Source};
use difftastic_matching::tree_sitter::{Node, Parser, Tree};
use std::ops::Range;

pub struct Toml;

// Keep the recursive layout within the stack available to a serve worker.
const MAX_DEPTH: usize = 128;

fn parse(text: &str) -> Tree {
    let mut parser = Parser::new();
    parser
        .set_language(&difftastic_matching::tree_sitter_toml_ng::LANGUAGE.into())
        .expect("the vendored TOML grammar matches tree-sitter");
    parser.parse(text, None).expect("parsing was not cancelled")
}

pub(crate) fn parse_check(text: &str) -> Result<(), Refusal> {
    check(&parse(text))
}

fn check(tree: &Tree) -> Result<(), Refusal> {
    let mut node = tree.root_node();
    if !node.has_error() {
        if node.descendant_count() < MAX_DEPTH {
            return Ok(());
        }
        let mut cursor = tree.walk();
        let mut depth = 0;
        loop {
            if cursor.goto_first_child() {
                depth += 1;
                if depth >= MAX_DEPTH {
                    return Err(Refusal {
                        problem: Problem::Formatter,
                        detail: "TOML nesting is too deep to lay out".into(),
                        from_line: Some(cursor.node().start_position().row + 1),
                        to_line: None,
                    });
                }
                continue;
            }
            while !cursor.goto_next_sibling() {
                if !cursor.goto_parent() {
                    return Ok(());
                }
                depth -= 1;
            }
        }
    }
    while let Some(child) = node
        .children(&mut node.walk())
        .find(|child| child.has_error())
    {
        node = child;
    }
    Err(Refusal {
        problem: Problem::Syntax,
        detail: format!("unexpected or missing {}", node.kind()),
        from_line: Some(node.start_position().row + 1),
        to_line: None,
    })
}

#[derive(Default)]
struct Tokens {
    items: Vec<(Range<usize>, Kind)>,
    blocks: Vec<Block>,
}

impl Tokens {
    fn visit(&mut self, node: Node<'_>, parent: Option<usize>, depth: usize) {
        if node.is_missing() || node.byte_range().is_empty() {
            return;
        }
        let kind = match node.kind() {
            _ if depth >= MAX_DEPTH => Kind::Text,
            "bare_key" | "quoted_key" => Kind::Name,
            "boolean" => Kind::Keyword,
            "integer" | "float" | "offset_date_time" | "local_date_time" | "local_date"
            | "local_time" => Kind::Number,
            "string" => Kind::String,
            "comment" => Kind::Comment,
            "," => Kind::Comma,
            "[" | "]" if node.parent().is_some_and(|p| p.kind() == "array") => {
                if node.kind() == "[" {
                    Kind::Open
                } else {
                    Kind::Close
                }
            }
            "{" => Kind::Open,
            "}" => Kind::Close,
            _ if node.child_count() > 0 || node.kind() == "document" => {
                let table = matches!(node.kind(), "table" | "table_array_element");
                let pair = node.kind() == "pair"
                    && node.parent().is_some_and(|p| p.kind() != "inline_table");
                let block = (table || pair).then(|| {
                    let start = self.items.len();
                    self.blocks.push(Block {
                        kind: BlockKind::Statement,
                        tokens: start..start,
                        header: start..start,
                        parent,
                    });
                    self.blocks.len() - 1
                });
                for child in node.children(&mut node.walk()) {
                    self.visit(child, block.or(parent), depth + 1);
                    if table && matches!(child.kind(), "]" | "]]") {
                        self.blocks[block.unwrap()].header.end = self.items.len();
                    }
                }
                if let Some(index) = block {
                    self.blocks[index].tokens.end = self.items.len();
                    if pair {
                        self.blocks[index].header.end = self.items.len();
                    }
                }
                return;
            }
            _ => Kind::Punctuation,
        };
        self.items.push((node.byte_range(), kind));
    }
}

fn source(text: &str, tree: &Tree) -> Source {
    let mut tokens = Tokens::default();
    tokens.visit(tree.root_node(), None, 0);
    let mut source = Source::new(text.to_owned(), tokens.items);
    source.blocks = tokens.blocks;
    source
}

/// A version or dependency string is one review token, including its quotes.
fn mark_strings(matches: &mut Matches, old: &Source, new: &Source) {
    for (source, side) in [(old, &mut matches.old), (new, &mut matches.new)] {
        for (token, found) in source.tokens.iter().zip(side) {
            if token.kind == Kind::String && matches!(found, Match::Partly { .. }) {
                *found = Match::Changed;
            }
        }
    }
}

fn final_comma(source: &Source, index: usize) -> bool {
    source.tokens[index].kind == Kind::Comma
        && (index + 1..source.tokens.len())
            .find(|&i| source.tokens[i].kind != Kind::Comment)
            .is_some_and(|i| source.tokens[i].kind == Kind::Close && source.token_text(i) == "]")
}

fn inline_comment(source: &Source, index: usize) -> bool {
    index > 0
        && !source.text[source.tokens[index - 1].range.end..source.tokens[index].range.start]
            .contains('\n')
}

// Compare tokens after both texts have passed the grammar check.
fn same_tokens(from: &Source, to: &Source) -> Result<(), Refusal> {
    let significant = |s: &Source, i| !final_comma(s, i);
    let mut a = (0..from.tokens.len()).filter(|&i| significant(from, i));
    let mut b = (0..to.tokens.len()).filter(|&i| significant(to, i));
    loop {
        let (i, j) = (a.next(), b.next());
        match (i, j) {
            (None, None) => return Ok(()),
            (Some(i), Some(j))
                if from.tokens[i].kind == to.tokens[j].kind
                    && from.token_text(i) == to.token_text(j)
                    && (from.tokens[i].kind != Kind::Comment
                        || inline_comment(from, i) == inline_comment(to, j)) => {}
            _ => {
                return Err(Refusal {
                    problem: Problem::Meaning,
                    detail: "TOML token or comment placement changed".into(),
                    from_line: i.map(|i| from.line_at(from.tokens[i].range.start)),
                    to_line: j.map(|j| to.line_at(to.tokens[j].range.start)),
                });
            }
        }
    }
}

impl Plugin for Toml {
    fn keep_crlf(&self) -> bool {
        true
    }
    fn table_moves(&self) -> bool {
        true
    }
    fn equivalent_layouts(&self, old: &Source, new: &Source) -> bool {
        same_tokens(old, new).is_ok()
    }

    fn require_checked_breaks(&self) -> bool {
        true
    }

    fn finish_matches(&self, matched: &mut Matches, old: &Source, new: &Source) {
        mark_strings(matched, old, new);
    }

    fn read(&self, text: &str) -> Source {
        source(text, &parse(text))
    }

    fn format(&self, text: &str, width: u16) -> Result<String, Refusal> {
        let tree = parse(text);
        check(&tree)?;
        Ok(format::write(
            &source(text, &tree),
            width,
            &Default::default(),
        ))
    }

    fn same_meaning(&self, from: &Source, to: &Source) -> Result<(), Refusal> {
        parse_check(&from.text)?;
        parse_check(&to.text)?;
        same_tokens(from, to)
    }

    fn optional(&self, source: &Source, token: usize) -> bool {
        final_comma(source, token)
    }

    fn relayout(&self, old: &Source, new: &Source, marks: &Marks, width: u16) -> Option<String> {
        let mut breaks = std::collections::HashMap::new();
        for link in &marks.links {
            let i = old.token_at(link.old.start);
            let j = new.token_at(link.new.start);
            if old
                .tokens
                .get(i)
                .is_some_and(|t| t.kind == Kind::Open && t.range == link.old)
                && new
                    .tokens
                    .get(j)
                    .is_some_and(|t| t.kind == Kind::Open && t.range == link.new)
                && old.token_text(i) == "["
                && new.token_text(j) == "["
                && let Some(close) = new.tokens[j].mate
            {
                breaks.insert(
                    i,
                    new.line_at(link.new.start) != new.line_at(new.tokens[close].range.start),
                );
            }
        }
        (!breaks.is_empty()).then(|| format::write(old, width, &breaks))
    }
}
