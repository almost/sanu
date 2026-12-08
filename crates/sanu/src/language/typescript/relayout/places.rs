//! What a layout says of each token: which list, element or statement it is in, what
//! it does there, and whether a line starts with it.

use super::super::{TypeScript, bytes, plain};
use crate::source::{BlockKind, Kind, Source};
use biome_js_syntax::{AnyJsExpression, JsSyntaxKind, JsSyntaxNode};
use biome_rowan::{AstNode, Direction, SyntaxKind, WalkEvent};
use std::collections::{BTreeSet, HashMap};
use std::ops::Range;

pub struct Side<'a> {
    pub source: &'a Source,
    /// The token before this one that is no comment and no `{" "}`.
    pub before: Vec<Option<usize>>,
    /// Whether a line ends between `before` and this token.
    pub breaks: Vec<bool>,
    /// The indentation of the line that holds each token. A line inside a string does
    /// not count.
    pub indents: Vec<usize>,
    /// The token that the line of each token starts with.
    pub starts: Vec<usize>,
    pub places: Vec<Place>,
    /// Each comes after the one round it.
    pub holders: Vec<Holder>,
    /// By the opening bracket. The element that starts with the same `<` has its own map.
    pub brackets: HashMap<usize, usize>,
    pub elements: HashMap<usize, usize>,
    /// For the curly bracket of a statement's own body: where the statement starts. Its body is
    /// as far in from there wherever the bracket is.
    pub bodies: HashMap<usize, usize>,
    /// What a line can start with or end with at the gap before each token.
    pub signs: Vec<Option<Sign>>,
    /// For a gap inside an entry: the last gap before it with a line that is less far in.
    pub outer: Vec<Option<usize>>,
    /// The last token of the longest expression that starts here, and its kind.
    pub expressions: HashMap<usize, (usize, JsSyntaxKind)>,
    /// The tokens near a syntax error, which must stay as they are.
    errors: BTreeSet<usize>,
    breaks_before: Vec<usize>,
    comments_before: Vec<usize>,
    /// Blocks with something in them, which never go on one line.
    blocks_before: Vec<usize>,
}

/// Where a token is, and what that makes of the gap before it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Place {
    /// None outside every statement.
    pub holder: Option<usize>,
    pub role: Role,
    /// The first token of the entry that holds this token.
    pub entry: usize,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Role {
    /// The first entry of its holder, such as an argument, an attribute or a word.
    First,
    /// Any other entry.
    Next,
    /// The end of the holder: a closing bracket, or the closing tag of an element.
    Last,
    /// In an entry, after its start.
    Inside,
    /// A statement, a member or a clause. These always start where they do now.
    Statement,
    /// A `{" "}`, which is part of the gap and not a token to us.
    Space,
    Comment,
    /// Where nothing may move, such as inside a template.
    Fixed,
}

/// Something with entries.
pub struct Holder {
    /// The first token. The entries are so much further in than the line that has it.
    pub open: usize,
    pub close: usize,
    pub kind: HolderKind,
    pub parent: Option<usize>,
    pub entries: Vec<usize>,
    /// A comma or semicolon after the last entry.
    pub last_separator: Option<usize>,
    pub depth: usize,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HolderKind {
    /// Without its brackets and blocks.
    Statement,
    /// The curly brackets of a function, a class, an interface and so on.
    Block,
    /// Arguments, arrays and the like, where a last comma is free.
    List,
    /// An object, or the names of an import, with spaces inside the brackets.
    Object,
    ObjectType,
    /// Where a last comma can be an error.
    Types,
    Tag,
    /// What is between an opening and a closing tag.
    Children,
    /// Brackets round one thing, such as `if (a)` or the `{a}` of JSX.
    Single,
    /// The same, when an expression has them to itself.
    Round,
    Other,
}

/// Code breaks over lines at the same signs when it has the same shape.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Sign {
    /// These end a line.
    Operator(JsSyntaxKind),
    Value,
    Arrow,
    Comma,
    /// Before the `b` of `if (a) b`.
    Body,
    /// These start one.
    Dot {
        after_bracket: bool,
    },
    Question,
    Colon,
    Type(JsSyntaxKind),
    Heritage,
    ClassBody,
}

impl Sign {
    /// Whether the sign is the token before the gap, and not the one after it.
    pub fn ends_line(self) -> bool {
        matches!(
            self,
            Sign::Operator(_) | Sign::Value | Sign::Arrow | Sign::Comma | Sign::Body
        )
    }
}

impl<'a> Side<'a> {
    pub fn new(plugin: &TypeScript, source: &'a Source) -> Side<'a> {
        let count = source.tokens.len();
        let mut side = Side {
            source,
            before: vec![None; count],
            breaks: vec![false; count],
            indents: vec![0; count],
            starts: vec![0; count],
            places: vec![
                Place {
                    holder: None,
                    role: Role::Fixed,
                    entry: 0
                };
                count
            ],
            holders: vec![],
            brackets: HashMap::new(),
            elements: HashMap::new(),
            bodies: HashMap::new(),
            signs: vec![None; count],
            outer: vec![None; count],
            expressions: HashMap::new(),
            errors: BTreeSet::new(),
            breaks_before: vec![0; count + 1],
            comments_before: vec![0; count + 1],
            blocks_before: vec![0; count + 1],
        };
        let parsed = plugin.parse(&source.text);
        let mut broken = plain::broken(&parsed);
        let tree = side.read_tree(&parsed.syntax(), &mut broken);
        let mut fixed = side.read_layout();
        // Biome may leave the code round an error as it was, so all of the statement stays.
        let whole = source.blocks.iter().filter(|block| block.parent.is_none());
        let whole: Vec<_> = whole.map(|block| block.tokens.clone()).collect();
        for part in broken {
            let mut tokens = source.token_at(part.start)..source.token_at(part.end);
            for block in &whole {
                if block.start < tokens.end && tokens.start < block.end {
                    tokens = tokens.start.min(block.start)..tokens.end.max(block.end);
                }
            }
            side.errors.extend(tokens.clone());
            fixed[tokens].fill(true);
        }
        side.find_places(&tree, &fixed);
        side.find_signs(&tree);
        side.find_outer();
        side.count();
        side
    }

    fn read_tree(&mut self, root: &JsSyntaxNode, broken: &mut Vec<Range<usize>>) -> Tree {
        use JsSyntaxKind as K;
        let count = self.source.tokens.len();
        let mut tree = Tree {
            owners: vec![K::JS_MODULE; count],
            starts_item: vec![false; count],
        };
        for event in root.preorder() {
            let WalkEvent::Enter(node) = event else {
                continue;
            };
            let range = bytes(node.text_trimmed_range());
            if node.kind().is_bogus() {
                broken.push(range.clone());
            }
            let is_item = node.parent().is_some_and(|list| {
                matches!(
                    list.kind(),
                    K::JSX_ATTRIBUTE_LIST | K::TS_TYPE_MEMBER_LIST | K::TS_ENUM_MEMBER_LIST
                )
            });
            let start = self.source.token_at(range.start);
            if start >= count || range.is_empty() {
                continue;
            }
            tree.starts_item[start] |= is_item;
            if AnyJsExpression::can_cast(node.kind()) {
                let last = self.source.token_at(range.end) - 1;
                // The outer of two comes first.
                self.expressions.entry(start).or_insert((last, node.kind()));
            }
        }
        for token in root.descendants_tokens(Direction::Next) {
            let start = bytes(token.text_trimmed_range()).start;
            let index = self.source.token_at(start);
            if let Some(found) = self.source.tokens.get(index)
                && found.range.start == start
                && let Some(parent) = token.parent()
            {
                let holder = parent.parent().map(|holder| holder.kind());
                tree.owners[index] = match (parent.kind(), holder) {
                    // The comma of `<T,>() => {}` tells it from JSX, so these stay as they are.
                    (JsSyntaxKind::TS_TYPE_PARAMETERS, Some(arrow))
                        if arrow == JsSyntaxKind::JS_ARROW_FUNCTION_EXPRESSION =>
                    {
                        arrow
                    }
                    (kind, _) => kind,
                };
            }
        }
        tree
    }

    /// Returns what is inside a template.
    fn read_layout(&mut self) -> Vec<bool> {
        let (mut before, mut breaks, mut indent, mut start) = (None, false, 0, 0);
        let mut templates = 0;
        let mut fixed = vec![false; self.source.tokens.len()];
        for (index, token) in self.source.tokens.iter().enumerate() {
            fixed[index] = templates > 0;
            let gap = self.gap(index);
            if templates == 0
                && let Some(end) = gap
                    .rfind('\n')
                    .map(|at| at + 1)
                    .or((index == 0).then_some(0))
            {
                breaks |= index > 0;
                indent = gap.len() - end;
                start = index;
            }
            match token.kind {
                Kind::StringStart => templates += 1,
                Kind::StringEnd => templates -= usize::from(templates > 0),
                _ => {}
            }
            self.before[index] = before;
            self.breaks[index] = breaks;
            self.indents[index] = indent;
            self.starts[index] = start;
            if !matches!(token.kind, Kind::Comment | Kind::JsxSpace) {
                (before, breaks) = (Some(index), false);
            }
        }
        fixed
    }

    fn find_places(&mut self, tree: &Tree, fixed: &[bool]) {
        let source = self.source;
        let mut blocks = source.blocks.iter().peekable();
        // The holders round this token, and the entry that each is at.
        let mut round: Vec<(usize, usize)> = vec![];
        let mut children: HashMap<usize, (usize, usize)> = HashMap::new();
        for (index, token) in source.tokens.iter().enumerate() {
            while let Some((holder, _)) = round.last()
                && self.holders[*holder].close < index
            {
                round.pop();
            }
            let mut statements = vec![];
            while let Some(block) = blocks.next_if(|block| block.tokens.start <= index) {
                match block.kind {
                    BlockKind::Statement | BlockKind::Clause => statements.push(block),
                    BlockKind::Element => {
                        // An element without a closing tag has nothing in it.
                        let closing_tag = block
                            .tokens
                            .end
                            .checked_sub(1)
                            .and_then(|last| source.tokens[last].mate)
                            .filter(|tag| *tag >= block.header.end);
                        if let Some(closing_tag) = closing_tag {
                            children.insert(block.header.end - 1, (index, closing_tag));
                        }
                    }
                }
            }
            if fixed[index] {
                self.places[index].entry = index;
                self.places[index].holder = round.last().map(|it| it.0);
                if token.kind == Kind::JsxSpace {
                    self.places[index].role = Role::Space;
                }
                continue;
            }
            self.places[index] = self.place(tree, index, &mut round, !statements.is_empty());
            for block in statements {
                self.bodies.insert(block.header.end - 1, index);
                self.hold(
                    &mut round,
                    index,
                    block.tokens.end - 1,
                    HolderKind::Statement,
                );
            }
            if token.kind == Kind::Open
                && let Some(close) = token.mate
            {
                let kind = holder_kind(tree.owners[index], source.token_text(index));
                self.hold(&mut round, index, close, kind);
            }
            if let Some((open, closing_tag)) = children.remove(&index) {
                // The bracket of the opening tag ends here.
                while round
                    .last()
                    .is_some_and(|it| self.holders[it.0].close <= index)
                {
                    round.pop();
                }
                self.hold(&mut round, open, closing_tag, HolderKind::Children);
            }
        }
    }

    fn hold(
        &mut self,
        round: &mut Vec<(usize, usize)>,
        open: usize,
        close: usize,
        kind: HolderKind,
    ) {
        let parent = round.last().map(|it| it.0);
        let holder = self.holders.len();
        match kind {
            HolderKind::Statement => {}
            HolderKind::Children => {
                self.elements.insert(open, holder);
            }
            _ => {
                self.brackets.insert(open, holder);
            }
        }
        self.holders.push(Holder {
            open,
            close,
            kind,
            parent,
            entries: vec![],
            last_separator: None,
            depth: round.len(),
        });
        round.push((holder, open));
    }

    fn place(
        &mut self,
        tree: &Tree,
        index: usize,
        round: &mut [(usize, usize)],
        starts_statement: bool,
    ) -> Place {
        let source = self.source;
        let Some((holder_index, entry)) = round.last_mut() else {
            return Place {
                holder: None,
                role: Role::Statement,
                entry: index,
            };
        };
        let holder = &mut self.holders[*holder_index];
        let place = |role, entry| Place {
            holder: Some(*holder_index),
            role,
            entry,
        };
        match source.tokens[index].kind {
            Kind::Comment => return place(Role::Comment, *entry),
            Kind::JsxSpace => return place(Role::Space, *entry),
            _ => {}
        }
        if starts_statement {
            *entry = index;
            return place(Role::Statement, index);
        }
        let before = self.before[index];
        let text = source.token_text(index);
        let closes_tag = holder.kind == HolderKind::Tag
            && tree.owners[index] == JsSyntaxKind::JSX_SELF_CLOSING_ELEMENT
            && text == "/";
        if closes_tag || index == holder.close && holder.kind != HolderKind::Statement {
            let follows_slash = holder.kind == HolderKind::Tag
                && before.is_some_and(|before| {
                    self.places[before].role == Role::Last
                        && self.places[before].holder == Some(*holder_index)
                });
            let role = if follows_slash {
                Role::Fixed
            } else {
                Role::Last
            };
            return place(role, holder.open);
        }
        let is_separator = |token: usize| matches!(source.token_text(token), "," | ";");
        let starts_entry = match holder.kind {
            HolderKind::Statement | HolderKind::Other => false,
            HolderKind::Block => {
                if self.breaks[index] && !is_separator(index) && tree.starts_item[index] {
                    *entry = index;
                    return place(Role::Statement, index);
                }
                false
            }
            HolderKind::Tag | HolderKind::ObjectType => tree.starts_item[index],
            HolderKind::Children => true,
            _ => {
                holder.entries.is_empty()
                    || before.is_some_and(|before| {
                        is_separator(before) && self.places[before].holder == Some(*holder_index)
                    })
            }
        };
        if starts_entry {
            *entry = index;
            holder.last_separator = None;
            let is_first = holder.entries.is_empty();
            holder.entries.push(index);
            return place(if is_first { Role::First } else { Role::Next }, index);
        }
        if is_separator(index) {
            holder.last_separator = Some(index);
        }
        place(Role::Inside, *entry)
    }

    fn find_signs(&mut self, tree: &Tree) {
        use JsSyntaxKind as K;
        let source = self.source;
        for index in 0..source.tokens.len() {
            let Some(before) = self.before[index] else {
                continue;
            };
            let place = self.places[index];
            let holder = place.holder.map(|holder| self.holders[holder].kind);
            if place.role == Role::Statement
                && holder == Some(HolderKind::Statement)
                && matches!(source.token_text(before), ")" | "else")
                && source.token_text(index) != "if"
            {
                self.signs[index] = Some(Sign::Body);
            }
            if place.role != Role::Inside {
                continue;
            }
            let after_bracket = source.tokens[before].kind == Kind::Close;
            let starts_line = match (tree.owners[index], source.token_text(index)) {
                (K::JS_STATIC_MEMBER_EXPRESSION, "." | "?.") => Some(Sign::Dot { after_bracket }),
                (K::JS_CONDITIONAL_EXPRESSION | K::TS_CONDITIONAL_TYPE, "?") => {
                    Some(Sign::Question)
                }
                (K::JS_CONDITIONAL_EXPRESSION | K::TS_CONDITIONAL_TYPE, ":") => Some(Sign::Colon),
                (kind @ K::TS_UNION_TYPE_VARIANT_LIST, "|")
                | (kind @ K::TS_INTERSECTION_TYPE_ELEMENT_LIST, "&") => Some(Sign::Type(kind)),
                (K::JS_EXTENDS_CLAUSE | K::TS_IMPLEMENTS_CLAUSE | K::TS_EXTENDS_CLAUSE, _) => {
                    matches!(source.token_text(index), "extends" | "implements")
                        .then_some(Sign::Heritage)
                }
                (K::JS_CLASS_DECLARATION | K::JS_CLASS_EXPRESSION, "{") => Some(Sign::ClassBody),
                _ => None,
            };
            let ends_line = || match (tree.owners[before], source.token_text(before)) {
                (
                    kind @ (K::JS_BINARY_EXPRESSION
                    | K::JS_LOGICAL_EXPRESSION
                    | K::JS_IN_EXPRESSION
                    | K::JS_INSTANCEOF_EXPRESSION),
                    _,
                ) if matches!(
                    source.tokens[before].kind,
                    Kind::Punctuation | Kind::Keyword
                ) =>
                {
                    Some(Sign::Operator(kind))
                }
                (
                    K::JS_INITIALIZER_CLAUSE
                    | K::JS_ASSIGNMENT_EXPRESSION
                    | K::TS_TYPE_ALIAS_DECLARATION
                    | K::TS_DEFAULT_TYPE_CLAUSE
                    | K::JS_PROPERTY_OBJECT_MEMBER
                    | K::TS_TYPE_ANNOTATION,
                    sign,
                ) if sign.ends_with(['=', ':']) => Some(Sign::Value),
                (K::JS_ARROW_FUNCTION_EXPRESSION | K::TS_FUNCTION_TYPE, "=>") => Some(Sign::Arrow),
                (K::JS_VARIABLE_DECLARATOR_LIST | K::TS_TYPE_LIST, ",") => Some(Sign::Comma),
                _ => None,
            };
            self.signs[index] = starts_line.or_else(ends_line);
        }
    }

    fn find_outer(&mut self) {
        let mut last: HashMap<usize, usize> = HashMap::new();
        for token in 0..self.source.tokens.len() {
            let place = self.places[token];
            if place.role != Role::Inside || !self.breaks[token] {
                continue;
            }
            let mut outer = last.insert(place.entry, token);
            while let Some(gap) = outer
                && self.indents[gap] >= self.indents[token]
            {
                outer = self.outer[gap];
            }
            self.outer[token] = outer;
        }
    }

    fn count(&mut self) {
        for index in 0..self.source.tokens.len() {
            let place = self.places[index];
            let add = |counts: &mut Vec<usize>, one: bool| {
                counts[index + 1] = counts[index] + usize::from(one);
            };
            add(&mut self.breaks_before, self.breaks[index]);
            add(&mut self.comments_before, place.role == Role::Comment);
            add(&mut self.blocks_before, place.role == Role::Statement);
        }
    }

    /// What is between a token and the one before it, with any `{" "}`.
    pub fn gap(&self, token: usize) -> &'a str {
        let tokens = &self.source.tokens;
        let is_space = |token: &usize| tokens[*token].kind == Kind::JsxSpace;
        let before = (0..token).rev().find(|token| !is_space(token));
        let start = before.map_or(0, |before| tokens[before].range.end);
        &self.source.text[start..tokens[token].range.start]
    }

    pub fn next_code(&self, token: usize) -> Option<usize> {
        let mut rest = token + 1..self.source.tokens.len();
        rest.find(|token| {
            !matches!(
                self.source.tokens[*token].kind,
                Kind::Comment | Kind::JsxSpace
            )
        })
    }

    /// The token whose line the indentation of this one is measured from.
    pub fn anchor(&self, token: usize) -> Option<usize> {
        let place = self.places[token];
        match place.role {
            Role::Inside => Some(place.entry),
            _ => place.holder.map(|holder| self.holders[holder].open),
        }
    }

    /// How much further in a token is than its anchor.
    pub fn step(&self, token: usize) -> isize {
        let anchor = self.anchor(token).map_or(0, |anchor| self.indents[anchor]);
        self.indents[token] as isize - anchor as isize
    }

    /// Whether a line ends between two of these tokens.
    pub fn is_broken(&self, tokens: Range<usize>) -> bool {
        !tokens.is_empty() && self.breaks_before[tokens.end] > self.breaks_before[tokens.start + 1]
    }

    /// Whether this code can go on one line at all.
    pub fn can_join(&self, tokens: Range<usize>) -> bool {
        self.comments_before[tokens.end] == self.comments_before[tokens.start]
            && self.blocks_before[tokens.end] == self.blocks_before[tokens.start]
    }

    pub fn has_error(&self, tokens: Range<usize>) -> bool {
        self.errors.range(tokens).next().is_some()
    }

    pub fn is_word(&self, token: usize) -> bool {
        self.source.tokens[token].kind == Kind::JsxText
    }
}

struct Tree {
    /// The kind of the node that each token belongs to.
    owners: Vec<JsSyntaxKind>,
    /// Starts an attribute or a member that has no separator before it.
    starts_item: Vec<bool>,
}

fn holder_kind(owner: JsSyntaxKind, bracket: &str) -> HolderKind {
    use JsSyntaxKind as K;
    match owner {
        K::JS_CALL_ARGUMENTS
        | K::JS_PARAMETERS
        | K::JS_CONSTRUCTOR_PARAMETERS
        | K::JS_ARRAY_EXPRESSION
        | K::JS_ARRAY_BINDING_PATTERN
        | K::JS_ARRAY_ASSIGNMENT_PATTERN
        | K::TS_TUPLE_TYPE => HolderKind::List,
        K::JS_OBJECT_EXPRESSION
        | K::JS_OBJECT_BINDING_PATTERN
        | K::JS_OBJECT_ASSIGNMENT_PATTERN
        | K::JS_NAMED_IMPORT_SPECIFIERS
        | K::JS_EXPORT_NAMED_CLAUSE
        | K::JS_EXPORT_NAMED_FROM_CLAUSE => HolderKind::Object,
        K::TS_OBJECT_TYPE => HolderKind::ObjectType,
        K::TS_TYPE_PARAMETERS | K::TS_TYPE_ARGUMENTS => HolderKind::Types,
        K::JSX_OPENING_ELEMENT | K::JSX_OPENING_FRAGMENT | K::JSX_SELF_CLOSING_ELEMENT => {
            HolderKind::Tag
        }
        K::JS_PARENTHESIZED_EXPRESSION => HolderKind::Round,
        K::JS_IF_STATEMENT
        | K::JS_WHILE_STATEMENT
        | K::JS_DO_WHILE_STATEMENT
        | K::JS_FOR_IN_STATEMENT
        | K::JS_FOR_OF_STATEMENT
        | K::TS_PARENTHESIZED_TYPE
        | K::JS_COMPUTED_MEMBER_EXPRESSION
        | K::TS_INDEXED_ACCESS_TYPE
        | K::JSX_EXPRESSION_ATTRIBUTE_VALUE
        | K::JSX_EXPRESSION_CHILD => HolderKind::Single,
        K::JS_SWITCH_STATEMENT if bracket == "(" => HolderKind::Single,
        K::JS_BLOCK_STATEMENT
        | K::JS_FUNCTION_BODY
        | K::JS_CLASS_DECLARATION
        | K::JS_CLASS_EXPRESSION
        | K::JS_CLASS_EXPORT_DEFAULT_DECLARATION
        | K::JS_STATIC_INITIALIZATION_BLOCK_CLASS_MEMBER
        | K::JS_SWITCH_STATEMENT
        | K::TS_INTERFACE_DECLARATION
        | K::TS_ENUM_DECLARATION
        | K::TS_MODULE_BLOCK => HolderKind::Block,
        _ => HolderKind::Other,
    }
}
