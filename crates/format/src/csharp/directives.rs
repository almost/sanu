//! Preprocessor lines and conditional branches. The grammar gives each
//! branch its own tree; all branches print at the surrounding code's indent.

use ruff_formatter::prelude::*;
use ruff_formatter::{format_args, write};
use tree_sitter::Node;

use super::parts::{blank_before, items, part};
use crate::comments::{Placement, Position};
use crate::doc::{self, Doc, concat, hard_line};
use crate::{Formatter, shared, tree};

pub(super) fn doc<'a>(node: Node<'a>, f: &mut Formatter<'_, '_, 'a>) -> Option<Doc<'a>> {
    let region = matches!(node.kind(), "preproc_region" | "preproc_endregion");
    let conditional = matches!(node.kind(), "preproc_if" | "preproc_elif" | "preproc_else");
    if !(conditional
        || region
        || matches!(
            node.kind(),
            "shebang_directive"
                | "ignored_directive"
                | "preproc_define"
                | "preproc_undef"
                | "preproc_nullable"
                | "preproc_pragma"
                | "preproc_line"
                | "preproc_warning"
                | "preproc_error"
        ))
    {
        return None;
    }
    let source = f.context().source();
    let comments = f.context().comments();
    let start = node.start_byte();
    let text = &source[node.byte_range()];
    let header_end = if conditional {
        start + text.lines().next().unwrap_or_default().trim_end().len()
    } else {
        // A directive argument may span continued lines and include trailing
        // spaces. Keep all bytes belonging to the token itself.
        let end = start + text.trim_end().len();
        tree::of_kind(node, "preproc_arg").map_or(end, |arg| end.max(arg.end_byte()))
    };
    // A region sits at the code indent. Other directives start at column one.
    let indent = if region { region_indent(node) } else { Some(0) };
    let header = directive_line(start..header_end, indent);
    if !conditional {
        return Some(header);
    }

    let endif = super::parts::token_of(node, "#endif");
    let tokens = tree::children(node);
    let start = tokens.partition_point(|n| n.start_byte() <= header_end);
    let end = tokens.len() - usize::from(endif.is_some());
    let entries = std::iter::successors(node.parent(), |p| p.parent())
        .find(|p| !p.kind().starts_with("preproc"))
        .filter(|p| is_array_initializer(*p))
        .and_then(|_| array_entries(tokens.get(start..end)?, false, f));
    if tree::field(node, "condition").is_some_and(|condition| condition.end_byte() > header_end)
        || entries.is_none() && tokens.iter().any(|token| {
            !token.is_named()
                && token.start_byte() > header_end
                && Some(*token) != endif
                && !source[token.byte_range()].trim().is_empty()
        })
    {
        // In expression position the grammar can leave a branch value as
        // an unnamed token. Keep that span together with its directives.
        return Some(doc::format(move |f| {
            write!(f, [crate::source::as_written(node)])
        }));
    }
    let mut docs = vec![header];
    let body: Vec<_> = items(node, comments)
        .into_iter()
        .filter(|n| n.start_byte() > header_end)
        .collect();
    // Comments on the directive itself belong to the source range above.
    // When a direct comment leads a different branch, keeping the region
    // together avoids changing its owner across the conditional boundary.
    let loose = tree::children(node)
        .into_iter()
        .filter(|&n| comments.is_comment(n))
        .filter(|&n| !(n.end_byte() <= header_end && comments.find(n).is_some_and(|c| c.owner == node)))
        .collect::<Vec<_>>();
    if body.is_empty() && !loose.is_empty() && loose.iter().all(|n| n.start_byte() > header_end) {
        let first = loose[0];
        let last = loose[loose.len() - 1];
        docs.push(hard_line());
        docs.push(doc::format(move |f| {
            write!(
                f,
                [crate::source::as_written_range(
                    node,
                    first.start_byte()..last.end_byte()
                )]
            )
        }));
    } else if loose.iter().any(|&n| {
        n.start_byte() <= header_end || comments.find(n).is_none_or(|c| !body.contains(&c.owner))
    }) {
        return Some(doc::format(move |f| {
            write!(f, [crate::source::as_written(node)])
        }));
    }
    if let Some(first) = body.first() {
        docs.push(hard_line());
        if crate::source::newlines_between(
            source,
            header_end,
            comments.start_with_leading(*first, header_end),
        ) >= 2
        {
            docs.push(hard_line());
        }
        let in_members = std::iter::successors(node.parent(), |p| p.parent())
            .find(|p| !p.kind().starts_with("preproc"))
            .is_some_and(|p| p.kind() == "declaration_list");
        docs.push(entries.unwrap_or_else(|| {
            if in_members {
                super::declarations::members_with_forced_lines(node, body, true)
            } else {
                doc::format(move |f| write!(f, [shared::lines(&body)]))
            }
        }));
    }
    if let Some(end) = endif {
        docs.push(hard_line());
        let before = source[..end.start_byte()].trim_end().len();
        let in_members = node
            .parent()
            .is_some_and(|p| p.kind() == "declaration_list")
            && node.next_named_sibling().is_some()
            && last_member(node).is_some_and(|n| n.kind() == "method_declaration");
        if !in_members && crate::source::newlines_between(source, before, end.start_byte()) >= 2 {
            docs.push(hard_line());
        }
        docs.push(directive_line(end.byte_range(), Some(0)));
    }
    Some(concat(docs))
}

/// Array elements with a conditional between them.
pub(super) fn array_initializer<'a>(node: Node<'a>, f: &Formatter<'_, '_, 'a>) -> Option<Doc<'a>> {
    if !is_array_initializer(node) {
        return None;
    }
    let tokens = tree::children(node);
    let [open, inside @ .., close] = tokens.as_slice() else {
        return None;
    };
    Some(concat(vec![
        part(*open),
        doc::indent(vec![hard_line(), array_entries(inside, true, f)?]),
        hard_line(),
        part(*close),
    ]))
}

fn is_array_initializer(node: Node<'_>) -> bool {
    node.kind() == "initializer_expression"
        && node.parent().is_some_and(|p| {
            matches!(p.kind(), "array_creation_expression" | "implicit_array_creation_expression")
        })
}

/// Keep each comma on its side of every directive. Only the final
/// unconditional element before the closing brace may gain a comma.
fn array_entries<'a>(
    tokens: &[Node<'a>],
    before_close: bool,
    f: &Formatter<'_, '_, 'a>,
) -> Option<Doc<'a>> {
    let comments = f.context().comments();
    let source = f.context().source();
    let mut docs = Vec::new();
    let mut needs_comma = false;
    for &token in tokens {
        if comments.is_comment(token) {
            let c = comments.find(token)?;
            if c.position != Position::OwnLine || c.placement != Placement::Leading
                || !c.owner.is_named() || !tokens.contains(&c.owner)
                || comments.starts_off(c, source) || comments.ends_off(c, source)
            {
                return None;
            }
        } else if needs_comma {
            if token.kind() != "," {
                return None;
            }
            docs.push(part(token));
            needs_comma = false;
        } else {
            if !token.is_named() {
                return None;
            }
            if !docs.is_empty() {
                docs.push(hard_line());
                if blank_before(token, comments, source) {
                    docs.push(hard_line());
                }
            }
            if token.kind().starts_with("preproc") {
                if !matches!(token.kind(), "preproc_if" | "preproc_elif" | "preproc_else") {
                    return None;
                }
            } else {
                needs_comma = true;
            }
            docs.push(part(token));
        }
    }
    if needs_comma {
        if !before_close {
            return None;
        }
        docs.push(",".into());
    }
    Some(concat(docs))
}

/// The last declaration printed before an `#endif`, possibly in an `#else`.
pub(super) fn last_member(mut branch: Node<'_>) -> Option<Node<'_>> {
    while let Some(next) = tree::field(branch, "alternative") {
        branch = next;
    }
    tree::named(branch)
        .into_iter()
        .rev()
        .find(|n| n.kind() != "comment" && Some(*n) != tree::field(branch, "condition"))
}

/// A closing region takes its opening region's indent, even when they sit
/// on opposite sides of a brace. Most pairs share the same parent.
fn region_indent(node: Node<'_>) -> Option<usize> {
    if node.kind() != "preproc_endregion" {
        return None;
    }
    let mut cursor = node;
    let mut depth = 0usize;
    loop {
        if let Some(previous) = cursor.prev_named_sibling() {
            cursor = previous;
            while let Some(last) =
                cursor.named_child((cursor.named_child_count() as u32).saturating_sub(1))
            {
                cursor = last;
            }
        } else {
            cursor = cursor.parent()?;
        }
        match cursor.kind() {
            "preproc_region" if depth == 0 => break,
            "preproc_region" => depth -= 1,
            "preproc_endregion" => depth += 1,
            _ => {}
        }
    }
    (cursor.parent() != node.parent()).then(|| {
        std::iter::successors(cursor.parent(), |n| n.parent())
            .filter(|n| {
                matches!(
                    n.kind(),
                    "declaration_list"
                        | "block"
                        | "switch_body"
                        | "switch_section"
                        | "accessor_list"
                        | "enum_member_declaration_list"
                )
            })
            .count()
    })
}

fn directive_line<'a>(range: std::ops::Range<usize>, indent: Option<usize>) -> Doc<'a> {
    let text = doc::source_range(range);
    let Some(indent) = indent else {
        return text;
    };
    // A hard break resets Ruff's pending indent even on an empty line.
    let line = (0..indent).fold(doc::hard_line_if_no_previous_line(), |line, _| {
        doc::indent(line)
    });
    doc::format(move |f| write!(f, [dedent_to_root(&format_args![line, text])]))
}
