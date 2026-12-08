//! C# type syntax: `List<int>`, `int[]`, `int?`, `(int a, string b)`,
//! `ref readonly T` and qualified names, after CSharpier's printers of the
//! same names.

use tree_sitter::Node;

use super::parts::{code_parts, comma_spaced_parts, items, part, token_with};
use crate::Formatter;
use crate::doc::{Doc, child, concat, group, indent, indent_if, join, leaf, line, soft_line};
use crate::shared::separated;
use crate::tree;

pub fn doc<'a>(node: Node<'a>, f: &mut Formatter<'_, '_, 'a>) -> Option<Doc<'a>> {
    let comments = f.context().comments().clone();
    let parts = items(node, &comments);
    if comments.has_dangling(node) && matches!(
        node.kind(),
        "constructor_constraint" | "type_parameter_constraint" | "attribute_target_specifier"
            | "calling_convention" | "scoped_type"
    ) {
        return Some(leaf(node));
    }
    let doc = match node.kind() {
        "attribute_target_specifier" | "type_parameter_constraint" | "constructor_constraint" =>
            concat(code_parts(node, &comments).into_iter().map(part).collect()),
        "scoped_type" => join(" ".into(), code_parts(node, &comments).into_iter().map(part)),
        "calling_convention" => comma_spaced_parts(node, &comments),
        // `GenericName`.
        "generic_name" => group(parts.into_iter().map(child).collect::<Vec<_>>()),
        "type_argument_list" => return type_argument_list(node, parts),
        // `QualifiedName` and `AliasQualifiedName`: the parts and the
        // punctuation between them.
        "qualified_name" | "alias_qualified_name" => concat(
            tree::children(node)
                .into_iter()
                .filter(|part| !comments.is_comment(*part))
                .map(|part| if part.is_named() { child(part) } else { leaf(part) })
                .collect(),
        ),
        "nullable_type" => concat(vec![
            concat(parts.into_iter().map(child).collect()),
            token_with(node, "?", Doc::Null),
        ]),
        "pointer_type" => concat(vec![
            concat(parts.into_iter().map(child).collect()),
            token_with(node, "*", Doc::Null),
        ]),
        "array_type" => concat(parts.into_iter().map(child).collect()),
        "array_rank_specifier" => return array_rank_specifier(node, parts),
        "tuple_type" => group(vec![
            "(".into(),
            indent(vec![
                soft_line(),
                separated(parts.into_iter().map(child).collect(), line(), false),
            ]),
            soft_line(),
            ")".into(),
        ]),
        "tuple_element" => {
            let name = tree::field(node, "name");
            concat(vec![
                tree::field(node, "type").map_or(Doc::Null, child),
                match name {
                    Some(name) => concat(vec![" ".into(), child(name)]),
                    None => Doc::Null,
                },
            ])
        }
        "ref_type" => concat(vec![
            token_with(node, "ref", " ".into()),
            token_with(node, "readonly", " ".into()),
            concat(parts.into_iter().map(child).collect()),
        ]),
        "function_pointer_type" => function_pointer_type(node, parts),
        // A parameter of a function pointer type: its modifiers, then its
        // type.
        "function_pointer_parameter" => join(
            " ".into(),
            tree::children(node)
                .into_iter()
                .filter(|part| !comments.is_comment(*part))
                .map(|part| if part.is_named() { child(part) } else { leaf(part) }),
        ),
        _ => return None,
    };
    Some(doc)
}

/// `FunctionPointerType`: `delegate* unmanaged[Cdecl]<int, void>`, breaking
/// inside the angle brackets.
fn function_pointer_type<'a>(node: Node<'a>, parts: Vec<Node<'a>>) -> Doc<'a> {
    let (convention, parameters): (Vec<Node<'a>>, Vec<Node<'a>>) = parts
        .into_iter()
        .partition(|part| part.kind() == "calling_convention");
    concat(vec![
        token_with(node, "delegate", Doc::Null),
        token_with(node, "*", " ".into()),
        concat(convention.into_iter().map(child).collect()),
        token_with(node, "<", Doc::Null),
        indent(group(vec![
            soft_line(),
            separated(parameters.into_iter().map(child).collect(), line(), false),
        ])),
        token_with(node, ">", Doc::Null),
    ])
}

/// `TypeArgumentList`: `<int, string>`, breaking inside the brackets when
/// there are several or one is generic.
fn type_argument_list<'a>(node: Node<'a>, arguments: Vec<Node<'a>>) -> Option<Doc<'a>> {
    // `Dictionary<,>` leaves its type arguments out; it stays as written.
    if arguments.is_empty() {
        return Some(leaf(node));
    }
    let break_inside =
        arguments.len() > 1 || arguments.iter().any(|argument| argument.kind() == "generic_name");
    let soft = || if break_inside { soft_line() } else { Doc::Null };
    Some(concat(vec![
        "<".into(),
        indent_if(
            break_inside,
            vec![
                soft(),
                separated(arguments.into_iter().map(child).collect(), line(), false),
            ],
        ),
        soft(),
        ">".into(),
    ]))
}

/// `ArrayRankSpecifier`: `[]` and `[,]` as they are, sizes in a group.
fn array_rank_specifier<'a>(node: Node<'a>, sizes: Vec<Node<'a>>) -> Option<Doc<'a>> {
    if sizes.is_empty() {
        // Only commas, if anything, between the brackets.
        let commas = tree::children(node)
            .into_iter()
            .filter(|part| part.kind() == ",")
            .map(leaf)
            .collect();
        return Some(concat(vec!["[".into(), concat(commas), "]".into()]));
    }
    Some(group(vec![
        "[".into(),
        indent(vec![
            soft_line(),
            separated(sizes.into_iter().map(child).collect(), line(), false),
        ]),
        soft_line(),
        "]".into(),
    ]))
}
