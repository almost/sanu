//! The Rust rules for macro calls, at width 100 (where a case matches
//! rustfmt 1.100.1 with the options `bin/format-compare rust` uses, except
//! that a trailing comma stays as written) and at width 40.

use sanu_format::rust;

/// SOURCE laid out at WIDTH gives EXPECTED, and laying that out again
/// changes nothing.
#[track_caller]
fn check(source: &str, width: u16, expected: &str) {
    let out = rust(source, width).unwrap();
    assert_eq!(out, expected, "at width {width}");
    assert_eq!(
        rust(&out, width).unwrap(),
        out,
        "second pass at width {width}"
    );
}

/// `vec![…]` breaks at its commas like an array, with a trailing comma only when it breaks, as rustfmt's; `vec![x; n]` keeps its form.
#[test]
fn vec_breaks_like_call() {
    let source = "fn f() {\n    let names = vec![first_name_value, second_name_value, third_name_value, fourth_name_value, fifth];\n    let zeros = vec![0u8; buffer_length];\n    let kept = vec![first, second,];\n}\n";
    check(
        source,
        100,
        "fn f() {\n    let names = vec![\n        first_name_value,\n        second_name_value,\n        third_name_value,\n        fourth_name_value,\n        fifth,\n    ];\n    let zeros = vec![0u8; buffer_length];\n    let kept = vec![first, second];\n}\n",
    );
    check(
        source,
        40,
        "fn f() {\n  let names = vec![\n    first_name_value,\n    second_name_value,\n    third_name_value,\n    fourth_name_value,\n    fifth,\n  ];\n  let zeros = vec![0u8; buffer_length];\n  let kept = vec![first, second];\n}\n",
    );
}

/// `println!` keeps its format string on the first line and packs simple arguments after it; `assert_eq!` breaks like a call.
#[test]
fn format_like_macros() {
    let source = "fn f() {\n    println!(\"{} and {} and {}\", first_value_with_a_long_name, second_value_with_a_long_name, third);\n    assert_eq!(compute_the_result(first_input, second_input), expected_value_for_this_case, \"case\");\n    write!(out, \"{}\", value)?;\n}\n";
    check(
        source,
        100,
        "fn f() {\n    println!(\n        \"{} and {} and {}\",\n        first_value_with_a_long_name, second_value_with_a_long_name, third\n    );\n    assert_eq!(\n        compute_the_result(first_input, second_input),\n        expected_value_for_this_case,\n        \"case\"\n    );\n    write!(out, \"{}\", value)?;\n}\n",
    );
    check(
        source,
        40,
        "fn f() {\n  println!(\n    \"{} and {} and {}\",\n    first_value_with_a_long_name,\n    second_value_with_a_long_name,\n    third\n  );\n  assert_eq!(\n    compute_the_result(\n      first_input,\n      second_input\n    ),\n    expected_value_for_this_case,\n    \"case\"\n  );\n  write!(out, \"{}\", value)?;\n}\n",
    );
}

/// A macro call inside another breaks like a nested call.
#[test]
fn nested_macros() {
    let source = "fn f() {\n    assert!(matches!(parse_the_input(first_argument, second_argument), Ok(Value::Number(_))));\n}\n";
    check(
        source,
        100,
        "fn f() {\n    assert!(matches!(\n        parse_the_input(first_argument, second_argument),\n        Ok(Value::Number(_))\n    ));\n}\n",
    );
    check(
        source,
        40,
        "fn f() {\n  assert!(matches!(\n    parse_the_input(\n      first_argument,\n      second_argument\n    ),\n    Ok(Value::Number(_))\n  ));\n}\n",
    );
}

/// A macro body in braces, or one that does not parse as expressions, keeps its tokens and lines.
#[test]
fn braced_and_unparsed_kept() {
    let source = "fn f() {\n    let tokens = quote! {\n        fn   generated() {}\n    };\n    custom!(a => b,   c => d);\n}\n";
    check(
        source,
        100,
        "fn f() {\n    let tokens = quote! {\n        fn   generated() {}\n    };\n    custom!(a => b,   c => d);\n}\n",
    );
    check(
        source,
        40,
        "fn f() {\n  let tokens = quote! {\n      fn   generated() {}\n  };\n  custom!(a => b,   c => d);\n}\n",
    );
}

/// Punctuation that touches stays touching: `,&` would read differently to a procedural macro if spaced.
#[test]
fn joint_tokens_kept() {
    let source = "fn f() {\n    joined!(a,&b);\n}\n";
    check(
        source,
        100,
        "fn f() {\n    joined!(a,&b);\n}\n",
    );
}

/// `macro_rules!` keeps its body as written.
#[test]
fn macro_rules_kept() {
    let source = "macro_rules! twice {\n    ($e:expr) => { $e; $e };\n}\n";
    check(
        source,
        100,
        "macro_rules! twice {\n    ($e:expr) => { $e; $e };\n}\n",
    );
}
