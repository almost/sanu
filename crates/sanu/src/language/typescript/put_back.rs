//! Biome makes some small changes that the spec does not allow. This puts back what
//! the original had, so that the file can still be formatted. The walk and the
//! meaning check then read the result like any other, so a mistake here can make us
//! refuse a file but not show it wrongly.

use super::{Extra, bytes, leads_a_type, tokens};
use crate::source::{Kind, Source};
use crate::walk::comment;
use biome_js_syntax::{JsSyntaxKind, JsSyntaxNode, JsSyntaxToken};
use std::collections::HashMap;
use std::ops::Range;

pub fn put_back(
    text: &str,
    root: &JsSyntaxNode,
    formatted: String,
    formatted_root: &JsSyntaxNode,
    allowed: &[Extra],
) -> String {
    let from = Side::new(text, root);
    let to = Side::new(&formatted, formatted_root);
    // Without the same code there is nothing to go by, and the walk will refuse it.
    if from.fixed.len() != to.fixed.len() {
        return formatted;
    }
    let mut edits = vec![];
    for (extra, find) in [
        (Extra::LeadingSign, signs as Find),
        (Extra::CommaInType, commas),
        (Extra::NewBrackets, new_brackets),
        (Extra::EmptyStatement, empty_statements),
        (Extra::CommentStars, stars),
        (Extra::ImportQuotes, import_quotes),
    ] {
        if !allowed.contains(&extra) {
            find(&from, &to, &mut edits);
        }
    }
    edits.sort_by_key(|(place, _)| place.start);
    let mut result = formatted.clone();
    for (place, new) in edits.into_iter().rev() {
        result.replace_range(place, &new);
    }
    result
}

type Edits = Vec<(Range<usize>, String)>;
type Find = fn(&Side, &Side, &mut Edits);

struct Side {
    source: Source,
    root: JsSyntaxNode,
    /// The tokens that are the same in both texts, whatever Biome does. The number
    /// of these before some code says where it is in the other text.
    fixed: Vec<usize>,
}

impl Side {
    fn new(text: &str, root: &JsSyntaxNode) -> Side {
        let source = Source::new(text.to_string(), tokens::of(root, &[]));
        let is_fixed = |token: &usize| match source.tokens[*token].kind {
            Kind::Comment | Kind::Comma | Kind::JsxSpace => false,
            Kind::Open | Kind::Close => !matches!(source.token_text(*token), "(" | ")"),
            Kind::Punctuation => source.token_text(*token) != ";" && !leads_a_type(&source, *token),
            _ => true,
        };
        let fixed = (0..source.tokens.len()).filter(is_fixed).collect();
        Side {
            fixed,
            root: root.clone(),
            source,
        }
    }

    /// How many fixed tokens start before this byte.
    fn count(&self, offset: usize) -> usize {
        self.fixed
            .partition_point(|token| self.source.tokens[*token].range.start < offset)
    }

    /// The fixed tokens that a node holds, which name it in both texts.
    fn span(&self, node: &JsSyntaxNode) -> (usize, usize) {
        let range = bytes(node.text_trimmed_range());
        (self.count(range.start), self.count(range.end))
    }

    fn nodes(&self, kinds: &[JsSyntaxKind]) -> impl Iterator<Item = JsSyntaxNode> {
        let nodes = self.root.descendants();
        nodes.filter(move |node| kinds.contains(&node.kind()))
    }
}

/// `| A | B` and `A | B`.
fn signs(from: &Side, to: &Side, edits: &mut Edits) {
    use JsSyntaxKind as K;
    let sign = |node: &JsSyntaxNode| {
        let token = node.slot(0)?.into_token()?;
        Some(token.text_trimmed_range())
    };
    for kind in [K::TS_UNION_TYPE, K::TS_INTERSECTION_TYPE] {
        let original: HashMap<_, _> = from
            .nodes(&[kind])
            .map(|node| (from.span(&node), sign(&node).is_some()))
            .collect();
        for node in to.nodes(&[kind]) {
            let start = bytes(node.text_trimmed_range()).start;
            match (original.get(&to.span(&node)), sign(&node)) {
                (Some(true), None) => {
                    let new = if kind == K::TS_UNION_TYPE { "| " } else { "& " };
                    edits.push((start..start, new.to_string()));
                }
                // A space keeps the first part in line with the others.
                (Some(false), Some(place)) => edits.push((bytes(place), " ".to_string())),
                _ => {}
            }
        }
    }
}

/// `{ a: A, b: B }` and `{ a: A; b: B }`.
fn commas(from: &Side, to: &Side, edits: &mut Edits) {
    let separator = |member: &JsSyntaxNode| {
        let last = member.last_token();
        last.filter(|token| matches!(token.kind(), JsSyntaxKind::COMMA | JsSyntaxKind::SEMICOLON))
    };
    let mut original = HashMap::new();
    for list in from.nodes(&[JsSyntaxKind::TS_TYPE_MEMBER_LIST]) {
        let mut has_comma = false;
        for member in list.children() {
            // The last may have none, so it goes by the one before it.
            if member.next_sibling().is_some() {
                let token = separator(&member);
                has_comma = token.is_some_and(|token| token.kind() == JsSyntaxKind::COMMA);
            }
            original.insert(from.span(&member), has_comma);
        }
    }
    for list in to.nodes(&[JsSyntaxKind::TS_TYPE_MEMBER_LIST]) {
        for member in list.children() {
            if original.get(&to.span(&member)) == Some(&true)
                && let Some(token) = separator(&member)
            {
                edits.push((bytes(token.text_trimmed_range()), ",".to_string()));
            }
        }
    }
}

/// `new A` and `new A()`.
fn new_brackets(from: &Side, to: &Side, edits: &mut Edits) {
    use JsSyntaxKind as K;
    let brackets = |node: &JsSyntaxNode| {
        let mut children = node.children();
        children.find(|child| child.kind() == K::JS_CALL_ARGUMENTS)
    };
    let bare: Vec<_> = from
        .nodes(&[K::JS_NEW_EXPRESSION])
        .filter(|node| brackets(node).is_none())
        .map(|node| from.span(&node).0)
        .collect();
    for node in to.nodes(&[K::JS_NEW_EXPRESSION]) {
        if bare.binary_search(&to.span(&node).0).is_err() {
            continue;
        }
        let Some(brackets) = brackets(&node) else {
            continue;
        };
        // `(new A).b` is not `new A.b`.
        let goes_on = node.parent().is_some_and(|parent| {
            matches!(
                parent.kind(),
                K::JS_STATIC_MEMBER_EXPRESSION
                    | K::JS_COMPUTED_MEMBER_EXPRESSION
                    | K::JS_CALL_EXPRESSION
                    | K::JS_TEMPLATE_EXPRESSION
                    | K::TS_NON_NULL_ASSERTION_EXPRESSION
            ) && parent.first_child().as_ref() == Some(&node)
        });
        let start = bytes(node.text_trimmed_range()).start;
        if goes_on {
            edits.push((start..start, "(".to_string()));
        }
        let end = if goes_on { ")" } else { "" };
        edits.push((bytes(brackets.text_trimmed_range()), end.to_string()));
    }
}

/// `a();;` and `a();`.
fn empty_statements(from: &Side, to: &Side, edits: &mut Edits) {
    use JsSyntaxKind as K;
    let places = |side: &Side| {
        let nodes = side.nodes(&[K::JS_EMPTY_STATEMENT, K::JS_EMPTY_CLASS_MEMBER]);
        let in_list = nodes.filter(super::meaning::is_in_list);
        let mut places: Vec<usize> = in_list.map(|node| side.span(&node).0).collect();
        places.sort_unstable();
        places
    };
    let there = places(to);
    for place in places(from) {
        if there.binary_search(&place).is_ok() {
            continue;
        }
        let first = place.checked_sub(1).map_or(0, |before| to.fixed[before]);
        let next = to.fixed.get(place).copied();
        let next = next.unwrap_or(to.source.tokens.len());
        // After the semicolon of the statement before it, if it has one.
        let end = (first..next)
            .rev()
            .find(|token| to.source.token_text(*token) == ";")
            .or((place > 0).then_some(first))
            .map_or(0, |token| to.source.tokens[token].range.end);
        edits.push((end..end, ";".to_string()));
    }
}

/// How far in the stars of a `/** */` comment are.
fn stars(from: &Side, to: &Side, edits: &mut Edits) {
    let comments = |side: &Side| {
        let tokens = side.source.tokens.iter();
        let comments = tokens.filter(|token| token.kind == Kind::Comment);
        comments
            .map(|token| token.range.clone())
            .collect::<Vec<_>>()
    };
    for (a, b) in comments(from).into_iter().zip(comments(to)) {
        let (a_indent, b_indent) = (from.source.indent_at(a.start), to.source.indent_at(b.start));
        let (a_text, b_text) = (&from.source.text[a], &to.source.text[b.clone()]);
        let is_same = comment::shared(a_text, a_indent, b_text, b_indent, false).is_some();
        // Only the stars may differ, not the words.
        if a_text != b_text
            && !is_same
            && comment::shared(a_text, a_indent, b_text, b_indent, true).is_some()
            && let Some(new) = comment::moved(a_text, a_indent, b_indent)
        {
            edits.push((b, new));
        }
    }
}

/// `with { "type": "json" }` and `with { type: "json" }`.
fn import_quotes(from: &Side, to: &Side, edits: &mut Edits) {
    let names = |side: &Side| -> Vec<JsSyntaxToken> {
        let entries = side.nodes(&[JsSyntaxKind::JS_IMPORT_ASSERTION_ENTRY]);
        entries.filter_map(|entry| entry.first_token()).collect()
    };
    for (a, b) in names(from).into_iter().zip(names(to)) {
        let is_string = |token: &JsSyntaxToken| token.kind() == JsSyntaxKind::JS_STRING_LITERAL;
        if is_string(&a) && !is_string(&b) {
            let new = format!("\"{}\"", b.text_trimmed());
            edits.push((bytes(b.text_trimmed_range()), new));
        }
    }
}
