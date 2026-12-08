//! LINQ clauses share the group of the expression that holds the query.

use super::{code_parts, part};
use crate::Formatter;
use crate::csharp::parts::blank_before;
use crate::doc::{Doc, concat, group, hard_line, indent, join, line};
use tree_sitter::Node;

pub(super) fn print<'a>(node: Node<'a>, f: &Formatter<'_, '_, 'a>) -> Option<Doc<'a>> {
    let comments = f.context().comments();
    let parts = code_parts(node, comments);
    Some(match node.kind() {
        "query_expression" => {
            let mut docs = Vec::new();
            for (index, token) in parts.iter().enumerate() {
                if index != 0 {
                    if token.kind() == "into" || parts[index - 1].kind() == "into" {
                        docs.push(" ".into());
                    } else if blank_before(*token, comments, f.context().source()) {
                        docs.extend([hard_line(), hard_line()]);
                    } else {
                        docs.push(line());
                    }
                }
                docs.push(part(*token));
            }
            concat(docs)
        }
        "where_clause" => {
            let [keyword, value] = parts.as_slice() else {
                return None;
            };
            group(vec![part(*keyword), indent(vec![line(), part(*value)])])
        }
        "join_clause" => {
            let at = parts.iter().position(|token| token.kind() == "on")?;
            let mut tail = Vec::new();
            for (i, token) in parts[at..].iter().enumerate() {
                tail.push(if i == 0 || token.kind() == "join_into_clause" {
                    line()
                } else {
                    " ".into()
                });
                tail.push(part(*token));
            }
            group(vec![
                join(" ".into(), parts[..at].iter().copied().map(part)),
                indent(tail),
            ])
        }
        "order_by_clause" => {
            let mut docs = Vec::new();
            for token in parts {
                if !docs.is_empty() && token.kind() != "," {
                    docs.push(" ".into());
                }
                docs.push(part(token));
            }
            concat(docs)
        }
        _ => join(" ".into(), parts.into_iter().map(part)),
    })
}
