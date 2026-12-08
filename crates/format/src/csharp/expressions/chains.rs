//! CSharpier's InvocationExpression.PrintMemberChain. Tree-sitter nests
//! calls, member access and indexing down the left side of the expression.

use tree_sitter::Node;

use super::{can_flatten, code_parts, part};
use crate::comments::Placement;
use crate::csharp::parts::leading;
use crate::doc::{self, Doc, concat, group, indent_if};
use crate::{Formatter, shared, tree};
use ruff_formatter::Buffer;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    Member,
    Call,
    Index,
    Postfix,
}

struct Suffix<'a> {
    kind: Kind,
    node: Node<'a>,
    comment_before: bool,
    doc: Doc<'a>,
}

impl Suffix<'_> {
    fn ends_in_call(&self) -> bool {
        match self.kind {
            Kind::Call | Kind::Index => true,
            Kind::Postfix => self.node.named_child(0)
                .is_some_and(|operand| operand.kind() == "invocation_expression"),
            Kind::Member => false,
        }
    }
}

fn short_receiver(node: Node<'_>, source: &str) -> bool {
    matches!(node.kind(), "this" | "base" | "predefined_type")
        || node.kind() == "identifier"
            && source[node.byte_range()].encode_utf16().take(5).count() <= 4
}

pub(super) fn indent_first_arguments(args: Node<'_>, source: &str) -> bool {
    let Some(call) = args
        .parent()
        .filter(|n| n.kind() == "invocation_expression")
    else {
        return false;
    };
    let Some(function) = tree::field(call, "function") else {
        return false;
    };
    let simple = matches!(function.kind(), "identifier" | "generic_name")
        || function.kind() == "member_access_expression"
            && tree::field(function, "expression").is_some_and(|n| short_receiver(n, source));
    let mut parent = call.parent();
    if parent.is_some_and(|p| p.kind() == "postfix_unary_expression") {
        parent = parent.and_then(|p| p.parent());
    }
    simple
        && parent
            .and_then(|p| p.parent())
            .is_some_and(|p| p.kind() == "invocation_expression")
}

pub(super) fn print<'a>(node: Node<'a>, f: &Formatter<'_, '_, 'a>) -> Option<Doc<'a>> {
    let comments = f.context().comments();
    let mut base = node;
    let mut suffixes = Vec::new();
    while base == node || can_flatten(base, comments) {
        // The chain owns a leading comment on its dot. Other placements
        // can involve either side of a suffix, so keep those spans intact.
        let mut commented_dot = None;
        for token in tree::children(base).into_iter().filter(|&n| comments.is_comment(n)) {
            let Some(comment) = comments.find(token).filter(|c| {
                c.placement == Placement::Leading && c.owner.kind() == "."
            }) else {
                return Some(doc::format(move |f| {
                    ruff_formatter::write!(f, [crate::source::as_written(node)])
                }));
            };
            commented_dot = Some(comment.owner);
        }
        let (kind, receiver, doc) = match base.kind() {
            "invocation_expression" => (
                Kind::Call,
                tree::field(base, "function")?,
                part(tree::field(base, "arguments")?),
            ),
            // A final index lays out its receiver and brackets independently.
            // Only an index inside a longer chain participates in its groups.
            "element_access_expression" if base == node => {
                return Some(concat(vec![
                    part(tree::field(base, "expression")?),
                    part(tree::field(base, "subscript")?),
                ]));
            }
            "element_access_expression" => (
                Kind::Index,
                tree::field(base, "expression")?,
                part(tree::field(base, "subscript")?),
            ),
            "member_access_expression"
            | "conditional_access_expression"
            | "postfix_unary_expression" => {
                let parts = code_parts(base, comments);
                let (&receiver, rest) = parts.split_first()?;
                let kind = if base.kind() == "postfix_unary_expression" {
                    Kind::Postfix
                } else {
                    Kind::Member
                };
                (
                    kind,
                    receiver,
                    concat(rest.iter().copied().map(part).collect()),
                )
            }
            _ => break,
        };
        suffixes.push(Suffix {
            kind,
            node: base,
            comment_before: commented_dot.is_some(),
            doc: match commented_dot {
                Some(dot) => concat(vec![leading(dot), doc]),
                None => doc,
            },
        });
        base = receiver;
    }
    if base == node {
        return None;
    }
    suffixes.reverse();
    let literal = matches!(
        base.kind(),
        "raw_string_literal" | "verbatim_string_literal" | "interpolated_string_expression"
    ) && base.start_position().row != base.end_position().row;
    let has_call = suffixes.iter().any(|s| s.kind == Kind::Call);
    let mut suffixes = suffixes.into_iter().peekable();
    let mut head = vec![part(base)];
    let mut head_ends_in_call = false;
    while suffixes.peek().is_some_and(|s| s.kind == Kind::Call) {
        head.push(suffixes.next()?.doc);
        head_ends_in_call = true;
    }
    if suffixes
        .peek()
        .is_some_and(|s| matches!(s.kind, Kind::Index | Kind::Postfix))
    {
        let next = suffixes.next()?;
        head_ends_in_call = next.kind == Kind::Index || head_ends_in_call;
        head.push(next.doc);
    }

    let mut groups: Vec<Vec<Suffix<'a>>> = Vec::new();
    let mut after_call = false;
    for suffix in suffixes {
        if groups.is_empty()
            || suffix.kind == Kind::Member && (!has_call || after_call || suffix.comment_before)
        {
            groups.push(Vec::new());
            after_call = false;
        }
        after_call |= matches!(suffix.kind, Kind::Call | Kind::Index);
        groups.last_mut()?.push(suffix);
    }
    let commented = groups.iter().any(|group| group[0].comment_before);
    let merge = head.len() == 1
        && short_receiver(base, f.context().source())
        && groups.first().is_some_and(|first| {
            !first[0].comment_before && (first.len() == 1
                || first[1].kind != Kind::Member
                || node.parent().is_some_and(|p| {
                    matches!(
                        p.kind(),
                        "argument"
                            | "binary_expression"
                            | "expression_statement"
                            | "lambda_expression"
                    )
                }))
        });
    let cutoff = if merge { 2 } else { 1 };
    let force_flat_chain = groups.len() <= cutoff
        && ((!merge && !head_ends_in_call)
            || groups.iter().any(|group| group.last().is_some_and(|s| !s.ends_in_call())));
    // An interpolation keeps member dots on the receiver's line. Its
    // argument lists can still break inside a multiline raw string.
    if !commented
        && (force_flat_chain || literal
            || std::iter::successors(node.parent(), |p| p.parent())
                .any(|p| p.kind() == "interpolation"))
    {
        head.extend(groups.into_iter().flatten().map(|s| s.doc));
        return Some(group(head));
    }
    let indent_merged = groups.len() > 1
        && groups[0].last().is_some_and(|s| {
            !tree::field(s.node, "arguments")
                .is_some_and(|args| indent_first_arguments(args, f.context().source()))
        });
    let mut groups = groups.into_iter();
    if merge && let Some(first) = groups.next() {
        head.push(indent_if(
            indent_merged,
            first.into_iter().map(|s| s.doc).collect::<Vec<_>>(),
        ));
    }
    let mut depth = 0;
    let mut rest = Vec::new();
    for group in groups {
        let then_include = tree::field(group[0].node, "name")
            .is_some_and(|n| &f.context().source()[n.byte_range()] == "ThenInclude");
        depth = if then_include { depth + 1 } else { 0 };
        rest.push((depth, concat(group.into_iter().map(|s| s.doc).collect())));
    }
    // CSharpier expands the chain on a parenthesized query or switch even
    // when all the calls would fit on one line.
    let separator = if commented
        || base.kind() == "parenthesized_expression"
        && base
            .named_child(0)
            .is_some_and(|value| matches!(value.kind(), "query_expression" | "switch_expression"))
    {
        doc::hard_line()
    } else {
        doc::soft_line()
    };
    Some(shared::call_chain(concat(head), rest, separator))
}
