//! The same as `relayout.rs`, for CSS. Rules and declarations always start a line, so
//! what the old side takes is where a value or the inside of a function breaks.

mod shown;

use sanu::diff::{OldBreaks, diff};
use sanu::language::Language;
use sanu::rows::Cell;
use shown::show;

#[track_caller]
fn assert_rows(old: &str, new: &str, width: u16, breaks: OldBreaks, expected: &[&str]) {
    let diff = diff(old, new, Some(Language::Css), width);
    assert_eq!(show(&diff), expected);
    assert_eq!(diff.old_breaks, breaks);
}

/// Each row as its old text and its new text, without marks.
#[track_caller]
fn assert_texts(old: &str, new: &str, width: u16, breaks: OldBreaks, expected: &[(&str, &str)]) {
    let diff = diff(old, new, Some(Language::Css), width);
    let rows: Vec<(&str, &str)> = diff
        .rows
        .iter()
        .map(|row| (text(row.old.as_ref()), text(row.new.as_ref())))
        .collect();
    assert_eq!(rows, expected);
    assert_eq!(diff.old_breaks, breaks);
}

#[test]
fn a_value_that_wraps_on_the_new_side_wraps_on_the_old() {
    let old = ".a {\n  font-family: Inter, Roboto, Arial, sans-serif;\n}\n";
    let new = ".a {\n  font-family: \"Inter Variable\", Roboto, Arial, sans-serif;\n}\n";
    // On its own, the old value fits on the line after the colon.
    assert_rows(
        old,
        new,
        40,
        OldBreaks::Copied,
        &[
            "  .a {",
            "    font-family:",
            "~     [Inter], Roboto, Arial, =>     [\"Inter Variable\"], Roboto, Arial,",
            "      sans-serif;",
            "  }",
        ],
    );
    assert_rows(
        new,
        old,
        40,
        OldBreaks::Copied,
        &[
            "  .a {",
            "    font-family:",
            "~     [\"Inter Variable\"], Roboto, Arial, sans-serif; =>     [Inter], Roboto, Arial, sans-serif;",
            "  }",
        ],
    );
    let row = "~   font-family: [Inter], Roboto, Arial, sans-serif; =>   \
                 font-family: [\"Inter Variable\"], Roboto, Arial, sans-serif;";
    assert_rows(old, new, 80, OldBreaks::Own, &["  .a {", row, "  }"]);
}

#[test]
fn a_function_that_fits_on_the_new_side_joins_on_the_old() {
    let old = ".a {\n  width: calc(100% - var(--gutter-width-large));\n}\n";
    let new = ".a {\n  width: calc(100% - var(--gap));\n}\n";
    // The old side alone breaks inside `calc(`, and the spaces round `-` stay.
    let row = "~   width: calc(100% - var([--gutter-width-large])); =>   \
                 width: calc(100% - var([--gap]));";
    assert_rows(old, new, 40, OldBreaks::Copied, &["  .a {", row, "  }"]);
    assert_rows(
        new,
        old,
        40,
        OldBreaks::Copied,
        &[
            "  .a {",
            "    width: calc(",
            "      100% -",
            "~     var([--gap]) =>     var([--gutter-width-large])",
            "    );",
            "  }",
        ],
    );
    assert_rows(old, new, 80, OldBreaks::Own, &["  .a {", row, "  }"]);
}

#[test]
fn one_selector_of_a_list_changed() {
    let old = ".header .nav a:hover, .footer .links a:focus-visible {\n  color: red;\n}\n";
    let new = ".header .nav a:hover, .footer .list a:focus-visible {\n  color: red;\n}\n";
    // Each selector has a line of its own on both sides, at any width.
    for width in [40, 80] {
        assert_texts(
            old,
            new,
            width,
            OldBreaks::Own,
            &[
                (".header .nav a:hover,", ".header .nav a:hover,"),
                (
                    ".footer .links a:focus-visible {",
                    ".footer .list a:focus-visible {",
                ),
                ("  color: red;", "  color: red;"),
                ("}", "}"),
            ],
        );
    }
}

#[test]
fn an_inserted_declaration_has_a_row_of_its_own() {
    let old = ".a {\n  margin: 0 auto;\n  width: calc(100% - var(--gutter-width-large));\n}\n";
    let new = ".a {\n  margin: 0 auto;\n  padding: 0 1rem;\n  width: calc(100% - var(--gap));\n}\n";
    let row = "~   width: calc(100% - var([--gutter-width-large])); =>   \
                 width: calc(100% - var([--gap]));";
    let expected = [
        "  .a {",
        "    margin: 0 auto;",
        "+   [padding: 0 1rem;]",
        row,
        "  }",
    ];
    assert_rows(old, new, 40, OldBreaks::Copied, &expected);
    assert_rows(old, new, 80, OldBreaks::Own, &expected);
}

#[test]
fn a_line_far_too_long_to_join_keeps_the_old_layout() {
    let old = ".a {\n  font-family: system-ui, -apple-system, BlinkMacSystemFont, \"Segoe UI\", \
               Roboto, Oxygen, Ubuntu, Cantarell, \"Open Sans\", \"Helvetica Neue\", Helvetica, \
               Arial, sans-serif;\n}\n";
    let new = ".a {\n  font-family: system-ui, sans-serif;\n}\n";
    // Joining the colon's line to the next would make a line of over 150 columns.
    let row = "~     system-ui, [-apple-system, BlinkMacSystemFont, \"Segoe UI\", Roboto, \
               Oxygen, Ubuntu, Cantarell, \"Open Sans\", \"Helvetica Neue\", Helvetica, Arial,] \
               sans-serif; =>   font-family: system-ui, sans-serif;";
    for width in [40, 80] {
        assert_rows(
            old,
            new,
            width,
            OldBreaks::Own,
            &["  .a {", "-   font-family:", row, "  }"],
        );
    }
}

#[test]
fn a_selector_that_breaks_at_its_combinators_on_the_new_side_breaks_on_the_old() {
    let old = ".nav :is(.item, .link) .icon-label {\n  color: red;\n}\n";
    let new = ".nav :is(.item, .link) .icon-label .extra {\n  color: red;\n}\n";
    // On its own, the old selector fits on one line. Its two combinators take the
    // new side's breaks, and the new one has its mark next to its selector.
    assert_rows(
        old,
        new,
        40,
        OldBreaks::Copied,
        &[
            "  .nav",
            "    :is(.item, .link)",
            "~   .icon-label { =>   .icon-label",
            "+  [ .extra] {",
            "    color: red;",
            "  }",
        ],
    );
}

#[test]
fn a_selector_is_not_left_half_joined() {
    let old = ".nav :is(.item, .link) .icon-label .extra-thing {\n  color: red;\n}\n";
    let new = ".nav :is(.item, .link) .icon-label {\n  color: red;\n}\n";
    // The combinator that went has no partner, so its line break would stay while
    // the others joined. Biome breaks at all of them or none, so the old side keeps
    // its own.
    assert_rows(
        old,
        new,
        40,
        OldBreaks::Own,
        &[
            "- .nav",
            "~   :is(.item, .link) => .nav :is(.item, .link) .icon-label {",
            "-   .icon-label",
            "-  [ .extra-thing] {",
            "    color: red;",
            "  }",
        ],
    );
}

#[test]
fn a_value_is_not_left_half_joined_after_its_colon() {
    let old = ".a {\n  transition-property: opacity 0.2s, transform 0.2s, color 0.2s;\n}\n";
    let new = ".a {\n  transition-property: opacity 0.2s;\n}\n";
    // The gap after the colon could join, but not those after the commas of the
    // entries that went. Biome breaks such a value after the colon and at each
    // comma, so the old side keeps its own breaks and not `opacity 0.2s,` after
    // the colon above two lines of its own.
    assert_rows(
        old,
        new,
        40,
        OldBreaks::Own,
        &[
            "  .a {",
            "-   transition-property:",
            "-     opacity [0.2s,]",
            "-     [transform 0.2s,]",
            "~     [color] 0.2s; =>   transition-property: opacity 0.2s;",
            "  }",
        ],
    );
}

fn text(cell: Option<&Cell>) -> &str {
    cell.map_or("", |cell| &cell.text)
}

#[test]
fn a_function_is_not_left_half_joined() {
    let old = ".mod.zen :is(.mod-h, .versions, .cpanel, .question-reply, .question-agree, .copy),\n.b {\n  color: red;\n}\n";
    let new = ".mod.zen :is(.mod-h, .versions, .cpanel, .copy),\n.b {\n  color: red;\n}\n";
    // The gaps after `(` and the commas of the arguments that stay could join, but
    // not those after the commas of the arguments that went. Biome breaks such a
    // list after `(`, at each comma and before `)`, so the old side keeps its own
    // breaks and not `:is(.mod-h, .versions, .cpanel,` above three lines of its own.
    assert_texts(
        old,
        new,
        62,
        OldBreaks::Own,
        &[
            (".mod.zen", ""),
            ("  :is(", ""),
            (
                "    .mod-h,",
                ".mod.zen :is(.mod-h, .versions, .cpanel, .copy),",
            ),
            ("    .versions,", ""),
            ("    .cpanel,", ""),
            ("    .question-reply,", ""),
            ("    .question-agree,", ""),
            ("    .copy", ""),
            ("  ),", ""),
            (".b {", ".b {"),
            ("  color: red;", "  color: red;"),
            ("}", "}"),
        ],
    );
}
