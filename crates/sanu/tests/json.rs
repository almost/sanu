//! The JSON plug-in: its reader, its printer, and the walk that checks each layout.

use sanu::diff::{Diff, OldBreaks, Options, Pair, Present, TextSide, diff};
use sanu::language::json::JSON;
use sanu::language::{Language, Plugin, Problem};
use sanu::layout::{Layout, Lines, Place, lay_out_as};
use sanu::marks::{Mark, Marks};
use sanu::matcher::{GaveUp, MatchedBy, Matcher, PlainTokens};
use sanu::rows::Cell;
use sanu::source::Kind;

fn lay_out(text: &str, width: u16) -> Layout {
    sanu::layout::lay_out(text, Language::Json, width)
}

#[track_caller]
fn printed(text: &str, width: u16) -> String {
    let layout = lay_out(text, width);
    assert_eq!(layout.as_written, None, "{text:?}");
    layout.source.text
}

/// The problem and line of a text that is not JSON, which then stays as written.
#[track_caller]
fn syntax_error(text: &str) -> (String, Option<usize>) {
    let refusal = JSON.format(text, 80).unwrap_err();
    assert_eq!(refusal.problem, Problem::Syntax, "{text:?}");
    let layout = lay_out(text, 80);
    assert_eq!(layout.as_written, Some(refusal.clone()));
    assert_eq!(layout.source.text, text);
    (refusal.detail, refusal.from_line)
}

fn texts(layout: &Layout) -> Vec<&str> {
    let tokens = 0..layout.source.tokens.len();
    tokens
        .map(|token| layout.source.token_text(token))
        .collect()
}

#[test]
fn a_container_that_fits_stays_on_one_line() {
    let text = "{\n  \"a\" :1,\"b\":[1,\n2]}";
    assert_eq!(printed(text, 80), "{\"a\": 1, \"b\": [1, 2]}\n");
    // Exactly the width.
    assert_eq!(printed(text, 21), "{\"a\": 1, \"b\": [1, 2]}\n");
}

#[test]
fn a_container_that_does_not_fit_breaks_and_nests() {
    let text = r#"{"name": "sanu", "list": [1, 2, 3], "deep": {"x": [true, null]}}"#;
    assert_eq!(
        printed(text, 30),
        "{\n  \"name\": \"sanu\",\n  \"list\": [1, 2, 3],\n  \"deep\": {\"x\": [true, null]}\n}\n"
    );
    assert_eq!(
        printed(text, 12),
        "{\n  \"name\": \"sanu\",\n  \"list\": [\n    1,\n    2,\n    3\n  ],\n  \"deep\": {\n    \"x\": [\n      true,\n      null\n    ]\n  }\n}\n"
    );
}

#[test]
fn the_comma_after_a_container_counts_toward_its_line() {
    // `  "a": [1, 2],` is 14 columns.
    let text = r#"{"a": [1, 2], "b": 3}"#;
    assert_eq!(printed(text, 14), "{\n  \"a\": [1, 2],\n  \"b\": 3\n}\n");
    assert_eq!(
        printed(text, 13),
        "{\n  \"a\": [\n    1,\n    2\n  ],\n  \"b\": 3\n}\n"
    );
}

#[test]
fn empty_containers_stay_whole() {
    assert_eq!(printed("{ }", 1), "{}\n");
    assert_eq!(printed("[\n\n]", 1), "[]\n");
    assert_eq!(
        printed(r#"{"a": {}, "b": [ ]}"#, 1),
        "{\n  \"a\": {},\n  \"b\": []\n}\n"
    );
}

#[test]
fn a_long_string_or_number_stays_whole() {
    let long = "x".repeat(400);
    let number = format!("1{}e-7", "0".repeat(400));
    let text = format!("[\"{long}\", {number}]");
    for width in [1, 320] {
        let layout = lay_out(&text, width);
        assert_eq!(layout.as_written, None);
        assert_eq!(
            layout.source.text,
            format!("[\n  \"{long}\",\n  {number}\n]\n")
        );
        assert_eq!(
            texts(&layout),
            ["[", &format!("\"{long}\""), ",", &number, "]"]
        );
    }
    assert_eq!(printed("[\"ab\"]", 1), "[\n  \"ab\"\n]\n");
}

#[test]
fn a_value_of_any_kind_can_stand_alone() {
    assert_eq!(printed("  \"a\"\n", 1), "\"a\"\n");
    assert_eq!(printed("-1.5E+3", 1), "-1.5E+3\n");
    assert_eq!(printed("true", 1), "true\n");
    assert_eq!(printed("\nnull\n\n", 1), "null\n");
}

#[test]
fn tokens_and_their_spelling_never_change() {
    let text = r#"{"\u0061": 1e0, "a b": -0.0, "\/": "\"\n"}"#;
    for width in [1, 40, 320] {
        let layout = lay_out(text, width);
        assert_eq!(layout.as_written, None);
        assert_eq!(texts(&layout), texts(&lay_out(text, 0)));
        assert_eq!(
            texts(&layout),
            [
                "{",
                r#""\u0061""#,
                ":",
                "1e0",
                ",",
                r#""a b""#,
                ":",
                "-0.0",
                ",",
                r#""\/""#,
                ":",
                r#""\"\n""#,
                "}"
            ]
        );
    }
}

#[test]
fn tokens_have_their_kind_and_bracket() {
    let source = JSON.read(r#"{"a": [1, true, null]}"#);
    let kinds: Vec<Kind> = source.tokens.iter().map(|token| token.kind).collect();
    use Kind::*;
    assert_eq!(
        kinds,
        [
            Open,
            String,
            Punctuation,
            Open,
            Number,
            Comma,
            Keyword,
            Comma,
            Keyword,
            Close,
            Close
        ]
    );
    assert_eq!(source.tokens[0].mate, Some(10));
    assert_eq!(source.tokens[3].mate, Some(9));
}

#[test]
fn the_walk_refuses_any_change_to_a_token() {
    let refused = |from: &str, to: &str| {
        let (from, to) = (JSON.read(from), JSON.read(to));
        sanu::walk::walk(&JSON, &from, &to).unwrap_err().problem
    };
    assert_eq!(refused(r#"["\u0061"]"#, r#"["a"]"#), Problem::String);
    assert_eq!(refused("[1e0]", "[1E0]"), Problem::Code);
    assert_eq!(refused("[1e0]", "[1.0]"), Problem::Code);
    assert_eq!(refused(r#"["a b"]"#, r#"["ab"]"#), Problem::String);
    assert_eq!(refused("[1, 2]", "[1, 2,]"), Problem::Code);
    assert_eq!(refused(r#"{"a": 1}"#, r#"{a: 1}"#), Problem::String);
}

#[test]
fn syntax_errors_name_their_line() {
    let cases: &[(&str, &str, usize)] = &[
        ("", "the text is empty", 1),
        (" \n\n", "the text is empty", 1),
        ("{\n  // note\n  \"a\": 1\n}", "JSON has no comments", 2),
        ("[1,\n /* note */ 2]", "JSON has no comments", 2),
        ("[1,\n2,\n]", "a comma before the closing bracket", 2),
        ("{\"a\": 1,\n}", "a comma before the closing bracket", 1),
        ("[\ntru]", "a bad literal", 2),
        ("[True]", "a bad literal", 1),
        ("[01]", "a bad number", 1),
        ("[+1]", "a bad number", 1),
        ("[1.]", "a bad number", 1),
        ("[.5]", "a bad number", 1),
        ("[1e]", "a bad number", 1),
        ("[0x1f]", "a bad number", 1),
        ("[\"a\\x\"]", "a bad escape", 1),
        ("[\"\\u12g4\"]", "a bad escape", 1),
        ("[\n\"a\tb\"]", "a control character in a string", 2),
        ("[\"a\nb\"]", "a string without its closing quote", 1),
        ("{}\n[]", "more after the value", 2),
        ("1 2", "more after the value", 1),
        ("{\"a\":\n [1,\n", "the text ends inside a value", 2),
        ("{\"a\"", "the text ends inside a value", 1),
        ("{\"a\" 1}", "a colon is missing after the name", 1),
        ("{a: 1}", "a name must be a string", 1),
        ("{'a': 1}", "a name must be a string", 1),
        ("[1 2]", "a comma or closing bracket is missing", 1),
        ("[1}", "a comma or closing bracket is missing", 1),
        ("[,]", "a value is missing", 1),
    ];
    for (text, detail, line) in cases {
        assert_eq!(
            syntax_error(text),
            (detail.to_string(), Some(*line)),
            "{text:?}"
        );
    }
}

#[test]
fn a_text_with_an_error_keeps_the_tokens_it_can_read() {
    let layout = lay_out("{\"a\": tru,\n \"b\": [1,]}", 80);
    assert_eq!(
        texts(&layout),
        [
            "{", "\"a\"", ":", "tru", ",", "\"b\"", ":", "[", "1", ",", "]", "}"
        ]
    );
    assert_eq!(layout.source.tokens[3].kind, Kind::Name);
    assert_eq!(layout.token_lines[5], Lines { first: 2, last: 2 });
    assert_eq!(layout.origins[5].place, Place { line: 2, column: 1 });
}

#[test]
fn repeated_names_each_keep_their_place() {
    let layout = lay_out("{\"a\": 1,\n\"a\": 2}", 80);
    assert_eq!(layout.source.text, "{\"a\": 1, \"a\": 2}\n");
    assert_eq!(layout.token_lines[1], Lines { first: 1, last: 1 });
    assert_eq!(layout.token_lines[5], Lines { first: 2, last: 2 });
}

#[test]
fn unicode_keeps_its_utf16_columns() {
    // Each emoji is two UTF-16 units and four bytes. The printer counts it as one
    // character.
    let text = "{\"😀😀\": \"é\",\n \"b\": [\"𝄞\", 1]}";
    let layout = lay_out(text, 80);
    assert_eq!(layout.source.text, "{\"😀😀\": \"é\", \"b\": [\"𝄞\", 1]}\n");
    let starts: Vec<(usize, usize)> = layout
        .origins
        .iter()
        .map(|origin| (origin.place.line, origin.place.column))
        .collect();
    // A string is one piece here, as its quotes and its text are the same bytes.
    assert_eq!(
        starts,
        [
            (1, 0),
            (1, 1),
            (1, 7),
            (1, 9),
            (1, 12),
            (2, 1),
            (2, 4),
            (2, 6),
            (2, 7),
            (2, 11),
            (2, 13),
            (2, 14),
            (2, 15),
        ]
    );
    let width = "{\"😀😀\": \"é\", \"b\": [\"𝄞\", 1]}".chars().count();
    assert!(lay_out(text, width as u16).source.text.lines().count() == 1);
    assert!(lay_out(text, width as u16 - 1).source.text.lines().count() > 1);
}

#[test]
fn a_byte_order_mark_and_crlf_are_not_code() {
    let text = "\u{feff}{\r\n  \"a\": [1,\r\n 2]\r\n}\r\n";
    let layout = lay_out(text, 80);
    assert_eq!(layout.as_written, None);
    assert_eq!(layout.source.text, "{\"a\": [1, 2]}\n");
    assert_eq!(layout.origins[0].place, Place { line: 1, column: 0 });
    let two = layout
        .source
        .tokens
        .iter()
        .position(|token| &layout.source.text[token.range.clone()] == "2");
    assert_eq!(
        layout.token_lines[two.unwrap()],
        Lines { first: 3, last: 3 }
    );

    let broken = "\u{feff}[1,\r\n2,]\r\n";
    let layout = lay_out(broken, 80);
    assert_eq!(layout.source.text, "[1,\n2,]\n");
    let reason = layout.as_written.unwrap();
    assert_eq!(reason.from_line, Some(2));
    assert_eq!(layout.origins[0].place, Place { line: 1, column: 0 });
}

#[test]
fn every_layout_reads_back_the_same() {
    let text = r#"{"a": [1, {"b": [], "c": {"d": "e"}}, [[2], 3]], "f": null}"#;
    let mut last = String::new();
    for width in 0..70 {
        let printed = printed(text, width);
        assert_eq!(
            texts(&lay_out(&printed, width)),
            texts(&lay_out(text, width))
        );
        // Formatting again at the same width changes nothing.
        assert_eq!(JSON.format(&printed, width).unwrap(), printed);
        if width > 0 && printed != last {
            assert!(printed.lines().count() <= last.lines().count());
        }
        last = printed;
    }
    assert_eq!(last, format!("{text}\n"));
}

/// The old text at a width with the new side's breaks, marks from the plain-token
/// matcher, and checked to have the old tokens.
#[track_caller]
fn relaid(old: &str, new: &str, width: u16) -> Option<String> {
    let (old_layout, new_layout) = (lay_out(old, width), lay_out(new, width));
    let (a, b) = (&old_layout.source, &new_layout.source);
    let matches = PlainTokens.compare(a, b).unwrap();
    let marks = Marks::new(&old_layout, &new_layout, &matches, &[]);
    let text = JSON.relayout(a, b, &marks, width)?;
    let checked = lay_out_as(old, &text, &JSON).unwrap();
    assert_eq!(texts(&checked), texts(&old_layout));
    Some(text)
}

#[test]
fn an_old_array_on_one_line_takes_the_new_breaks() {
    let (old, new) = ("[1, 2, 3]", "[1, 2, 3, 4]");
    assert_eq!(printed(new, 11), "[\n  1,\n  2,\n  3,\n  4\n]\n");
    assert_eq!(printed(old, 11), "[1, 2, 3]\n");
    assert_eq!(
        relaid(old, new, 11).as_deref(),
        Some("[\n  1,\n  2,\n  3\n]\n")
    );
}

#[test]
fn a_nested_object_takes_the_new_breaks_at_each_level() {
    let old = r#"{"a": {"b": 1, "c": 2}, "d": 3}"#;
    let new = r#"{"a": {"b": 1, "c": 2, "e": 4}, "d": 3}"#;
    assert_eq!(
        printed(new, 31),
        "{\n  \"a\": {\n    \"b\": 1,\n    \"c\": 2,\n    \"e\": 4\n  },\n  \"d\": 3\n}\n"
    );
    assert_eq!(printed(old, 31), format!("{old}\n"));
    assert_eq!(
        relaid(old, new, 31).as_deref(),
        Some("{\n  \"a\": {\n    \"b\": 1,\n    \"c\": 2\n  },\n  \"d\": 3\n}\n")
    );
}

#[test]
fn an_old_container_with_no_partner_keeps_its_layout() {
    // The array became an object, which breaks on the new side.
    let (old, new) = (r#"{"a": [1, 2]}"#, r#"{"a": {"x": 1, "y": 2}}"#);
    assert_eq!(
        printed(new, 15),
        "{\n  \"a\": {\n    \"x\": 1,\n    \"y\": 2\n  }\n}\n"
    );
    assert_eq!(printed(old, 15), format!("{old}\n"));
    assert_eq!(
        relaid(old, new, 15).as_deref(),
        Some("{\n  \"a\": [1, 2]\n}\n")
    );
}

#[test]
fn nothing_changes_when_the_old_side_already_matches() {
    // Both on one line.
    assert_eq!(relaid("[1, 2]", "[1, 3]", 80), None);
    // Both broken already.
    assert_eq!(relaid("[1, 2, 3, 4]", "[1, 2, 3, 5]", 8), None);
    // The new side on one line, the old broken: the old keeps its breaks.
    assert_eq!(relaid("[1, 2, 3, 4]", "[1]", 8), None);
}

// Two versions of a file, through `sanu::diff`.

const JSON_LANGUAGE: Option<Language> = Some(Language::Json);
const WIDTHS: [u16; 5] = [1, 40, 62, 128, 320];

fn cells(diff: &Diff, side: TextSide) -> impl Iterator<Item = &Cell> {
    diff.rows.iter().filter_map(move |row| match side {
        TextSide::Old => row.old.as_ref(),
        TextSide::New => row.new.as_ref(),
    })
}

/// Every marked token of one side, in order.
fn marked(diff: &Diff, side: TextSide) -> Vec<String> {
    let mut found = vec![];
    for cell in cells(diff, side) {
        let tokens = cell.tokens.iter();
        let tokens = tokens.filter(|token| token.mark != Mark::Unchanged);
        found.extend(tokens.map(|token| cell.text[token.range.clone()].to_string()));
    }
    found
}

/// Every token of one side as the rows show it, in order.
fn shown(diff: &Diff, side: TextSide) -> Vec<String> {
    let mut found = vec![];
    for cell in cells(diff, side) {
        let tokens = cell.tokens.iter();
        found.extend(tokens.map(|token| cell.text[token.range.clone()].to_string()));
    }
    found
}

/// The tokens of a text as the reader finds them.
fn read(text: &str) -> Vec<String> {
    let source = JSON.read(text);
    let tokens = 0..source.tokens.len();
    tokens
        .map(|token| source.token_text(token).to_string())
        .collect()
}

/// The marked tokens of both sides at every width. Each width shows every token in
/// source order, and nothing comes from the safety net.
#[track_caller]
fn assert_marks(old: &str, new: &str, gone: &[&str], added: &[&str]) {
    let pair = Pair::new(old, new, JSON_LANGUAGE, Options::default());
    for width in WIDTHS {
        let diff = pair.at(width);
        assert_eq!(diff.as_written, None, "at {width}");
        assert!(!diff.formatting_only && !diff.used_safety_net, "at {width}");
        assert_eq!(diff.matched_by, Some(MatchedBy::Difftastic), "at {width}");
        assert_eq!(shown(&diff, TextSide::Old), read(old), "old at {width}");
        assert_eq!(shown(&diff, TextSide::New), read(new), "new at {width}");
        assert_eq!(marked(&diff, TextSide::Old), gone, "old at {width}");
        assert_eq!(marked(&diff, TextSide::New), added, "new at {width}");
    }
}

#[test]
fn a_renamed_key_is_marked() {
    assert_marks(
        r#"{"retries": 2, "log": true}"#,
        r#"{"attempts": 2, "log": true}"#,
        &[r#""retries""#],
        &[r#""attempts""#],
    );
}

#[test]
fn a_new_value_leaves_its_key_and_neighbours_unmarked() {
    assert_marks(
        r#"{"retries": 2, "log": true, "name": "a"}"#,
        r#"{"retries": 3, "log": true, "name": "a"}"#,
        &["2"],
        &["3"],
    );
    assert_marks(
        r#"{"a": [10, 20, 30], "b": null}"#,
        r#"{"a": [10, 25, 30], "b": null}"#,
        &["20"],
        &["25"],
    );
}

#[test]
fn an_inserted_element_leaves_later_ones_unmarked() {
    assert_marks(
        r#"["one", "two", "four", "five"]"#,
        r#"["one", "two", "three", "four", "five"]"#,
        &[],
        &[r#""three""#, ","],
    );
}

#[test]
fn a_reorder_is_visible() {
    let pair = Pair::new(
        r#"{"a": 1, "b": 2, "c": 3}"#,
        r#"{"b": 2, "a": 1, "c": 3}"#,
        JSON_LANGUAGE,
        Options::default(),
    );
    for width in WIDTHS {
        let diff = pair.at(width);
        assert!(!diff.formatting_only && !diff.used_safety_net, "at {width}");
        assert!(!marked(&diff, TextSide::Old).is_empty(), "at {width}");
        assert!(!marked(&diff, TextSide::New).is_empty(), "at {width}");
    }
    let diff = Pair::new("[1, 2, 3]", "[3, 2, 1]", JSON_LANGUAGE, Options::default()).at(40);
    assert!(!diff.used_safety_net);
    assert!(!marked(&diff, TextSide::New).is_empty());
}

#[test]
fn editing_one_of_two_repeated_members_leaves_the_other() {
    assert_marks(
        r#"{"a": 1, "b": 2, "a": 3}"#,
        r#"{"a": 1, "b": 2, "a": 4}"#,
        &["3"],
        &["4"],
    );
    assert_marks(
        r#"{"a": 1, "b": 2, "a": 3}"#,
        r#"{"a": 5, "b": 2, "a": 3}"#,
        &["1"],
        &["5"],
    );
}

#[test]
fn the_spelling_of_a_string_or_number_is_a_change() {
    // An escape for "a", written with a `u` from elsewhere so that nothing on the way
    // to this file reads it as the letter.
    let escaped = format!(r#""\u{}""#, "0061");
    assert_marks(
        &format!("[{escaped}]"),
        r#"["a"]"#,
        &[&escaped],
        &[r#""a""#],
    );
    assert_marks("[1e0]", "[1.0]", &["1e0"], &["1.0"]);
    assert_marks(r#"["a b"]"#, r#"["ab"]"#, &[r#""a b""#], &[r#""ab""#]);
}

#[test]
fn content_and_spaces_that_both_change_mark_only_the_content() {
    assert_marks(
        "{\n    \"a\": 1,\n    \"b\": [1, 2]\n}\n",
        "{\"a\":1,\"b\":[1,3]}",
        &["2"],
        &["3"],
    );
}

#[test]
fn a_change_of_spaces_alone_is_formatting_only() {
    let old = "{\"a\": [1, 2],\n\n \"b\": {\"c\": \"d e\"}}\n";
    let new = "{\n  \"a\": [\n    1,\n    2\n  ],\n  \"b\": {\"c\":\"d e\"}\n}";
    let pair = Pair::new(old, new, JSON_LANGUAGE, Options::default());
    assert!(pair.formatting_only());
    for width in WIDTHS {
        let diff = pair.at(width);
        assert!(diff.formatting_only, "at {width}");
        assert_eq!(diff.as_written, None);
        assert_eq!(diff.matched_by, None);
        assert!(marked(&diff, TextSide::Old).is_empty());
        assert!(marked(&diff, TextSide::New).is_empty());
        assert_eq!(shown(&diff, TextSide::Old), shown(&diff, TextSide::New));
    }
}

#[test]
fn every_width_shows_the_same_tokens_and_marks() {
    let old = r#"{"name": "sanu", "list": [1, 2, 3, "a long string of words"], "deep": {"x": [true, null, {"k": -1.5e3}]}, "😀": "é"}"#;
    let new = r#"{"name": "šanû", "list": [1, 2, 4, "a long string of words"], "deep": {"x": [true, false, {"k": -1.5e3}]}, "😀": "é", "new": []}"#;
    let pair = Pair::new(old, new, JSON_LANGUAGE, Options::default());
    let wide = pair.at(320);
    for width in WIDTHS {
        let diff = pair.at(width);
        assert_eq!(diff.as_written, None, "at {width}");
        assert_eq!(shown(&diff, TextSide::Old), read(old), "at {width}");
        assert_eq!(shown(&diff, TextSide::New), read(new), "at {width}");
        assert_eq!(
            marked(&diff, TextSide::Old),
            marked(&wide, TextSide::Old),
            "at {width}"
        );
        assert_eq!(
            marked(&diff, TextSide::New),
            marked(&wide, TextSide::New),
            "at {width}"
        );
    }
    assert_eq!(marked(&wide, TextSide::Old), [r#""sanu""#, "3", "null"]);
    // A long string stays whole, even at a width of one.
    let narrow = pair.at(1);
    let long = cells(&narrow, TextSide::New).find(|cell| cell.text.contains("long string"));
    assert_eq!(long.unwrap().text, "    \"a long string of words\"");
}

#[test]
fn an_old_array_on_one_line_follows_the_new_breaks() {
    let (old, new) = (r#"{"a": [1, 2, 3]}"#, r#"{"a": [1, 2, 3, 4]}"#);
    let pair = Pair::new(old, new, JSON_LANGUAGE, Options::default());
    let diff = pair.at(17);
    assert_eq!(diff.old_breaks, OldBreaks::Copied);
    let lines = |side| {
        cells(&diff, side)
            .map(|cell| cell.text.clone())
            .collect::<Vec<_>>()
    };
    assert_eq!(
        lines(TextSide::New),
        [
            "{",
            "  \"a\": [",
            "    1,",
            "    2,",
            "    3,",
            "    4",
            "  ]",
            "}"
        ]
    );
    assert_eq!(
        lines(TextSide::Old),
        ["{", "  \"a\": [", "    1,", "    2,", "    3", "  ]", "}"]
    );
    assert_eq!(shown(&diff, TextSide::Old), read(old));
    assert_eq!(marked(&diff, TextSide::New), [",", "4"]);
    assert!(marked(&diff, TextSide::Old).is_empty());
}

#[test]
fn a_missing_side_lays_out_the_present_one() {
    let text = r#"{"a": [1, 2], "b": "c"}"#;
    let present = |old, new| Options {
        present: Present { old, new },
        ..Options::default()
    };
    for (old, new, options) in [
        ("", text, Options::default()),
        ("", text, present(Some(false), Some(true))),
        // A missing side's text does not count.
        ("ignored", text, present(Some(false), None)),
    ] {
        let diff = Pair::new(old, new, JSON_LANGUAGE, options).at(12);
        assert_eq!(diff.as_written, None);
        assert!(diff.rows.iter().all(|row| row.old.is_none()));
        assert_eq!(diff.rows.len(), 7);
        assert_eq!(marked(&diff, TextSide::New), read(text));
    }
    let gone = Pair::new(text, "", JSON_LANGUAGE, Options::default()).at(320);
    assert_eq!(gone.as_written, None);
    let row = gone
        .rows
        .iter()
        .map(|row| (row.old.is_some(), row.new.is_some()));
    assert_eq!(row.collect::<Vec<_>>(), [(true, false)]);
}

/// One side is as written, and so is the other: the problem, its side and line,
/// and what each side marks.
#[track_caller]
fn assert_as_written(
    old: &str,
    new: &str,
    options: Options,
    (side, line): (TextSide, usize),
    gone: &[&str],
    added: &[&str],
) {
    let pair = Pair::new(old, new, JSON_LANGUAGE, options);
    assert!(!pair.formatting_only());
    for width in WIDTHS {
        let diff = pair.at(width);
        let why = diff.as_written.as_ref().expect("as written");
        assert_eq!(
            (why.side, why.reason.problem, why.reason.from_line),
            (side, Problem::Syntax, Some(line)),
            "at {width}"
        );
        assert!(!diff.formatting_only);
        // Our reader found the error, so the plain token diff matches.
        if !old.is_empty() && !new.is_empty() {
            assert_eq!(
                diff.matched_by,
                Some(MatchedBy::PlainTokens(GaveUp::ReaderSyntaxError)),
                "at {width}"
            );
        }
        // As written: each row is one line of the file.
        for (text, side) in [(old, TextSide::Old), (new, TextSide::New)] {
            let rows: Vec<&str> = cells(&diff, side).map(|cell| cell.text.as_str()).collect();
            let lines: Vec<&str> = text.lines().collect();
            if !text.is_empty() || options.present != Present::default() {
                assert_eq!(rows, lines, "{side:?} at {width}");
            }
        }
        assert_eq!(marked(&diff, TextSide::Old), gone, "at {width}");
        assert_eq!(marked(&diff, TextSide::New), added, "at {width}");
    }
}

#[test]
fn a_file_that_is_there_and_empty_is_a_syntax_error() {
    let options = Options {
        present: Present {
            old: Some(true),
            new: Some(true),
        },
        ..Options::default()
    };
    let text = "{\"a\": 1}\n";
    assert_as_written(
        "",
        text,
        options,
        (TextSide::Old, 1),
        &[],
        &["{", "\"a\"", ":", "1", "}"],
    );
    assert_as_written(
        text,
        "",
        options,
        (TextSide::New, 1),
        &["{", "\"a\"", ":", "1", "}"],
        &[],
    );
}

#[test]
fn a_trailing_comma_shows_both_sides_as_written() {
    assert_as_written(
        "{\"log\": true}\n",
        "{\"log\": true,}\n",
        Options::default(),
        (TextSide::New, 1),
        &[],
        &[","],
    );
    let diff = diff_at("{\"log\": true}\n", "{\"log\": true,}\n", 40);
    let by = Some(MatchedBy::PlainTokens(GaveUp::ReaderSyntaxError));
    assert_eq!(diff.matched_by, by);
}

#[test]
fn a_truncated_object_shows_both_sides_as_written() {
    assert_as_written(
        "{\n  \"a\": 1,\n  \"b\": [2, 3]\n}\n",
        "{\n  \"a\": 1,\n  \"b\": [2, 4\n",
        Options::default(),
        (TextSide::New, 3),
        // The plain token diff keeps the matched opening brackets unmarked.
        &["3", "]", "}"],
        &["4"],
    );
}

#[test]
fn a_trailing_comma_marks_only_the_comma_over_several_lines() {
    assert_as_written(
        "{\n  \"items\": [\n    1,\n    2\n  ],\n  \"name\": \"demo\"\n}\n",
        "{\n  \"items\": [\n    1,\n    2,\n  ],\n  \"name\": \"demo\"\n}\n",
        Options::default(),
        (TextSide::New, 4),
        &[],
        &[","],
    );
}

#[test]
fn a_malformed_literal_shows_both_sides_as_written() {
    assert_as_written(
        "{\n  \"a\": tru,\n  \"b\": 1\n}\n",
        "{\n  \"a\": tru,\n  \"b\": 2\n}\n",
        Options::default(),
        (TextSide::Old, 2),
        &["1"],
        &["2"],
    );
}

#[test]
fn a_change_of_spaces_in_malformed_json_is_not_formatting_only() {
    let (old, new) = ("{\"a\": [1, 2,]}\n", "{\"a\": [1,  2,]}\n");
    let pair = Pair::new(old, new, JSON_LANGUAGE, Options::default());
    assert!(!pair.formatting_only());
    let diff = pair.at(40);
    assert!(diff.as_written.is_some() && !diff.formatting_only);
    // The plug-in keeps the defaults that make this so, and valid JSON folds.
    assert!(JSON.blank_lines_count());
    assert!(!JSON.as_written_folds());
    assert!(diff_at("{\"a\": [1, 2]}\n", "{\"a\": [1,  2]}\n", 40).formatting_only);
}

fn diff_at(old: &str, new: &str, width: u16) -> Diff {
    diff(old, new, JSON_LANGUAGE, width)
}

#[test]
fn a_comment_that_difftastic_reads_is_still_a_syntax_error() {
    assert_as_written(
        "{\n  \"a\": 1\n}\n",
        "{\n  // why\n  \"a\": 2\n}\n",
        Options::default(),
        (TextSide::New, 2),
        &["1"],
        &["// why", "2"],
    );
}
