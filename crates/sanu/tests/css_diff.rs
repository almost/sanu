//! CSS through `diff`: what a reader sees of each kind of edit to a stylesheet, with
//! `[ ]` round the marks.

mod shown;

use sanu::diff::{Diff, OldBreaks, Options, Pair, diff};
use sanu::language::{Language, Problem};
use sanu::layout::lay_out;
use sanu::marks::Mark;
use sanu::matcher::{Limits, match_sources};
use sanu::rows::{Cell, Row};
use shown::show;

const CSS: Option<Language> = Some(Language::Css);
const WIDTHS: [u16; 7] = [40, 50, 62, 80, 100, 128, 320];

/// The rows at a width, and checks that the match is sound and that the marks are
/// the same at every width.
#[track_caller]
fn assert_rows(old: &str, new: &str, width: u16, expected: &[&str]) -> Diff {
    let [a, b] = [old, new].map(|text| lay_out(text, Language::Css, 320));
    let matches = match_sources(Language::Css, Limits::default(), &a.source, &b.source).matches;
    assert_eq!(matches.check(&a.source, &b.source), Ok(()));
    let pair = Pair::new(old, new, CSS, Options::default());
    let wide = marked(&pair.at(320));
    for width in WIDTHS {
        let diff = pair.at(width);
        assert!(!diff.used_safety_net, "{width}");
        assert_eq!(marked(&diff), wide, "at {width}");
    }
    let diff = pair.at(width);
    assert_eq!(show(&diff), expected);
    diff
}

/// The marked tokens on each side, in order, whatever the layout.
fn marked(diff: &Diff) -> [Vec<String>; 2] {
    let side = |cell: fn(&Row) -> Option<&Cell>| {
        let cells = diff.rows.iter().filter_map(cell);
        let tokens = cells.flat_map(|cell| {
            let tokens = cell
                .tokens
                .iter()
                .filter(|token| token.mark != Mark::Unchanged);
            tokens.map(|token| cell.text[token.range.clone()].to_string())
        });
        tokens.collect()
    };
    [side(|row| row.old.as_ref()), side(|row| row.new.as_ref())]
}

#[test]
fn a_change_of_layout_alone_folds() {
    let old = ".a{color:red;margin:0}\n";
    let new = ".a {\n  color: red;\n  margin: 0;\n}\n";
    for width in WIDTHS {
        let diff = diff(old, new, CSS, width);
        assert!(diff.formatting_only && diff.as_written.is_none());
        assert_eq!(
            show(&diff),
            ["  .a {", "    color: red;", "    margin: 0;", "  }"]
        );
    }
}

#[test]
fn a_change_of_layout_folds_only_when_both_sides_pass() {
    // The new side has a rule that we cannot check, so both sides are as written.
    let old = ".a{color:red}\n@scope (.x) { .y { color: red } }\n";
    let new = ".a {\n  color: red;\n}\n@scope (.x) { .y { color: red } }\n";
    let diff = diff(old, new, CSS, 80);
    assert!(!diff.formatting_only);
    let reason = diff.as_written.unwrap().reason;
    assert_eq!(reason.problem, Problem::Meaning);
    assert_eq!(
        reason.to_string(),
        "the meaning changed at line 2: we do not check @scope"
    );
}

#[test]
fn an_added_and_a_deleted_file() {
    let text = ".a {\n  color: red;\n}\n";
    assert_rows("", text, 80, &["+ [.a {]", "+   [color: red;]", "+ [}]"]);
    assert_rows(text, "", 80, &["- [.a {]", "-   [color: red;]", "- [}]"]);
}

#[test]
fn a_selector_edit_marks_only_what_changed() {
    assert_rows(
        ".card .title {\n  color: red;\n}\n",
        ".card .heading {\n  color: red;\n}\n",
        80,
        &[
            "~ .card .[title] { => .card .[heading] {",
            "    color: red;",
            "  }",
        ],
    );
}

/// Difftastic's grammar has no token for the space of `.a .b`, so it says nothing of
/// it, and an unchanged combinator used to show as changed beside any other edit.
#[test]
fn an_unchanged_descendant_combinator_has_no_mark() {
    let old = ".header .nav {\n  color: red;\n}\n.card > .title:is(.a, .b) .x {\n  gap: 1px;\n}\n";
    let new = ".header .nav {\n  color: blue;\n}\n.card > .title:is(.a, .b) .x {\n  gap: 2px;\n}\n";
    assert_rows(
        old,
        new,
        80,
        &[
            "  .header .nav {",
            "~   color: [red]; =>   color: [blue];",
            "  }",
            "  .card > .title:is(.a, .b) .x {",
            "~   gap: [1px]; =>   gap: [2px];",
            "  }",
        ],
    );
    // Nor when the selectors round it changed.
    assert_rows(
        ".nav .a {\n  color: red;\n}\n",
        ".nav .b {\n  color: red;\n}\n",
        80,
        &["~ .nav .[a] { => .nav .[b] {", "    color: red;", "  }"],
    );
}

#[test]
fn a_space_that_came_or_went_in_a_selector_is_marked_beside_a_value_edit() {
    assert_rows(
        ".card.title {\n  color: red;\n}\n",
        ".card .title {\n  color: blue;\n}\n",
        80,
        &[
            "~ .card.title { => .card[ ].title {",
            "~   color: [red]; =>   color: [blue];",
            "  }",
        ],
    );
    assert_rows(
        ".card .title {\n  color: red;\n}\n",
        ".card.title {\n  color: blue;\n}\n",
        80,
        &[
            "~ .card[ ].title { => .card.title {",
            "~   color: [red]; =>   color: [blue];",
            "  }",
        ],
    );
}

#[test]
fn punctuation_edits_are_marked_beside_other_edits_in_the_rule() {
    // A combinator.
    assert_rows(
        ".card .title {\n  color: red;\n}\n",
        ".card > .title {\n  color: blue;\n}\n",
        80,
        &[
            "~ .card[ ].title { => .card [>] .title {",
            "~   color: [red]; =>   color: [blue];",
            "  }",
        ],
    );
    // A comma in a value, beside an edit to another declaration and to its own.
    assert_rows(
        ".a {\n  font-family: Inter Roboto;\n  color: red;\n}\n",
        ".a {\n  font-family: Inter, Roboto;\n  color: blue;\n}\n",
        80,
        &[
            "  .a {",
            "~   font-family: Inter Roboto; =>   font-family: Inter[,] Roboto;",
            "~   color: [red]; =>   color: [blue];",
            "  }",
        ],
    );
    assert_rows(
        ".a {\n  font-family: Inter Roboto, serif;\n}\n",
        ".a {\n  font-family: Inter, Roboto, sans-serif;\n}\n",
        80,
        &[
            "  .a {",
            "~   font-family: Inter Roboto, [serif]; =>   font-family: Inter[,] Roboto, [sans-serif];",
            "  }",
        ],
    );
    assert_rows(
        ".a {\n  color: rgb(1 2 3);\n}\n",
        ".a {\n  color: rgb(1, 2, 4);\n}\n",
        80,
        &[
            "  .a {",
            "~   color: rgb(1 2 [3]); =>   color: rgb(1[,] 2[, 4]);",
            "  }",
        ],
    );
    // A comma of a selector list in place of a combinator.
    assert_rows(
        ".x, .a .b {\n  color: red;\n}\n",
        ".x, .a, .b {\n  color: blue;\n}\n",
        80,
        &[
            "  .x,",
            "+ .a[,]",
            "~ .a[ ].b { => .b {",
            "~   color: [red]; =>   color: [blue];",
            "  }",
        ],
    );
}

#[test]
fn a_combinator_edit_where_the_selector_wraps() {
    let old =
        ".card-header .navigation-list > .item:is(.active, .current) .icon {\n  color: red;\n}\n";
    let new =
        ".card-header .navigation-list .item:is(.active, .current) .icon {\n  color: blue;\n}\n";
    // The new space is at a line break, so its mark is the space before `.item`.
    assert_rows(
        old,
        new,
        40,
        &[
            "  .card-header",
            "    .navigation-list",
            "~   [>] .item:is(.active, .current) =>  [ ].item:is(.active, .current)",
            "    .icon {",
            "~   color: [red]; =>   color: [blue];",
            "  }",
        ],
    );
}

#[test]
fn a_combinator_of_a_line_break_alone_is_laid_out() {
    let edited = assert_rows(
        ".a\n.b {\n  color: red;\n}\n",
        ".a\n.b {\n  color: blue;\n}\n",
        80,
        &["  .a .b {", "~   color: [red]; =>   color: [blue];", "  }"],
    );
    assert!(edited.as_written.is_none());
    // Against a space, it is the same code.
    let diff = diff(
        ".a\n.b {\n  color: red;\n}\n",
        ".a .b {\n  color: red;\n}\n",
        CSS,
        80,
    );
    assert!(diff.formatting_only && diff.as_written.is_none());
}

#[test]
fn property_and_value_edits() {
    assert_rows(
        ".a {\n  margin-top: 0;\n}\n",
        ".a {\n  margin-bottom: 0;\n}\n",
        80,
        &[
            "  .a {",
            "~   [margin-top]: 0; =>   [margin-bottom]: 0;",
            "  }",
        ],
    );
    assert_rows(
        ".a {\n  font: 12px/1.5 serif;\n  color: red;\n}\n",
        ".a {\n  font: 12px 1.5 serif;\n  color: blue;\n}\n",
        80,
        &[
            "  .a {",
            "~   font: 12px [/] 1.5 serif; =>   font: 12px 1.5 serif;",
            "~   color: [red]; =>   color: [blue];",
            "  }",
        ],
    );
}

#[test]
fn a_declaration_inserted_and_deleted() {
    let short = ".a {\n  color: red;\n  margin: 0;\n}\n";
    let long = ".a {\n  color: red;\n  padding: 1px;\n  margin: 0;\n}\n";
    let rows = |sign| {
        [
            "  .a {".to_string(),
            "    color: red;".to_string(),
            format!("{sign}   [padding: 1px;]"),
            "    margin: 0;".to_string(),
            "  }".to_string(),
        ]
    };
    assert_rows(short, long, 80, &rows('+').each_ref().map(String::as_str));
    assert_rows(long, short, 80, &rows('-').each_ref().map(String::as_str));
}

#[test]
fn reordered_rules_and_declarations_stay_visible() {
    // Two rules swapped.
    assert_rows(
        ".a {\n  color: red;\n}\n.b {\n  color: blue;\n}\n",
        ".b {\n  color: blue;\n}\n.a {\n  color: red;\n}\n",
        80,
        &[
            "- [.a {]",
            "-   [color: red;]",
            "- [}]",
            "  .b {",
            "    color: blue;",
            "  }",
            "+ [.a {]",
            "+   [color: red;]",
            "+ [}]",
        ],
    );
    // Two declarations swapped.
    assert_rows(
        ".a {\n  color: red;\n  margin: 0;\n}\n",
        ".a {\n  margin: 0;\n  color: red;\n}\n",
        80,
        &[
            "  .a {",
            "-   [color]: [red];",
            "-   [margin]: [0];",
            "+   [margin]: [0];",
            "+   [color]: [red];",
            "  }",
        ],
    );
    // A swap between repeated properties with different values: the last wins.
    assert_rows(
        ".a {\n  color: red;\n  color: var(--c);\n}\n",
        ".a {\n  color: var(--c);\n  color: red;\n}\n",
        80,
        &[
            "  .a {",
            "-   [color: red;]",
            "    color: var(--c);",
            "+   [color: red;]",
            "  }",
        ],
    );
    // A swap between a shorthand and its longhand.
    assert_rows(
        ".a {\n  margin: 0;\n  margin-top: 1px;\n}\n",
        ".a {\n  margin-top: 1px;\n  margin: 0;\n}\n",
        80,
        &[
            "  .a {",
            "-   [margin]: [0];",
            "-   [margin-top]: [1px];",
            "+   [margin-top]: [1px];",
            "+   [margin]: [0];",
            "  }",
        ],
    );
}

#[test]
fn edits_in_nested_rules_and_at_rules() {
    assert_rows(
        "@media (min-width: 40em) {\n  .a {\n    color: red;\n    &:hover {\n      color: blue;\n    }\n  }\n}\n",
        "@media (min-width: 48em) {\n  .a {\n    color: red;\n    &:focus {\n      color: blue;\n    }\n  }\n}\n",
        80,
        &[
            "~ @media (min-width: [40em]) { => @media (min-width: [48em]) {",
            "    .a {",
            "      color: red;",
            "~     &:[hover] { =>     &:[focus] {",
            "        color: blue;",
            "      }",
            "    }",
            "  }",
        ],
    );
}

#[test]
fn edits_in_strings_comments_and_urls_mark_words() {
    assert_rows(
        ".a::before {\n  content: \"it\\'s a \\\"b\\\"\";\n}\n",
        ".a::before {\n  content: \"it\\'s the \\\"b\\\"\";\n}\n",
        80,
        &[
            "  .a::before {",
            "~   content: \"it\\'s [a] \\\"b\\\"\"; =>   content: \"it\\'s [the] \\\"b\\\"\";",
            "  }",
        ],
    );
    assert_rows(
        "/* Cards for the list */\n.a {\n  color: red; /* brand */\n}\n",
        "/* Cards for the grid */\n.a {\n  color: red; /* accent */\n}\n",
        80,
        &[
            "~ /* Cards for the [list] */ => /* Cards for the [grid] */",
            "  .a {",
            "~   color: red; [/* brand */] =>   color: red; [/* accent */]",
            "  }",
        ],
    );
    assert_rows(
        ".a {\n  background: url(img/a.png) no-repeat;\n  src: url(\"x.woff\");\n}\n",
        ".a {\n  background: url(img/b.png) no-repeat;\n  src: url(\"y.woff\");\n}\n",
        80,
        &[
            "  .a {",
            "~   background: url([img/a.png]) no-repeat; =>   background: url([img/b.png]) no-repeat;",
            "~   src: url(\"[x].woff\"); =>   src: url(\"[y].woff\");",
            "  }",
        ],
    );
}

#[test]
fn a_custom_property_over_several_lines_keeps_them() {
    assert_rows(
        ":root {\n  --shadow: 0 0 1px red,\n             0 0 2px blue;\n}\n",
        ":root {\n  --shadow: 0 0 1px red,\n             0 0 3px blue;\n}\n",
        40,
        &[
            "  :root {",
            "    --shadow: 0 0 1px red,",
            "~              0 0 [2px] blue; =>              0 0 [3px] blue;",
            "  }",
        ],
    );
}

#[test]
fn malformed_input_is_shown_as_written_with_a_reason() {
    let diff = diff(
        ".a {\n  color: red;\n}\n",
        ".a {\n  color: blue;\n",
        CSS,
        80,
    );
    let as_written = diff.as_written.unwrap();
    assert_eq!(as_written.reason.problem, Problem::Syntax);
    assert_eq!(as_written.reason.to_string(), "syntax error at line 3");
    let texts: Vec<_> = diff
        .rows
        .iter()
        .map(|row| row.new.as_ref().map(|cell| cell.text.as_str()))
        .collect();
    assert_eq!(texts, [Some(".a {"), Some("  color: blue;"), None]);
}

#[test]
fn a_long_rule_wraps_and_a_long_url_stays_whole() {
    assert_rows(
        ".card-header .title, .card-footer .title { box-shadow: 0 0 0 1px red, inset 0 1px 2px blue; color: red }\n",
        ".card-header .title, .card-footer .title { box-shadow: 0 0 0 1px red, inset 0 1px 2px green; color: red }\n",
        40,
        &[
            "  .card-header .title,",
            "  .card-footer .title {",
            "    box-shadow:",
            "      0 0 0 1px red,",
            "~     inset 0 1px 2px [blue]; =>     inset 0 1px 2px [green];",
            "    color: red;",
            "  }",
        ],
    );
    let diff = assert_rows(
        ".a {\n  background: url(\"https://example.com/a/very/long/path/to/an/image.png\");\n  color: red;\n}\n",
        ".a {\n  background: url(\"https://example.com/a/very/long/path/to/an/image.png\");\n  color: blue;\n}\n",
        40,
        &[
            "  .a {",
            "    background: url(\"https://example.com/a/very/long/path/to/an/image.png\");",
            "~   color: [red]; =>   color: [blue];",
            "  }",
        ],
    );
    assert_eq!(diff.old_breaks, OldBreaks::Own);
}
