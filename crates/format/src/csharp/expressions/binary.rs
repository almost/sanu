//! CSharpier's BinaryExpression.PrintParts.

use tree_sitter::Node;

use super::{can_flatten, part, patterns};
use crate::comments::Comments;
use crate::doc::{Doc, concat, group, hard_line, line};
use crate::{Formatter, shared, tree};

pub(in crate::csharp) fn is_binary(node: Node<'_>) -> bool {
    matches!(
        node.kind(),
        "binary_expression" | "is_expression" | "as_expression"
    )
}

pub(in crate::csharp) fn simple_coalesce(node: Node<'_>) -> bool {
    tree::field(node, "operator").is_some_and(|op| op.kind() == "??")
        && tree::field(node, "left").is_some_and(|left| !is_binary(left))
}

pub(super) fn precedence(node: Node<'_>) -> Option<u8> {
    Some(match tree::field(node, "operator")?.kind() {
        "??" => 1,
        "||" => 2,
        "&&" => 3,
        "|" => 4,
        "^" => 5,
        "&" => 6,
        "!=" => 7,
        "==" => 8,
        "<" | "<=" | ">" | ">=" | "is" | "as" => 9,
        "<<" | ">>" | ">>>" => 10,
        "-" | "+" => 11,
        "*" | "/" | "%" => 12,
        _ => return None,
    })
}

fn group_coalesce(mut left: Node<'_>) -> bool {
    if left.kind() == "await_expression"
        && let Some(expr) = left.named_child(0)
    {
        left = expr;
    }
    match left.kind() {
        "parenthesized_expression" | "switch_expression" => true,
        "cast_expression" => {
            tree::field(left, "value").is_some_and(|v| v.kind() == "parenthesized_expression")
        }
        "invocation_expression" => {
            let mut cursor = tree::field(left, "function").unwrap_or(left).walk();
            loop {
                let node = cursor.node();
                if matches!(
                    node.kind(),
                    "invocation_expression" | "conditional_access_expression"
                ) {
                    return false;
                }
                if node.kind() != "parenthesized_expression" && cursor.goto_first_child() {
                    continue;
                }
                while !cursor.goto_next_sibling() {
                    if !cursor.goto_parent() {
                        return true;
                    }
                }
            }
        }
        _ => false,
    }
}

pub(in crate::csharp) fn binary_parts<'a>(
    node: Node<'a>,
    comments: &Comments<'a>,
) -> Option<(Doc<'a>, Vec<Doc<'a>>)> {
    let level = precedence(node)?;
    let right_associative = level == 1;
    let mut nodes = vec![node];
    let mut current = node;
    let next_field = if right_associative { "right" } else { "left" };
    while let Some(next) = tree::field(current, next_field) {
        if !is_binary(next) || precedence(next) != Some(level) || !can_flatten(next, comments) {
            break;
        }
        nodes.push(next);
        current = next;
    }
    if !right_associative {
        nodes.reverse();
    }
    let first = tree::field(nodes[0], "left")?;
    let (head, mut tails) = if right_associative
        && first.kind() == "conditional_access_expression"
        && let Some(receiver) = tree::field(first, "condition")
        && precedence(receiver) == Some(level)
        && can_flatten(first, comments)
        && can_flatten(receiver, comments)
    {
        // The grammar can put b?.P's suffix around all of `a ?? b`.
        // Print the suffix with b while grouping the surrounding ?? operators.
        let (head, mut inner) = binary_parts(receiver, comments)?;
        let tail = inner.pop()?;
        let suffix = super::code_parts(first, comments)
            .into_iter()
            .skip(1)
            .map(part);
        inner.push(concat(std::iter::once(tail).chain(suffix).collect()));
        (head, inner)
    } else {
        (part(first), Vec::new())
    };
    for (index, &binary) in nodes.iter().enumerate() {
        let left = tree::field(binary, "left")?;
        let right = tree::field(binary, "right")?;
        let operand = if right_associative && let Some(next) = nodes.get(index + 1) {
            tree::field(*next, "left")?
        } else {
            right
        };
        let operator = tree::field(binary, "operator")?;
        // A pattern on the right may contain the rest of this same logical chain.
        if operand.kind() == "is_pattern_expression"
            && matches!(level, 2 | 3)
            && let Some((pattern, rest, inner_level)) = patterns::logical_parts(operand, comments)
            && inner_level == level
        {
            tails.push(binary_tail(operator, operand, pattern, comments));
            tails.extend(rest);
            continue;
        }
        let tail = binary_tail(operator, operand, part(operand), comments);
        let group_tail = binary.parent().and_then(precedence) != Some(level)
            && !is_binary(left)
            && !is_binary(right)
            && !patterns::is_type_test(right)
            && left.kind() != "is_pattern_expression"
            && (!right_associative || group_coalesce(left));
        tails.push(if group_tail { group(tail) } else { tail });
    }
    Some((head, tails))
}

pub(super) fn binary_tail<'a>(
    operator: Node<'a>,
    operand: Node<'a>,
    value: Doc<'a>,
    comments: &Comments<'a>,
) -> Doc<'a> {
    let before_operator = if comments.leading(operator).next().is_some() {
        concat(vec![hard_line(), crate::csharp::parts::leading(operator)])
    } else {
        line()
    };
    concat(vec![
        before_operator,
        part(operator),
        before_operand(operand, comments),
        value,
    ])
}

fn before_operand<'a>(node: Node<'a>, comments: &Comments<'a>) -> Doc<'a> {
    if comments
        .leading(node)
        .next()
        .is_some_and(|c| c.lines_before > 0)
    {
        hard_line()
    } else {
        " ".into()
    }
}

pub(super) fn print<'a>(node: Node<'a>, f: &Formatter<'_, '_, 'a>) -> Option<Doc<'a>> {
    let comments = f.context().comments();
    let (first, rest) =
        conditional_call_comparison(node, comments).or_else(|| binary_parts(node, comments))?;
    layout(node, first, rest, f)
}

/// In `a && b?.M() == c`, the grammar can make `a && b` the
/// conditional receiver. Put the call and comparison in the right operand.
fn conditional_call_comparison<'a>(
    node: Node<'a>,
    comments: &Comments<'a>,
) -> Option<(Doc<'a>, Vec<Doc<'a>>)> {
    let cmp = tree::field(node, "operator")?;
    if !matches!(cmp.kind(), "==" | "!=") {
        return None;
    }
    let call = tree::field(node, "left")?;
    let access = tree::field(call, "function")?;
    let receiver = tree::field(access, "condition")?;
    let logical = tree::field(receiver, "operator")?;
    if call.kind() != "invocation_expression"
        || access.kind() != "conditional_access_expression"
        || !matches!(logical.kind(), "&&" | "||")
        || [call, access, receiver].into_iter().any(|n| {
            !can_flatten(n, comments) || tree::children(n).iter().any(|&c| comments.is_comment(c))
        })
    {
        return None;
    }
    let left = tree::field(receiver, "left")?;
    let object = tree::field(receiver, "right")?;
    // A simple receiver and one call form a single member-chain group.
    // More complex receivers have their own chain and precedence rules.
    if object.kind() != "identifier"
        && !(object.kind() == "member_access_expression"
            && tree::field(object, "expression").is_some_and(|n| n.kind() == "identifier"))
    {
        return None;
    }
    let parts = super::code_parts(access, comments);
    let &[_, question, binding] = parts.as_slice() else {
        return None;
    };
    let args = tree::field(call, "arguments")?;
    let call = group(vec![part(object), part(question), part(binding), part(args)]);
    let right = tree::field(node, "right")?;
    let tail = binary_tail(cmp, right, part(right), comments);
    let tail = if is_binary(right) { tail } else { group(tail) };
    let comparison = shared::binary_chain(call, vec![tail], true);
    let (head, mut rest) =
        if precedence(left) == precedence(receiver) && can_flatten(left, comments) {
            binary_parts(left, comments)?
        } else {
            (part(left), Vec::new())
        };
    rest.push(binary_tail(logical, object, comparison, comments));
    Some((head, rest))
}

pub(super) fn layout<'a>(
    node: Node<'a>,
    first: Doc<'a>,
    rest: Vec<Doc<'a>>,
    f: &Formatter<'_, '_, 'a>,
) -> Option<Doc<'a>> {
    let parent = node.parent()?;
    if parent.kind() == "if_statement" {
        return Some(concat(vec![first, concat(rest)]));
    }
    let no_indent = matches!(
        parent.kind(),
        "arrow_expression_clause"
            | "assignment_expression"
            | "catch_filter_clause"
            | "checked_expression"
            | "do_statement"
            | "variable_declarator"
            | "property_declaration"
            | "parameter"
            | "enum_member_declaration"
            | "parenthesized_expression"
            | "lambda_expression"
            | "switch_expression"
            | "switch_statement"
            | "where_clause"
            | "while_statement"
    ) || (parent.kind() == "return_statement"
        && (!simple_coalesce(node) || f.context().comments().leading(node).next().is_some()))
        || (parent.kind() == "conditional_expression"
            && tree::field(parent, "condition") == Some(node));
    Some(shared::binary_chain(first, rest, !no_indent))
}
