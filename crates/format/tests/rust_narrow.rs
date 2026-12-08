//! Rust at narrow widths: every edge case at 24 and 40 leaves no line over
//! the width that could have broken, and a second pass gives the same bytes.
//! The indent is 2 below width 100 and 4 at it.

use std::fs;
use std::path::PathBuf;

use sanu_format::rust;
use sanu_format::rust::width::{Cause, overlong};

/// The inputs of `tests/rust/edge/`, by name.
fn edge_cases() -> Vec<(String, String)> {
    let folder = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/rust/edge");
    let mut cases: Vec<(String, String)> = fs::read_dir(&folder)
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .filter(|path| {
            path.extension().is_some_and(|extension| extension == "rs")
                && !path.file_name().unwrap().to_string_lossy().contains(".expected.")
        })
        .map(|path| {
            let name = path.file_stem().unwrap().to_string_lossy().into_owned();
            (name, fs::read_to_string(&path).unwrap())
        })
        .collect();
    cases.sort();
    assert!(cases.len() >= 15, "found {} edge cases", cases.len());
    cases
}

/// SOURCE at WIDTH: no breakable overlong line, and the same bytes again.
fn check(name: &str, source: &str, width: u16) -> String {
    let out = rust(source, width).unwrap_or_else(|refusal| panic!("{name} at {width}: {refusal}"));
    let breakable: Vec<_> = overlong(&out, width)
        .unwrap()
        .into_iter()
        .filter(|row| row.cause == Cause::Breakable)
        .collect();
    assert!(breakable.is_empty(), "{name} at {width}: lines {breakable:?} could break\n{out}");
    let again = rust(&out, width).unwrap();
    assert_eq!(again, out, "{name} at {width}: a second pass changes the output");
    out
}

#[test]
fn edge_cases_fit_at_40() {
    for (name, source) in edge_cases() {
        check(&name, &source, 40);
    }
}

#[test]
fn edge_cases_fit_at_24() {
    for (name, source) in edge_cases() {
        check(&name, &source, 24);
    }
}

#[test]
fn the_indent_is_two_below_100_and_four_at_it() {
    let source = "fn f() {\n    if a {\n        b();\n    }\n}\n";
    assert_eq!(rust(source, 100).unwrap(), source);
    assert_eq!(rust(source, 99).unwrap(), "fn f() {\n  if a {\n    b();\n  }\n}\n");
    assert_eq!(rust(source, 24).unwrap(), "fn f() {\n  if a {\n    b();\n  }\n}\n");
}

/// A `let` whose value does not fit after its `=` puts it on the next line
/// before anything inside it breaks.
#[test]
fn a_let_value_moves_to_the_next_line_first() {
    let source = "fn f() {\n    let comments = comments::Comments::from_tree(spec, root);\n}\n";
    let out = check("let", source, 40);
    assert!(out.contains("  let comments =\n    comments::Comments::from_tree(\n"), "{out}");
}

/// A `use` list breaks after its brace, its names filling the lines.
#[test]
fn a_use_list_breaks_after_its_brace() {
    let source = "use ruff_formatter::{FormatResult, write};\n";
    let out = check("use", source, 24);
    assert_eq!(out, "use ruff_formatter::{\n  FormatResult, write,\n};\n");
}

/// A line with no place left to break in the normal layout breaks between
/// its tokens, before `&&` rather than after it.
#[test]
fn a_condition_breaks_before_its_operators() {
    let source = "fn f() {\n    if first_condition_here && second_condition_here {\n        g();\n    }\n}\n";
    let out = check("condition", source, 24);
    for line in out.lines() {
        assert!(!line.trim_end().ends_with("&&"), "{out}");
    }
}

/// A part that cannot fit stays as long as it must, and the rest of its
/// item still breaks.
#[test]
fn a_long_string_does_not_stop_the_rest_breaking() {
    let source = "fn f() {\n    call_something(\"a string far too long to fit at this width\", other_argument, third);\n}\n";
    let out = check("string", source, 24);
    assert!(out.lines().any(|line| line.trim() == "other_argument,"), "{out}");
    let rows = overlong(&out, 24).unwrap();
    assert!(rows.iter().all(|row| row.cause == Cause::String), "{rows:?}");
}

/// A macro's tokens that touch go on touching, as Šanû's check reads them.
#[test]
fn a_macro_body_as_written_breaks_only_where_marks_do_not_touch() {
    let source = "fn f() {\n    m!(a => b, c, &&d, eeeeeeeeeeee + ffffffffffff);\n}\n";
    let out = check("macro", source, 24);
    assert!(out.contains("&&d"), "{out}");
    assert!(out.contains("=>"), "{out}");
}

/// Width 100 and wider keep rustfmt's layout: nothing here breaks more.
#[test]
fn wide_layouts_do_not_change() {
    let source = "fn f() {\n    let comments = comments::Comments::from_tree(spec, root);\n}\n";
    assert_eq!(rust(source, 100).unwrap(), source);
    assert_eq!(rust(source, 320).unwrap(), source);
}
