//! Compares two CSS syntax trees, and finds what we do not check.
//!
//! Each tree becomes a list of items: where a node starts, its tokens, and where it
//! ends. A child also has its place in its parent. So rules, selectors and
//! declarations keep their order, duplicates and all, and `.a .b` (a combinator)
//! is not `.a.b` (one compound selector). The last `;` of a block is not in the
//! lists, as it may come or go.
//!
//! Spaces mean something in three places, which the lists also hold:
//! - The value of a custom property is raw text, so it must be the same byte for
//!   byte, with its spaces and comments.
//! - Inside a math function such as `calc()`, `+` and `-` need a space on each side
//!   to be operators, so whether each side has one must stay.
//! - Inside a math function, two values side by side must stay apart or together.
//!
//! The walk already compares the spelling of tokens, strings and comments.

use super::{bytes, put_back};
use biome_css_syntax::{CssSyntaxKind, CssSyntaxNode, CssSyntaxToken};
use biome_rowan::{SyntaxKind, SyntaxSlot};
use std::collections::HashMap;

/// Where the two trees differ first, in bytes into each text.
pub type Place = (Option<usize>, Option<usize>);

/// The items of each tree come from `shape`.
pub fn difference(from: &[Item], to: &[Item]) -> Option<Place> {
    let mut pairs = from.iter().zip(to);
    if let Some((a, b)) = pairs.find(|(a, b)| a.what != b.what) {
        return Some((Some(a.at), Some(b.at)));
    }
    let shared = from.len().min(to.len());
    let next = |items: &[Item]| items.get(shared).map(|item| item.at);
    (from.len() != to.len()).then(|| (next(from), next(to)))
}

/// The list of items of a tree, which `difference` compares.
pub fn shape(root: &CssSyntaxNode) -> Vec<Item> {
    let mut shape = Shape {
        items: vec![],
        text: root.to_string(),
    };
    shape.node(root, 0, false);
    shape.items
}

/// The first part of a stylesheet that we cannot check: where it starts, in
/// bytes, and why.
pub fn unchecked(root: &CssSyntaxNode) -> Option<(usize, String)> {
    use CssSyntaxKind as K;
    // Whether each kind is bogus and whether it is plain CSS, by its name. A file
    // has few kinds and many nodes.
    let mut kinds: HashMap<CssSyntaxKind, (bool, bool)> = HashMap::new();
    for node in root.descendants() {
        let kind = node.kind();
        let (bogus, plain) = *kinds.entry(kind).or_insert_with(|| {
            let name = format!("{kind:?}");
            let bogus = kind.is_bogus() || name.starts_with("CSS_BOGUS");
            (bogus, name.starts_with("CSS_"))
        });
        let start = || bytes(node.text_trimmed_range()).start;
        if bogus {
            return Some((start(), "a part the parser could not read".to_string()));
        }
        if !plain {
            return Some((start(), "syntax that is not plain CSS".to_string()));
        }
        if kind != K::CSS_AT_RULE {
            continue;
        }
        let Some(rule) = node.first_child() else {
            continue;
        };
        let checked = matches!(
            rule.kind(),
            K::CSS_MEDIA_AT_RULE
                | K::CSS_SUPPORTS_AT_RULE
                | K::CSS_LAYER_AT_RULE
                | K::CSS_CONTAINER_AT_RULE
                | K::CSS_FONT_FACE_AT_RULE
                | K::CSS_KEYFRAMES_AT_RULE
                | K::CSS_IMPORT_AT_RULE
                | K::CSS_CHARSET_AT_RULE
                | K::CSS_NAMESPACE_AT_RULE
                | K::CSS_PAGE_AT_RULE
        );
        if !checked {
            let at_rule = rule
                .first_token()
                .map(|token| token.text_trimmed().to_string());
            let at_rule = at_rule.unwrap_or_default();
            return Some((start(), format!("we do not check @{at_rule}")));
        }
    }
    None
}

pub struct Item {
    what: What,
    /// Where it starts, in bytes into the text.
    at: usize,
}

#[derive(PartialEq, Eq)]
enum What {
    Start(CssSyntaxKind, usize),
    End,
    Token(CssSyntaxKind, String),
    /// Text that must be the same byte for byte.
    Exact(String),
    /// Whether there is a space here.
    Gap(bool),
}

struct Shape {
    items: Vec<Item>,
    /// The whole text.
    text: String,
}

impl Shape {
    fn add(&mut self, what: What, at: usize) {
        self.items.push(Item { what, at });
    }

    /// `place` is which child of its parent the node is. The order is enough in a
    /// list. `math` is whether the node is inside a math function.
    fn node(&mut self, node: &CssSyntaxNode, place: usize, math: bool) {
        let kind = node.kind();
        let range = bytes(node.text_trimmed_range());
        self.add(What::Start(kind, place), range.start);
        if put_back::is_custom_property(node)
            && let (Some(name), Some(value)) = (node.first_child(), put_back::value(node))
        {
            let raw = self.text[value.clone()].trim_start().to_string();
            self.add(What::Exact(name.text_trimmed().to_string()), range.start);
            self.add(What::Exact(raw), value.start);
            return self.add(What::End, range.end);
        }
        let math = match kind {
            CssSyntaxKind::CSS_FUNCTION => is_math(node),
            _ => math,
        };
        let is_list = kind.is_list();
        let mut after_node = false;
        for (index, slot) in node.slots().enumerate() {
            let place = if is_list { 0 } else { index };
            match slot {
                SyntaxSlot::Node(child) => {
                    if math
                        && is_list
                        && after_node
                        && let Some(first) = child.first_token()
                    {
                        let at = bytes(child.text_trimmed_range()).start;
                        self.add(What::Gap(space_before(&first)), at);
                    }
                    self.node(&child, place, math);
                    after_node = true;
                }
                SyntaxSlot::Token(token) => {
                    self.token(&token, node);
                    after_node = false;
                }
                SyntaxSlot::Empty { .. } => {}
            }
        }
        self.add(What::End, range.end);
    }

    fn token(&mut self, token: &CssSyntaxToken, parent: &CssSyntaxNode) {
        use CssSyntaxKind as K;
        let at = bytes(token.text_trimmed_range()).start;
        let text = token.text_trimmed();
        match token.kind() {
            K::UNICODE_BOM | K::EOF => {}
            K::SEMICOLON
                if parent.kind() == K::CSS_DECLARATION_WITH_SEMICOLON
                    && token
                        .next_token()
                        .is_some_and(|next| next.kind() == K::R_CURLY) => {}
            K::PLUS | K::MINUS if parent.kind() == K::CSS_BINARY_EXPRESSION => {
                self.add(What::Gap(space_before(token)), at);
                self.add(What::Token(token.kind(), text.to_string()), at);
                self.add(What::Gap(space_after(token)), at);
            }
            // `url( a.png )` keeps the space before `)` in its token.
            K::CSS_URL_VALUE_RAW_LITERAL => {
                self.add(What::Token(token.kind(), text.trim_end().to_string()), at);
            }
            // The space of `.a .b`, which may be any run of spaces and line breaks.
            kind if text.trim().is_empty() => self.add(What::Token(kind, " ".to_string()), at),
            kind => self.add(What::Token(kind, text.to_string()), at),
        }
    }
}

/// `calc()`, `min()` and the like, where `+` and `-` need spaces.
fn is_math(function: &CssSyntaxNode) -> bool {
    let Some(name) = function.first_token() else {
        return false;
    };
    let name = name.text_trimmed().to_ascii_lowercase();
    let name = ["-webkit-", "-moz-"]
        .iter()
        .find_map(|prefix| name.strip_prefix(prefix))
        .unwrap_or(&name);
    matches!(
        name,
        "calc"
            | "calc-size"
            | "min"
            | "max"
            | "clamp"
            | "round"
            | "mod"
            | "rem"
            | "sin"
            | "cos"
            | "tan"
            | "asin"
            | "acos"
            | "atan"
            | "atan2"
            | "pow"
            | "sqrt"
            | "hypot"
            | "log"
            | "exp"
            | "abs"
            | "sign"
    )
}

/// Whether spaces or a line break come just before a token. A comment alone does
/// not part two values.
fn space_before(token: &CssSyntaxToken) -> bool {
    let before = token.prev_token().map(|last| last.trailing_trivia());
    let mut pieces = token.leading_trivia().pieces().collect::<Vec<_>>();
    pieces.extend(before.iter().flat_map(|trivia| trivia.pieces()));
    pieces
        .iter()
        .any(|piece| piece.is_whitespace() || piece.is_newline())
}

fn space_after(token: &CssSyntaxToken) -> bool {
    token.next_token().is_some_and(|next| space_before(&next))
}
