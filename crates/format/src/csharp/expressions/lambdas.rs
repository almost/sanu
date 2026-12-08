//! Anonymous functions and the call layouts that split a lambda at its arrow.

use super::{can_flatten, code_parts, part};
use crate::comments::Comments;
use crate::csharp::declarations::{
    keeps_raw_string_after_operator, is_parenthesized_lambda, modifiers, sorted_modifiers,
};
use crate::csharp::parts::{items, token_with};
use crate::doc::{self, Doc, child, concat, group, indent, join, line, soft_line};
use crate::{Formatter, shared, tree};
use ruff_formatter::prelude::{FormatElements, MemoizeFormat};
use ruff_formatter::{Buffer, GroupId, write};
use tree_sitter::Node;

struct Lambda<'a> {
    head: Doc<'a>,
    value: Node<'a>,
    parenthesized: bool,
}

impl<'a> Lambda<'a> {
    fn new(node: Node<'a>, comments: &Comments<'a>) -> Option<Self> {
        let fields: Vec<_> = node.children_by_field_name("parameters", &mut node.walk()).collect();
        let parameters = match fields.as_slice() {
            [single] => part(*single),
            // The external scanner consumes the opening parenthesis when
            // parameter types are implicit and any parameter has a modifier.
            [parts @ .., close] if close.kind() == ")" => {
                let entries = parts.split(|n| n.kind() == ",")
                    .map(|entry| join(" ".into(), entry.iter().copied().map(part))).collect();
                crate::shared::argument_list(node, "(", ")", entries, false)
            }
            _ => return None,
        };
        let head = concat(vec![
            concat(
                tree::all_of_kind(node, "attribute_list")
                    .into_iter()
                    .flat_map(|attr| [part(attr), line()])
                    .collect(),
            ),
            sorted_modifiers(node, comments),
            tree::field(node, "type")
                .map(|ty| concat(vec![part(ty), " ".into()]))
                .into(),
            parameters,
            " ".into(),
            token_with(node, "=>", Doc::Null),
        ]);
        Some(Self {
            head,
            value: tree::field(node, "body")?,
            parenthesized: is_parenthesized_lambda(node),
        })
    }

    fn braced(&self) -> bool {
        self.value.kind() == "block"
            || !self.parenthesized
                && matches!(
                    self.value.kind(),
                    "object_creation_expression" | "anonymous_object_creation_expression"
                )
    }

    fn body(
        &self,
        value: Doc<'a>,
        single_empty_parameters: bool,
        comments: &Comments<'a>,
    ) -> Doc<'a> {
        if self.value.kind() == "block" {
            return if self.parenthesized {
                let before = if items(self.value, comments).is_empty() {
                    " ".into()
                } else {
                    doc::hard_line()
                };
                concat(vec![before, value])
            } else {
                value
            };
        }
        if self.braced() || keeps_raw_string_after_operator(self.value) {
            return group(vec![" ".into(), value]);
        }
        let body = indent(vec![line(), value]);
        if single_empty_parameters {
            conditional_body(body, None)
        } else if self.parenthesized {
            group(body)
        } else {
            body
        }
    }
}

// Both branches refer to the same body. Write it once so its comments
// count once, whichever layout the printer chooses.
fn conditional_body<'a>(body: Doc<'a>, id: Option<GroupId>) -> Doc<'a> {
    doc::format(move |f| {
        let memo = body.clone().memoized();
        let body = doc::format(move |f| write!(f, [memo]));
        let layout = if id.is_some() {
            doc::if_break(indent(group(body.clone())), body, id)
        } else {
            doc::if_break(body.clone(), group(body), None)
        };
        write!(f, [layout])
    })
}

pub(super) fn print<'a>(node: Node<'a>, comments: &Comments<'a>) -> Option<Doc<'a>> {
    if node.kind() == "anonymous_method_expression" {
        return Some(concat(vec![
            modifiers(node),
            token_with(node, "delegate", Doc::Null),
            doc::child_or_null(tree::field(node, "parameters")),
            child(tree::of_kind(node, "block")?),
        ]));
    }
    let lambda = Lambda::new(node, comments)?;
    let body = lambda.body(part(lambda.value), false, comments);
    let docs = vec![lambda.head, body];
    Some(if lambda.parenthesized {
        concat(docs)
    } else {
        group(docs)
    })
}

pub(super) fn arguments<'a>(
    list: Node<'a>,
    args: &[Node<'a>],
    comments: &Comments<'a>,
    f: &mut Formatter<'_, '_, 'a>,
) -> Option<Doc<'a>> {
    let (&last, earlier) = args.split_last()?;
    let node = tree::of_kind(last, "lambda_expression")?;
    // A single-line interpolation prints flat. Keep the lambda whole so
    // the space after its arrow belongs to the ordinary expression layout.
    if std::iter::successors(list.parent(), |p| p.parent())
        .find(|p| p.kind() == "interpolation")
        .is_some_and(|hole| hole.start_position().row == hole.end_position().row
            && hole.parent().and_then(super::strings::raw_hole_indent).is_none())
    {
        return None;
    }
    if comments.has_dangling(list)
        || !can_flatten(last, comments)
        || !can_flatten(node, comments)
        || earlier.iter().any(|arg| {
            tree::named(*arg).iter().any(|n| {
                matches!(
                    n.kind(),
                    "lambda_expression" | "anonymous_method_expression"
                )
            })
        })
        || code_parts(list, comments).iter().rev().nth(1)?.kind() == ","
    {
        return None;
    }
    let lambda = Lambda::new(node, comments)?;
    let mut head = Vec::new();
    for token in code_parts(last, comments)
        .into_iter()
        .take_while(|&n| n != node)
    {
        head.push(part(token));
        if token.kind() != "identifier" {
            head.push(" ".into());
        }
    }
    head.push(lambda.head.clone());
    let braced = lambda.braced();
    let contents = if earlier.is_empty() {
        if lambda.parenthesized && tree::field(node, "parameters")?.named_child_count() != 0 {
            return None;
        }
        let id = f.group_id("lambda arguments");
        let head = doc::group_with_id(id, indent(vec![soft_line(), concat(head)]));
        let body = lambda.body(part(lambda.value), lambda.parenthesized, comments);
        let body = if lambda.parenthesized {
            doc::indent_if_break(body, id)
        } else {
            conditional_body(body, Some(id))
        };
        concat(vec![
            head,
            body,
            if braced {
                doc::if_break(soft_line(), Doc::Null, Some(id))
            } else {
                soft_line()
            },
        ])
    } else {
        let start = list.start_byte();
        let end = lambda.value.start_byte();
        let all = comments.all();
        if all
            .get(all.partition_point(|comment| comment.start() < start))
            .is_some_and(|comment| comment.start() < end)
        {
            return None;
        }
        trailing_lambda(earlier.to_vec(), concat(head), lambda)
    };
    Some(group(vec!["(".into(), contents, ")".into()]))
}

// Build each argument once. Nested calls with trailing lambdas otherwise
// format the same child again for every alternative of each enclosing call.
fn measured<'a>(
    value: Doc<'a>,
    f: &mut Formatter<'_, '_, 'a>,
) -> ruff_formatter::FormatResult<(Doc<'a>, bool)> {
    let memo = value.memoized();
    let breaks = memo.inspect(f)?.will_break();
    Ok((doc::format(move |f| write!(f, [memo])), breaks))
}

fn trailing_lambda<'a>(earlier: Vec<Node<'a>>, head: Doc<'a>, lambda: Lambda<'a>) -> Doc<'a> {
    doc::format(move |f| {
        let mut arguments = Vec::new();
        let mut head_breaks = false;
        for &arg in &earlier {
            let (value, breaks) = measured(child(arg), f)?;
            arguments.push(value);
            head_breaks |= breaks;
        }
        let (head, breaks) = measured(head.clone(), f)?;
        head_breaks |= breaks;
        let (value, value_breaks) = measured(part(lambda.value), f)?;
        let ordinary_body = lambda.body(value.clone(), false, f.context().comments());
        let flat_head = concat(vec![
            shared::separated(arguments.clone(), " ".into(), false),
            ", ".into(),
            head.clone(),
        ]);
        let ordinary = vec![head, ordinary_body.clone()];
        arguments.push(if lambda.parenthesized {
            concat(ordinary)
        } else {
            group(ordinary)
        });
        let chop = concat(vec![
            indent(vec![
                soft_line(),
                shared::separated(arguments, line(), false),
            ]),
            soft_line(),
        ]);
        if head_breaks {
            return write!(f, [chop]);
        }
        let body_breaks =
            !lambda.braced() && !keeps_raw_string_after_operator(lambda.value) && value_breaks;
        let head = doc::force_flat(flat_head);
        let wrap = if body_breaks {
            concat(vec![
                head,
                indent(vec![doc::hard_line(), group(value)]),
                doc::hard_line(),
            ])
        } else {
            let body = if lambda.parenthesized && !lambda.braced() {
                indent(vec![line(), value])
            } else {
                ordinary_body
            };
            concat(vec![
                head,
                body,
                if lambda.braced() {
                    Doc::Null
                } else {
                    soft_line()
                },
            ])
        };
        let choices = doc::conditional_group(vec![wrap.clone(), wrap, chop]);
        write!(f, [choices])?;
        if body_breaks {
            write!(f, [doc::break_parent()])?;
        }
        Ok(())
    })
}
