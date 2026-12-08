use super::bytes;
use crate::blocks::{self, Node};
use crate::source::{BlockKind, Source};
use biome_js_syntax::{AnyJsStatement, JsSyntaxKind, JsSyntaxNode};
use biome_rowan::AstNode;

/// Statements, class members and JSX elements, and the clauses of a statement.
pub fn of(source: &mut Source, root: &JsSyntaxNode) {
    let mut nodes = vec![];
    add(root, None, &mut nodes);
    blocks::build(source, nodes);
}

fn add(node: &JsSyntaxNode, parent: Option<usize>, nodes: &mut Vec<Node>) {
    let mut parent = parent;
    if let Some(kind) = block_kind(node) {
        let bytes = bytes(node.text_trimmed_range());
        nodes.push(Node {
            kind,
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

fn block_kind(node: &JsSyntaxNode) -> Option<BlockKind> {
    use JsSyntaxKind as K;
    match node.kind() {
        K::JS_EMPTY_STATEMENT | K::JS_EMPTY_CLASS_MEMBER => return None,
        K::JS_ELSE_CLAUSE
        | K::JS_CATCH_CLAUSE
        | K::JS_FINALLY_CLAUSE
        | K::JS_CASE_CLAUSE
        | K::JS_DEFAULT_CLAUSE => return Some(BlockKind::Clause),
        K::JSX_ELEMENT | K::JSX_FRAGMENT | K::JSX_SELF_CLOSING_ELEMENT => {
            return Some(BlockKind::Element);
        }
        _ => {}
    }
    let is_statement = match node.parent()?.kind() {
        K::JS_MODULE_ITEM_LIST
        | K::JS_STATEMENT_LIST
        | K::JS_DIRECTIVE_LIST
        | K::JS_CLASS_MEMBER_LIST => true,
        holder => holds_a_statement(holder) && is_lone_body(node),
    };
    is_statement.then_some(BlockKind::Statement)
}

fn holds_a_statement(kind: JsSyntaxKind) -> bool {
    use JsSyntaxKind as K;
    matches!(
        kind,
        K::JS_IF_STATEMENT
            | K::JS_ELSE_CLAUSE
            | K::JS_FOR_STATEMENT
            | K::JS_FOR_IN_STATEMENT
            | K::JS_FOR_OF_STATEMENT
            | K::JS_WHILE_STATEMENT
            | K::JS_DO_WHILE_STATEMENT
            | K::JS_WITH_STATEMENT
            | K::JS_LABELED_STATEMENT
    )
}

/// Such as `b` in `if (a) b;`. Curly brackets are part of the statement round them.
fn is_lone_body(node: &JsSyntaxNode) -> bool {
    node.kind() != JsSyntaxKind::JS_BLOCK_STATEMENT && AnyJsStatement::can_cast(node.kind())
}

/// The first byte after the header, for a block that has a body.
fn body(node: &JsSyntaxNode) -> Option<usize> {
    use JsSyntaxKind as K;
    let start = |node: &JsSyntaxNode| bytes(node.text_trimmed_range()).start;
    let after_bracket = |node: &JsSyntaxNode| {
        let bracket = node.first_token()?;
        Some(bytes(bracket.text_trimmed_range()).end)
    };
    if node.kind() == K::JS_BLOCK_STATEMENT {
        return after_bracket(node);
    }
    node.children().find_map(|child| match child.kind() {
        K::JS_BLOCK_STATEMENT | K::JS_FUNCTION_BODY | K::TS_MODULE_BLOCK => after_bracket(&child),
        K::JS_CLASS_MEMBER_LIST
        | K::JS_STATEMENT_LIST
        | K::JS_SWITCH_CASE_LIST
        | K::TS_TYPE_MEMBER_LIST
        | K::TS_ENUM_MEMBER_LIST => Some(start(&child)),
        K::JSX_OPENING_ELEMENT | K::JSX_OPENING_FRAGMENT => {
            Some(bytes(child.text_trimmed_range()).end)
        }
        // `export` goes round a whole statement.
        K::JS_EXPORT_DEFAULT_DECLARATION_CLAUSE | K::TS_EXPORT_DECLARE_CLAUSE => body(&child),
        _ if matches!(
            node.kind(),
            K::JS_EXPORT
                | K::JS_EXPORT_DEFAULT_DECLARATION_CLAUSE
                | K::TS_EXPORT_DECLARE_CLAUSE
                | K::TS_DECLARE_STATEMENT
        ) =>
        {
            body(&child)
        }
        _ if holds_a_statement(node.kind()) && is_lone_body(&child) => Some(start(&child)),
        _ => None,
    })
}
