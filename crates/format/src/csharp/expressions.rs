//! CSharpier's expression printers.

mod binary;
mod chains;
mod initializers;
mod lambdas;
mod patterns;
mod queries;
mod strings;

use tree_sitter::Node;

use super::declarations::{keeps_raw_string_after_operator, right_hand_side};
use super::parts::{code_parts, comma_spaced_parts, items, part};
use crate::comments::Comments;
use crate::doc::{self, Doc, child, concat, group, indent, indent_if, join, line, soft_line};
use crate::{Formatter, shared, tree};

pub(super) use binary::{binary_parts, is_binary, simple_coalesce};
pub(super) use patterns::pattern_with_pragmas;

pub fn doc<'a>(node: Node<'a>, f: &mut Formatter<'_, '_, 'a>) -> Option<Doc<'a>> {
    let comments = f.context().comments().clone();
    let kind = node.kind();
    if comments.has_dangling(node) && !is_list(kind) && !uses_delimited_body(kind) {
        return None;
    }
    Some(match kind {
        "argument_list" | "bracketed_argument_list" | "element_binding_expression" => {
            argument_list(node, &comments, f)
        }
        "argument" => {
            if let Some(doc) = super::parts::commented_named_argument(node, &comments) {
                return Some(doc);
            }
            let tokens = code_parts(node, &comments);
            if let &[name, colon, value] = tokens.as_slice() && colon.kind() == ":" {
                if let Some(collection) =
                    initializers::named_collection(value, &comments, f.context().source())
                {
                    return Some(concat(vec![part(name), part(colon), collection]));
                }
                if value.kind() == "identifier" {
                    return Some(group(vec![part(name), part(colon), indent(vec![line(), part(value)])]));
                }
            }
            let mut docs = Vec::new();
            for token in tokens {
                docs.push(part(token));
                if matches!(token.kind(), ":" | "in" | "out" | "ref") {
                    docs.push(" ".into());
                }
            }
            concat(docs)
        }
        "binary_expression" | "as_expression" | "is_expression" => binary::print(node, f)?,
        "invocation_expression"
        | "member_access_expression"
        | "element_access_expression"
        | "conditional_access_expression"
        | "postfix_unary_expression" => chains::print(node, f)?,
        "member_binding_expression" => {
            concat(code_parts(node, &comments).into_iter().map(part).collect())
        }
        "assignment_expression" => {
            let left = tree::field(node, "left")?;
            let operator = tree::field(node, "operator")?;
            let right = tree::field(node, "right")?;
            right_hand_side(
                f,
                concat(vec![part(left), " ".into()]),
                part(operator),
                right,
                &comments,
            )
        }
        "conditional_expression" => conditional(node, &comments)?,
        "cast_expression" => {
            let ty = tree::field(node, "type")?;
            let value = tree::field(node, "value")?;
            let cast = concat(vec!["(".into(), part(ty), ")".into()]);
            if parenthesized_additive(node, value) {
                return Some(group(vec![cast, indent(vec![line(), part(value)])]));
            }
            let simple = value.kind() == "identifier"
                || tree::field(value, "function")
                    .is_some_and(|function| function.kind() == "identifier");
            if value.kind() == "parenthesized_expression"
                || keeps_raw_string_after_operator(value)
                || (simple && ty.kind() != "generic_name")
            {
                concat(vec![cast, part(value)])
            } else {
                group(vec![cast, indent(vec![soft_line(), part(value)])])
            }
        }
        "parenthesized_expression" => {
            let parts = code_parts(node, &comments);
            let [open, value, close] = parts.as_slice() else {
                return None;
            };
            group(vec![
                part(*open),
                indent(vec![soft_line(), part(*value)]),
                soft_line(),
                part(*close),
            ])
        }
        "object_creation_expression"
        | "implicit_object_creation_expression"
        | "array_creation_expression"
        | "implicit_array_creation_expression"
        | "stackalloc_expression"
        | "implicit_stackalloc_expression" => {
            let mut docs = Vec::new();
            for token in code_parts(node, &comments) {
                if token.kind() == "initializer_expression" {
                    docs.push(line());
                } else if tree::field(node, "type") == Some(token) {
                    docs.push(" ".into());
                }
                docs.push(part(token));
            }
            group(docs)
        }
        "prefix_unary_expression" => {
            let parts = code_parts(node, &comments);
            let [op, value] = parts.as_slice() else {
                return None;
            };
            // A space keeps two unary signs from becoming ++ or --.
            let need_space = node.parent().is_some_and(|parent| parenthesized_additive(parent, node))
                || matches!(op.kind(), "-" | "+" | "&")
                    && f.context().source()[value.byte_range()].starts_with(op.kind());
            concat(vec![
                part(*op),
                if need_space { " ".into() } else { Doc::Null },
                part(*value),
            ])
        }
        "await_expression" if tree::of_kind(node, "query_expression").is_some() => concat(vec![
            "await".into(),
            indent(vec![line(), part(tree::of_kind(node, "query_expression")?)]),
        ]),
        "await_expression" | "throw_expression" | "ref_expression" | "declaration_expression" => {
            join(
                " ".into(),
                code_parts(node, &comments).into_iter().map(part),
            )
        }
        "lambda_expression" | "anonymous_method_expression" => lambdas::print(node, &comments)?,
        "initializer_expression"
        | "collection_expression"
        | "anonymous_object_creation_expression"
        | "with_expression" => initializers::print(node, &comments, f.context().source())?,
        "expression_element" | "collection_element" => part(*code_parts(node, &comments).first()?),
        "with_initializer" => {
            let fields = code_parts(node, &comments);
            let [name, equals, value] = fields.as_slice() else {
                return None;
            };
            right_hand_side(
                f,
                concat(vec![part(*name), " ".into()]),
                part(*equals),
                *value,
                &comments,
            )
        }
        "tuple_expression" => shared::argument_list(
            node,
            "(",
            ")",
            items(node, &comments).into_iter().map(child).collect(),
            false,
        ),
        "interpolated_string_expression"
        | "interpolation"
        | "interpolation_alignment_clause"
        | "interpolation_format_clause" => strings::print(node, &comments),
        "checked_expression" => {
            let parts = code_parts(node, &comments);
            let [keyword, open, value, close] = parts.as_slice() else {
                return None;
            };
            concat(vec![
                part(*keyword),
                group(vec![
                    part(*open),
                    indent(vec![soft_line(), part(*value)]),
                    soft_line(),
                    part(*close),
                ]),
            ])
        }
        "typeof_expression" | "sizeof_expression" | "default_expression" | "makeref_expression"
        | "reftype_expression" | "range_expression" => {
            concat(code_parts(node, &comments).into_iter().map(part).collect())
        }
        "refvalue_expression" => comma_spaced_parts(node, &comments),
        "spread_element" => join(
            " ".into(),
            code_parts(node, &comments).into_iter().map(part),
        ),
        "switch_expression"
        | "switch_expression_arm"
        | "is_pattern_expression"
        | "positional_pattern_clause"
        | "property_pattern_clause"
        | "subpattern" => patterns::print(node, f)?,
        k if k.ends_with("_pattern") => patterns::print(node, f)?,
        "query_expression" | "from_clause" | "join_clause" | "join_into_clause" | "let_clause"
        | "order_by_clause" | "where_clause" | "group_clause" | "select_clause" => {
            queries::print(node, f)?
        }
        _ => return None,
    })
}

/// C# treats `(name) + value` and `(name) - value` as addition and subtraction.
/// Tree-sitter can read them as a cast to `name` followed by a unary sign.
fn parenthesized_additive(cast: Node<'_>, value: Node<'_>) -> bool {
    cast.kind() == "cast_expression"
        && tree::field(cast, "type").is_some_and(|ty| ty.kind() == "identifier")
        && value.kind() == "prefix_unary_expression"
        && (tree::of_kind(value, "+").is_some() || tree::of_kind(value, "-").is_some())
}

pub(super) fn uses_delimited_body(kind: &str) -> bool {
    matches!(
        kind,
        "initializer_expression"
            | "anonymous_object_creation_expression"
            | "with_expression"
            | "collection_expression"
            | "switch_expression"
            | "list_pattern"
            | "property_pattern_clause"
            | "positional_pattern_clause"
    )
}

fn is_list(kind: &str) -> bool {
    matches!(
        kind,
        "argument_list" | "bracketed_argument_list" | "element_binding_expression"
    )
}

/// A flattened child still needs its own rule when its comments set the
/// layout, or when it holds a preprocessor line.
pub(super) fn can_flatten(node: Node<'_>, comments: &Comments<'_>) -> bool {
    comments.leading(node).next().is_none()
        && comments.trailing(node).next().is_none()
        && !comments.has_dangling(node)
        && !comments.crosses_token(node)
        && !super::preprocessor_inside(node)
}

fn argument_list<'a>(
    node: Node<'a>,
    comments: &Comments<'a>,
    f: &mut Formatter<'_, '_, 'a>,
) -> Doc<'a> {
    let args = items(node, comments);
    let parens = node.kind() == "argument_list";
    if let Some(body) = super::parts::block_commented_body(node, comments, f.context().source(), false) {
        let (open, close) = if parens { ("(", ")") } else { ("[", "]") };
        return indent_if(
            parens && chains::indent_first_arguments(node, f.context().source()),
            group(vec![open.into(), body, close.into()]),
        );
    }
    if parens && let Some(layout) = lambdas::arguments(node, &args, comments, f) {
        return indent_if(
            chains::indent_first_arguments(node, f.context().source()),
            layout,
        );
    }
    if parens
        && let [arg] = args.as_slice()
        && arg.named_child_count() == 1
        && arg
            .named_child(0)
            .is_some_and(|v| v.kind() == "collection_expression")
        && !comments.has_dangling(node)
    {
        return indent_if(
            chains::indent_first_arguments(node, f.context().source()),
            group(vec!["(".into(), child(*arg), ")".into()]),
        );
    }
    let trailing = code_parts(node, comments)
        .iter()
        .rev()
        .nth(1)
        .is_some_and(|t| t.kind() == ",");
    let (open, close) = if parens { ("(", ")") } else { ("[", "]") };
    let doc = shared::argument_list(
        node,
        open,
        close,
        args.into_iter().map(child).collect(),
        trailing,
    );
    indent_if(
        parens && chains::indent_first_arguments(node, f.context().source()),
        doc,
    )
}

fn chained_conditional(node: Node<'_>) -> bool {
    tree::field(node, "alternative").is_some_and(|n| n.kind() == "conditional_expression")
        && tree::field(node, "consequence").is_some_and(|n| n.kind() != "conditional_expression")
}

/// A return with a binary condition lets the condition's group decide
/// whether a space or a line break goes after the keyword.
pub(super) fn break_after_return(node: Node<'_>, comments: &Comments<'_>) -> bool {
    node.kind() == "conditional_expression"
        && !chained_conditional(node)
        && tree::field(node, "condition")
            .is_some_and(|c| is_binary(c) || c.kind() == "is_pattern_expression")
        && can_flatten(node, comments)
}

/// Keep nested ternaries in the layout chosen by the outermost ternary.
/// A ladder of false branches aligns its colons like switch arms.
fn conditional<'a>(node: Node<'a>, comments: &Comments<'a>) -> Option<Doc<'a>> {
    let condition = tree::field(node, "condition")?;
    let yes = tree::field(node, "consequence")?;
    let no = tree::field(node, "alternative")?;
    let operator = |kind| {
        let token = super::parts::token_of(node, kind)?;
        let separator = if comments.trailing(token).next().is_some() {
            concat(vec![super::parts::trailing(token), doc::hard_line()])
        } else {
            " ".into()
        };
        Some(concat(vec![part(token), separator]))
    };
    let question = operator("?")?;
    let colon = operator(":")?;
    let mut outer = node;
    while let Some(parent) = outer
        .parent()
        .filter(|p| p.kind() == "conditional_expression")
    {
        outer = parent;
    }
    let nested = node != outer;
    let chained = chained_conditional(outer);
    let force = if nested {
        doc::break_parent()
    } else {
        Doc::Null
    };
    let parent = node.parent().map(|p| p.kind());
    if chained {
        let content = group(vec![
            force,
            group(vec![
                part(condition),
                indent(vec![
                    line(),
                    question,
                    indent_if(yes.kind() == "conditional_expression", part(yes)),
                ]),
            ]),
            line(),
            group(vec![colon, part(no)]),
        ]);
        let many_args = parent == Some("argument")
            && node
                .parent()?
                .parent()
                .is_some_and(|list| tree::all_of_kind(list, "argument").len() > 1);
        return Some(indent_if(
            many_args || parent == Some("return_statement"),
            content,
        ));
    }
    let cond = if parent == Some("return_statement") && break_after_return(node, comments) {
        indent(group(vec![line(), part(condition)]))
    } else {
        part(condition)
    };
    let content = concat(vec![
        force,
        cond,
        indent(vec![
            line(),
            question,
            part(yes),
            line(),
            colon,
            part(no),
        ]),
    ]);
    Some(if nested { content } else { group(content) })
}
