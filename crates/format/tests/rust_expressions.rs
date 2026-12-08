//! The Rust rules for expressions, one construct at a time, at width 100
//! (where a case matches rustfmt 1.100.1 with the options
//! `bin/format-compare rust` uses) and at width 40. Macro calls are in
//! `rust_macros.rs`.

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

/// A call stays on one line when it fits; past the width its arguments go one to a line, with a trailing comma.
#[test]
fn call_fits() {
    let source = "fn f() {\n    let total = add(first_value, second_value, third_value);\n}\n";
    check(
        source,
        100,
        "fn f() {\n    let total = add(first_value, second_value, third_value);\n}\n",
    );
    check(
        source,
        40,
        "fn f() {\n  let total = add(\n    first_value,\n    second_value,\n    third_value,\n  );\n}\n",
    );
}

/// A call whose arguments are wider than `fn_call_width` puts them one to a line.
#[test]
fn call_breaks() {
    let source = "fn f() {\n    let total = combine_all_the_values(first_value, second_value, third_value, fourth_value);\n}\n";
    check(
        source,
        100,
        "fn f() {\n    let total = combine_all_the_values(first_value, second_value, third_value, fourth_value);\n}\n",
    );
    check(
        source,
        40,
        "fn f() {\n  let total = combine_all_the_values(\n    first_value,\n    second_value,\n    third_value,\n    fourth_value,\n  );\n}\n",
    );
}

/// A struct literal as the last argument keeps its opening brace on the call's line when the rest fits.
#[test]
fn last_struct_overflows() {
    let source = "fn f() {\n    let shape = draw(canvas, Point { x: first_coordinate, y: second_coordinate, z: third });\n}\n";
    check(
        source,
        100,
        "fn f() {\n    let shape = draw(\n        canvas,\n        Point {\n            x: first_coordinate,\n            y: second_coordinate,\n            z: third,\n        },\n    );\n}\n",
    );
    check(
        source,
        40,
        "fn f() {\n  let shape = draw(\n    canvas,\n    Point {\n      x: first_coordinate,\n      y: second_coordinate,\n      z: third,\n    },\n  );\n}\n",
    );
}

/// Nested calls, behind `&` too, keep their brackets together while the innermost arguments break.
#[test]
fn last_call_overflows() {
    let source = "fn f() {\n    compact_gaps(&ensure_contiguous(&match_preceding_blanks(&matched_lines, lhs_lines, rhs_lines)))\n}\n";
    check(
        source,
        100,
        "fn f() {\n    compact_gaps(&ensure_contiguous(&match_preceding_blanks(\n        &matched_lines,\n        lhs_lines,\n        rhs_lines,\n    )))\n}\n",
    );
    check(
        source,
        40,
        "fn f() {\n  compact_gaps(\n    &ensure_contiguous(\n      &match_preceding_blanks(\n        &matched_lines,\n        lhs_lines,\n        rhs_lines,\n      ),\n    ),\n  )\n}\n",
    );
}

/// Short simple items fill their lines when the list breaks (rustfmt's mixed layout).
#[test]
fn short_items_fill() {
    let source = "fn f() {\n    let primes = [2, 3, 5, 7, 11, 13, 17, 19, 23, 29, 31, 37, 41, 43, 47, 53, 59, 61, 67, 71, 73];\n}\n";
    check(
        source,
        100,
        "fn f() {\n    let primes = [\n        2, 3, 5, 7, 11, 13, 17, 19, 23, 29, 31, 37, 41, 43, 47, 53, 59, 61, 67, 71, 73,\n    ];\n}\n",
    );
    check(
        source,
        40,
        "fn f() {\n  let primes = [\n    2, 3, 5, 7, 11, 13, 17, 19, 23, 29,\n    31, 37, 41, 43, 47, 53, 59, 61, 67,\n    71, 73,\n  ];\n}\n",
    );
}

/// `[x; n]` stays on one line when it fits; the length goes to the next line when it does not.
#[test]
fn array_repeat() {
    let source = "fn f() {\n    let buffer = [0u8; 4096];\n    let grid = [[default_cell_value_for_the_grid(); number_of_columns]; number_of_rows_in_grid];\n}\n";
    check(
        source,
        100,
        "fn f() {\n    let buffer = [0u8; 4096];\n    let grid = [[default_cell_value_for_the_grid(); number_of_columns]; number_of_rows_in_grid];\n}\n",
    );
    check(
        source,
        40,
        "fn f() {\n  let buffer = [0u8; 4096];\n  let grid =\n    [[default_cell_value_for_the_grid();\n      number_of_columns];\n      number_of_rows_in_grid];\n}\n",
    );
}

/// A chain stays on one line when it fits within `chain_width`.
#[test]
fn chain_fits() {
    let source = "fn f() {\n    let names = people.iter().map(name).collect();\n}\n";
    check(
        source,
        100,
        "fn f() {\n    let names = people.iter().map(name).collect();\n}\n",
    );
    check(
        source,
        40,
        "fn f() {\n  let names =\n    people.iter().map(name).collect();\n}\n",
    );
}

/// A chain wider than `chain_width` puts each link on a line of its own.
#[test]
fn chain_vertical() {
    let source = "fn f() {\n    let names = people.iter().filter(is_adult).map(full_name).collect::<Vec<_>>();\n}\n";
    check(
        source,
        100,
        "fn f() {\n    let names = people\n        .iter()\n        .filter(is_adult)\n        .map(full_name)\n        .collect::<Vec<_>>();\n}\n",
    );
    check(
        source,
        40,
        "fn f() {\n  let names = people\n    .iter()\n    .filter(is_adult)\n    .map(full_name)\n    .collect::<Vec<_>>();\n}\n",
    );
}

/// `?` and `.await` stay with the link before them.
#[test]
fn chain_tries() {
    let source = "async fn f() {\n    let body = client.get(address).send().await?.error_for_status()?.text().await?;\n}\n";
    check(
        source,
        100,
        "async fn f() {\n    let body = client\n        .get(address)\n        .send()\n        .await?\n        .error_for_status()?\n        .text()\n        .await?;\n}\n",
    );
    check(
        source,
        40,
        "async fn f() {\n  let body = client\n    .get(address)\n    .send()\n    .await?\n    .error_for_status()?\n    .text()\n    .await?;\n}\n",
    );
}

/// Field access is a link of the chain; a root of four characters or fewer keeps the next link on its line.
#[test]
fn chain_fields() {
    let source = "fn f() {\n    let size = self.config.layout.window.inner_size.width.saturating_sub(margin_width);\n}\n";
    check(
        source,
        100,
        "fn f() {\n    let size = self\n        .config\n        .layout\n        .window\n        .inner_size\n        .width\n        .saturating_sub(margin_width);\n}\n",
    );
    check(
        source,
        40,
        "fn f() {\n  let size = self\n    .config\n    .layout\n    .window\n    .inner_size\n    .width\n    .saturating_sub(margin_width);\n}\n",
    );
}

/// The last call of a chain lets its arguments break when the rest stays on the first line.
#[test]
fn chain_last_overflows() {
    let source = "fn f() {\n    dest.extend_from_slice(env.wsl_prefix.as_ref().map(as_bytes).unwrap_or(empty_slice()));\n}\n";
    check(
        source,
        100,
        "fn f() {\n    dest.extend_from_slice(\n        env.wsl_prefix\n            .as_ref()\n            .map(as_bytes)\n            .unwrap_or(empty_slice()),\n    );\n}\n",
    );
    check(
        source,
        40,
        "fn f() {\n  dest.extend_from_slice(\n    env.wsl_prefix\n      .as_ref()\n      .map(as_bytes)\n      .unwrap_or(empty_slice()),\n  );\n}\n",
    );
}

/// Links after a call whose arguments broke stay at the call's indent.
#[test]
fn chain_after_block() {
    let source = "fn f() {\n    rows.foo(alpha_beta_gamma, alpha_beta_gamma, alpha_beta_gamma, alpha_beta_gamma, alpha).collect()\n}\n";
    check(
        source,
        100,
        "fn f() {\n    rows.foo(\n        alpha_beta_gamma,\n        alpha_beta_gamma,\n        alpha_beta_gamma,\n        alpha_beta_gamma,\n        alpha,\n    )\n    .collect()\n}\n",
    );
    check(
        source,
        40,
        "fn f() {\n  rows.foo(\n    alpha_beta_gamma,\n    alpha_beta_gamma,\n    alpha_beta_gamma,\n    alpha_beta_gamma,\n    alpha,\n  )\n  .collect()\n}\n",
    );
}

/// A binary expression breaks before its operators, those of another precedence nesting.
#[test]
fn binary_breaks() {
    let source = "fn f() {\n    let ready = first_condition_holds && second_condition_holds || third_condition_holds_too;\n}\n";
    check(
        source,
        100,
        "fn f() {\n    let ready = first_condition_holds && second_condition_holds || third_condition_holds_too;\n}\n",
    );
    check(
        source,
        40,
        "fn f() {\n  let ready = first_condition_holds\n    && second_condition_holds\n    || third_condition_holds_too;\n}\n",
    );
}

/// A run of one operator stays on one line or breaks before every operator.
#[test]
fn binary_same_operator() {
    let source = "fn f() {\n    let total = first_length + second_length + third_length + fourth_length + fifth_length;\n}\n";
    check(
        source,
        100,
        "fn f() {\n    let total = first_length + second_length + third_length + fourth_length + fifth_length;\n}\n",
    );
    check(
        source,
        40,
        "fn f() {\n  let total = first_length\n    + second_length\n    + third_length\n    + fourth_length\n    + fifth_length;\n}\n",
    );
}

/// An operand that ends in a closing bracket on its own line takes the next operator onto that line.
#[test]
fn binary_joins_closing_bracket() {
    let source = "fn f() {\n    let x = matches(parent.kind(), \"if_statement\" | \"while_statement\" | \"do_statement\" | \"for\") || (parent.kind() == \"return_statement\" && simple(node)) || done;\n}\n";
    check(
        source,
        100,
        "fn f() {\n    let x = matches(\n        parent.kind(),\n        \"if_statement\" | \"while_statement\" | \"do_statement\" | \"for\",\n    ) || (parent.kind() == \"return_statement\" && simple(node))\n        || done;\n}\n",
    );
    check(
        source,
        40,
        "fn f() {\n  let x = matches(\n    parent.kind(),\n    \"if_statement\"\n      | \"while_statement\"\n      | \"do_statement\"\n      | \"for\",\n  ) || (parent.kind()\n    == \"return_statement\"\n    && simple(node))\n    || done;\n}\n",
    );
}

/// An assignment keeps its value after `=` or `+=` and breaks the value there.
#[test]
fn assignment() {
    let source = "fn f() {\n    total = first_length_of_something + second_length_of_something_else;\n    total += first_length_of_something + second_length_of_something_else;\n    self.cached_value = Some(compute_the_value(first_argument, second_argument));\n}\n";
    check(
        source,
        100,
        "fn f() {\n    total = first_length_of_something + second_length_of_something_else;\n    total += first_length_of_something + second_length_of_something_else;\n    self.cached_value = Some(compute_the_value(first_argument, second_argument));\n}\n",
    );
    check(
        source,
        40,
        "fn f() {\n  total = first_length_of_something\n    + second_length_of_something_else;\n  total += first_length_of_something\n    + second_length_of_something_else;\n  self.cached_value = Some(\n    compute_the_value(\n      first_argument,\n      second_argument,\n    ),\n  );\n}\n",
    );
}

/// A cast keeps `as` after the value when it fits.
#[test]
fn cast() {
    let source = "fn f() {\n    let offset = (base_address_of_the_mapping + index_into_the_table * entry_size) as usize;\n}\n";
    check(
        source,
        100,
        "fn f() {\n    let offset = (base_address_of_the_mapping + index_into_the_table * entry_size) as usize;\n}\n",
    );
    check(
        source,
        40,
        "fn f() {\n  let offset =\n    (base_address_of_the_mapping\n      + index_into_the_table\n        * entry_size) as usize;\n}\n",
    );
}

/// Ranges, unary operators, references and indexing stay together.
#[test]
fn range_unary_reference() {
    let source = "fn f() {\n    let slice = &mut buffer[start..=end];\n    let flag = !*enabled && -value < limit;\n    let all = ..;\n}\n";
    check(
        source,
        100,
        "fn f() {\n    let slice = &mut buffer[start..=end];\n    let flag = !*enabled && -value < limit;\n    let all = ..;\n}\n",
    );
    check(
        source,
        40,
        "fn f() {\n  let slice = &mut buffer[start..=end];\n  let flag =\n    !*enabled && -value < limit;\n  let all = ..;\n}\n",
    );
}

/// Parentheses stay as written.
#[test]
fn parentheses_kept() {
    let source = "fn f() {\n    let x = (a + b) * (c);\n    let y = ((first_value_in_parentheses + second_value_in_parentheses) * third_value_in_there);\n}\n";
    check(
        source,
        100,
        "fn f() {\n    let x = (a + b) * (c);\n    let y = ((first_value_in_parentheses + second_value_in_parentheses) * third_value_in_there);\n}\n",
    );
    check(
        source,
        40,
        "fn f() {\n  let x = (a + b) * (c);\n  let y = ((first_value_in_parentheses\n    + second_value_in_parentheses)\n    * third_value_in_there);\n}\n",
    );
}

/// A struct literal stays on one line within `struct_lit_width`, keeps shorthand fields, and has no comma after `..base`.
#[test]
fn struct_literal() {
    let source = "fn f() {\n    let p = Point { x, y: 2 };\n    let q = Point { x: 1, y: 2, z: 3 };\n    let r = Config { verbose: true, ..base };\n}\n";
    check(
        source,
        100,
        "fn f() {\n    let p = Point { x, y: 2 };\n    let q = Point { x: 1, y: 2, z: 3 };\n    let r = Config {\n        verbose: true,\n        ..base\n    };\n}\n",
    );
    check(
        source,
        40,
        "fn f() {\n  let p = Point { x, y: 2 };\n  let q = Point { x: 1, y: 2, z: 3 };\n  let r = Config {\n    verbose: true,\n    ..base\n  };\n}\n",
    );
}

/// A one-element tuple keeps its comma; a long tuple puts its items one to a line.
#[test]
fn tuples() {
    let source = "fn f() {\n    let one = (only,);\n    let pair = (first_value_of_the_tuple, second_value_of_the_tuple, third_value_of_tuple);\n}\n";
    check(
        source,
        100,
        "fn f() {\n    let one = (only,);\n    let pair = (\n        first_value_of_the_tuple,\n        second_value_of_the_tuple,\n        third_value_of_tuple,\n    );\n}\n",
    );
    check(
        source,
        40,
        "fn f() {\n  let one = (only,);\n  let pair = (\n    first_value_of_the_tuple,\n    second_value_of_the_tuple,\n    third_value_of_tuple,\n  );\n}\n",
    );
}

/// The values of `return` and `break` break as a `let` value does.
#[test]
fn return_and_break() {
    let source = "fn f() -> usize {\n    let n = loop {\n        break first_length_of_something + second_length_of_something_else + third;\n    };\n    return first_length_of_something + second_length_of_something_else + n;\n}\n";
    check(
        source,
        100,
        "fn f() -> usize {\n    let n = loop {\n        break first_length_of_something + second_length_of_something_else + third;\n    };\n    return first_length_of_something + second_length_of_something_else + n;\n}\n",
    );
    check(
        source,
        40,
        "fn f() -> usize {\n  let n = loop {\n    break first_length_of_something\n      + second_length_of_something_else\n      + third;\n  };\n  return first_length_of_something\n    + second_length_of_something_else\n    + n;\n}\n",
    );
}

/// A binary condition breaks before its operator, the brace going on a line of its own; a const generic argument stays as it is.
#[test]
fn condition_and_const_generic() {
    let source = "fn f() {\n    if first_condition_holds_for_this && second_condition_holds_for_that_value {\n        g::<{ N + 1 }>();\n    }\n}\n";
    check(
        source,
        100,
        "fn f() {\n    if first_condition_holds_for_this && second_condition_holds_for_that_value {\n        g::<{ N + 1 }>();\n    }\n}\n",
    );
    check(
        source,
        40,
        "fn f() {\n  if first_condition_holds_for_this\n    && second_condition_holds_for_that_value\n  {\n    g::<{ N + 1 }>();\n  }\n}\n",
    );
}

/// A block body holding one simple expression loses its braces where the closure then fits on its line.
#[test]
fn closure_block_loses_braces() {
    let source = "fn f() {\n    let doubled = values.iter().map(|value| { value * 2 }).collect::<Vec<_>>();\n}\n";
    check(
        source,
        100,
        "fn f() {\n    let doubled = values.iter().map(|value| value * 2).collect::<Vec<_>>();\n}\n",
    );
    check(
        source,
        40,
        "fn f() {\n  let doubled = values\n    .iter()\n    .map(|value| value * 2)\n    .collect::<Vec<_>>();\n}\n",
    );
}

/// A last-argument closure too long for the call's line overflows it, its body in braces.
#[test]
fn closure_overflows_with_braces() {
    let source = "fn f() {\n    let sum = numbers.iter().fold(0, |accumulator, value| accumulator + value.weight() * value.count());\n}\n";
    check(
        source,
        100,
        "fn f() {\n    let sum = numbers.iter().fold(0, |accumulator, value| {\n        accumulator + value.weight() * value.count()\n    });\n}\n",
    );
    check(
        source,
        40,
        "fn f() {\n  let sum = numbers\n    .iter()\n    .fold(0, |accumulator, value| {\n      accumulator\n        + value.weight() * value.count()\n    });\n}\n",
    );
}

/// A long closure written on one line gets braces, and keeps them on a second pass.
#[test]
fn closure_long_line() {
    let source = "fn f() {\n    let handle = thread::spawn(move || compute_the_heavy_result(first_input_value, second_input_value, third));\n}\n";
    check(
        source,
        100,
        "fn f() {\n    let handle = thread::spawn(move || {\n        compute_the_heavy_result(first_input_value, second_input_value, third)\n    });\n}\n",
    );
    check(
        source,
        40,
        "fn f() {\n  let handle = thread::spawn(move || {\n    compute_the_heavy_result(\n      first_input_value,\n      second_input_value,\n      third,\n    )\n  });\n}\n",
    );
}

/// An `if` body stays on the closure's line where it fits on one line, and takes braces where it does not.
#[test]
fn closure_if_body() {
    let source = "fn f() {\n    let pick = |flag: bool| if flag { first_choice } else { second_choice };\n    let wide = |flag: bool| if flag { first_choice_long_name_here } else { second_choice_long_name };\n}\n";
    check(
        source,
        100,
        "fn f() {\n    let pick = |flag: bool| if flag { first_choice } else { second_choice };\n    let wide = |flag: bool| {\n        if flag {\n            first_choice_long_name_here\n        } else {\n            second_choice_long_name\n        }\n    };\n}\n",
    );
    check(
        source,
        40,
        "fn f() {\n  let pick = |flag: bool| if flag {\n    first_choice\n  } else {\n    second_choice\n  };\n  let wide = |flag: bool| {\n    if flag {\n      first_choice_long_name_here\n    } else {\n      second_choice_long_name\n    }\n  };\n}\n",
    );
}

/// With a return type the braces stay; at 40 the closure goes below the `=` rather than break its head.
#[test]
fn closure_return_type() {
    let source = "fn f() {\n    let parse = |text: &str| -> Option<u32> { text.parse().ok() };\n}\n";
    check(
        source,
        100,
        "fn f() {\n    let parse = |text: &str| -> Option<u32> { text.parse().ok() };\n}\n",
    );
    check(
        source,
        40,
        "fn f() {\n  let parse =\n    |text: &str| -> Option<u32> {\n      text.parse().ok()\n    };\n}\n",
    );
}

/// A block body with statements breaks, one statement to a line.
#[test]
fn closure_statements() {
    let source = "fn f() {\n    items.for_each(|item| { let total = item.size(); report(total); });\n}\n";
    check(
        source,
        100,
        "fn f() {\n    items.for_each(|item| {\n        let total = item.size();\n        report(total);\n    });\n}\n",
    );
    check(
        source,
        40,
        "fn f() {\n  items.for_each(|item| {\n    let total = item.size();\n    report(total);\n  });\n}\n",
    );
}

/// A `match` body stays without braces and breaks its arms.
#[test]
fn closure_match_body() {
    let source = "fn f() {\n    let name = |kind| match kind { Kind::First => \"first\", Kind::Second => \"second\", _ => \"other\" };\n}\n";
    check(
        source,
        100,
        "fn f() {\n    let name = |kind| match kind {\n        Kind::First => \"first\",\n        Kind::Second => \"second\",\n        _ => \"other\",\n    };\n}\n",
    );
    check(
        source,
        40,
        "fn f() {\n  let name = |kind| match kind {\n    Kind::First => \"first\",\n    Kind::Second => \"second\",\n    _ => \"other\",\n  };\n}\n",
    );
}

#[test]
fn a_root_that_ends_in_a_point_keeps_the_space_before_a_link() {
    check(
        "fn f() {\n    || .. .method();\n    || 1.. .method();\n    || 10. .method();\n}\n",
        100,
        "fn f() {\n    || .. .method();\n    || 1.. .method();\n    || 10. .method();\n}\n",
    );
}
