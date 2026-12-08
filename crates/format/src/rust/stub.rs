//! The stub that prints what no rule claims yet: each item and statement on
//! its own line, a braced body indented, and everything else in its source
//! layout, re-indented.

use crate::rust::RustKind;
use std::cell::RefCell;
use std::collections::BTreeMap;

use ruff_formatter::prelude::{hard_line_break, space, token};
use ruff_formatter::{Buffer, FormatResult, write};
use tree_sitter::Node;

use crate::comments::dangling_comments;
use crate::shared::{braced_lines, lines};
use crate::source::{as_written, as_written_range};
use crate::{Formatter, node, tree};

thread_local! {
    /// How many nodes of each kind have printed through the stub on this
    /// thread since the last [`take_counts`].
    static COUNTS: RefCell<BTreeMap<String, usize>> = const { RefCell::new(BTreeMap::new()) };
}

/// The counts [`COUNTS`] holds, which it then forgets.
pub fn take_counts() -> BTreeMap<String, usize> {
    COUNTS.with(|counts| std::mem::take(&mut *counts.borrow_mut()))
}

pub(super) fn format<'a>(item: Node<'a>, f: &mut Formatter<'_, '_, 'a>) -> FormatResult<()> {
    COUNTS.with(|counts| *counts.borrow_mut().entry(item.rust_kind().to_string()).or_default() += 1);
    match item.rust_kind() {
        "source_file" => {
            let items = crate::rust::parts::named(item);
            write!(f, [lines(&items), dangling_comments(item)])
        }
        "block" | "declaration_list" => {
            let items = crate::rust::parts::named(item);
            if items.is_empty() && item.parent().is_some_and(|p| p.rust_kind() == "function_item") {
                // `{}`, as rustfmt writes an empty function body.
                return write!(f, [token("{}")]);
            }
            write!(f, [braced_lines(item, &items)])
        }
        _ => match body(item) {
            Some(body) => {
                let last = tree::children(item)
                    .into_iter()
                    .take_while(|&child| child != body)
                    .last();
                let head = last.map_or(item.start_byte(), |last| last.end_byte());
                write!(f, [as_written_range(item, item.start_byte()..head)])?;
                // A line comment before the body ends its line.
                let comments = f.context().comments().clone();
                let is_block = f.context().spec().comments.is_block;
                if last.is_some_and(|last| {
                    comments.is_comment(last) && !is_block(f.context().text(last))
                }) {
                    write!(f, [hard_line_break()])?;
                } else {
                    write!(f, [space()])?;
                }
                write!(f, [node(body)])
            }
            None => write!(f, [as_written(item)]),
        },
    }
}

/// The braced body that ends ITEM, if it has one.
fn body(item: Node<'_>) -> Option<Node<'_>> {
    let body = tree::field(item, "body")?;
    (matches!(body.rust_kind(), "block" | "declaration_list") && body.next_sibling().is_none())
        .then_some(body)
}
