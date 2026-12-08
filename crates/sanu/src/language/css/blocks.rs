use super::bytes;
use crate::blocks::{self, Node};
use crate::source::{BlockKind, Source};
use biome_css_syntax::{CssSyntaxKind, CssSyntaxNode};
use biome_rowan::Direction;

/// Rules, at-rules and declarations.
pub fn of(source: &mut Source, root: &CssSyntaxNode) {
    let mut nodes = vec![];
    add(root, None, &mut nodes);
    blocks::build(source, nodes);
}

fn add(node: &CssSyntaxNode, parent: Option<usize>, nodes: &mut Vec<Node>) {
    let mut parent = parent;
    if is_item(node) {
        let bytes = bytes(node.text_trimmed_range());
        nodes.push(Node {
            kind: BlockKind::Statement,
            body: body(node).unwrap_or(bytes.end),
            bytes,
            parent,
        });
        parent = Some(nodes.len() - 1);
    }
    for child in node.children() {
        add(&child, parent, nodes);
    }
}

/// Whether a node is one of the things that a stylesheet or a block holds.
pub fn is_item(node: &CssSyntaxNode) -> bool {
    node.kind() != CssSyntaxKind::CSS_EMPTY_DECLARATION
        && node.parent().is_some_and(|list| is_list(list.kind()))
}

pub fn is_list(kind: CssSyntaxKind) -> bool {
    use CssSyntaxKind as K;
    matches!(
        kind,
        K::CSS_ROOT_ITEM_LIST
            | K::CSS_RULE_LIST
            | K::CSS_DECLARATION_LIST
            | K::CSS_DECLARATION_OR_RULE_LIST
            | K::CSS_DECLARATION_OR_AT_RULE_LIST
            | K::CSS_KEYFRAMES_ITEM_LIST
            | K::CSS_PAGE_AT_RULE_ITEM_LIST
            | K::CSS_FONT_FEATURE_VALUES_ITEM_LIST
    )
}

/// The first byte after the `{` that opens the body. Neither a selector nor the
/// prelude of an at-rule holds a `{`.
fn body(node: &CssSyntaxNode) -> Option<usize> {
    let mut tokens = node.descendants_tokens(Direction::Next);
    let bracket = tokens.find(|token| token.kind() == CssSyntaxKind::L_CURLY)?;
    Some(bytes(bracket.text_trimmed_range()).end)
}
