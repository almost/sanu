//! How a language's rules are written, shown with a small spec of our own
//! that breaks an argument list when it does not fit.

#![cfg(feature = "csharp")]

use ruff_formatter::prelude::*;
use ruff_formatter::{FormatResult, IndentStyle, write};
use sanu_format::comments::CommentSpec;
use sanu_format::shared::lines;
use sanu_format::source::{as_written, token as source_token};
use sanu_format::{Formatter, Spec, format_spec, node, tree};
use tree_sitter::Node;

static SPEC: Spec = Spec {
    name: "C# (test)",
    grammar: || tree_sitter_c_sharp::LANGUAGE.into(),
    indent_style: IndentStyle::Space,
    indent_width: 2,
    rules,
    keep_inside: |kind| kind == "comment",
    leave_alone: |_| false,
    comments: CommentSpec::kinds(&["comment"]),
};

fn rules<'a>(n: Node<'a>, f: &mut Formatter<'_, '_, 'a>) -> FormatResult<()> {
    match n.kind() {
        "compilation_unit" => write!(f, [lines(&tree::named(n))]),
        "global_statement" => write!(f, [node(n.named_child(0).unwrap())]),
        "expression_statement" => write!(f, [node(n.named_child(0).unwrap()), token(";")]),
        "invocation_expression" => {
            let function = tree::field(n, "function").unwrap();
            let arguments = tree::field(n, "arguments").unwrap();
            write!(f, [node(function), node(arguments)])
        }
        "argument_list" => {
            let arguments = tree::named(n);
            let inside = format_with(|f: &mut Formatter<'_, '_, 'a>| {
                f.join_with(&ruff_formatter::format_args!(
                    token(","),
                    soft_line_break_or_space()
                ))
                .entries(arguments.iter().map(|&argument| node(argument)))
                .finish()
            });
            write!(
                f,
                [group(&ruff_formatter::format_args!(
                    token("("),
                    soft_block_indent(&inside),
                    token(")")
                ))]
            )
        }
        "identifier" | "argument" => write!(f, [source_token(n)]),
        _ => write!(f, [as_written(n)]),
    }
}

#[test]
fn a_group_breaks_only_when_it_does_not_fit() {
    let source = "Call(alpha, beta, gamma);\n";
    assert_eq!(
        format_spec(&SPEC, source, 80).unwrap(),
        "Call(alpha, beta, gamma);\n"
    );
    assert_eq!(
        format_spec(&SPEC, source, 20).unwrap(),
        "Call(\n  alpha,\n  beta,\n  gamma\n);\n"
    );
}
