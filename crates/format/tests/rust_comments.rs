//! Comments in Rust, one position at a time, at width 100 and at a narrow
//! width, each with a second pass that must not change the output.
//!
//! A comment keeps its text and line breaks. A `//` comment that trails a
//! line too long for the width moves onto a line of its own just above it,
//! where Šanû's check allows; anything else stays where it was.

use sanu_format::rust;

fn check(source: &str, width: u16, expected: &str) {
    let out = rust(source, width).unwrap();
    assert_eq!(out, expected, "at width {width}");
    assert_eq!(rust(&out, width).unwrap(), out, "second pass at width {width}");
}

/// Between items, after attributes and at the end of the file.
#[test]
fn comments_between_items_stay_beside_their_items() {
    let source = r#"// leading
use a::b; // after use

/// Doc.
#[derive(Debug)] // after attribute
struct S; // after struct
/* block before fn */
fn f() {} // after fn
// end of file
"#;
    check(source, 100, source);
}

/// After a `{`, between statements, after an `=` and before a `}`.
#[test]
fn comments_in_a_body_stay_where_they_were() {
    let source = r#"fn f() { // after brace
    // before let
    let x = 1; // after let
    let y = /* inline */ 2;
    let z = // after equals
        3;
    g(); /* block after call */
    // before closing brace
}
"#;
    check(source, 100, source);
    check(
        source,
        24,
        r#"fn f() { // after brace
  // before let
  // after let
  let x = 1;
  let y =
    /* inline */ 2;
  let z = // after equals
    3;
  g(); /* block after call */
  // before closing brace
}
"#,
    );
}

/// In parameters, arguments, arrays, tuples, fields, variants, generics and
/// use lists. A line comment keeps its list off one line.
#[test]
fn comments_in_lists_keep_their_lists_broken() {
    let source = r#"fn f(a: u8, // first
     b: u8 /* second */) {
    g(a, // a
      b);
    let v = [1, /* one */ 2, 3];
    let t = (a /* a */, b);
}
struct S {
    a: u8, // a
    // before b
    b: u8,
}
enum E {
    A, // a
    B /* b */,
}
fn h<T /* t */, U>() {}
use a::{b, // b
    c};
"#;
    check(
        source,
        100,
        r#"fn f(
    a: u8, // first
    b: u8 /* second */
) {
    g(
        a, // a
        b,
    );
    let v = [1, /* one */ 2, 3];
    let t = (a /* a */, b);
}
struct S {
    a: u8, // a
    // before b
    b: u8,
}
enum E {
    A, // a
    B /* b */,
}
fn h<T /* t */, U>() {}
use a::{
    b, // b
    c,
};
"#,
    );
    check(
        source,
        24,
        r#"fn f(
  a: u8, // first
  b: u8 /* second */
) {
  g(
    a, // a
    b,
  );
  let v = [
    1, /* one */ 2, 3,
  ];
  let t = (
    a /* a */, b,
  );
}
struct S {
  a: u8, // a
  // before b
  b: u8,
}
enum E {
  A, // a
  B /* b */,
}
fn h<T /* t */, U>() {}
use a::{
  b, // b
  c,
};
"#,
    );
}

/// In chains, struct literals, match arms, `if` and `else`, operators and
/// `where` clauses.
#[test]
fn comments_in_chains_arms_literals_and_signatures() {
    let source = r#"fn f() {
    let x = a // a
        .b() // b
        .c();
    let s = S { a: 1, // a
        b: 2 };
    match x {
        // before arm
        0 => 1, // zero
        1 if y /* guard */ => 2,
        _ => // after arrow
            3,
    }
    if a { // then
        b
    } else { // else
        c
    }
    let w = a + // plus
        b;
}
fn g<T>(t: T) // after params
where
    // before bound
    T: Copy, // after bound
{
}
"#;
    check(
        source,
        100,
        r#"fn f() {
    let x = a // a
        .b() // b
        .c();
    let s = S {
        a: 1, // a
        b: 2,
    };
    match x {
        // before arm
        0 => 1, // zero
        1 if y /* guard */ => 2,
        _ =>
            // after arrow
            3,
    }
    if a { // then
        b
    } else { // else
        c
    }
    let w = a
        + // plus
        b;
}
fn g<T>(
    t: T,
) // after params
where
    // before bound
    T: Copy, // after bound
{
}
"#,
    );
    check(
        source,
        24,
        r#"fn f() {
  let x = a // a
    .b() // b
    .c();
  let s = S {
    a: 1, // a
    b: 2,
  };
  match x {
    // before arm
    0 => 1, // zero
    1 if y /* guard */
    => 2,
    _ =>
      // after arrow
      3,
  }
  if a { // then
    b
  } else { // else
    c
  }
  let w = a
    + // plus
    b;
}
fn g<T>(
  t: T,
) // after params
where
  // before bound
  T: Copy, // after bound
{
}
"#,
    );
}

/// Beside a pattern and its guard, before the `=>`.
#[test]
fn comments_round_a_guard_keep_the_arrow_after_them() {
    let source = r#"fn f() {
    match x {
        1 if y /* guard */ => 2,
        3 /* pat */ => 4,
        5 if z // guard
            => 6,
        _ => 7,
    }
}
"#;
    check(
        source,
        100,
        r#"fn f() {
    match x {
        1 if y /* guard */ => 2,
        3 /* pat */ => 4,
        5 if z // guard
        => 6,
        _ => 7,
    }
}
"#,
    );
}

#[test]
fn an_own_line_comment_before_the_arrow_stays_on_its_line() {
    let source = r#"fn f() {
    match x {
        5 if z
            // own
            => 6,
        _ => 7,
    }
}
"#;
    check(
        source,
        100,
        r#"fn f() {
    match x {
        5 if z
        // own
        => 6,
        _ => 7,
    }
}
"#,
    );
}

#[test]
fn doc_comments_mix_with_attributes() {
    let source = r#"//! Inner doc.
//! More.

/** Block doc. */
#[inline] // why inline
/// Doc after attribute.
fn f() {
    //! Inner in a body.
    let x = 1;
}
"#;
    check(source, 100, source);
}

#[test]
fn a_comment_after_a_closure_head_puts_the_body_below() {
    let source = r#"fn f() {
    let g = |x| // after head
        x + 1;
    v.iter().map(|x| {
        // inside
        x
    });
}
"#;
    check(source, 100, source);
    check(
        source,
        24,
        r#"fn f() {
  let g = |x| // after head
    x + 1;
  v.iter().map(|x| {
    // inside
    x
  });
}
"#,
    );
}

/// At 24 the comment on the `let` moves above it. The one on the last line of
/// a statement written over several lines stays, as Šanû's check allows no
/// move there, and the layout keeps that statement's shape so that the next
/// pass does not move it either. A block comment never moves.
#[test]
fn a_trailing_comment_moves_above_a_line_too_long_where_the_check_allows() {
    let source = r#"fn f() {
    let x = compute(alpha, beta); // a comment long enough to pass the width
    let y = g(
        a,
    ); // trails a statement over several lines, so it stays
    h(alpha, beta); /* a block comment never moves at all */
}
"#;
    check(
        source,
        100,
        r#"fn f() {
    let x = compute(alpha, beta); // a comment long enough to pass the width
    let y = g(a); // trails a statement over several lines, so it stays
    h(alpha, beta); /* a block comment never moves at all */
}
"#,
    );
    check(
        source,
        24,
        r#"fn f() {
  // a comment long enough to pass the width
  let x = compute(
    alpha, beta,
  );
  let y = g(
    a,
  ); // trails a statement over several lines, so it stays
  h(
    alpha, beta,
  ); /* a block comment never moves at all */
}
"#,
    );
}

/// The check lets an arm's braces come or go only with no comment beside
/// them, and a comma before a closing bracket likewise.
#[test]
fn an_arm_comment_moves_but_not_beside_braces_or_the_last_comma() {
    let source = r#"fn f(x: u8) -> u8 {
    match x {
        0 => 1, // zero, a comment long enough to go over the narrow width
        1 => { 2 } // after the braces of an arm, which may come or go
        _ => 3, // the last arm keeps its comment beside its comma
    }
}
"#;
    check(
        source,
        100,
        r#"fn f(x: u8) -> u8 {
    match x {
        0 => 1, // zero, a comment long enough to go over the narrow width
        1 => 2, // after the braces of an arm, which may come or go
        _ => 3, // the last arm keeps its comment beside its comma
    }
}
"#,
    );
    check(
        source,
        24,
        r#"fn f(x: u8) -> u8 {
  match x {
    // zero, a comment long enough to go over the narrow width
    0 => 1,
    1 => {
      2
    } // after the braces of an arm, which may come or go
    _ => 3, // the last arm keeps its comment beside its comma
  }
}
"#,
    );
}

/// A line still too long at a narrow width breaks at a space beside a block
/// comment; a block comment that runs onto later lines takes them with it.
#[test]
fn a_narrow_line_breaks_beside_a_block_comment() {
    check(
        "/* comment 1 */ use std::{};\n",
        24,
        "/* comment 1 */\nuse std::{};\n",
    );
    let source = r#"pub fn foo() -> fmt::Result /*
                             *
                             */
{
    panic!()
}
"#;
    check(
        source,
        24,
        r#"pub fn foo()
  -> fmt::Result /*
                      *
                      */
{
  panic!()
}
"#,
    );
}

/// Wide characters count as two columns when a trailing comment decides
/// whether its line is too long.
#[test]
fn a_comment_of_wide_characters_moves_above_its_line() {
    check(
        "impl S {\n    fn f1() {} // こんにちは\n}\n",
        24,
        "impl S {\n  // こんにちは\n  fn f1() {}\n}\n",
    );
}
