//! Initializer and pattern lists share CSharpier's comma and bracket rules.

use super::{code_parts, part};
use crate::comments::{
    Comments, Placement, dangling_comments, leading_comments, trailing_comments,
};
use crate::csharp::parts::blank_before;
use crate::doc::{self, Doc, concat, group, hard_line, indent, join, line, soft_line};
use crate::{shared, tree};
use ruff_formatter::{Buffer, write};
use tree_sitter::Node;

pub(super) fn print<'a>(node: Node<'a>, comments: &Comments<'a>, source: &str) -> Option<Doc<'a>> {
    delimited(node, comments, source, false)
}

/// The opening bracket of a named collection argument owns the separator
/// after the colon, so its line breaks with the collection's own group.
pub(super) fn named_collection<'a>(
    node: Node<'a>,
    comments: &Comments<'a>,
    source: &str,
) -> Option<Doc<'a>> {
    if node.kind() != "collection_expression" || !super::can_flatten(node, comments) {
        return None;
    }
    delimited(node, comments, source, true)
}

fn delimited<'a>(
    node: Node<'a>,
    comments: &Comments<'a>,
    source: &str,
    after_colon: bool,
) -> Option<Doc<'a>> {
    let kind = node.kind();
    let parent = node.parent().map_or("", |p| p.kind());
    let parts = code_parts(node, comments);
    let at = parts
        .iter()
        .position(|token| matches!(token.kind(), "{" | "[" | "("))?;
    let (&open, inner) = parts[at..].split_first()?;
    let close_at = inner.iter().position(|n| matches!(n.kind(), "}" | "]" | ")"))?;
    let (inner, suffix) = inner.split_at(close_at);
    let (close, designation) = suffix.split_first()?;
    // A dangling comment amid tokens with no named owner still needs its
    // original position. Here we can place comments just inside the opener.
    if !inner.is_empty()
        && comments
            .dangling(node)
            .any(|comment| comment.start() >= inner[0].start_byte())
    {
        return Some(doc::format(move |f| {
            write!(f, [crate::source::as_written(node)])
        }));
    }
    let entries: Vec<_> = inner
        .split(|token| token.kind() == ",")
        .filter(|item| !item.is_empty())
        .collect();
    let count = entries.len();
    let first = entries.first().map_or("", |item| item[0].kind());
    let Some(members) = list_members(node, &entries, comments, source) else {
        if after_colon {
            return None;
        }
        // A switch on a delimiter can interrupt an entry itself.
        return Some(doc::format(move |f| {
            write!(f, [crate::source::as_written(node).raw()])
        }));
    };
    let nested = first == "initializer_expression";
    let nested_array = nested && is_array_initializer(node);
    let complex_element = parent == "initializer_expression" && !is_array_initializer(node);
    let pattern = kind.ends_with("pattern_clause") || kind == "list_pattern";
    let switch = kind == "switch_expression";
    let collection = kind == "collection_expression";
    let nested_collection = collection
        && tree::of_kind(node, "collection_element")
            .and_then(|element| tree::of_kind(element, "expression_element"))
            .is_some_and(|element| tree::of_kind(element, "collection_expression").is_some());
    let force = switch
        || nested_array
        || nested_collection
        || count >= 3
            && (kind == "anonymous_object_creation_expression"
                || kind == "initializer_expression"
                    && (nested || first == "assignment_expression"));
    let space = if force {
        hard_line()
    } else if open.kind() == "{" {
        line()
    } else {
        soft_line()
    };
    let trailing = inner.last().is_some_and(|n| n.kind() == ",");
    let may_add = !complex_element && (!pattern || kind == "list_pattern");
    let block_comments = (kind == "initializer_expression")
        .then(|| crate::csharp::parts::block_commented_body(node, comments, source, may_add))
        .flatten();
    let body = if let Some(body) = block_comments {
        body
    } else if count == 0 {
        let after_open = doc::format(move |f| write!(f, [dangling_comments(node).same_line()]));
        let inside = if comments.dangling(node).any(|c| c.lines_before > 0) {
            concat(vec![
                indent(vec![
                    hard_line(),
                    doc::format(move |f| write!(f, [dangling_comments(node).own_line()])),
                ]),
                hard_line(),
            ])
        } else if switch || comments.dangling(node).any(|c| c.is_line()) {
            hard_line()
        } else if collection && comments.has_dangling(node) {
            soft_line()
        } else if open.kind() == "{" {
            " ".into()
        } else {
            Doc::Null
        };
        concat(vec![after_open, inside])
    } else {
        concat(vec![
            doc::format(move |f| write!(f, [dangling_comments(node).same_line()])),
            indent(vec![
                space.clone(),
                shared::separated(
                    members,
                    if force { hard_line() } else { line() },
                    trailing || may_add,
                ),
            ]),
            space,
        ])
    };
    let mut docs = Vec::new();
    match kind {
        "switch_expression" | "anonymous_object_creation_expression" | "with_expression" => {
            docs.push(join(" ".into(), parts[..at].iter().copied().map(part)));
            docs.push(if switch { hard_line() } else { line() });
        }
        "initializer_expression"
            if matches!(parent, "assignment_expression" | "variable_declarator") =>
        {
            docs.push(line())
        }
        "property_pattern_clause"
            if node
                .parent()
                .is_some_and(|p| tree::field(p, "type").is_some())
                && !node.prev_named_sibling().is_some_and(|p| p.kind() == "preproc_pragma") =>
        {
            docs.push(line())
        }
        "collection_expression" if after_colon => docs.push(line()),
        "collection_expression"
            if matches!(
                parent,
                "variable_declarator" | "return_statement" | "assignment_expression"
            ) =>
        {
            docs.push(line())
        }
        _ => {}
    }
    docs.extend([
        part(open),
        body,
        part(*close),
    ]);
    for &name in designation {
        docs.extend([" ".into(), part(name)]);
    }
    let creation = matches!(
        parent,
        "object_creation_expression"
            | "implicit_object_creation_expression"
            | "array_creation_expression"
            | "implicit_array_creation_expression"
            | "stackalloc_expression"
            | "implicit_stackalloc_expression"
    );
    Some(if kind == "initializer_expression" && creation {
        concat(docs)
    } else {
        group(docs)
    })
}

// An array can contain initializer lists at several ranks. In a dictionary,
// the same grammar node represents one key/value entry instead.
fn is_array_initializer(mut node: Node<'_>) -> bool {
    while let Some(container) = node
        .parent()
        .filter(|p| p.kind() == "initializer_expression")
    {
        node = container;
    }
    node.parent().is_some_and(|p| {
        matches!(
            p.kind(),
            "array_creation_expression"
                | "implicit_array_creation_expression"
                | "stackalloc_expression"
                | "implicit_stackalloc_expression"
                | "variable_declarator"
        )
    })
}

/// Entries separated by commas, including anonymous members whose name and
/// equals sign sit loose in the enclosing node. Treat an ignored run as a
/// single document so it keeps its internal commas and white space.
fn list_members<'a>(
    node: Node<'a>,
    entries: &[&[Node<'a>]],
    comments: &Comments<'a>,
    source: &str,
) -> Option<Vec<Doc<'a>>> {
    let misplaced_switch = tree::children(node)
        .into_iter()
        .filter(|&token| comments.is_comment(token))
        .filter_map(|token| comments.find(token))
        .filter(|c| comments.starts_off(c, source) || comments.ends_off(c, source))
        .any(|c| {
            c.placement != Placement::Leading || !entries.iter().any(|entry| entry[0] == c.owner)
        });
    if misplaced_switch {
        return None;
    }
    let mut result = Vec::with_capacity(entries.len());
    let mut i = 0;
    while i < entries.len() {
        let entry = entries[i];
        let first = entry[0];
        let end_marker = |node| comments.leading(node).any(|c| comments.ends_off(c, source));
        let start_marker = comments
            .leading(first)
            .find(|c| comments.starts_off(c, source))
            .filter(|_| !end_marker(first));
        // CSharpier separates an ignored initializer run from the previous entry.
        let blank = i > 0 && (start_marker.is_some() || blank_before(first, comments, source));
        i += 1;
        let content = if let Some(marker) = start_marker {
            while i < entries.len() && !end_marker(entries[i][0]) {
                i += 1;
            }
            let last = *entries[i - 1].last()?;
            let start = marker.start();
            doc::format(move |f| {
                write!(
                    f,
                    [
                        leading_comments(first).before(start),
                        crate::source::as_written_range(node, start..last.end_byte()).raw(),
                        trailing_comments(last)
                    ]
                )
            })
        } else {
            join(" ".into(), entry.iter().copied().map(part))
        };
        result.push(if blank {
            concat(vec![hard_line(), content])
        } else {
            content
        });
    }
    Some(result)
}
