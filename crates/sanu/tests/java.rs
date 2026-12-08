//! Java through the shared tree-sitter layout: wraps at safe boundaries, keeps text
//! blocks whole, and shows the file as written where it cannot check a layout.

#![cfg(feature = "lang-java")]

use sanu::diff::{Diff, TextSide, diff};
use sanu::language::{Language, Problem};
use sanu::layout::{lay_out, lay_out_as};
use sanu::marks::Mark;
use sanu::matcher::MatchedBy;
use sanu::rows::Cell;

fn compare(old: &str, new: &str, width: u16) -> Diff {
    diff(old, new, Some(Language::Java), width)
}

fn layout(text: &str, width: u16) -> String {
    let result = lay_out(text, Language::Java, width);
    assert_eq!(result.as_written, None, "{text}");
    result.source.text
}

fn cells(diff: &Diff, old: bool) -> Vec<&Cell> {
    let side = diff
        .rows
        .iter()
        .map(|row| if old { &row.old } else { &row.new });
    side.filter_map(Option::as_ref).collect()
}

/// Each marked token: its text, its mark and where it starts in the original.
fn marked(diff: &Diff) -> Vec<(String, Mark, usize, usize)> {
    let mut found = vec![];
    for old in [true, false] {
        for cell in cells(diff, old) {
            for token in cell.tokens.iter().filter(|t| t.mark != Mark::Unchanged) {
                let place = token.origin.expect("a marked token has an origin");
                let text = cell.text[token.range.clone()].to_string();
                found.push((text, token.mark, place.line, place.column));
            }
        }
    }
    found
}

const SEND_OLD: &str = "class Mail {\n    void deliver() {\n        send(limits, standard, requestID, retryPolicy, deadlineMillis);\n    }\n}\n";

#[test]
fn a_long_call_wraps_with_the_same_marks_and_lines() {
    let new = SEND_OLD.replace("standard", "priority");
    let narrow = compare(SEND_OLD, &new, 40);
    let wide = compare(SEND_OLD, &new, 128);
    assert_eq!(narrow.as_written, None);
    assert_eq!(narrow.matched_by, Some(MatchedBy::Difftastic));
    let texts = |diff: &Diff| -> Vec<String> {
        cells(diff, false).iter().map(|c| c.text.clone()).collect()
    };
    assert_eq!(
        texts(&narrow),
        [
            "class Mail {",
            "    void deliver() {",
            "        send(limits, priority,",
            "            requestID, retryPolicy,",
            "            deadlineMillis);",
            "    }",
            "}",
        ]
    );
    assert_eq!(texts(&wide), new.lines().collect::<Vec<_>>());
    assert_eq!(marked(&narrow), marked(&wide));
    assert_eq!(
        marked(&wide),
        [
            ("standard".to_string(), Mark::Removed, 3, 21),
            ("priority".to_string(), Mark::Added, 3, 21)
        ]
    );
    // Every wrapped row comes from line 3 of both files.
    for old in [true, false] {
        let lines: Vec<_> = cells(&narrow, old)
            .iter()
            .map(|c| c.lines.map(|l| (l.first, l.last)))
            .collect();
        let expected = [1, 2, 3, 3, 3, 4, 5].map(|l| Some((l, l)));
        assert_eq!(lines, expected, "old: {old}");
    }
}

#[test]
fn wrapped_rows_keep_their_original_source_ranges() {
    let new = SEND_OLD.replace("standard", "priority");
    let diff = compare(SEND_OLD, &new, 40);
    for (old, text) in [(true, SEND_OLD), (false, new.as_str())] {
        let lines: Vec<&str> = text.lines().collect();
        for cell in cells(&diff, old) {
            for token in &cell.tokens {
                let place = token.origin.expect("every token comes from the original");
                let original = &lines[place.line - 1][place.column..];
                let shown = &cell.text[token.range.clone()];
                assert!(original.starts_with(shown), "{shown:?} at {place:?}");
            }
        }
    }
}

#[test]
fn a_line_breaks_at_its_outermost_list_first() {
    let text = "class A {\n    void f() {\n        result = compute(first(alpha, beta, gamma), second(delta, epsilon));\n    }\n}\n";
    assert_eq!(
        layout(text, 50),
        "class A {\n    void f() {\n        result = compute(\n            first(alpha, beta, gamma),\n            second(delta, epsilon));\n    }\n}\n"
    );
    assert!(layout(text, 30).contains("            first(alpha, beta,\n                gamma),\n"));
    // A line that fits stays as written, odd spacing and all.
    let odd = "class A {\n  int  x =f( a ,b );\n}\n";
    assert_eq!(layout(odd, 40), odd);
}

#[test]
fn a_parameter_list_wraps() {
    let text = "interface Store {\n    Record fetch(String identifier, long version, boolean includeDeleted);\n}\n";
    assert_eq!(
        layout(text, 40),
        "interface Store {\n    Record fetch(String identifier,\n        long version,\n        boolean includeDeleted);\n}\n"
    );
}

#[test]
fn a_text_block_stays_whole() {
    let block = "\"\"\"\n            Dear {name},\n              indented line\n            \"\"\"";
    let text = format!(
        "class A {{\n    String letter() {{\n        return format({block}, recipientName, senderName, signature);\n    }}\n}}\n"
    );
    for width in [40, 62, 128] {
        let laid_out = layout(&text, width);
        assert!(laid_out.contains(block), "{width}:\n{laid_out}");
    }
    // What follows the block wraps with the indentation of the line it started on.
    assert!(
        layout(&text, 40).contains("\"\"\", recipientName,\n            senderName, signature);")
    );
    // A change inside it marks the string and keeps every line.
    let new = text.replace("indented line", "indented words");
    let result = compare(&text, &new, 40);
    assert_eq!(result.as_written, None);
    let rows: Vec<&str> = cells(&result, false)
        .iter()
        .map(|c| c.text.as_str())
        .collect();
    assert!(rows.contains(&"              indented words"));
    assert!(rows.contains(&"            \"\"\", recipientName,"));
    assert!(
        marked(&result)
            .iter()
            .any(|(text, mark, line, _)| text == "words" && *mark == Mark::Added && *line == 5)
    );
}

#[test]
fn a_unicode_escape_outside_a_string_shows_the_file_as_written() {
    let escaped = "class A {\n    int x = 1;\n    int y \\u003d computeTheValueOf(firstArgument, secondArgument);\n}\n";
    let result = lay_out(escaped, Language::Java, 40);
    assert_eq!(result.source.text, escaped);
    let why = result.as_written.expect("the escape stops the layout");
    assert_eq!((why.problem, why.from_line), (Problem::Unchecked, Some(3)));

    let new = escaped.replace("int x = 1", "int x = 2");
    let diff = compare(escaped, &new, 40);
    let why = diff.as_written.clone().expect("both sides as written");
    assert_eq!(why.side, TextSide::Old);
    assert!(!diff.formatting_only);
    assert!(marked(&diff).iter().any(|(text, ..)| text == "2"));

    // In a comment Java reads it too.
    let comment = "class A {\n    // \\u000a int z;\n}\n";
    assert!(lay_out(comment, Language::Java, 40).as_written.is_some());
    // One that could end a block comment too.
    let star = "class A {\n    /* \\u002a/ int z; */\n}\n";
    assert!(lay_out(star, Language::Java, 40).as_written.is_some());
    // Another character in a comment changes no token, as in gson's JsonWriter.
    let quiet = "class A {\n    // We escape '\\u2028' and '\\uu2029' as well.\n    /** \\u00e9 */\n    void send() { deliver(limits, standard, requestID); }\n}\n";
    assert!(
        layout(quiet, 40).contains("deliver(limits,\n        standard, requestID); }\n"),
        "{}",
        layout(quiet, 40)
    );
    // `\\u` is a backslash and a `u`, not an escape.
    let doubled = "class A {\n    // \\\\u000a int z;\n}\n";
    assert_eq!(layout(doubled, 40), doubled);
    // Inside a string or a character it is the string's business.
    let string = "class A {\n    String s = \"\\u0041\";\n    char c = '\\u0042';\n}\n";
    assert_eq!(layout(string, 40), string);
}

#[test]
fn a_syntax_error_names_the_side_and_line() {
    let old = "class A {\n    void f() {\n        call(a, b);\n    }\n}\n";
    let new = "class A {\n    void f() {\n        call(a, b;\n    }\n}\n";
    let result = compare(old, new, 40);
    let why = result.as_written.expect("the new side does not parse");
    assert_eq!(why.side, TextSide::New);
    assert_eq!(why.reason.problem, Problem::Syntax);
    assert_eq!(why.reason.from_line, Some(3));
    assert!(why.reason.to_string().contains("line 3"), "{}", why.reason);
    assert!(!result.formatting_only);
    let swapped = compare(new, old, 40);
    assert_eq!(swapped.as_written.unwrap().side, TextSide::Old);
}

#[test]
fn a_spacing_only_edit_is_formatting_only() {
    let old = "class A {\n    int f(int a,int b) {\n        return a+b;\n    }\n}\n";
    let new = "class A {\n  int f(int a, int b)\n  {\n    return a + b;\n  }\n\n}\n";
    for width in [40, 128] {
        let result = compare(old, new, width);
        assert!(result.formatting_only, "{width}");
        assert!(marked(&result).is_empty());
    }
}

#[test]
fn a_real_edit_beside_a_spacing_edit_does_not_fold() {
    let old = "class A {\n    int f(int a,int b) {\n        return a+b;\n    }\n}\n";
    let new = "class A {\n    int f(int a, int b) {\n        return a-b;\n    }\n}\n";
    let result = compare(old, new, 40);
    assert!(!result.formatting_only);
    let marks = marked(&result);
    assert!(
        marks
            .iter()
            .any(|(text, mark, ..)| text == "-" && *mark == Mark::Added)
    );
    assert!(marks.iter().all(|(text, ..)| text == "-" || text == "+"));
}

#[test]
fn a_comment_that_changes_place_does_not_fold() {
    let old = "class A {\n    int x = 1; // one\n}\n";
    let new = "class A {\n    int x = 1;\n    // one\n}\n";
    assert!(!compare(old, new, 40).formatting_only);
    let plugin = Language::Java.plugin().unwrap();
    assert!(lay_out_as(old, new, plugin).is_err());
    assert!(lay_out_as(old, "class A {\n  int x=1; // one\n}\n", plugin).is_ok());
}

#[test]
fn an_added_comma_stays_marked() {
    let old = "class A {\n    int[] values = {1, 2};\n}\n";
    let new = "class A {\n    int[] values = {1, 2,};\n}\n";
    let result = compare(old, new, 40);
    assert!(!result.formatting_only);
    assert!(!result.used_safety_net);
    assert_eq!(marked(&result), [(",".to_string(), Mark::Added, 2, 24)]);
}

#[test]
fn a_moved_method_is_a_move() {
    let first = "    int first(int value) {\n        int doubled = value * 2;\n        return doubled + offset(value);\n    }\n";
    let second = "    String second(String name) {\n        String greeting = \"Hello \" + name;\n        return greeting.trim();\n    }\n";
    let third = "    void third() {\n        System.out.println(\"third\");\n    }\n";
    let old = format!("class A {{\n{first}\n{second}\n{third}}}\n");
    let new = format!("class A {{\n{second}\n{third}\n{first}}}\n");
    let result = compare(&old, &new, 62);
    let moved: Vec<&str> = cells(&result, false)
        .iter()
        .filter(|c| c.moved.is_some())
        .map(|c| c.text.as_str())
        .collect();
    assert!(moved.contains(&"    int first(int value) {"), "{moved:?}");
}

#[test]
fn the_reader_gives_whole_strings_and_comments() {
    let plugin = Language::Java.plugin().unwrap();
    let source = plugin.read("/** doc */\nclass A { String s = \"a b\"; char c = 'x'; } // end\n");
    let words: Vec<&str> = (0..source.tokens.len())
        .map(|i| source.token_text(i))
        .collect();
    assert!(words.contains(&"/** doc */"));
    assert!(words.contains(&"\"a b\""));
    assert!(words.contains(&"'x'"));
    assert!(words.contains(&"// end"));
}

/// The new side's rows at a width, and the original lines of each.
fn rows_and_lines(diff: &Diff) -> Vec<(String, Option<(usize, usize)>)> {
    let cells = cells(diff, false);
    let lines = cells
        .iter()
        .map(|c| (c.text.clone(), c.lines.map(|l| (l.first, l.last))));
    lines.collect()
}

#[test]
fn a_long_condition_wraps_after_its_operators() {
    let old = "class A {\n    boolean ready(Order order) {\n        return order.isPaid() && order.hasAddress() && !order.isCancelled();\n    }\n}\n";
    let new = old.replace("hasAddress", "hasPostcode");
    let narrow = compare(old, &new, 40);
    let wide = compare(old, &new, 128);
    assert_eq!(narrow.as_written, None);
    let rows = rows_and_lines(&narrow);
    let texts: Vec<&str> = rows.iter().map(|(text, _)| text.as_str()).collect();
    assert_eq!(
        texts[2..5],
        [
            "        return order.isPaid() &&",
            "            order.hasPostcode() &&",
            "            !order.isCancelled();",
        ]
    );
    assert!(rows[2..5].iter().all(|(_, lines)| *lines == Some((3, 3))));
    assert_eq!(rows_and_lines(&wide).len(), 5);
    assert_eq!(marked(&narrow), marked(&wide));
    assert_eq!(
        marked(&wide),
        [
            ("hasAddress".to_string(), Mark::Removed, 3, 39),
            ("hasPostcode".to_string(), Mark::Added, 3, 39)
        ]
    );
}

#[test]
fn a_builder_chain_wraps_before_its_calls() {
    let old = "class A {\n    Request build() {\n        return Request.builder().url(endpoint).header(\"Accept\", json).timeout(seconds).build();\n    }\n}\n";
    let new = old.replace("seconds", "millis");
    let narrow = compare(old, &new, 40);
    let wide = compare(old, &new, 128);
    assert_eq!(narrow.as_written, None);
    let rows = rows_and_lines(&narrow);
    let texts: Vec<&str> = rows.iter().map(|(text, _)| text.as_str()).collect();
    assert_eq!(
        texts[2..6],
        [
            "        return Request.builder()",
            "            .url(endpoint)",
            "            .header(\"Accept\", json)",
            "            .timeout(millis).build();",
        ]
    );
    assert!(rows[2..6].iter().all(|(_, lines)| *lines == Some((3, 3))));
    assert_eq!(marked(&narrow), marked(&wide));
    assert_eq!(
        marked(&wide),
        [
            ("seconds".to_string(), Mark::Removed, 3, 78),
            ("millis".to_string(), Mark::Added, 3, 78)
        ]
    );
    // A member taken from a field, not from a call, is no chain to break.
    let print = "class A {\n    void f() {\n        System.out.println(\"a long message for the reader\" + count);\n    }\n}\n";
    assert!(layout(print, 40).contains("        System.out.println(\n"));
}

#[test]
fn a_long_constant_wraps_after_its_equals_sign() {
    let old = "class Limits {\n    private static final Duration DEFAULT_TIMEOUT = Configuration.defaults.requestTimeout;\n}\n";
    let new = old.replace("requestTimeout", "readTimeout");
    let narrow = compare(old, &new, 62);
    let wide = compare(old, &new, 128);
    assert_eq!(narrow.as_written, None);
    let rows = rows_and_lines(&narrow);
    let texts: Vec<&str> = rows.iter().map(|(text, _)| text.as_str()).collect();
    assert_eq!(
        texts,
        [
            "class Limits {",
            "    private static final Duration DEFAULT_TIMEOUT =",
            "        Configuration.defaults.readTimeout;",
            "}",
        ]
    );
    assert!(rows[1..3].iter().all(|(_, lines)| *lines == Some((2, 2))));
    assert_eq!(rows_and_lines(&wide).len(), 3);
    assert_eq!(marked(&narrow), marked(&wide));
    assert_eq!(
        marked(&wide),
        [
            ("requestTimeout".to_string(), Mark::Removed, 2, 75),
            ("readTimeout".to_string(), Mark::Added, 2, 75)
        ]
    );
}

#[test]
fn an_equals_sign_breaks_only_when_the_value_cannot_start_beside_it() {
    // A call whose head fits keeps its `=` and breaks in its arguments.
    let call = "class A {\n    void f() {\n        total = computeTheTotal(first, second, third, fourth);\n    }\n}\n";
    assert!(layout(call, 50).contains("        total = computeTheTotal(first, second,\n"));
    // A long string does not fit beside it, and stays whole on the next line.
    let string = "class A {\n    void f() {\n        description += \"a description that is long enough\" + suffix;\n    }\n}\n";
    assert!(
        layout(string, 50).contains(
            "        description +=\n            \"a description that is long enough\" +\n                suffix;\n"
        ),
        "{}",
        layout(string, 50)
    );
    // An array breaks after its own brace instead.
    let array =
        "class A {\n    static final int[] PRIMES = {2, 3, 5, 7, 11, 13, 17, 19, 23, 29};\n}\n";
    assert!(layout(array, 50).contains("    static final int[] PRIMES = {2, 3, 5, 7, 11,\n"));
    // A local variable with a long field access.
    let local = "class A {\n    void f() {\n        String name = settings.profileNameOverride;\n    }\n}\n";
    assert!(
        layout(local, 40)
            .contains("        String name =\n            settings.profileNameOverride;\n")
    );
}

#[test]
fn a_long_string_stays_whole_and_overflows() {
    let old = "class A {\n    void f() {\n        log(\"a message far longer than the narrowest width we show\");\n    }\n}\n";
    let new = old.replace("void f", "void g");
    for (width, row) in [
        (
            40,
            "            \"a message far longer than the narrowest width we show\");",
        ),
        (
            128,
            "        log(\"a message far longer than the narrowest width we show\");",
        ),
    ] {
        let result = compare(old, &new, width);
        assert_eq!(result.as_written, None);
        let rows: Vec<&str> = cells(&result, false)
            .iter()
            .map(|c| c.text.as_str())
            .collect();
        assert!(rows.contains(&row), "{rows:?}");
    }
    assert_eq!(
        marked(&compare(old, &new, 40)),
        marked(&compare(old, &new, 128))
    );
}

#[test]
fn a_syntax_error_still_marks_its_tokens() {
    let old = "class A {\n    void f() {\n        call(a, b);\n    }\n}\n";
    let new = "class A {\n    void f() {\n        call(a, c;\n    }\n}\n";
    let result = compare(old, new, 40);
    assert!(result.as_written.is_some());
    let marks = marked(&result);
    assert!(
        marks.contains(&("b".to_string(), Mark::Removed, 3, 16)),
        "{marks:?}"
    );
    assert!(
        marks.contains(&("c".to_string(), Mark::Added, 3, 16)),
        "{marks:?}"
    );
}

const LETTER: &str = "class A {\n    String letter() {\n        return format(\"\"\"\n            Dear {name},\n              indented line\n            \"\"\", recipientName, senderName, signature);\n    }\n}\n";

#[test]
fn no_width_changes_a_text_block() {
    let block = "\"\"\"\n            Dear {name},\n              indented line\n            \"\"\"";
    for width in [40, 50, 62, 80, 100, 128] {
        assert!(layout(LETTER, width).contains(block), "{width}");
    }
}

#[test]
fn moving_the_closing_delimiter_of_a_text_block_shows() {
    // The closing delimiter sets how much indentation Java strips from each line.
    let new = LETTER.replace(
        "            \"\"\", recipientName",
        "        \"\"\", recipientName",
    );
    for width in [40, 128] {
        let result = compare(LETTER, &new, width);
        assert!(!result.formatting_only, "{width}");
        assert!(!marked(&result).is_empty(), "{width}");
    }
    let plugin = Language::Java.plugin().unwrap();
    assert!(lay_out_as(LETTER, &new, plugin).is_err());
}

#[test]
fn a_space_inside_a_text_block_and_another_edit_both_show() {
    let new = LETTER
        .replace(
            "              indented line",
            "                indented line",
        )
        .replace("senderName", "senderTitle");
    for width in [40, 128] {
        let result = compare(LETTER, &new, width);
        assert!(!result.formatting_only, "{width}");
        let marks = marked(&result);
        assert!(
            marks.iter().any(|(text, ..)| text == "senderTitle"),
            "{marks:?}"
        );
        assert!(
            marks
                .iter()
                .any(|(_, mark, line, _)| *mark == Mark::Added && *line == 5),
            "{width}: {marks:?}"
        );
    }
    assert_eq!(
        marked(&compare(LETTER, &new, 40)),
        marked(&compare(LETTER, &new, 128))
    );
}

#[test]
fn positions_count_past_non_ascii_text() {
    let old = "class Café {\n    String naïve = \"größe 🙂\"; int count = computeTheCount(alpha, beta, 1);\n}\n";
    let new = old.replace(", 1)", ", 2)");
    let narrow = compare(old, &new, 40);
    let wide = compare(old, &new, 128);
    assert_eq!(narrow.as_written, None);
    assert_eq!(marked(&narrow), marked(&wide));
    // Columns count UTF-16 units, as the viewers do.
    let column = "    String naïve = \"größe 🙂\"; int count = computeTheCount(alpha, beta, "
        .encode_utf16()
        .count();
    assert_eq!(
        marked(&wide),
        [
            ("1".to_string(), Mark::Removed, 2, column),
            ("2".to_string(), Mark::Added, 2, column)
        ]
    );
}

#[test]
fn an_added_and_a_deleted_file_wrap_and_mark_every_token() {
    let text = SEND_OLD;
    for (old, new) in [("", text), (text, "")] {
        let narrow = compare(old, new, 40);
        let wide = compare(old, new, 128);
        assert_eq!(narrow.as_written, None);
        assert_eq!(marked(&narrow), marked(&wide));
        let added = old.is_empty();
        let rows: Vec<&str> = cells(&narrow, !added)
            .iter()
            .map(|c| c.text.as_str())
            .collect();
        assert!(
            rows.contains(&"            requestID, retryPolicy,"),
            "{rows:?}"
        );
        let mark = if added { Mark::Added } else { Mark::Removed };
        assert!(marked(&narrow).iter().all(|(_, m, ..)| *m == mark));
        assert!(marked(&narrow).iter().any(|(t, ..)| t == "deadlineMillis"));
    }
}

#[test]
fn a_unicode_escape_inside_a_string_still_wraps() {
    let text = "class A {\n    void f() {\n        send(\"\\u00e9t\\u00e9\", standard, requestID, retryPolicy);\n    }\n}\n";
    assert!(layout(text, 40).contains("        send(\"\\u00e9t\\u00e9\", standard,\n"));
}
