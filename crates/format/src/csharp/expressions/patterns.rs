//! Switch expressions, is expressions and their patterns.

use super::{binary, can_flatten, code_parts, initializers, part};
use crate::comments::Comments;
use crate::doc::{self, Doc, concat, group, indent, indent_if, join, line, soft_line};
use crate::{Formatter, tree};
use tree_sitter::Node;

/// A pragma can sit after `is` or between a type and its property pattern.
pub(in crate::csharp) fn pattern_with_pragmas<'a>(
    node: Node<'a>,
) -> Option<Doc<'a>> {
    if !matches!(node.kind(), "is_pattern_expression" | "recursive_pattern") {
        return None;
    }
    let parts = tree::children(node);
    let (mut docs, pragmas, tail) = match (node.kind(), parts.as_slice()) {
        ("is_pattern_expression", [expr, keyword, pragmas @ .., pattern])
            if Some(*expr) == tree::field(node, "expression") && keyword.kind() == "is"
                && Some(*pattern) == tree::field(node, "pattern") =>
        {
            (vec![part(*expr), " ".into(), part(*keyword)], pragmas, *pattern)
        }
        ("recursive_pattern", [ty, pragmas @ .., clause])
            if Some(*ty) == tree::field(node, "type") && clause.kind() == "property_pattern_clause" =>
        {
            (vec![part(*ty)], pragmas, *clause)
        }
        _ => return None,
    };
    if pragmas.is_empty() || pragmas.iter().any(|p| p.kind() != "preproc_pragma") {
        return None;
    }
    docs.extend(pragmas.iter().copied().map(part));
    docs.push(doc::hard_line());
    docs.push(part(tail));
    Some(concat(docs))
}

pub(super) fn print<'a>(node: Node<'a>, f: &mut Formatter<'_, '_, 'a>) -> Option<Doc<'a>> {
    let comments = f.context().comments().clone();
    let parts = code_parts(node, &comments);
    let parent = node.parent().map_or("", |p| p.kind());
    Some(match node.kind() {
        "switch_expression"
        | "list_pattern"
        | "property_pattern_clause"
        | "positional_pattern_clause" => {
            initializers::print(node, &comments, f.context().source())?
        }
        "switch_expression_arm" => {
            let (value, head) = parts.split_last()?;
            let (arrow, pattern) = head.split_last()?;
            let id = f.group_id("switch arm value");
            group(vec![
                group(concat(pattern.iter().copied().map(part).collect())),
                " ".into(),
                part(*arrow),
                doc::group_with_id(id, indent(line())),
                doc::indent_if_break(part(*value), id),
            ])
        }
        "is_pattern_expression" => {
            if let Some((first, rest, _)) = logical_parts(node, &comments) {
                let chain = binary::layout(node, first, rest, f)?;
                // ReturnStatement indents only grammar-level binary expressions.
                return Some(indent_if(parent == "return_statement", chain));
            }
            let [expr, keyword, pattern] = parts.as_slice() else {
                return None;
            };
            let inline = matches!(
                parent,
                "if_statement"
                    | "parenthesized_expression"
                    | "variable_declarator"
                    | "property_declaration"
            );
            if inline && pattern.kind() == "recursive_pattern" && can_flatten(*pattern, &comments) {
                let head = concat(vec![part(*expr), " ".into(), part(*keyword)]);
                if let Some(ty) = tree::field(*pattern, "type") {
                    group(vec![
                        group(vec![
                            part(*expr),
                            line(),
                            part(*keyword),
                            " ".into(),
                            part(ty),
                        ]),
                        recursive_parts(&code_parts(*pattern, &comments)[1..]),
                    ])
                } else {
                    group(vec![head, line(), part(*pattern)])
                }
            } else {
                group(vec![
                    part(*expr),
                    indent_if(
                        !inline && (parent != "conditional_expression" || !is_type_test(node)),
                        vec![line(), part(*keyword), " ".into(), part(*pattern)],
                    ),
                ])
            }
        }
        "recursive_pattern" => recursive_parts(&parts),
        "parenthesized_pattern" => {
            let [open, pat, close] = parts.as_slice() else {
                return None;
            };
            group(vec![
                part(*open),
                indent(vec![soft_line(), part(*pat)]),
                soft_line(),
                part(*close),
            ])
        }
        "and_pattern" | "or_pattern" => {
            let [left, op, right] = parts.as_slice() else {
                return None;
            };
            indent_if(
                matches!(parent, "subpattern" | "is_pattern_expression"),
                vec![part(*left), line(), part(*op), " ".into(), part(*right)],
            )
        }
        "subpattern" => {
            if let [name, colon, value] = parts.as_slice() {
                let space = if value.kind() == "recursive_pattern"
                    && tree::field(*value, "type").is_none()
                {
                    line()
                } else {
                    " ".into()
                };
                group(vec![part(*name), part(*colon), space, part(*value)])
            } else {
                part(*parts.first()?)
            }
        }
        "slice_pattern"
        | "relational_pattern"
        | "negated_pattern"
        | "declaration_pattern"
        | "var_pattern"
        | "type_pattern"
        | "constant_pattern" => join(" ".into(), parts.into_iter().map(part)),
        _ => return None,
    })
}

/// Roslyn parses `x is Name` and `x is Qualifier.Name` as binary type
/// tests, even when the name later binds to a constant.
pub(super) fn is_type_test(node: Node<'_>) -> bool {
    if node.kind() != "is_pattern_expression" {
        return false;
    }
    let Some(mut name) = tree::field(node, "pattern")
        .filter(|pattern| pattern.kind() == "constant_pattern")
        .and_then(|pattern| pattern.named_child(0))
    else {
        return false;
    };
    while name.kind() == "member_access_expression" {
        let Some(qualifier) = tree::field(name, "expression") else {
            return false;
        };
        name = qualifier;
    }
    matches!(name.kind(), "identifier" | "generic_name")
}

/// Tree-sitter can take the remaining `&&` or `||` operands as part of
/// the last constant in a pattern. Follow only unparenthesized pattern
/// forms and peel off one precedence level for the surrounding binary group.
pub(super) fn logical_parts<'a>(
    node: Node<'a>,
    comments: &Comments<'a>,
) -> Option<(Doc<'a>, Vec<Doc<'a>>, u8)> {
    if !can_flatten(node, comments) {
        return None;
    }
    let parts = code_parts(node, comments);
    let &[expr, keyword, mut pattern] = parts.as_slice() else {
        return None;
    };
    let mut prefixes = Vec::new();
    loop {
        if !can_flatten(pattern, comments) {
            return None;
        }
        let parts = code_parts(pattern, comments);
        match (pattern.kind(), parts.as_slice()) {
            ("constant_pattern", &[value]) => {
                pattern = value;
                break;
            }
            ("negated_pattern", &[not, inner]) => {
                prefixes.push((concat(vec![part(not), " ".into()]), false));
                pattern = inner;
            }
            ("or_pattern" | "and_pattern", &[left, op, right]) => {
                let indent = pattern.parent() == Some(node);
                let prefix = concat(vec![part(left), line(), part(op), " ".into()]);
                prefixes.push((prefix, indent));
                pattern = right;
            }
            _ => return None,
        }
    }
    let level = binary::precedence(pattern)?;
    if !matches!(level, 2 | 3) {
        return None;
    }
    let mut tails = Vec::new();
    while binary::precedence(pattern) == Some(level) {
        if !can_flatten(pattern, comments) {
            return None;
        }
        let op = tree::field(pattern, "operator")?;
        let right = tree::field(pattern, "right")?;
        tails.push(binary::binary_tail(op, right, part(right), comments));
        pattern = tree::field(pattern, "left")?;
    }
    if matches!(binary::precedence(pattern), Some(2 | 3)) {
        return None;
    }
    tails.reverse();
    let mut pattern = part(pattern);
    for (prefix, indent) in prefixes.into_iter().rev() {
        pattern = indent_if(indent, vec![prefix, pattern]);
    }
    let head = group(vec![
        part(expr),
        indent(vec![line(), part(keyword), " ".into(), pattern]),
    ]);
    Some((head, tails, level))
}

fn recursive_parts<'a>(parts: &[Node<'a>]) -> Doc<'a> {
    let mut result = Vec::new();
    for (index, &node) in parts.iter().enumerate() {
        if index > 0
            && !matches!(
                node.kind(),
                "positional_pattern_clause" | "property_pattern_clause"
            )
        {
            result.push(" ".into());
        }
        result.push(part(node));
    }
    concat(result)
}
