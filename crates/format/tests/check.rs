#![cfg(feature = "csharp")]

use sanu_format::Language::CSharp;
use sanu_format::check::same_meaning;

fn ok(before: &str, after: &str) {
    if let Err(error) = same_meaning(CSharp, before, after) {
        panic!("should accept, but: {error}");
    }
}

fn refuses(before: &str, after: &str) -> String {
    same_meaning(CSharp, before, after).expect_err("should refuse")
}

#[test]
fn accepts_white_space_and_line_changes() {
    ok(
        "class C { void M(int a, int b) { F(a, b); } }",
        "class C\n{\n    void M(int a, int b)\n    {\n        F(a, b);\n    }\n}\n",
    );
}

#[test]
fn accepts_a_trailing_comma_added_or_removed() {
    let flat = "class C { int[] a = { 1, 2 }; }";
    let broken = "class C\n{\n    int[] a =\n    {\n        1,\n        2,\n    };\n}\n";
    ok(flat, broken);
    ok(broken, flat);
    ok("enum E { A, B }", "enum E\n{\n    A,\n    B,\n}\n");
}

#[test]
fn keeps_scanner_semicolons_on_their_declarations() {
    let original = "enum E { };\nstruct S { };\n";
    ok(original, "enum E{};\nstruct S{};");
    refuses(original, "enum E { }\nstruct S { };\n");
    refuses("namespace N { class C { }; }", "namespace N { class C { } };");
    refuses("class C { }; /* note */", "class C { } /* note */");
}

#[test]
fn keeps_interpolation_format_text_including_spaces() {
    let source = r#"var s = $"{amount:N2}";"#;
    ok(source, r#"var s=$"{ amount :N2}";"#);
    refuses(source, r#"var s = $"{amount:N3}";"#);
    refuses(source, r#"var s = $"{amount: N2}";"#);
    refuses(source, r#"var s = $"{amount:N2 }";"#);
}

#[test]
fn accepts_a_comment_moved_past_a_comma() {
    ok(
        "enum E { A, // first\n B }",
        "enum E\n{\n    A, // first\n    B,\n}\n",
    );
    ok(
        "class C { int[] a = { 1 /* one */, 2 }; }",
        "class C { int[] a = { 1, /* one */ 2 }; }",
    );
}

#[test]
fn accepts_a_reindented_block_comment() {
    ok(
        "class C {\n/* a\n   b */\nint x; }",
        "class C {\n    /* a\n       b */\n    int x;\n}\n",
    );
}

#[test]
fn accepts_crlf_turned_to_lf_in_a_verbatim_string() {
    ok(
        "class C { string s = @\"a\r\nb\"; }",
        "class C { string s = @\"a\nb\"; }",
    );
}

#[test]
fn keeps_the_rank_comma_in_an_array_type() {
    refuses("class C { int[,] a; }", "class C { int[] a; }");
}

#[test]
fn refuses_a_dropped_token() {
    let message = refuses(
        "class C { void M() { F(1); } }",
        "class C { void M() { F(1) } }",
    );
    assert!(!message.is_empty());
    refuses("class C { int a; int b; }", "class C { int a; }");
}

#[test]
fn refuses_a_changed_identifier() {
    let message = refuses("class C { int a; }", "class C\n{\n    int b;\n}\n");
    assert!(message.contains("line 3"), "{message}");
}

#[test]
fn refuses_reordered_arguments() {
    refuses(
        "class C { void M() { F(a, b); } }",
        "class C { void M() { F(b, a); } }",
    );
}

#[test]
fn refuses_a_changed_string() {
    refuses(
        "class C { string s = \"a b\"; }",
        "class C { string s = \"a  b\"; }",
    );
}

#[test]
fn refuses_a_dropped_comment() {
    refuses("class C { // note\n int a; }", "class C { int a; }");
}

#[test]
fn refuses_two_comments_swapped() {
    refuses(
        "class C {\n// one\n// two\nint a; }",
        "class C {\n// two\n// one\nint a; }",
    );
}

#[test]
fn refuses_a_comment_moved_across_a_name() {
    refuses(
        "class C { int /* x */ a; int b; }",
        "class C { int a; int /* x */ b; }",
    );
}

#[test]
fn refuses_source_that_does_not_parse() {
    refuses("class C { int a; }", "class C { int a;");
    refuses("class C { int a;", "class C { int a; }");
}

#[test]
fn refuses_a_changed_tree_with_the_same_tokens() {
    refuses(
        "class C { void M() { a = b + c * d; } }",
        "class C { void M() { a = (b + c) * d; } }",
    );
}
