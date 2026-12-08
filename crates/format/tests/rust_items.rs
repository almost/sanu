//! The Rust rules for items, one construct at a time, at width 100 (where a
//! case matches rustfmt 1.100.1 with the options `bin/format-compare rust`
//! uses, unless its comment says otherwise) and at a narrow width. Function
//! bodies still print through the stub.

use sanu_format::rust;

/// SOURCE laid out at WIDTH gives EXPECTED, and laying that out again
/// changes nothing.
#[track_caller]
fn check(source: &str, width: u16, expected: &str) {
    let out = rust(source, width).unwrap();
    assert_eq!(out, expected, "at width {width}");
    assert_eq!(rust(&out, width).unwrap(), out, "second pass at width {width}");
}

// ------------------------------------------------------------ item lists

#[test]
fn blank_lines_between_items_stay_but_never_more_than_one() {
    check(
        "\n\nuse a::b;\n\n\n\nfn f() {}\nstruct S;\n",
        100,
        "use a::b;\n\nfn f() {}\nstruct S;\n",
    );
}

#[test]
fn no_blank_line_after_a_brace_or_before_one_except_after_a_mods() {
    check(
        "impl A {\n\n    fn a() {}\n\n\n    fn b() {}\n\n}\nmod m {\n\n    fn a() {}\n\n}\n",
        100,
        "impl A {\n    fn a() {}\n\n    fn b() {}\n}\nmod m {\n\n    fn a() {}\n}\n",
    );
}

#[test]
fn an_inner_doc_comment_keeps_the_blank_line_after_it() {
    check(
        "//! Inner\n\n/// Outer\nfn f() {}\n",
        100,
        "//! Inner\n\n/// Outer\nfn f() {}\n",
    );
}

// ------------------------------------------------------------ use, mod, extern crate

#[test]
fn use_lists_stay_on_one_line_when_they_fit() {
    check(
        "use std::collections::{HashMap,HashSet};\npub(crate) use self::inner::{Thing as Other, *};\nuse super::{};\n",
        100,
        "use std::collections::{HashMap, HashSet};\npub(crate) use self::inner::{Thing as Other, *};\nuse super::{};\n",
    );
}

#[test]
fn a_long_use_list_fills_lines_with_a_trailing_comma() {
    check(
        "use aaaaaaaaaaaaa::bbbbbbbbbbbbbbbbbbbbbbbbb::{cccccccccccccccc, dddddddddddddddddd, eeeeeeeeeeeeeeee, ffffffffffff, gggggggggg};\n",
        100,
        "use aaaaaaaaaaaaa::bbbbbbbbbbbbbbbbbbbbbbbbb::{\n    cccccccccccccccc, dddddddddddddddddd, eeeeeeeeeeeeeeee, ffffffffffff, gggggggggg,\n};\n",
    );
    check(
        "use std::collections::{HashMap, HashSet};\n",
        32,
        "use std::collections::{\n  HashMap, HashSet,\n};\n",
    );
}

#[test]
fn rustfmt_lets_a_use_list_run_three_columns_over() {
    let source = "use aaaaaaaaaaaaaaa::{bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb, ccccccccccccccccccccccccccccccc, ddddddddddd};\n";
    assert_eq!(source.len() - 1, 103);
    check(source, 100, source);
    let source = source.replace("ddd}", "dddd}");
    check(
        &source,
        100,
        "use aaaaaaaaaaaaaaa::{\n    bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb, ccccccccccccccccccccccccccccccc, dddddddddddd,\n};\n",
    );
}

#[test]
fn a_use_list_holding_a_list_breaks_with_paths_on_their_own_lines() {
    check(
        "use crate::{a, b::{c, d}, e, f};\n",
        100,
        "use crate::{\n    a,\n    b::{c, d},\n    e, f,\n};\n",
    );
}

#[test]
fn modules_and_extern_crates() {
    check(
        "mod a;\npub mod b { fn f() {} }\npub(crate) mod c {}\nextern crate foo;\npub extern crate bar as baz;\n",
        100,
        "mod a;\npub mod b {\n    fn f() {}\n}\npub(crate) mod c {}\nextern crate foo;\npub extern crate bar as baz;\n",
    );
}

// ------------------------------------------------------------ functions

#[test]
fn signatures_on_one_line_when_they_fit() {
    check(
        "async fn g<'a, T: Clone + Send>(&'a mut self, x: &'a T) -> Option<&'a T> { None }\n",
        100,
        "async fn g<'a, T: Clone + Send>(&'a mut self, x: &'a T) -> Option<&'a T> {\n    None\n}\n",
    );
    check(
        "fn p(self: Box<Self>, mut q: u8, (a, b): (u8, u8), #[cfg(x)] r: u8) {}\n",
        100,
        "fn p(self: Box<Self>, mut q: u8, (a, b): (u8, u8), #[cfg(x)] r: u8) {}\n",
    );
}

#[test]
fn qualifiers_keep_their_order_and_their_abi() {
    // rustfmt, told not to write the ABI, drops `"C"`; the formatter keeps
    // every token.
    check(
        "pub(crate)   const unsafe extern \"C\" fn f() {}\n",
        100,
        "pub(crate) const unsafe extern \"C\" fn f() {}\n",
    );
}

#[test]
fn parameters_go_one_to_a_line_with_a_trailing_comma_when_they_do_not_fit() {
    check(
        "fn long_name_for_a_function_xxxxxxxx(first_argument: FirstType, second_argument: SecondType) -> ReturnType { x }\n",
        100,
        "fn long_name_for_a_function_xxxxxxxx(\n    first_argument: FirstType,\n    second_argument: SecondType,\n) -> ReturnType {\n    x\n}\n",
    );
    // Narrow: generics that fit stay, and the empty body takes two lines.
    check(
        "fn g<'a, T>(x: &'a T, y: u8) {}\n",
        24,
        "fn g<'a, T>(\n  x: &'a T,\n  y: u8,\n) {\n}\n",
    );
}

#[test]
fn generics_that_do_not_fit_break_and_so_do_the_parameters() {
    check(
        "pub fn very_long_function_name_here<TTTTTTTTTTTTTTTTTTTTT: Clone, UUUUUUUUUUUUUUUUUUUUUUUUU: Debug, V>(a: u8) {}\n",
        100,
        "pub fn very_long_function_name_here<\n    TTTTTTTTTTTTTTTTTTTTT: Clone,\n    UUUUUUUUUUUUUUUUUUUUUUUUU: Debug,\n    V,\n>(\n    a: u8,\n) {\n}\n",
    );
}

#[test]
fn where_clauses_take_their_own_lines() {
    // rustfmt also puts a comma after the last predicate, which Šanû's Rust
    // check refuses (it allows an added comma only before a closing
    // bracket).
    check(
        "fn h<T, U>(t: T, u: U) -> T where T: Clone + Default, U: Into<T> { t }\n",
        100,
        "fn h<T, U>(t: T, u: U) -> T\nwhere\n    T: Clone + Default,\n    U: Into<T>\n{\n    t\n}\n",
    );
    check(
        "fn k<T>(t: T) where T: Clone, {}\n",
        100,
        "fn k<T>(t: T)\nwhere\n    T: Clone,\n{\n}\n",
    );
    check("fn f<T>() where T: X;\n", 100, "fn f<T>()\nwhere\n    T: X;\n");
}

#[test]
fn where_follows_the_parenthesis_of_broken_parameters_with_no_return_type() {
    check(
        "fn long_name_for_a_function_without_return(first_argument: FirstType, second: SecondType) -> R where T: Clone, { x }\n",
        100,
        "fn long_name_for_a_function_without_return(first_argument: FirstType, second: SecondType) -> R\nwhere\n    T: Clone,\n{\n    x\n}\n",
    );
    check(
        "fn long_name_for_a_function_without_return_xxxxxxxxxxxxx(first_argument: FirstType, second: SecondType) where T: Clone, { x }\n",
        100,
        "fn long_name_for_a_function_without_return_xxxxxxxxxxxxx(\n    first_argument: FirstType,\n    second: SecondType,\n) where\n    T: Clone,\n{\n    x\n}\n",
    );
}

#[test]
fn attributes_on_parameters() {
    check(
        "fn add(#[cfg(something)] #[deny(C)] x: i32, y: i32) -> i32 { x + y }\n",
        100,
        "fn add(\n    #[cfg(something)]\n    #[deny(C)]\n    x: i32,\n    y: i32,\n) -> i32 {\n    x + y\n}\n",
    );
    check(
        "trait Trait { fn foo(&self, /// some docs\n bar: String); }\n",
        100,
        "trait Trait {\n    fn foo(\n        &self,\n        /// some docs\n        bar: String,\n    );\n}\n",
    );
}

// ------------------------------------------------------------ structs and enums

#[test]
fn structs_unit_tuple_and_named() {
    check(
        "pub struct Unit;\nstruct Tuple(pub u8, String);\nstruct Named<T> { pub a: T, b: u8,\n\n    c: Vec<T> }\nstruct Empty {}\n",
        100,
        "pub struct Unit;\nstruct Tuple(pub u8, String);\nstruct Named<T> {\n    pub a: T,\n    b: u8,\n\n    c: Vec<T>,\n}\nstruct Empty {}\n",
    );
}

#[test]
fn a_tuple_struct_breaks_like_an_argument_list() {
    check(
        "pub struct LongTuple(pub VeryLongTypeName, AnotherVeryLongTypeName, YetAnotherVeryLongTypeName, Last);\n",
        100,
        "pub struct LongTuple(\n    pub VeryLongTypeName,\n    AnotherVeryLongTypeName,\n    YetAnotherVeryLongTypeName,\n    Last,\n);\n",
    );
    check(
        "struct T(#[x] pub u8, u16);\n",
        100,
        "struct T(#[x] pub u8, u16);\n",
    );
}

#[test]
fn a_where_clause_on_a_struct() {
    check(
        "struct Named<T> where T: Clone { a: T }\nstruct B<T>(T) where T: X;\n",
        100,
        "struct Named<T>\nwhere\n    T: Clone\n{\n    a: T,\n}\nstruct B<T>(T)\nwhere\n    T: X;\n",
    );
}

#[test]
fn unions_lay_out_like_structs() {
    check("union U { a: u8, b: u16 }\n", 100, "union U {\n    a: u8,\n    b: u16,\n}\n");
}

#[test]
fn enum_variants_go_one_to_a_line() {
    check(
        "enum E { A = 1, B(u8, u16), C { x: u8, y: u16 }, D }\n",
        100,
        "enum E {\n    A = 1,\n    B(u8, u16),\n    C { x: u8, y: u16 },\n    D,\n}\n",
    );
    check(
        "pub enum WithAttributes { #[default] A, /// Doc\nB }\n",
        100,
        "pub enum WithAttributes {\n    #[default]\n    A,\n    /// Doc\n    B,\n}\n",
    );
}

#[test]
fn struct_variants_share_a_line_within_struct_variant_width() {
    check(
        "enum E { B { xxxxxxxxxxxxxxxxxxxxxxx: u8, y: u8 }, C { xxxxxxxxxxxxxxxxxxxxxxxxx: u8, y: u8 } }\n",
        100,
        "enum E {\n    B {\n        xxxxxxxxxxxxxxxxxxxxxxx: u8,\n        y: u8,\n    },\n    C {\n        xxxxxxxxxxxxxxxxxxxxxxxxx: u8,\n        y: u8,\n    },\n}\n",
    );
    // Alone, the first fits; with a variant that takes more than one line
    // beside it, every struct variant breaks.
    check(
        "enum E { B { xxxxxxxxxxxxxxxxxxxxxxx: u8, y: u8 } }\n",
        100,
        "enum E {\n    B { xxxxxxxxxxxxxxxxxxxxxxx: u8, y: u8 },\n}\n",
    );
}

// ------------------------------------------------------------ traits and impls

#[test]
fn traits_with_supertraits_and_associated_items() {
    check(
        "pub trait T: Clone + Send { type X: Y; const C: u8 = 1; fn f(&self) -> u8; fn g() {} }\nunsafe auto trait A {}\ntrait Alias = Clone + Send;\n",
        100,
        "pub trait T: Clone + Send {\n    type X: Y;\n    const C: u8 = 1;\n    fn f(&self) -> u8;\n    fn g() {}\n}\nunsafe auto trait A {}\ntrait Alias = Clone + Send;\n",
    );
}

#[test]
fn impls_generic_negative_unsafe_and_inherent() {
    check(
        "impl<T> !Send for X<T> {}\nunsafe impl<T: Clone> Trait for Wrapper<T> { fn f(&self) {} }\nimpl Inherent { pub fn new() -> Self { Self } }\n",
        100,
        "impl<T> !Send for X<T> {}\nunsafe impl<T: Clone> Trait for Wrapper<T> {\n    fn f(&self) {}\n}\nimpl Inherent {\n    pub fn new() -> Self {\n        Self\n    }\n}\n",
    );
}

#[test]
fn a_long_impl_header_breaks_before_the_trait_or_for_and_puts_the_brace_on_its_own_line() {
    check(
        "impl<ExcessivelyLongGenericName, AnotherExcessivelyLongGenericName> SomeTrait<ExcessivelyLongGenericName> for Bar {}\n",
        100,
        "impl<ExcessivelyLongGenericName, AnotherExcessivelyLongGenericName>\n    SomeTrait<ExcessivelyLongGenericName> for Bar\n{\n}\n",
    );
    check(
        "unsafe impl<T: Clone> Trait for Wrapper<T> { fn f(&self) {} }\n",
        32,
        "unsafe impl<T: Clone> Trait\n  for Wrapper<T>\n{\n  fn f(&self) {}\n}\n",
    );
}

#[test]
fn generics_that_break_put_a_traits_brace_on_its_own_line() {
    check(
        "pub trait Fooooooooooooooooooooooooooooo<Aaaaaaaaaaaaaaaaaaaaaaa, Bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb, Cc> { fn a(); }\n",
        100,
        "pub trait Fooooooooooooooooooooooooooooo<\n    Aaaaaaaaaaaaaaaaaaaaaaa,\n    Bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb,\n    Cc,\n>\n{\n    fn a();\n}\n",
    );
}

// ------------------------------------------------------------ the rest

#[test]
fn type_aliases_consts_and_statics() {
    check(
        "type A<T> = B<T>;\nconst X: u8 = 1;\npub static mut Y: &str = \"y\";\n",
        100,
        "type A<T> = B<T>;\nconst X: u8 = 1;\npub static mut Y: &str = \"y\";\n",
    );
}

#[test]
fn a_value_that_does_not_fit_goes_on_the_next_line_when_it_fits_there() {
    check(
        "const AAAAAAAAAAAAAAAAAAAAAAAAAA: &str = \"bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb\";\n",
        100,
        "const AAAAAAAAAAAAAAAAAAAAAAAAAA: &str =\n    \"bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb\";\n",
    );
    check(
        "type Aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa = Bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb;\n",
        100,
        "type Aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa =\n    Bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb;\n",
    );
    // A string too long for the next line too stays after the `=`.
    check(
        "const X: &str = \"a string that is long enough that it cannot fit\";\n",
        40,
        "const X: &str = \"a string that is long enough that it cannot fit\";\n",
    );
}

#[test]
fn extern_blocks_keep_their_abi() {
    check(
        "extern \"C\" { fn g(x: u8) -> u8; static S: u8; }\nunsafe extern \"C\" { pub fn v(fmt: *const u8, ...); }\n",
        100,
        "extern \"C\" {\n    fn g(x: u8) -> u8;\n    static S: u8;\n}\nunsafe extern \"C\" {\n    pub fn v(fmt: *const u8, ...);\n}\n",
    );
    check(
        "unsafe extern \"C\" { pub fn v(fmt: *const u8, ...); }\n",
        24,
        "unsafe extern \"C\" {\n  pub fn v(\n    fmt: *const u8,\n    ...\n  );\n}\n",
    );
}

#[test]
fn macros_keep_their_tokens_and_lines() {
    // Out of scope: rustfmt lays out the body of `macro_rules!`. Lines keep
    // their indent from the macro's first line.
    check(
        "#[macro_export]  #[doc(hidden)]\nmacro_rules!   n {\n        () => {}\n    }\nm! { x y }\n",
        100,
        "#[macro_export]\n#[doc(hidden)]\nmacro_rules!   n {\n        () => {}\n    }\nm! { x y }\n",
    );
    check(
        "mod m {\n        macro_rules! n {\n            () => {}\n        }\n}\n",
        100,
        "mod m {\n    macro_rules! n {\n        () => {}\n    }\n}\n",
    );
}

// ------------------------------------------------------------ attributes

#[test]
fn attributes_go_one_to_a_line_with_rustfmts_spacing() {
    check(
        "#![allow(dead_code)]\n/// Outer doc\n#[derive(Debug,Clone)]  #[serde(rename_all=\"camelCase\")]\npub struct S;\n#[doc = \"x\"] #[must_use] fn h() {}\n",
        100,
        "#![allow(dead_code)]\n/// Outer doc\n#[derive(Debug, Clone)]\n#[serde(rename_all = \"camelCase\")]\npub struct S;\n#[doc = \"x\"]\n#[must_use]\nfn h() {}\n",
    );
}

#[test]
fn a_long_attribute_breaks_like_a_call_without_a_trailing_comma() {
    check(
        "#[foo(aaaaaaaaaaaaaaaaaaaaaaaaa, bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb, cccccccccccccccccc)]\nfn g() {}\n",
        100,
        "#[foo(\n    aaaaaaaaaaaaaaaaaaaaaaaaa,\n    bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb,\n    cccccccccccccccccc\n)]\nfn g() {}\n",
    );
    // A lone list hugs the parentheses.
    check(
        "#[cfg(any(target_os = \"linux\", target_os = \"macos\", target_os = \"freebsd\", target_os = \"netbsd\"))]\nfn f() {}\n",
        100,
        "#[cfg(any(\n    target_os = \"linux\",\n    target_os = \"macos\",\n    target_os = \"freebsd\",\n    target_os = \"netbsd\"\n))]\nfn f() {}\n",
    );
    check(
        "#[derive(Debug, Clone, Copy)]\nstruct S;\n",
        20,
        "#[derive(\n  Debug,\n  Clone,\n  Copy\n)]\nstruct S;\n",
    );
}

#[test]
fn rustfmt_skip_leaves_an_item_as_written() {
    check(
        "#[rustfmt::skip]\nfn   skipped ( ) { }\n",
        100,
        "#[rustfmt::skip]\nfn   skipped ( ) { }\n",
    );
    check(
        "#[rustfmt::skip::attributes(other)]\nfn main() {\n    #[other(a,\n  b)]\n    struct S {}\n}\n",
        100,
        "#[rustfmt::skip::attributes(other)]\nfn main() {\n    #[other(a,\n  b)]\n    struct S {}\n}\n",
    );
}

#[test]
fn a_bound_keeps_the_marks_written_before_it() {
    check(
        "fn f() where i32: !Copy, {}\ntrait T: ~const A + !B {}\n",
        100,
        "fn f()\nwhere\n    i32: !Copy,\n{\n}\ntrait T: ~const A + !B {}\n",
    );
}
