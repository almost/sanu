//! Turns the syntax nodes a reader found into the blocks of a source, the same for
//! every parser, so that any reader can hand over its functions and statements for
//! the moves pass without knowing how tokens are numbered.

use crate::source::{Block, BlockKind, Kind, Source};
use std::ops::Range;

/// One function, type or statement, in bytes of the source's text.
pub struct Node {
    pub kind: BlockKind,
    /// The whole node.
    pub bytes: Range<usize>,
    /// Where its body starts, or where it ends when it has none, so that it is
    /// all header.
    pub body: usize,
    /// The index in the same list of the node that holds this one, which comes
    /// before it. None at top level.
    pub parent: Option<usize>,
}

/// Sets the blocks of the source from these nodes, in their order, a parent
/// before what it holds.
pub fn build(source: &mut Source, nodes: Vec<Node>) {
    source.blocks = nodes
        .into_iter()
        .map(|node| {
            let start = source.token_at(node.bytes.start);
            let body = source.token_at(node.body);
            // The comments just before the body belong to the body, not the header.
            let is_comment = |token: &usize| source.tokens[*token].kind == Kind::Comment;
            let comments = (start..body).rev().take_while(is_comment).count();
            Block {
                kind: node.kind,
                tokens: start..source.token_at(node.bytes.end),
                header: start..body - comments,
                parent: node.parent,
            }
        })
        .collect();
}
