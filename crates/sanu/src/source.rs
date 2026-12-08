use crate::walk::docstring::columns;
use std::borrow::Cow;
use std::ops::Range;

/// A text with its tokens and blocks. Positions are bytes into `text`, which
/// has only `\n` line endings.
#[derive(Clone, Debug)]
pub struct Source {
    pub text: String,
    /// Where each line starts. The first is 0, and a newline at the very end
    /// starts no line.
    pub line_starts: Vec<usize>,
    /// In order, and never over the spaces between them, but for `Kind::Space`.
    pub tokens: Vec<Token>,
    /// In order of where they start, so a parent comes before its children.
    pub blocks: Vec<Block>,
    /// The reader found a syntax error. Only a plug-in that needs to know sets it.
    pub syntax_error: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Token {
    pub range: Range<usize>,
    pub kind: Kind,
    /// The token that closes this bracket, or opens it.
    pub mate: Option<usize>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Kind {
    Name,
    Keyword,
    Number,
    /// A whole string, with its prefix and quotes.
    String,
    /// A string that documents a module, class or function. The formatter may
    /// change its indentation.
    Docstring,
    /// An f-string or template is a start, then text and code, then an end.
    StringStart,
    StringText,
    StringEnd,
    Regex,
    /// The name of a property where the formatter may put quotes round it or take
    /// them off, with its quotes.
    Property,
    /// One word of the text inside a JSX element.
    JsxText,
    /// A `{" "}`, which the formatter writes for a space where a line ends.
    JsxSpace,
    Comment,
    /// The angle brackets of types and of JSX tags are brackets too, and `${` is one.
    Open,
    Close,
    Comma,
    /// Every other sign, operators too.
    Punctuation,
    /// One word of a file that has no plug-in.
    Text,
    /// A run of spaces or one line ending, in a file that has no plug-in. There we
    /// cannot say which spaces mean something.
    Space,
}

/// Code that stands as one thing, with token positions into `Source::tokens`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Block {
    pub kind: BlockKind,
    pub tokens: Range<usize>,
    /// The part before the body, such as `if x:` or `if (x) {`. A simple statement
    /// is all header, even when a function inside it has statements.
    pub header: Range<usize>,
    pub parent: Option<usize>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum BlockKind {
    Statement,
    /// An `elif`, `else`, `except`, `catch`, `finally` or `case` with its body. Its parent
    /// is the statement it belongs to. It is a block because an `else` can move
    /// from one `if` to another by its indentation alone.
    Clause,
    /// A JSX element, with its opening tag as the header. The last token is the `>`
    /// of its closing tag, whose mate is where that tag starts.
    Element,
}

impl Source {
    /// The plug-in gives the tokens in order. The mates of brackets come from here.
    pub fn new(text: String, tokens: Vec<(Range<usize>, Kind)>) -> Source {
        let line_starts = std::iter::once(0)
            .chain(text.match_indices('\n').map(|(at, _)| at + 1))
            .filter(|start| *start == 0 || *start < text.len())
            .collect();
        let mut tokens: Vec<Token> = tokens
            .into_iter()
            .map(|(range, kind)| Token {
                range,
                kind,
                mate: None,
            })
            .collect();
        pair_brackets(&text, &mut tokens);
        Source {
            text,
            line_starts,
            tokens,
            blocks: vec![],
            syntax_error: false,
        }
    }

    pub fn token_text(&self, token: usize) -> &str {
        &self.text[self.tokens[token].range.clone()]
    }

    /// Some tokens as a text of their own, with the lines they are on. Their brackets
    /// must be in there with them.
    pub fn part(&self, tokens: Range<usize>) -> Source {
        let start = self.part_start(&tokens);
        let end = tokens.end.checked_sub(1);
        let end = end.map_or(start, |last| self.tokens[last].range.end.max(start));
        let lines = self.line_at(start) - 1..self.line_at(end.max(start + 1) - 1);
        let first = self
            .blocks
            .partition_point(|block| block.tokens.start < tokens.start);
        let inside = |block: &&Block| block.tokens.end <= tokens.end;
        let after = self
            .blocks
            .partition_point(|block| block.tokens.start < tokens.end);
        let shifted = |it: &Range<usize>| it.start - tokens.start..it.end - tokens.start;
        Source {
            text: self.text[start..end].to_string(),
            line_starts: self.line_starts[lines]
                .iter()
                .map(|line| line - start)
                .collect(),
            tokens: self.tokens[tokens.clone()]
                .iter()
                .map(|token| Token {
                    range: token.range.start - start..token.range.end - start,
                    kind: token.kind,
                    mate: token
                        .mate
                        .filter(|mate| tokens.contains(mate))
                        .map(|mate| mate - tokens.start),
                })
                .collect(),
            blocks: self.blocks[first..after]
                .iter()
                .filter(inside)
                .map(|block| Block {
                    kind: block.kind,
                    tokens: shifted(&block.tokens),
                    header: shifted(&block.header),
                    parent: block.parent.and_then(|parent| parent.checked_sub(first)),
                })
                .collect(),
            syntax_error: self.syntax_error,
        }
    }

    /// The byte that `part` starts at.
    pub fn part_start(&self, tokens: &Range<usize>) -> usize {
        let start = self.tokens.get(tokens.start);
        let start = start.map_or(self.text.len(), |token| token.range.start);
        self.line_starts[self.line_at(start) - 1]
    }

    /// The tokens of a range that are in no brackets of their own. It steps over
    /// what is in brackets.
    pub fn direct(&self, range: Range<usize>) -> impl Iterator<Item = usize> + '_ {
        let mut next = range.start;
        std::iter::from_fn(move || {
            let token = next;
            next = match self.tokens.get(token)?.mate {
                Some(mate) if mate > token => mate + 1,
                _ => token + 1,
            };
            (token < range.end).then_some(token)
        })
    }

    /// The line that holds this byte, counted from 1.
    pub fn line_at(&self, offset: usize) -> usize {
        self.line_starts.partition_point(|start| *start <= offset)
    }

    /// How far in the line that holds this byte starts, in columns.
    pub fn indent_at(&self, offset: usize) -> usize {
        let line = &self.text[self.line_starts[self.line_at(offset) - 1]..];
        let spaces = line.len() - line.trim_start_matches([' ', '\t']).len();
        columns(&line[..spaces])
    }

    /// The first token that starts at or after this byte.
    pub fn token_at(&self, offset: usize) -> usize {
        self.tokens
            .partition_point(|token| token.range.start < offset)
    }
}

/// A file with a syntax error may have brackets without a mate.
fn pair_brackets(text: &str, tokens: &mut [Token]) {
    let mut open = vec![];
    for index in 0..tokens.len() {
        match tokens[index].kind {
            Kind::Open => open.push(index),
            Kind::Close => {
                let Some(mate) = open.pop() else { continue };
                let sign = |token: &Token| &text[token.range.clone()];
                let (opening, closing) = (sign(&tokens[mate]), sign(&tokens[index]));
                if matches!(
                    (opening, closing),
                    ("(", ")") | ("[", "]") | ("{" | "${", "}") | ("<", ">")
                ) {
                    tokens[mate].mate = Some(index);
                    tokens[index].mate = Some(mate);
                } else {
                    open.push(mate);
                }
            }
            _ => {}
        }
    }
}

/// `Source` wants texts like this. It keeps every line number.
pub fn with_plain_newlines(text: &str) -> Cow<'_, str> {
    if text.contains("\r\n") {
        Cow::Owned(text.replace("\r\n", "\n"))
    } else {
        Cow::Borrowed(text)
    }
}
