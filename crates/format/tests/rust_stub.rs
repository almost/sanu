use sanu_format::{Language, format, rust};

#[test]
fn items_and_statements_go_one_to_a_line() {
    let out = rust("fn a() { let x = 1; let y = 2; } struct S; fn b() {}", 100).unwrap();
    assert_eq!(out, "fn a() {\n    let x = 1;\n    let y = 2;\n}\nstruct S;\nfn b() {}\n");
}

#[test]
fn a_second_pass_changes_nothing() {
    let once = format(Language::Rust, "mod m { fn f() { g(); h(); } }", 40).unwrap();
    assert_eq!(format(Language::Rust, &once, 40).unwrap(), once);
}

#[test]
fn comments_survive() {
    let out = rust("// top\nfn f() {\n    // inside\n    g(); // after\n}\n", 100).unwrap();
    assert!(out.contains("// top") && out.contains("// inside") && out.contains("// after"));
}

#[test]
fn source_with_a_syntax_error_is_refused_with_a_line() {
    let refusal = rust("fn a() {}\nfn b( {\n", 100).unwrap_err();
    assert!(!refusal.reason.is_empty());
    assert!(refusal.line == 2, "line {}", refusal.line);
}
