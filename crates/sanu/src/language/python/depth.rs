//! How deep in the blocks each line of code is, so that a reader can see code that
//! went into a new `if` or out of a loop.

use crate::matcher::innermost_blocks;
use crate::source::{BlockKind, Kind, Source};

/// The depth of the header that holds each token. A body is one deeper than its
/// header. An `elif`, `else`, `except` or `finally` is as deep as its statement, but
/// a `case` is one deeper than its `match`. A decorator is in its function's header,
/// and so is a line that a long expression goes on to.
pub fn of_tokens(source: &Source) -> Vec<Option<u32>> {
    let mut depths: Vec<u32> = Vec::with_capacity(source.blocks.len());
    for block in &source.blocks {
        // A parent comes before its children.
        let depth = match block.parent {
            None => 0,
            Some(parent) if block.kind == BlockKind::Clause => {
                let is_case = source.token_text(block.tokens.start) == "case";
                depths[parent] + u32::from(is_case)
            }
            Some(parent) => depths[parent] + 1,
        };
        depths.push(depth);
    }
    let blocks = innermost_blocks(source).into_iter().enumerate();
    let tokens = blocks.map(|(token, block)| {
        let block = block?;
        let in_header = source.blocks[block].header.contains(&token);
        (in_header && source.tokens[token].kind != Kind::Comment).then(|| depths[block])
    });
    tokens.collect()
}
