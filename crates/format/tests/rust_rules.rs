//! The Rust rules for types, patterns, paths and literals, one construct at a
//! time, at width 100 (where each case matches rustfmt 1.100.1 with the
//! options `bin/format-compare rust` uses) and at a narrow width.
//!
//! Statements still print through the stub, so these cases go through a
//! small spec of their own that lays out a top-level `let` and a bare `type`
//! item and hands every other node to the Rust rules. Items are in
//! `rust_items.rs`.

use ruff_formatter::prelude::*;
use ruff_formatter::{FormatResult, IndentStyle, write};
use sanu_format::shared::lines;
use sanu_format::{Formatter, Spec, format_spec, node, rust, tree};
use tree_sitter::Node;

static SPEC: Spec = Spec {
    name: "Rust (test)",
    grammar: || tree_sitter_rust_orchard::LANGUAGE.into(),
    indent_style: IndentStyle::Space,
    indent_width: 4,
    rules,
    keep_inside: |kind| {
        matches!(
            kind,
            "line_comment" | "block_comment" | "string_literal" | "raw_string_literal" | "char_literal"
        )
    },
    leave_alone: |_| false,
    comments: rust::COMMENTS,
};

/// `let PATTERN: TYPE = VALUE;` and `type NAME = TYPE;` on one line each,
/// everything inside them through the Rust rules.
fn rules<'a>(n: Node<'a>, f: &mut Formatter<'_, '_, 'a>) -> FormatResult<()> {
    match n.kind() {
        "source_file" => write!(f, [lines(&tree::named(n))]),
        "let_declaration" => {
            write!(f, [token("let ")])?;
            if tree::of_kind(n, "mutable_specifier").is_some() {
                write!(f, [token("mut ")])?;
            }
            write!(f, [node(tree::field(n, "pattern").unwrap())])?;
            if let Some(ty) = tree::field(n, "type") {
                write!(f, [token(": "), node(ty)])?;
            }
            if let Some(value) = tree::field(n, "value") {
                write!(f, [token(" = "), node(value)])?;
            }
            write!(f, [token(";")])
        }
        "type_item" => write!(
            f,
            [
                token("type "),
                node(tree::field(n, "name").unwrap()),
                token(" = "),
                node(tree::field(n, "type").unwrap()),
                token(";")
            ]
        ),
        _ => (rust::SPEC.rules)(n, f),
    }
}

fn format(source: &str, width: u16) -> String {
    format_spec(&SPEC, source, width).unwrap()
}

/// SOURCE laid out at WIDTH gives EXPECTED, and laying that out again
/// changes nothing.
#[track_caller]
fn check(source: &str, width: u16, expected: &str) {
    let out = format(source, width);
    assert_eq!(out, expected, "at width {width}");
    assert_eq!(format(&out, width), out, "second pass at width {width}");
}

// ------------------------------------------------------------------ types

#[test]
fn generic_arguments_break_one_to_a_line_with_a_trailing_comma() {
    let source = "type T = HashMap < String , Vec<u8> >;\n";
    check(source, 100, "type T = HashMap<String, Vec<u8>>;\n");
    check(
        source,
        24,
        "type T = HashMap<\n    String,\n    Vec<u8>,\n>;\n",
    );
}

#[test]
fn a_lone_tuple_argument_hugs_the_angle_brackets() {
    let source = "type T = Option<(Aaaaaaaa, Bbbbbbbbb, Ccccccc)>;\n";
    check(source, 100, "type T = Option<(Aaaaaaaa, Bbbbbbbbb, Ccccccc)>;\n");
    check(
        source,
        30,
        "type T = Option<(\n    Aaaaaaaa,\n    Bbbbbbbbb,\n    Ccccccc,\n)>;\n",
    );
}

#[test]
fn associated_type_bindings_and_lifetimes() {
    let source = "let x: Foo<'a, T, Item = u8> = y;\nlet x: Option<&'static str> = y;\n";
    check(source, 100, source);
    check(
        "let x: Foo<'a, T, Item = u8> = y;\n",
        24,
        "let x: Foo<\n    'a,\n    T,\n    Item = u8,\n> = y;\n",
    );
}

#[test]
fn references_and_pointers() {
    let source = "let x: & 'a mut Vec < u8 > = y;\nlet x: * const  u8 = y;\nlet x: *mut ( u8 , u8 ) = y;\nlet x: &'a (u8, u8) = y;\n";
    let expected = "let x: &'a mut Vec<u8> = y;\nlet x: *const u8 = y;\nlet x: *mut (u8, u8) = y;\nlet x: &'a (u8, u8) = y;\n";
    check(source, 100, expected);
    check(source, 30, expected);
}

#[test]
fn a_reference_to_a_reference_keeps_the_space_that_parts_the_two() {
    // rustfmt writes `&&u8`; `&&` could read as one token.
    check("let x: & &u8 = y;\nlet x: &&u8 = y;\n", 100, "let x: & &u8 = y;\nlet x: &&u8 = y;\n");
}

#[test]
fn tuples_break_like_an_argument_list() {
    let source = "type T = ( Aaaaaaaaaa , Bbbbbbbbbbb , Ccccccccc );\n";
    check(source, 100, "type T = (Aaaaaaaaaa, Bbbbbbbbbbb, Ccccccccc);\n");
    check(
        source,
        30,
        "type T = (\n    Aaaaaaaaaa,\n    Bbbbbbbbbbb,\n    Ccccccccc,\n);\n",
    );
}

#[test]
fn a_one_item_tuple_keeps_its_comma_and_parentheses_take_none() {
    check("type T = ( u8 , );\ntype U = ( u8 );\n", 100, "type T = (u8,);\ntype U = (u8);\n");
}

#[test]
fn arrays_slices_unit_and_never() {
    let source = "let x: [ u8 ; 4 ] = y;\nlet x: & [ u8 ] = y;\nlet x: ( ) = y;\nlet x: ! = y;\n";
    let expected = "let x: [u8; 4] = y;\nlet x: &[u8] = y;\nlet x: () = y;\nlet x: ! = y;\n";
    check(source, 100, expected);
}

#[test]
fn fn_pointers_break_their_parameters_like_a_signature() {
    let source = "let x: fn ( Aaaaaaaaaa , Bbbbbbbbbb ) -> Ccc = y;\n";
    check(source, 100, "let x: fn(Aaaaaaaaaa, Bbbbbbbbbb) -> Ccc = y;\n");
    check(
        source,
        30,
        "let x: fn(\n    Aaaaaaaaaa,\n    Bbbbbbbbbb,\n) -> Ccc = y;\n",
    );
}

#[test]
fn fn_pointers_keep_their_abi_and_take_no_comma_after_a_variadic() {
    // rustfmt drops the `"C"`, which would change the tokens.
    let source = "let x: unsafe extern \"C\" fn ( a : u8 , ... ) -> ! = y;\n";
    check(source, 100, "let x: unsafe extern \"C\" fn(a: u8, ...) -> ! = y;\n");
    check(
        source,
        24,
        "let x: unsafe extern \"C\" fn(\n    a: u8,\n    ...\n) -> ! = y;\n",
    );
}

#[test]
fn impl_and_dyn_bounds_break_before_each_plus() {
    let source = "type T = Box < dyn Error + Send + Sync + 'static >;\nlet x: impl Fn ( u8 ) -> u8 + Send = y;\n";
    check(
        source,
        100,
        "type T = Box<dyn Error + Send + Sync + 'static>;\nlet x: impl Fn(u8) -> u8 + Send = y;\n",
    );
    check(
        "type T = Box<dyn Fn(Aaaaa) -> Dd + Send + 'a>;\n",
        24,
        "type T = Box<\n    dyn Fn(Aaaaa) -> Dd\n        + Send\n        + 'a,\n>;\n",
    );
}

#[test]
fn qualified_paths_and_higher_ranked_bounds() {
    let source = "let x: < T as Iterator > :: Item = y;\nlet x: for < 'a > fn ( & 'a u8 ) = y;\nlet x: dyn for<'a> Fn(&'a u8) -> &'a u8 = y;\n";
    let expected = "let x: <T as Iterator>::Item = y;\nlet x: for<'a> fn(&'a u8) = y;\nlet x: dyn for<'a> Fn(&'a u8) -> &'a u8 = y;\n";
    check(source, 100, expected);
}

// --------------------------------------------------------------- patterns

#[test]
fn bindings_with_ref_mut_and_at() {
    let source = "let ref   mut   x @ 1 ..= 5 = y;\nlet mut x = y;\nlet & mut ( a , b ) = y;\n";
    let expected = "let ref mut x @ 1..=5 = y;\nlet mut x = y;\nlet &mut (a, b) = y;\n";
    check(source, 100, expected);
    check(source, 24, expected);
}

#[test]
fn literals_wildcards_and_ranges_in_patterns() {
    let source = "let ( - 1 ..= 1 , _ , 'a'..='z' , b'x' ) = y;\n";
    check(source, 100, "let (-1..=1, _, 'a'..='z', b'x') = y;\n");
}

#[test]
fn struct_patterns_share_a_line_only_within_struct_lit_width() {
    // The fields take 14 columns, within rustfmt's 18.
    check("let Foo{bar,baz,quux}=x;\n", 100, "let Foo { bar, baz, quux } = x;\n");
    // 22 columns: one to a line, with a trailing comma.
    check(
        "let Foo { aaa, bbb, ccc, ddd, eee } = x;\n",
        100,
        "let Foo {\n    aaa,\n    bbb,\n    ccc,\n    ddd,\n    eee,\n} = x;\n",
    );
}

#[test]
fn struct_patterns_with_a_rest_take_no_comma_after_it() {
    check("let Foo { aaa, bbb, ccc, .. } = x;\n", 100, "let Foo { aaa, bbb, ccc, .. } = x;\n");
    // The fields fit in 18 columns, but not with the `..`.
    check(
        "let Foo { aaa, bbb, ccc, ddd, .. } = x;\n",
        100,
        "let Foo {\n    aaa, bbb, ccc, ddd, ..\n} = x;\n",
    );
    check(
        "let Foo { aaaaaaaaaaa: Some(x), bbbbbbbbbbbb: ref mut y, .. } = x;\n",
        100,
        "let Foo {\n    aaaaaaaaaaa: Some(x),\n    bbbbbbbbbbbb: ref mut y,\n    ..\n} = x;\n",
    );
    check("let Foo { .. } = x;\nlet Foo {} = x;\n", 100, "let Foo { .. } = x;\nlet Foo {} = x;\n");
    check(
        "let Foo :: < u8 > { a , .. } = x;\n",
        100,
        "let Foo::<u8> { a, .. } = x;\n",
    );
}

#[test]
fn struct_patterns_at_a_narrow_width() {
    check(
        "let Foo { aaa, bbb, ccc, .. } = x;\n",
        30,
        "let Foo {\n    aaa, bbb, ccc, ..\n} = x;\n",
    );
    check(
        "let Foo { aaa, bbb, ccc, .. } = x;\n",
        14,
        "let Foo {\n    aaa,\n    bbb,\n    ccc,\n    ..\n} = x;\n",
    );
}

#[test]
fn a_field_pattern_breaks_after_its_name_when_the_pattern_does_not_fit() {
    check(
        "let Foo { aaaaaaaaaaaa: Bar { b, c }, ref mut d, e: f } = x;\n",
        24,
        "let Foo {\n    aaaaaaaaaaaa: Bar {\n        b,\n        c,\n    },\n    ref mut d,\n    e: f,\n} = x;\n",
    );
    check(
        "let Foo { aaaaaaaaaaaa: bbbbbbbbbbbbbbb, c } = x;\n",
        24,
        "let Foo {\n    aaaaaaaaaaaa:\n        bbbbbbbbbbbbbbb,\n    c,\n} = x;\n",
    );
}

#[test]
fn tuple_and_tuple_struct_patterns_break_like_an_argument_list() {
    let source = "let Foo(aaaa, bbbbbbb, ccccc, ..) = x;\nlet (aaaa, bbbbbbb, ccccc) = x;\n";
    check(source, 100, source);
    check(
        source,
        24,
        "let Foo(\n    aaaa,\n    bbbbbbb,\n    ccccc,\n    ..,\n) = x;\nlet (\n    aaaa,\n    bbbbbbb,\n    ccccc,\n) = x;\n",
    );
    check("let ( a , ) = x;\nlet (..) = x;\nlet Foo() = x;\n", 100, "let (a,) = x;\nlet (..) = x;\nlet Foo() = x;\n");
}

#[test]
fn a_lone_struct_or_tuple_hugs_a_tuple_structs_parentheses() {
    check(
        "let Some(Foo { aaaaa, bbbbbb, ccccc }) = x;\n",
        100,
        "let Some(Foo {\n    aaaaa,\n    bbbbbb,\n    ccccc,\n}) = x;\n",
    );
    check(
        "let Some((aaaaa, bbbbbb, cc)) = x;\n",
        24,
        "let Some((\n    aaaaa,\n    bbbbbb,\n    cc,\n)) = x;\n",
    );
}

#[test]
fn slice_patterns_share_a_line_only_within_array_width() {
    check("let [ first , .. , last ] = x;\n", 100, "let [first, .., last] = x;\n");
    // 85 columns of items: over rustfmt's 60, though the line would fit.
    check(
        "let [aaaaaaaaaaaaaaaaaa, bbbbbbbbbbbbbbbbbbbbbb, cccccccccccccccccccc, dddd, rest @ ..] = x;\n",
        100,
        "let [\n    aaaaaaaaaaaaaaaaaa,\n    bbbbbbbbbbbbbbbbbbbbbb,\n    cccccccccccccccccccc,\n    dddd,\n    rest @ ..,\n] = x;\n",
    );
}

#[test]
fn or_patterns_of_short_alternatives_fill_each_line() {
    check("let (A|B) = x;\n", 100, "let (A | B) = x;\n");
    check(
        "let (Aaa | Bbb | Ccc | Ddd | Eee | Fff | Ggg) = y;\n",
        30,
        "let (Aaa | Bbb | Ccc | Ddd\n| Eee | Fff | Ggg) = y;\n",
    );
}

#[test]
fn or_patterns_of_long_alternatives_go_one_to_a_line() {
    let source = "let (Fooo::Aaaa(x) | Fooo::Bbbb(x) | Fooo::Cccc(x)) = y;\n";
    check(source, 100, source);
    check(
        source,
        30,
        "let (Fooo::Aaaa(x)\n| Fooo::Bbbb(x)\n| Fooo::Cccc(x)) = y;\n",
    );
}

// ------------------------------------------------------ paths and literals

#[test]
fn paths_and_turbofish_in_expressions() {
    let source = "let x = Vec :: < u8 > :: new;\nlet x = std :: mem :: size_of :: < u8 >;\nlet x = < T as Default > :: default;\n";
    let expected = "let x = Vec::<u8>::new;\nlet x = std::mem::size_of::<u8>;\nlet x = <T as Default>::default;\n";
    check(source, 100, expected);
}

#[test]
fn literals_print_byte_for_byte() {
    let source = "let x = \"two  spaces\\n\";\nlet x = r#\"raw \"string\"\"#;\nlet x = b\"bytes\";\nlet x = br\"raw bytes\";\nlet x = 'c';\nlet x = b'\\x7f';\nlet x = 1_000u32;\nlet x = 0x_ff_u8;\nlet x = 1.5e3f64;\nlet x = true;\n";
    check(source, 100, source);
    check(source, 10, source);
}

#[test]
fn a_string_over_lines_is_never_split_or_joined() {
    let source = "let x = r#\"line one\n   line  two\"#;\nlet y = \"a\\\n    b\";\n";
    check(source, 100, source);
    check(source, 10, source);
}
