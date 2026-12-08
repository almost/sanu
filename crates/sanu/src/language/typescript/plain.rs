//! Biome lets the author's line breaks decide some of the layout: a blank line
//! between two arguments, a line break after a decorator, inside `${}` or before
//! the first name of `export {} from`, where the text of an element ends, and more.
//! So we take out every line break that means nothing before Biome sees the text.
//! The walk compares what comes out with the original, so a mistake here can make
//! us refuse a file but not show it wrongly.

use super::{bytes, jsx};
use biome_js_parser::Parse;
use biome_js_syntax::{AnyJsRoot, JsSyntaxKind, JsSyntaxNode, JsSyntaxToken};
use biome_rowan::{Direction, SyntaxKind, SyntaxTriviaPiece, WalkEvent};
use std::borrow::Cow;
use std::collections::HashMap;
use std::ops::Range;

/// What may stand before something that starts a line.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Before {
    /// Biome always starts a line here, and keeps one blank line.
    BlankLine,
    /// The line break may stand for a missing semicolon.
    LineBreak,
}

pub fn without_layout<'a>(text: &'a str, tree: &Parse<AnyJsRoot>) -> Cow<'a, str> {
    // Biome prints the code after `biome-ignore format` as it finds it.
    let mut ignores = text.split("biome-ignore").skip(1);
    if ignores.any(|rest| rest.lines().next().unwrap_or("").contains("format")) {
        return Cow::Borrowed(text);
    }
    let root = tree.syntax();
    let mut keep = broken(tree);
    let mut starts = HashMap::new();
    let mut changes = vec![];
    for event in root.preorder() {
        let WalkEvent::Enter(node) = event else {
            continue;
        };
        if node.kind().is_bogus() {
            keep.push(bytes(node.text_trimmed_range()));
        } else if node.kind() == JsSyntaxKind::JSX_CHILD_LIST {
            children(&node, &mut changes);
        }
        if let Some(before) = before_items(&node) {
            for item in node.children() {
                starts.insert(bytes(item.text_trimmed_range()).start, before);
            }
        }
    }
    let mut last: Option<JsSyntaxToken> = None;
    for token in root.descendants_tokens(Direction::Next) {
        if let Some(last) = &last
            && token.kind() != JsSyntaxKind::EOF
        {
            let start = bytes(token.text_trimmed_range()).start;
            between(last, &token, starts.get(&start).copied(), &mut changes);
        }
        last = Some(token);
    }
    changes.sort_unstable_by_key(|(place, _)| place.start);
    keep.sort_unstable_by_key(|place| place.start);

    let mut result = String::with_capacity(text.len());
    let mut end = 0;
    let mut keep = keep.into_iter().peekable();
    let mut kept_to = 0;
    for (place, new) in changes {
        while let Some(part) = keep.next_if(|part| part.start <= place.start) {
            kept_to = kept_to.max(part.end);
        }
        if place.start < end || place.start < kept_to {
            continue;
        }
        result += &text[end..place.start];
        result += new;
        end = place.end;
    }
    result += &text[end..];
    Cow::Owned(result)
}

/// The statements, members and clauses with a syntax error. Biome may print any of
/// them as it finds it, so it must find it as its author wrote it. A bogus node is
/// not in this list, as the code round it is fine.
pub fn broken(tree: &Parse<AnyJsRoot>) -> Vec<Range<usize>> {
    let root = tree.syntax();
    let mut found = vec![];
    for problem in tree.diagnostics() {
        let start = problem.span().unwrap_or_default().start();
        let Some(token) = root.token_at_offset(start).right_biased() else {
            continue;
        };
        if token.ancestors().any(|holder| holder.kind().is_bogus()) {
            continue;
        }
        // The parser often notices at the first token of what follows.
        for token in [token.prev_token(), Some(token)].into_iter().flatten() {
            let mut holders = token.ancestors();
            let item = holders.find(|holder| {
                let list = holder.parent();
                list.is_some_and(|list| before_items(&list).is_some())
            });
            found.push(bytes(item.as_ref().unwrap_or(&root).text_trimmed_range()));
        }
    }
    found
}

type Changes = Vec<(Range<usize>, &'static str)>;

fn before_items(list: &JsSyntaxNode) -> Option<Before> {
    use JsSyntaxKind as K;
    match list.kind() {
        K::JS_MODULE_ITEM_LIST
        | K::JS_STATEMENT_LIST
        | K::JS_DIRECTIVE_LIST
        | K::JS_CLASS_MEMBER_LIST
        | K::JS_SWITCH_CASE_LIST
        | K::TS_ENUM_MEMBER_LIST => Some(Before::BlankLine),
        K::TS_TYPE_MEMBER_LIST => match list.parent()?.kind() {
            K::TS_INTERFACE_DECLARATION => Some(Before::BlankLine),
            _ => Some(Before::LineBreak),
        },
        _ => None,
    }
}

/// Line breaks between two tokens, with or without comments among them.
fn between(
    last: &JsSyntaxToken,
    token: &JsSyntaxToken,
    before: Option<Before>,
    changes: &mut Changes,
) {
    if before == Some(Before::BlankLine) {
        return;
    }
    let (trailing, leading) = (last.trailing_trivia(), token.leading_trivia());
    let pieces: Vec<_> = trailing.pieces().chain(leading.pieces()).collect();
    if pieces.iter().any(SyntaxTriviaPiece::is_skipped) {
        return;
    }
    // A line comment needs its line break, and where a comment stands is the author's choice.
    let has_comment = pieces.iter().any(SyntaxTriviaPiece::is_comments);
    let new = match has_comment || before.is_some() {
        true => "\n",
        false => " ",
    };
    for run in pieces.split(SyntaxTriviaPiece::is_comments) {
        let (Some(first), Some(end)) = (run.first(), run.last()) else {
            continue;
        };
        if run.iter().any(SyntaxTriviaPiece::is_newline) {
            let place = bytes(first.text_range()).start..bytes(end.text_range()).end;
            changes.push((place, new));
        }
    }
}

/// Leaves only the spaces that JSX keeps, and a blank line between two elements.
fn children(list: &JsSyntaxNode, changes: &mut Changes) {
    for child in list.children() {
        if jsx::is_space(&child) {
            changes.push((bytes(child.text_trimmed_range()), " "));
        }
        if child.kind() != JsSyntaxKind::JSX_TEXT {
            continue;
        }
        let Some(text) = child.first_token() else {
            continue;
        };
        let is_element = |child: Option<JsSyntaxNode>| child.is_some_and(|c| !jsx::is_space(&c));
        let between_elements = is_element(child.prev_sibling()) && is_element(child.next_sibling());
        let parts = jsx::parts(&text);
        let is_blank_line =
            between_elements && parts.len() == 1 && text.text_trimmed().matches('\n').count() > 1;
        for part in parts {
            match part {
                jsx::Part::Joint(place) => changes.push((place, " ")),
                jsx::Part::Edge(place) if is_blank_line => changes.push((place, "\n\n")),
                jsx::Part::Edge(place) => changes.push((place, "")),
                jsx::Part::Word(_) | jsx::Part::Space(_) => {}
            }
        }
    }
}
