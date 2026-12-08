//! Comment placement and off switches, in C#. Each expected output places
//! its comments where CSharpier does, unless a test says otherwise. Code
//! the C# rules do not yet cover, such as statements, prints as written.

#![cfg(feature = "csharp")]

use ruff_formatter::prelude::*;
use ruff_formatter::{FormatResult, IndentStyle, format_args, write};
use sanu_format::comments::dangling_comments;
use sanu_format::shared::lines;
use sanu_format::source::{as_written, token as source_token};
use sanu_format::{Formatter, Spec, csharp, format_spec, node, tree};
use tree_sitter::Node;

fn check(source: &str, expected: &str) {
    check_at_width(source, 100, expected);
}

fn check_at_width(source: &str, width: u16, expected: &str) {
    let out = csharp(source, width).unwrap_or_else(|refusal| panic!("refused: {refusal}"));
    assert_eq!(
        out, expected,
        "\n--- got ---\n{out}--- expected ---\n{expected}"
    );
    assert_eq!(csharp(&out, width).unwrap(), out, "second pass changed it");
}

#[test]
fn branch_and_operator_comments_leave_their_operands_free_to_wrap() {
    let source = r"if (first) // condition
{ Run(firstArgument, secondArgument, thirdArgument); }

// first reason
// second reason
else // branch
{ }
if (x) One(); else // next
if (z) Two();
var accepted = first && second
// check the final value
&& Test(firstArgument, secondArgument, thirdArgument);
";
    let expected = r"if (first) // condition
{
    Run(
        firstArgument,
        secondArgument,
        thirdArgument
    );
}
// first reason
// second reason
else // branch
{ }
if (x)
    One();
else // next
if (z)
    Two();
var accepted =
    first
    && second
    // check the final value
    && Test(
        firstArgument,
        secondArgument,
        thirdArgument
    );
";
    check_at_width(source, 40, expected);
    sanu_format::check::same_meaning(sanu_format::Language::CSharp, source, expected).unwrap();
}

#[test]
fn comments_on_directive_headers_leave_their_branches_free_to_wrap() {
    let source = r"namespace N;
#pragma warning disable CA1234 // reason
class C{
#if A // first
int  a = 1;
#elif B // second
int b  =2;
#else // third
void M(){Run(firstArgument, secondArgument, thirdArgument);}
#endif
}
";
    let expected = r"namespace N;

#pragma warning disable CA1234 // reason
class C
{
#if A // first
    int a = 1;
#elif B // second
    int b = 2;
#else // third
    void M()
    {
        Run(
            firstArgument,
            secondArgument,
            thirdArgument
        );
    }
#endif
}
";
    check_at_width(source, 40, expected);
    sanu_format::check::same_meaning(sanu_format::Language::CSharp, source, expected).unwrap();
}

#[test]
fn comments_before_else_keep_their_order_when_their_owners_differ() {
    for second in ["/* explanation */", "// csharpier-ignore"] {
        let source =
            std::format!("if (first) {{ Run(); }}\n// reason\n{second}\nelse {{ Stop(); }}");
        let output = csharp(&source, 40).unwrap();
        assert!(output.contains(&std::format!("// reason\n{second}\nelse")));
        assert_eq!(csharp(&output, 40).unwrap(), output);
        sanu_format::check::same_meaning(sanu_format::Language::CSharp, &source, &output).unwrap();
    }
}

/// C# with real rules for calls and argument lists, so that comments meet
/// groups that break or fit.
static CALLS: Spec = Spec {
    name: "C# calls (test)",
    ..CALLS_BASE
};

fn calls<'a>(n: Node<'a>, f: &mut Formatter<'_, '_, 'a>) -> FormatResult<()> {
    match n.kind() {
        "compilation_unit" => write!(f, [lines(&tree::named(n)), dangling_comments(n)]),
        "global_statement" => write!(f, [node(n.named_child(0).unwrap())]),
        "expression_statement" => write!(f, [node(n.named_child(0).unwrap()), token(";")]),
        "invocation_expression" => write!(
            f,
            [
                node(tree::field(n, "function").unwrap()),
                node(tree::field(n, "arguments").unwrap())
            ]
        ),
        "argument_list" => {
            let arguments: Vec<Node<'a>> = tree::named(n)
                .into_iter()
                .filter(|child| child.kind() == "argument")
                .collect();
            if arguments.is_empty() {
                return write!(
                    f,
                    [
                        token("("),
                        dangling_comments(n).soft_block_indent(),
                        token(")")
                    ]
                );
            }
            let inside = format_with(|f: &mut Formatter<'_, '_, 'a>| {
                f.join_with(&format_args!(token(","), soft_line_break_or_space()))
                    .entries(arguments.iter().map(|&argument| node(argument)))
                    .finish()
            });
            write!(
                f,
                [group(&format_args!(
                    token("("),
                    dangling_comments(n).same_line(),
                    soft_block_indent(&inside),
                    token(")")
                ))]
            )
        }
        "identifier" | "argument" => write!(f, [source_token(n)]),
        _ => write!(f, [as_written(n)]),
    }
}

fn check_calls(source: &str, width: u16, expected: &str) {
    let out = format_spec(&CALLS, source, width).unwrap();
    assert_eq!(
        out, expected,
        "\n--- got ---\n{out}--- expected ---\n{expected}"
    );
    assert_eq!(
        format_spec(&CALLS, &out, width).unwrap(),
        out,
        "second pass changed it"
    );
}

#[test]
fn a_comment_after_the_opening_bracket_stays_there_and_breaks_the_list() {
    check_calls(
        "Call( // first\n    a, b);\n",
        100,
        "Call( // first\n    a,\n    b\n);\n",
    );
}

#[test]
fn a_comment_after_the_last_argument_breaks_the_list() {
    check_calls(
        "Call(a, b // last\n);\n",
        100,
        "Call(\n    a,\n    b // last\n);\n",
    );
}

#[test]
fn a_line_comment_inside_an_argument_list_breaks_it() {
    check_calls(
        "Call(a, // first\n    b);\n",
        100,
        "Call(\n    a, // first\n    b\n);\n",
    );
}

#[test]
fn an_own_line_comment_leads_the_argument_after_it() {
    check_calls(
        "Call(\n    a,\n    // before b\n    b);\n",
        100,
        "Call(\n    a,\n    // before b\n    b\n);\n",
    );
}

/// CSharpier prints this comment at the indent of the `)`; ours keeps it
/// with the arguments it follows.
#[test]
fn an_own_line_comment_after_the_last_argument_stays_inside() {
    check_calls(
        "Call(\n    a,\n    b\n    // after b\n);\n",
        100,
        "Call(\n    a,\n    b\n    // after b\n);\n",
    );
}

/// CSharpier breaks a list for any comment in it; a block comment that fits
/// lets ours stay on one line, and the list still breaks when it is too long.
#[test]
fn block_comments_inside_a_line_stay_where_they_are() {
    check_calls(
        "Call(a /* after a */, /* before b */ b);\n",
        100,
        "Call(a /* after a */, /* before b */ b);\n",
    );
    check_calls(
        "Call(a /* after a */, /* before b */ b);\n",
        30,
        "Call(\n    a /* after a */,\n    /* before b */ b\n);\n",
    );
}

#[test]
fn block_comments_break_argument_and_initializer_lists_at_their_separators() {
    check(
        "F(a, /*b*/ b, c /*last*/);",
        "F(\n    a, /*b*/\n    b,\n    c /*last*/\n);\n",
    );
    check(
        "var a=new[]{ /*first*/ 1, /*second*/ 2 };",
        "var a = new[]\n{ /*first*/\n    1, /*second*/\n    2,\n};\n",
    );
    check(
        "[A(x: /*why*/ true)] class C {}",
        "[A(\n    x: /*why*/\n    true\n)]\nclass C { }\n",
    );
}

#[test]
fn sorting_usings_keeps_each_run_on_its_own_side_of_an_off_region() {
    let source = "using Z;\nusing Y;\n// csharpier-ignore-start\nusing  B;\nusing  A;\n// csharpier-ignore-end\nusing D;\nusing C;\n";
    let expected = "using Y;\nusing Z;\n// csharpier-ignore-start\nusing  B;\nusing  A;\n// csharpier-ignore-end\nusing C;\nusing D;\n";
    check(source, expected);
    sanu_format::check::same_meaning(sanu_format::Language::CSharp, source, expected).unwrap();
}

#[test]
fn a_comment_in_an_empty_argument_list_dangles_inside_it() {
    check_calls("Call(/* none */);\n", 100, "Call(/* none */);\n");
    check_calls("Call( // none\n);\n", 100, "Call(\n    // none\n);\n");
}

#[test]
fn an_end_of_line_comment_does_not_count_toward_the_width() {
    check_calls(
        "Call(alpha, beta); // a comment that runs past the width\n",
        20,
        "Call(alpha, beta); // a comment that runs past the width\n",
    );
}

#[test]
fn comments_in_blocks_after_the_brace_and_before_the_closing_one() {
    check(
        "class C\n{\n    void M()\n    { // after brace\n        a(); // trailing\n        // before close\n    }\n}\n",
        "class C\n{\n    void M()\n    { // after brace\n        a(); // trailing\n        // before close\n    }\n}\n",
    );
}

#[test]
fn a_comment_in_an_empty_block_goes_inside_it() {
    check(
        "class C\n{\n    void M() {\n    // only\n    }\n}\n",
        "class C\n{\n    void M()\n    {\n        // only\n    }\n}\n",
    );
    check(
        "class C\n{\n    void M() { // only\n    }\n}\n",
        "class C\n{\n    void M()\n    { // only\n    }\n}\n",
    );
}

#[test]
fn comments_before_members_and_statements_lead_them() {
    check(
        "class C\n{\n    /// <summary>Docs.</summary>\n    // and more\n    int x;\n    void M()\n    {\n        /* first */\n        a();\n    }\n}\n",
        "class C\n{\n    /// <summary>Docs.</summary>\n    // and more\n    int x;\n\n    void M()\n    {\n        /* first */\n        a();\n    }\n}\n",
    );
}

#[test]
fn a_comment_between_a_head_and_its_body() {
    check("class C // why\n{\n}\n", "class C // why\n{ }\n");
}

#[test]
fn blank_lines_around_comments_stay_and_become_one() {
    check(
        "class C\n{\n    int x;\n\n\n    // after blank\n\n\n    int y;\n    int z;\n\n    // last, after blank\n}\n",
        "class C\n{\n    int x;\n\n    // after blank\n\n    int y;\n    int z;\n\n    // last, after blank\n}\n",
    );
}

#[test]
fn comments_at_the_start_and_end_of_the_file() {
    check(
        "// header\n\nusing System;\n\nclass C { }\n// end of file\n",
        "// header\n\nusing System;\n\nclass C { }\n// end of file\n",
    );
    check("class C { }\n\n/* end */\n", "class C { }\n\n/* end */\n");
}

#[test]
fn a_file_of_only_comments() {
    check("// only\n\n\n/* two */\n", "// only\n\n/* two */\n");
    check("  // one\n// two\n", "// one\n// two\n");
}

#[test]
fn a_block_comment_between_members_on_one_line_trails_the_first() {
    check(
        "class C\n{\n    int g; /* block */ int h;\n}\n",
        "class C\n{\n    int g; /* block */\n    int h;\n}\n",
    );
}

#[test]
fn multi_line_block_comments_keep_their_inside() {
    check(
        "class C\n{\n  /* one\n     two */\n  int x;\n}\n",
        "class C\n{\n    /* one\n       two */\n    int x;\n}\n",
    );
}

#[test]
fn csharpier_ignore_prints_the_next_node_as_written() {
    check(
        "class C\n{\n    // csharpier-ignore\n    int[] a = { 1,2,\n       3 };\n\n    int   b;\n    void M()\n    {\n        // csharpier-ignore - a reason\n        w  =   4;\n        z = 3;\n    }\n}\n",
        "class C\n{\n    // csharpier-ignore\n    int[] a = { 1,2,\n       3 };\n\n    int b;\n\n    void M()\n    {\n        // csharpier-ignore - a reason\n        w  =   4;\n        z = 3;\n    }\n}\n",
    );
    // The switch keeps a class's own layout too.
    check(
        "// csharpier-ignore\nclass C {   }\nclass D { }\n",
        "// csharpier-ignore\nclass C {   }\n\nclass D { }\n",
    );
}

#[test]
fn csharpier_ignore_start_and_end_print_the_items_between_as_written() {
    check(
        "class C\n{\n    // csharpier-ignore-start\n    class   A { }\n      class  B { }   \n    // csharpier-ignore-end\n    class   D { }\n}\n",
        "class C\n{\n    // csharpier-ignore-start\n    class   A { }\n      class  B { }\n    // csharpier-ignore-end\n    class D { }\n}\n",
    );
}

#[test]
fn an_off_region_inside_a_block_with_blank_lines_and_comments_around() {
    check(
        "class C\n{\n    void M()\n    {\n        a();\n\n        // before\n        // csharpier-ignore-start\n        if (x)   { y(); }\n\n\n        // csharpier-ignore-end\n\n        // after\n        if (x)   { y(); }\n    }\n}\n",
        // As CSharpier 1.4.2: the end comment leads the next statement,
        // which prints as usual.
        "class C\n{\n    void M()\n    {\n        a();\n\n        // before\n        // csharpier-ignore-start\n        if (x)   { y(); }\n\n        // csharpier-ignore-end\n\n        // after\n        if (x)\n        {\n            y();\n        }\n    }\n}\n",
    );
}

#[test]
fn an_off_region_without_an_end_runs_to_the_end_of_the_list() {
    check(
        "class C\n{\n    // csharpier-ignore-start\n    class   A { }\n    class   B { }\n}\nclass   D { }\n",
        "class C\n{\n    // csharpier-ignore-start\n    class   A { }\n    class   B { }\n}\n\nclass D { }\n",
    );
}

#[test]
fn an_off_region_holding_no_items() {
    check(
        "class C\n{\n    // csharpier-ignore-start\n    // csharpier-ignore-end\n    class   D { }\n}\n",
        "class C\n{\n    // csharpier-ignore-start\n    // csharpier-ignore-end\n    class D { }\n}\n",
    );
}

/// Rules that drop or repeat a comment are bugs, and tests stop on them.
static LOSES: Spec = Spec {
    name: "C# that loses comments (test)",
    rules: |n, f| match n.kind() {
        "compilation_unit" => write!(f, [lines(&tree::named(n))]),
        "global_statement" => write!(f, [node(n.named_child(0).unwrap())]),
        // Writes the call's name only, so a comment inside it is lost.
        "expression_statement" => {
            let call = n.named_child(0).unwrap();
            write!(f, [source_token(tree::field(call, "function").unwrap())])
        }
        _ => write!(f, [as_written(n)]),
    },
    ..CALLS_BASE
};

static REPEATS: Spec = Spec {
    name: "C# that repeats comments (test)",
    rules: |n, f| match n.kind() {
        "compilation_unit" => write!(f, [lines(&tree::named(n))]),
        // Writes the statement twice, and with it the comment inside.
        _ => write!(f, [as_written(n), as_written(n)]),
    },
    ..CALLS_BASE
};

const CALLS_BASE: Spec = Spec {
    name: "",
    grammar: || tree_sitter_c_sharp::LANGUAGE.into(),
    indent_style: IndentStyle::Space,
    indent_width: 4,
    rules: calls,
    keep_inside: |kind| kind == "comment",
    leave_alone: |_| false,
    comments: sanu_format::csharp::COMMENTS,
};

#[test]
#[should_panic(expected = "would lose a comment")]
fn a_lost_comment_stops_the_tests() {
    let _ = format_spec(&LOSES, "Call(a /* gone */);\n", 80);
}

#[test]
#[should_panic(expected = "would repeat a comment")]
fn a_repeated_comment_stops_the_tests() {
    let _ = format_spec(&REPEATS, "Call(a /* twice */);\n", 80);
}

#[test]
fn comments_are_placed_once_each() {
    let source =
        "class C\n{\n    // a\n    int x; // b\n    /* c */ int y;\n    void M() { /* d */ }\n}\n";
    let out = csharp(source, 80).unwrap();
    for comment in ["// a", "// b", "/* c */", "/* d */"] {
        assert_eq!(out.matches(comment).count(), 1, "{comment} in\n{out}");
    }
}
