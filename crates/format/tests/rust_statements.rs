//! The Rust rules for blocks and statements, one construct at a time, at
//! width 100 (where a case matches rustfmt 1.100.1 with the options
//! `bin/format-compare rust` uses, unless its comment says otherwise) and at
//! a narrow width. Expressions such as calls still print through the stub.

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

/// Blank lines inside a block stay, at most one, and none after `{` or before `}`.
#[test]
fn blank_lines_in_a_block_stay_but_never_more_than_one() {
    let source = "fn f() {\n\n    let a = 1;\n\n\n\n    g(a);\n\n}\n";
    check(source, 100, "fn f() {\n    let a = 1;\n\n    g(a);\n}\n");
    check(source, 40, "fn f() {\n  let a = 1;\n\n  g(a);\n}\n");
}

/// An empty function body and an empty loop body print as `{}`.
#[test]
fn empty_blocks_print_as_braces() {
    let source = "fn f() {\n}\nfn g() {\n    loop {\n    }\n}\n";
    check(source, 100, "fn f() {}\nfn g() {\n    loop {}\n}\n");
    check(source, 40, "fn f() {}\nfn g() {\n  loop {}\n}\n");
}

/// An empty block in an if-else chain prints its braces on two lines.
#[test]
fn an_empty_block_in_an_if_else_chain_takes_two_lines() {
    let source = "fn f() {\n    if a {} else { b(); }\n}\n";
    check(
        source,
        100,
        "fn f() {\n    if a {\n    } else {\n        b();\n    }\n}\n",
    );
    check(
        source,
        40,
        "fn f() {\n  if a {\n  } else {\n    b();\n  }\n}\n",
    );
}

/// An unsafe block holding one expression stays on one line when it fits.
#[test]
fn an_unsafe_block_with_one_expression_stays_on_one_line() {
    let source =
        "fn f() {\n    let x = unsafe { g(1) };\n    let y = unsafe {\n        h()\n    };\n}\n";
    check(
        source,
        100,
        "fn f() {\n    let x = unsafe { g(1) };\n    let y = unsafe { h() };\n}\n",
    );
    check(
        source,
        24,
        "fn f() {\n  let x =\n    unsafe { g(1) };\n  let y =\n    unsafe { h() };\n}\n",
    );
}

/// A `let` keeps its type and value on one line when they fit.
#[test]
fn let_with_a_type_and_value() {
    let source =
        "fn f() {\n    let   x : u32=1;\n    let mut y;\n    let (a, b): (u8, u8) = (1, 2);\n}\n";
    check(
        source,
        100,
        "fn f() {\n    let x: u32 = 1;\n    let mut y;\n    let (a, b): (u8, u8) = (1, 2);\n}\n",
    );
    check(
        source,
        24,
        "fn f() {\n  let x: u32 = 1;\n  let mut y;\n  let (a, b): (u8, u8) =\n    (1, 2);\n}\n",
    );
}

/// A value that does not fit after `=` moves to the next line when it then fits.
#[test]
fn a_long_value_goes_on_the_next_line() {
    let source = "fn f() {\n    let some_long_variable_name: SomeLongTypeName = another_long_function_name_here_x(aaaa, bbbb, cccc);\n}\n";
    check(
        source,
        100,
        "fn f() {\n    let some_long_variable_name: SomeLongTypeName =\n        another_long_function_name_here_x(aaaa, bbbb, cccc);\n}\n",
    );
    check(
        source,
        64,
        "fn f() {\n  let some_long_variable_name: SomeLongTypeName =\n    another_long_function_name_here_x(aaaa, bbbb, cccc);\n}\n",
    );
}

/// A short let-else stays on one line.
#[test]
fn let_else_on_one_line() {
    let source = "fn f() {\n    let Some(x) = y else { return };\n}\n";
    check(
        source,
        100,
        "fn f() {\n    let Some(x) = y else { return };\n}\n",
    );
    check(
        source,
        24,
        "fn f() {\n  let Some(x) = y\n  else {\n    return\n  };\n}\n",
    );
}

/// A let-else too long for one line breaks its else block, and its final jump gains a `;`.
#[test]
fn a_long_let_else_breaks_with_a_semicolon_after_the_jump() {
    let source = "fn f() {\n    let Some(value) = some_function_with_a_long_name(argument_one, argument_two) else { return };\n}\n";
    check(
        source,
        100,
        "fn f() {\n    let Some(value) = some_function_with_a_long_name(argument_one, argument_two) else {\n        return;\n    };\n}\n",
    );
    check(
        source,
        40,
        "fn f() {\n  let Some(value) =\n    some_function_with_a_long_name(\n      argument_one,\n      argument_two,\n    )\n  else {\n    return;\n  };\n}\n",
    );
}

/// If, else if and else each put their block on its own lines.
#[test]
fn if_else_chains() {
    let source = "fn f() {\n    if a { b(); } else if c { d(); } else { e(); }\n}\n";
    check(
        source,
        100,
        "fn f() {\n    if a {\n        b();\n    } else if c {\n        d();\n    } else {\n        e();\n    }\n}\n",
    );
    check(
        source,
        40,
        "fn f() {\n  if a {\n    b();\n  } else if c {\n    d();\n  } else {\n    e();\n  }\n}\n",
    );
}

/// A short if-else used as a value stays on one line.
#[test]
fn a_short_if_else_value_stays_on_one_line() {
    let source = "fn f() {\n    let x = if a { 1 } else { 2 };\n}\n";
    check(
        source,
        100,
        "fn f() {\n    let x = if a { 1 } else { 2 };\n}\n",
    );
    check(
        source,
        24,
        "fn f() {\n  let x = if a {\n    1\n  } else {\n    2\n  };\n}\n",
    );
}

/// A let chain breaks before each `&&` when it does not fit or holds more than a name and a `let`.
#[test]
fn if_let_and_let_chains() {
    let source = "fn f() {\n    if let Some(x) = y { g(x); }\n    if a && let Some(x) = y { g(x); }\n    if let Some(x) = y && let Some(z) = x.next() && z > 1 { g(z); }\n}\n";
    check(
        source,
        100,
        "fn f() {\n    if let Some(x) = y {\n        g(x);\n    }\n    if a && let Some(x) = y {\n        g(x);\n    }\n    if let Some(x) = y\n        && let Some(z) = x.next()\n        && z > 1\n    {\n        g(z);\n    }\n}\n",
    );
    check(
        source,
        40,
        "fn f() {\n  if let Some(x) = y {\n    g(x);\n  }\n  if a && let Some(x) = y {\n    g(x);\n  }\n  if let Some(x) = y\n    && let Some(z) = x.next()\n    && z > 1\n  {\n    g(z);\n  }\n}\n",
    );
}

/// While, while let, loop and for keep their labels, and break and continue theirs.
#[test]
fn loops_with_labels() {
    let source = "fn f() {\n    'outer: for i in 0..10 {\n        while let Some(x) = it.next() { if x { continue 'outer; } }\n        loop { break 'outer; }\n        while i < 3 { return; }\n    }\n}\n";
    check(
        source,
        100,
        "fn f() {\n    'outer: for i in 0..10 {\n        while let Some(x) = it.next() {\n            if x {\n                continue 'outer;\n            }\n        }\n        loop {\n            break 'outer;\n        }\n        while i < 3 {\n            return;\n        }\n    }\n}\n",
    );
    check(
        source,
        40,
        "fn f() {\n  'outer: for i in 0..10 {\n    while let Some(x) = it.next() {\n      if x {\n        continue 'outer;\n      }\n    }\n    loop {\n      break 'outer;\n    }\n    while i < 3 {\n      return;\n    }\n  }\n}\n",
    );
}

/// A jump that ends a block of several lines gains a `;`.
#[test]
fn a_final_jump_gains_a_semicolon() {
    let source = "fn f() {\n    if a {\n        g();\n        return\n    }\n}\n";
    check(
        source,
        100,
        "fn f() {\n    if a {\n        g();\n        return;\n    }\n}\n",
    );
    check(
        source,
        40,
        "fn f() {\n  if a {\n    g();\n    return;\n  }\n}\n",
    );
}

/// Braces round an arm body of one expression come off, and the arm gains a comma.
#[test]
fn match_arms_drop_braces_round_one_expression() {
    let source = "fn f() {\n    match x {\n        1 => { a() }\n        2 => { return }\n        _ => b(),\n    }\n}\n";
    check(
        source,
        100,
        "fn f() {\n    match x {\n        1 => a(),\n        2 => return,\n        _ => b(),\n    }\n}\n",
    );
    check(
        source,
        24,
        "fn f() {\n  match x {\n    1 => a(),\n    2 => return,\n    _ => b(),\n  }\n}\n",
    );
}

/// An arm body that does not fit after `=>` goes in braces on the next line.
#[test]
fn a_long_arm_body_gains_braces() {
    let source = "fn f() {\n    match x {\n        Some(value) => some_long_function_name(value, another_argument, third_argument_x, fourth_one),\n        None => return,\n    }\n}\n";
    check(
        source,
        100,
        "fn f() {\n    match x {\n        Some(value) => {\n            some_long_function_name(value, another_argument, third_argument_x, fourth_one)\n        }\n        None => return,\n    }\n}\n",
    );
    check(
        source,
        40,
        "fn f() {\n  match x {\n    Some(value) => {\n      some_long_function_name(\n        value,\n        another_argument,\n        third_argument_x,\n        fourth_one,\n      )\n    }\n    None => return,\n  }\n}\n",
    );
}

/// A block arm body takes no comma, and a guard stays on the pattern line when it fits.
#[test]
fn a_block_arm_body_takes_no_comma() {
    let source = "fn f() {\n    match x {\n        Some(v) if v > 1 => {\n            a();\n            b();\n        },\n        _ => {}\n    }\n}\n";
    check(
        source,
        100,
        "fn f() {\n    match x {\n        Some(v) if v > 1 => {\n            a();\n            b();\n        }\n        _ => {}\n    }\n}\n",
    );
    check(
        source,
        24,
        "fn f() {\n  match x {\n    Some(v)\n      if v > 1 =>\n    {\n      a();\n      b();\n    }\n    _ => {}\n  }\n}\n",
    );
}

/// A stray `;` after a statement joins that statement's line, since the check refuses taking it away where rustfmt does.
#[test]
fn an_empty_statement_joins_the_line_before() {
    let source = "fn f() {\n    loop {}\n    ;\n    g();\n}\n";
    check(source, 100, "fn f() {\n    loop {};\n    g();\n}\n");
    check(source, 40, "fn f() {\n  loop {};\n  g();\n}\n");
}

/// A statement whose method call holds a string too wide for a line of its
/// own stays as written, as rustfmt cannot lay it out; one that fits there
/// breaks.
#[test]
fn a_method_call_with_a_string_too_wide_for_any_line_stays_as_written() {
    let source = "fn f() {\n    a.push_str(\"You can also use directories as arguments. Difftastic will walk both directories and compare files too\");\n    a.push_str(\"You can also use directories as arguments. Difftastic will walk both directories and\");\n}\n";
    check(
        source,
        100,
        "fn f() {\n    a.push_str(\"You can also use directories as arguments. Difftastic will walk both directories and compare files too\");\n    a.push_str(\n        \"You can also use directories as arguments. Difftastic will walk both directories and\",\n    );\n}\n",
    );
}

/// A `let` value, a chain whose last link would overflow after the `=`,
/// goes on the next line where it puts its links one to a line, as
/// rustfmt prefers a first line that does not end in a bracket.
#[test]
fn a_let_chain_that_would_overflow_after_the_equals_goes_below() {
    let source = "fn f() {\n    {\n        {\n            let (row, expected) = rows[..3].iter().zip([\"// first copy\", \"// second copy\", \"// lastxxxxx\"]);\n        }\n    }\n}\n";
    check(
        source,
        100,
        "fn f() {\n    {\n        {\n            let (row, expected) =\n                rows[..3]\n                    .iter()\n                    .zip([\"// first copy\", \"// second copy\", \"// lastxxxxx\"]);\n        }\n    }\n}\n",
    );
}
