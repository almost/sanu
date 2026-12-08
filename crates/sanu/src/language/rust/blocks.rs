use crate::blocks::{self, Node};
use crate::source::{BlockKind, Source};
use ra_ap_syntax::{AstNode, SyntaxKind as K, SyntaxNode, ast};

/// Items, their members, statements and match arms, each with its enclosing one as
/// parent.
pub(super) fn of(source: &mut Source, root: &SyntaxNode) {
    let mut nodes = vec![];
    add(root, None, &mut nodes);
    blocks::build(source, nodes);
}

fn add(node: &SyntaxNode, parent: Option<usize>, nodes: &mut Vec<Node>) {
    let mut parent = parent;
    if let Some(kind) = block_kind(node) {
        let range = node.text_range();
        let bytes = usize::from(range.start())..usize::from(range.end());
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

fn block_kind(node: &SyntaxNode) -> Option<BlockKind> {
    let holder = node.parent().map(|parent| parent.kind());
    if node.kind() == K::MATCH_ARM {
        return Some(BlockKind::Clause);
    }
    if holder == Some(K::STMT_LIST) {
        return (node.kind() != K::ATTR).then_some(BlockKind::Statement);
    }
    // A macro call inside an expression is not an item.
    let at_item_level = matches!(
        holder,
        None | Some(K::SOURCE_FILE | K::ITEM_LIST | K::ASSOC_ITEM_LIST | K::EXTERN_ITEM_LIST)
    );
    let is_item =
        ast::Item::can_cast(node.kind()) && (node.kind() != K::MACRO_CALL || at_item_level);
    is_item.then_some(BlockKind::Statement)
}

/// The first byte after the `{` of the node's own body, if it has one.
fn body(node: &SyntaxNode) -> Option<usize> {
    let is_list = |kind| {
        matches!(
            kind,
            K::ITEM_LIST
                | K::ASSOC_ITEM_LIST
                | K::EXTERN_ITEM_LIST
                | K::RECORD_FIELD_LIST
                | K::VARIANT_LIST
                | K::STMT_LIST
        )
    };
    let list = if node.kind() == K::MATCH_ARM {
        // Only an arm whose expression is itself a block.
        let block = node
            .children()
            .find(|child| child.kind() == K::BLOCK_EXPR)?;
        block
            .children()
            .find(|child| child.kind() == K::STMT_LIST)?
    } else if ast::Item::can_cast(node.kind()) {
        let child = node
            .children()
            .find(|child| is_list(child.kind()) || child.kind() == K::BLOCK_EXPR)?;
        if child.kind() == K::BLOCK_EXPR {
            child
                .children()
                .find(|child| child.kind() == K::STMT_LIST)?
        } else {
            child
        }
    } else {
        node.descendants()
            .find(|node| matches!(node.kind(), K::STMT_LIST | K::MATCH_ARM_LIST))?
    };
    let open = list
        .children_with_tokens()
        .filter_map(|elem| elem.into_token())
        .find(|token| token.kind() == K::L_CURLY)?;
    Some(usize::from(open.text_range().end()))
}

#[cfg(test)]
mod tests {
    use super::super::syntax::read;
    use crate::source::BlockKind;

    #[test]
    fn items_statements_and_arms_become_blocks() {
        let text = "\
impl Foo {
    fn run(&self) -> u8 {
        let x = 1;
        if x > 0 {
            call();
        }
        match x {
            1 => { other(); }
            _ => 2,
        }
    }
}
";
        let source = read(text);
        let shown: Vec<_> = source
            .blocks
            .iter()
            .map(|block| {
                let first = source.tokens[block.header.start].range.start;
                let last = source.tokens[block.header.end - 1].range.end;
                (block.kind, text[first..last].to_string(), block.parent)
            })
            .collect();
        use BlockKind::{Clause, Statement};
        let expected = [
            (Statement, "impl Foo {", None),
            (Statement, "fn run(&self) -> u8 {", Some(0)),
            (Statement, "let x = 1;", Some(1)),
            (Statement, "if x > 0 {", Some(1)),
            (Statement, "call();", Some(3)),
            (Statement, "match x {", Some(1)),
            (Clause, "1 => {", Some(5)),
            (Statement, "other();", Some(6)),
            (Clause, "_ => 2,", Some(5)),
        ];
        let expected: Vec<_> = expected
            .into_iter()
            .map(|(kind, text, parent)| (kind, text.to_string(), parent))
            .collect();
        assert_eq!(shown, expected);
    }
}
