//! Compares two syntax trees without what the formatter may change. Biome has no
//! comparison of its own.
//!
//! Each tree becomes a list of items: where a node starts, its tokens, and where
//! it ends. A child also has its place in its parent, so `for (a; ; )` is not
//! `for (; a; )`. Brackets that group, commas at the end of a list and semicolons
//! are not in the lists, as the shape of the tree says all that they do.
//!
//! A part with a syntax error must come out as it went in. The parser gives it one
//! of three shapes: a "bogus" node, which must be the same byte for byte, tokens it
//! passed over, which must be the same too, or a node that lacks something. Such a
//! node must lack the same thing on both sides, so a bracket or a comma that belongs
//! to a node is in the lists.

use super::{Extra, Place, bytes, jsx};
use biome_js_syntax::{JsSyntaxKind, JsSyntaxNode, JsSyntaxToken};
use biome_rowan::{SyntaxKind, SyntaxSlot};

pub fn difference(from: &JsSyntaxNode, to: &JsSyntaxNode, allowed: &[Extra]) -> Option<Place> {
    let [from, to] = [from, to].map(|root| {
        let mut shape = Shape {
            items: vec![],
            allowed,
        };
        shape.node(root, 0);
        shape.items
    });
    let mut pairs = from.iter().zip(&to);
    if let Some((a, b)) = pairs.find(|(a, b)| a.what != b.what) {
        return Some((Some(a.at), Some(b.at)));
    }
    let shared = from.len().min(to.len());
    let next = |items: &[Item]| items.get(shared).map(|item| item.at);
    (from.len() != to.len()).then(|| (next(&from), next(&to)))
}

struct Item {
    what: What,
    /// Where it starts, in bytes into the text.
    at: usize,
}

#[derive(PartialEq, Eq)]
enum What {
    Start(JsSyntaxKind, usize),
    End,
    Token(JsSyntaxKind, usize),
    /// Text that must be the same byte for byte.
    Exact(String),
    /// A space in JSX that the reader of the page can see.
    Space,
}

struct Shape<'a> {
    items: Vec<Item>,
    allowed: &'a [Extra],
}

impl Shape<'_> {
    fn allows(&self, extra: Extra) -> bool {
        self.allowed.contains(&extra)
    }

    fn add(&mut self, what: What, at: usize) {
        self.items.push(Item { what, at });
    }

    /// `place` is which child of its parent the node is. The order is enough in a list.
    fn node(&mut self, node: &JsSyntaxNode, place: usize) {
        use JsSyntaxKind as K;
        let kind = node.kind();
        let range = bytes(node.text_trimmed_range());
        match kind {
            K::JS_EMPTY_STATEMENT | K::JS_EMPTY_CLASS_MEMBER
                if self.allows(Extra::EmptyStatement) && is_in_list(node) =>
            {
                return;
            }
            _ if is_round_brackets(kind) && is_whole(node) && !ends_a_chain(node) => {
                if let Some(inner) = node.first_child() {
                    return self.node(&inner, place);
                }
            }
            // `| A` is `A`.
            K::TS_UNION_TYPE | K::TS_INTERSECTION_TYPE => {
                let parts = joined(node);
                if let [only] = parts.as_slice() {
                    return self.node(only, place);
                }
                self.add(What::Start(kind, place), range.start);
                for part in &parts {
                    self.node(part, 0);
                }
                return self.add(What::End, range.end);
            }
            K::JS_LOGICAL_EXPRESSION => {
                self.add(What::Start(kind, place), range.start);
                if let Some(operator) = operator(node) {
                    self.add(What::Token(operator, 1), range.start);
                }
                for part in joined(node) {
                    self.node(&part, 0);
                }
                return self.add(What::End, range.end);
            }
            // `x => x` is `(x) => x`.
            K::JS_PARAMETERS if is_whole(node) => {
                if let Some(name) = lone_name(node) {
                    return self.node(&name, place);
                }
            }
            // `new A` is `new A()`.
            K::JS_CALL_ARGUMENTS
                if self.allows(Extra::NewBrackets)
                    && place_in(node, K::JS_NEW_EXPRESSION)
                    && is_whole(node) =>
            {
                if node
                    .first_child()
                    .is_none_or(|list| list.first_child().is_none())
                {
                    return;
                }
            }
            // Biome reads `extends A<B>` as one node or two, by whether the line ends there.
            K::TS_INSTANTIATION_EXPRESSION if place_in(node, K::JS_EXTENDS_CLAUSE) => {
                for (index, child) in node.children().enumerate() {
                    self.node(&child, place + index);
                }
                return;
            }
            _ => {}
        }

        self.add(What::Start(kind, place), range.start);
        if kind.is_bogus() {
            self.add(What::Exact(node.text_trimmed().to_string()), range.start);
        } else if kind == K::JSX_CHILD_LIST {
            for child in node.children() {
                self.jsx_child(&child);
            }
        } else {
            for (index, slot) in node.slots().enumerate() {
                let place = if kind.is_list() { 0 } else { index };
                match slot {
                    SyntaxSlot::Node(child) => self.node(&child, place),
                    SyntaxSlot::Token(token) => self.token(&token, node, place),
                    SyntaxSlot::Empty { .. } => {}
                }
            }
        }
        self.add(What::End, range.end);
    }

    fn token(&mut self, token: &JsSyntaxToken, parent: &JsSyntaxNode, place: usize) {
        use JsSyntaxKind as K;
        let at = bytes(token.text_trimmed_range()).start;
        let (leading, trailing) = (token.leading_trivia(), token.trailing_trivia());
        for piece in leading.pieces().chain(trailing.pieces()) {
            if piece.is_skipped() {
                self.add(What::Exact(piece.text().to_string()), at);
            }
        }
        match token.kind() {
            _ if self.may_go(token, parent) => {}
            // The walk compares the names without their quotes.
            K::IDENT | K::JS_STRING_LITERAL
                if is_property_name(parent.kind())
                    || self.allows(Extra::ImportQuotes)
                        && parent.kind() == K::JS_IMPORT_ASSERTION_ENTRY
                        && place == 0 => {}
            // A backslash is only a backslash in these, which the walk does not know.
            // And any change of spelling could turn a directive off.
            K::JS_STRING_LITERAL | K::JSX_STRING_LITERAL
                if matches!(parent.kind(), K::JS_DIRECTIVE | K::JSX_STRING) =>
            {
                let text = token.text_trimmed();
                let inside = text.get(1..text.len() - 1).unwrap_or(text);
                self.add(What::Exact(inside.to_string()), at);
            }
            K::TEMPLATE_CHUNK => self.add(What::Exact(token.text_trimmed().to_string()), at),
            kind => self.add(What::Token(kind, place), at),
        }
    }

    fn may_go(&self, token: &JsSyntaxToken, parent: &JsSyntaxNode) -> bool {
        use JsSyntaxKind as K;
        match token.kind() {
            K::UNICODE_BOM => true,
            K::SEMICOLON => parent.kind() != K::JS_FOR_STATEMENT,
            K::COMMA if parent.kind().is_list() => token.next_sibling_or_token().is_none(),
            // A member of a type can end with a comma.
            K::COMMA if place_in(parent, K::TS_TYPE_MEMBER_LIST) => {
                self.allows(Extra::CommaInType) || parent.next_sibling().is_none()
            }
            _ => false,
        }
    }

    fn jsx_child(&mut self, child: &JsSyntaxNode) {
        let range = bytes(child.text_trimmed_range());
        if jsx::is_space(child) {
            return self.add(What::Space, range.start);
        }
        let text = child.first_token();
        let Some(text) = text.filter(|_| child.kind() == JsSyntaxKind::JSX_TEXT) else {
            return self.node(child, 0);
        };
        let content = |place: &std::ops::Range<usize>| {
            &text.text_trimmed()[place.start - range.start..place.end - range.start]
        };
        for part in jsx::parts(&text) {
            match part {
                jsx::Part::Word(place) => {
                    self.add(What::Exact(content(&place).to_string()), place.start);
                }
                jsx::Part::Joint(place) => self.add(What::Space, place.start),
                jsx::Part::Space(place) => {
                    for space in content(&place).chars() {
                        self.add(
                            match space {
                                ' ' => What::Space,
                                other => What::Exact(other.to_string()),
                            },
                            place.start,
                        );
                    }
                }
                jsx::Part::Edge(_) => {}
            }
        }
    }
}

/// Whether a pair of brackets has both, and what belongs in them.
fn is_whole(node: &JsSyntaxNode) -> bool {
    !node
        .slots()
        .any(|slot| matches!(slot, SyntaxSlot::Empty { .. }))
}

pub fn is_in_list(node: &JsSyntaxNode) -> bool {
    node.parent().is_some_and(|parent| parent.kind().is_list())
}

fn is_round_brackets(kind: JsSyntaxKind) -> bool {
    use JsSyntaxKind as K;
    matches!(
        kind,
        K::JS_PARENTHESIZED_EXPRESSION | K::JS_PARENTHESIZED_ASSIGNMENT | K::TS_PARENTHESIZED_TYPE
    )
}

fn is_property_name(parent: JsSyntaxKind) -> bool {
    use JsSyntaxKind as K;
    matches!(
        parent,
        K::JS_LITERAL_MEMBER_NAME | K::TS_LITERAL_ENUM_MEMBER_NAME
    )
}

fn place_in(node: &JsSyntaxNode, parent: JsSyntaxKind) -> bool {
    node.parent().is_some_and(|holder| holder.kind() == parent)
}

/// The name in `(x) => x`, when it has no type, default or anything else.
fn lone_name(parameters: &JsSyntaxNode) -> Option<JsSyntaxNode> {
    use JsSyntaxKind as K;
    if !place_in(parameters, K::JS_ARROW_FUNCTION_EXPRESSION) {
        return None;
    }
    let list = parameters.first_child()?;
    let parameter = list.first_child()?;
    if parameter.kind() != K::JS_FORMAL_PARAMETER || parameter.next_sibling().is_some() {
        return None;
    }
    // A list of decorators can be there and have nothing in it.
    let mut inside = parameter
        .children_with_tokens()
        .filter(|child| !child.text_trimmed_range().is_empty());
    let name = inside.next()?.into_node()?;
    (name.kind() == K::JS_IDENTIFIER_BINDING && inside.next().is_none()).then_some(name)
}

fn operator(logical: &JsSyntaxNode) -> Option<JsSyntaxKind> {
    let mut tokens = logical.tokens();
    tokens.next().map(|token| token.kind())
}

/// The parts of `a && (b && c)`, or of a type such as `A | (B | C)`, where the
/// brackets change nothing.
fn joined(node: &JsSyntaxNode) -> Vec<JsSyntaxNode> {
    let kind = node.kind();
    let is_logical = kind == JsSyntaxKind::JS_LOGICAL_EXPRESSION;
    let children: Vec<JsSyntaxNode> = match is_logical {
        true => node.children().collect(),
        false => node.children().flat_map(|list| list.children()).collect(),
    };
    let mut parts = vec![];
    for child in children {
        let mut inner = child.clone();
        while is_round_brackets(inner.kind())
            && let Some(inside) = inner.first_child()
        {
            inner = inside;
        }
        if inner.kind() == kind && (!is_logical || operator(&inner) == operator(node)) {
            parts.extend(joined(&inner));
        } else {
            parts.push(child);
        }
    }
    parts
}

/// Whether these brackets end an optional chain: `(a?.b).c` fails when `a` is
/// missing, and `a?.b.c` does not.
fn ends_a_chain(brackets: &JsSyntaxNode) -> bool {
    use JsSyntaxKind as K;
    let has_question = |node: &JsSyntaxNode| {
        let mut tokens = node.tokens();
        tokens.any(|token| token.kind() == K::QUESTIONDOT)
    };
    let is_chain = |kind| {
        matches!(
            kind,
            K::JS_STATIC_MEMBER_EXPRESSION
                | K::JS_COMPUTED_MEMBER_EXPRESSION
                | K::JS_CALL_EXPRESSION
                | K::TS_NON_NULL_ASSERTION_EXPRESSION
        ) || is_round_brackets(kind)
    };
    let links = std::iter::successors(brackets.first_child(), JsSyntaxNode::first_child);
    let mut links = links.take_while(|link| is_chain(link.kind()));
    if !links.any(|link| has_question(&link)) {
        return false;
    }
    // What goes on after the brackets, past a `!` or more brackets.
    let mut inner = brackets.clone();
    for holder in brackets.ancestors().skip(1) {
        let kind = holder.kind();
        let passes = kind == K::TS_NON_NULL_ASSERTION_EXPRESSION
            || kind == K::TS_INSTANTIATION_EXPRESSION
            || is_round_brackets(kind);
        if !passes {
            let goes_on = is_chain(kind)
                || matches!(
                    kind,
                    K::JS_NEW_EXPRESSION
                        | K::JS_TEMPLATE_EXPRESSION
                        | K::JS_STATIC_MEMBER_ASSIGNMENT
                        | K::JS_COMPUTED_MEMBER_ASSIGNMENT
                );
            return goes_on && holder.first_child() == Some(inner) && !has_question(&holder);
        }
        inner = holder;
    }
    false
}
