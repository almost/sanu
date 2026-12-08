//! C# through the linked formatter, its checked origins and the native diff.

#![cfg(feature = "lang-csharp")]

use sanu::diff::{Diff, TextSide, diff};
use sanu::language::{Language, Problem};
use sanu::layout::{lay_out, lay_out_as};
use sanu::marks::Mark;
use sanu::matcher::MatchedBy;
use sanu::rows::Cell;

fn compare(old: &str, new: &str, width: u16) -> Diff {
    diff(old, new, Some(Language::CSharp), width)
}

fn layout(text: &str, width: u16) -> String {
    let result = lay_out(text, Language::CSharp, width);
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

fn texts(diff: &Diff, old: bool) -> Vec<String> {
    cells(diff, old).iter().map(|c| c.text.clone()).collect()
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

fn has_mark(diff: &Diff, text: &str, mark: Mark, line: usize) -> bool {
    marked(diff)
        .iter()
        .any(|(t, m, l, _)| t == text && *m == mark && *l == line)
}

/// Every token shown comes from the place in the original that its origin names.
fn assert_origins(diff: &Diff, old_text: &str, new_text: &str) {
    for (old, text) in [(true, old_text), (false, new_text)] {
        let lines: Vec<&str> = text.lines().collect();
        for cell in cells(diff, old) {
            for token in &cell.tokens {
                let place = token.origin.expect("every token comes from the original");
                let line = lines[place.line - 1];
                let mut units = 0;
                let column = line
                    .char_indices()
                    .find(|(_, c)| {
                        units += c.len_utf16();
                        units > place.column
                    })
                    .map_or(line.len(), |(at, _)| at);
                let original = &line[column..];
                let shown = &cell.text[token.range.clone()];
                assert!(original.starts_with(shown), "{shown:?} at {place:?}");
            }
        }
    }
}

const SEND_OLD: &str = "class Mail\n{\n    void Deliver()\n    {\n        Send(limits, standard, requestId, retryPolicy, deadline);\n    }\n}\n";

#[test]
fn a_long_call_wraps_with_the_same_marks_and_lines() {
    let new = SEND_OLD.replace("standard", "priority");
    let narrow = compare(SEND_OLD, &new, 40);
    let wide = compare(SEND_OLD, &new, 128);
    assert_eq!(narrow.as_written, None);
    assert_eq!(narrow.matched_by, Some(MatchedBy::Difftastic));
    assert_eq!(
        texts(&narrow, false),
        [
            "class Mail",
            "{",
            "    void Deliver()",
            "    {",
            "        Send(",
            "            limits,",
            "            priority,",
            "            requestId,",
            "            retryPolicy,",
            "            deadline",
            "        );",
            "    }",
            "}",
        ]
    );
    assert_eq!(texts(&wide, false), new.lines().collect::<Vec<_>>());
    assert_eq!(marked(&narrow), marked(&wide));
    assert_eq!(
        marked(&wide),
        [
            ("standard".to_string(), Mark::Removed, 5, 21),
            ("priority".to_string(), Mark::Added, 5, 21)
        ]
    );
    for old in [true, false] {
        let lines: Vec<_> = cells(&narrow, old)
            .iter()
            .map(|c| c.lines.map(|l| (l.first, l.last)))
            .collect();
        let expected = [1, 2, 3, 4, 5, 5, 5, 5, 5, 5, 5, 6, 7].map(|l| Some((l, l)));
        assert_eq!(lines, expected, "old: {old}");
    }
    assert_origins(&narrow, SEND_OLD, &new);
}

#[test]
fn a_condition_and_a_call_chain_wrap() {
    let old = "class A\n{\n    bool Ready(Order order) => order.IsPaid && order.HasAddress && !order.IsCancelled;\n    IEnumerable<int> Ids() => orders.Where(o => o.IsPaid).Select(o => o.Id).OrderBy(id => id).ToList();\n}\n";
    let new = old.replace("HasAddress", "HasPostcode");
    let narrow = compare(old, &new, 40);
    assert_eq!(narrow.as_written, None);
    assert_eq!(
        texts(&narrow, false)[2..13],
        [
            "    bool Ready(Order order) =>",
            "        order.IsPaid",
            "        && order.HasPostcode",
            "        && !order.IsCancelled;",
            "",
            "    IEnumerable<int> Ids() =>",
            "        orders",
            "            .Where(o => o.IsPaid)",
            "            .Select(o => o.Id)",
            "            .OrderBy(id => id)",
            "            .ToList();",
        ]
    );
    assert_eq!(marked(&narrow), marked(&compare(old, &new, 128)));
    // A member of a name, not of a call, is no chain to break.
    let print = "class A\n{\n    void F()\n    {\n        System.Console.WriteLine(\"a long message\" + count);\n    }\n}\n";
    assert!(layout(print, 40).contains("        System.Console.WriteLine(\n"));
}

#[test]
fn a_spacing_only_edit_is_formatting_only() {
    let old = "class A\n{\n    int F(int a,int b)\n    {\n        return a+b;\n    }\n}\n";
    let new = "class A {\n  int F(int a, int b) {\n    return a + b;\n  }\n\n}\n";
    for width in [40, 128] {
        let result = compare(old, new, width);
        assert!(result.formatting_only, "{width}");
        assert!(marked(&result).is_empty());
    }
}

#[test]
fn a_moved_method_is_a_move() {
    let first = "    int First(int value)\n    {\n        int doubled = value * 2;\n        return doubled + Offset(value);\n    }\n";
    let second = "    string Second(string name)\n    {\n        string greeting = \"Hello \" + name;\n        return greeting.Trim();\n    }\n";
    let third = "    void Third()\n    {\n        Console.WriteLine(\"third\");\n    }\n";
    let old = format!("class A\n{{\n{first}\n{second}\n{third}}}\n");
    let new = format!("class A\n{{\n{second}\n{third}\n{first}}}\n");
    let result = compare(&old, &new, 62);
    let moved: Vec<&str> = cells(&result, false)
        .iter()
        .filter(|c| c.moved.is_some())
        .map(|c| c.text.as_str())
        .collect();
    assert!(moved.contains(&"    int First(int value)"), "{moved:?}");
}

#[test]
fn a_syntax_error_names_the_side_and_line() {
    let old = "class A\n{\n    void F()\n    {\n        Call(a, b);\n    }\n}\n";
    let new = "class A\n{\n    void F()\n    {\n        Call(a, c;\n    }\n}\n";
    let result = compare(old, new, 40);
    let why = result
        .as_written
        .clone()
        .expect("the new side does not parse");
    assert_eq!(why.side, TextSide::New);
    assert_eq!(why.reason.problem, Problem::Syntax);
    assert_eq!(why.reason.from_line, Some(5));
    assert!(why.reason.to_string().contains("line 5"), "{}", why.reason);
    assert!(!result.formatting_only);
    assert!(has_mark(&result, "c", Mark::Added, 5));
    assert_eq!(
        compare(new, old, 40).as_written.unwrap().side,
        TextSide::Old
    );
}

#[test]
fn a_long_string_stays_whole() {
    let text = "class A\n{\n    string s = $\"Dear {name}, your order {order.Id} has shipped to {address}\";\n}\n";
    for width in [40, 62] {
        let laid_out = layout(text, width);
        assert!(
            laid_out.contains("$\"Dear {name}, your order {order.Id} has shipped to {address}\""),
            "{laid_out}"
        );
    }
}

const RAW: &str =
    "\"\"\"\n            Dear {name},\n              \"quoted\" line\n            \"\"\"";

fn raw_text() -> String {
    format!(
        "class A\n{{\n    string Letter()\n    {{\n        return Format({RAW}, recipientName, senderName, signature);\n    }}\n}}\n"
    )
}

#[test]
fn a_raw_string_stays_whole_with_its_closing_indentation() {
    let text = raw_text();
    for width in [40, 50, 62, 80, 100, 128] {
        let laid_out = layout(&text, width);
        assert!(laid_out.contains(RAW), "{width}:\n{laid_out}");
    }
    assert!(layout(&text, 40).contains(
        "\"\"\",\n            recipientName,\n            senderName,\n            signature"
    ));
    // A raw string with more quotes, interpolated, and on one line.
    let more = "class A\n{\n    string a = \"\"\"\"\n        has \"\"\" inside\n          \"\"\"\";\n    string b = $$\"\"\"{{name}} and {not}\"\"\";\n}\n";
    assert_eq!(layout(more, 128), more);
    // At 40 the second breaks after its `=`, and both stay whole.
    assert_eq!(layout(more, 40), more.replace("b = $$", "b =\n        $$"));
}

#[test]
fn an_edit_inside_a_raw_string_shows() {
    let text = raw_text();
    let new = text.replace("\"quoted\" line", "\"quoted\" words");
    let result = compare(&text, &new, 40);
    assert_eq!(result.as_written, None);
    let rows = texts(&result, false);
    assert!(rows.contains(&"              \"quoted\" words".to_string()));
    assert!(has_mark(&result, "words", Mark::Added, 7));
    assert_origins(&result, &text, &new);
}

#[test]
fn moving_a_raw_closing_delimiter_is_an_edit_beside_another() {
    // The closing quotes say how much indentation each line loses, so moving them
    // changes the string. Together with another edit, neither folds away.
    let text = raw_text();
    let new = text
        .replace(
            "            \"\"\", recipientName",
            "          \"\"\", recipientName",
        )
        .replace("senderName", "authorName");
    let result = compare(&text, &new, 40);
    assert!(!result.formatting_only);
    assert!(has_mark(&result, "authorName", Mark::Added, 8));
    let plugin = Language::CSharp.plugin().unwrap();
    let moved_only = text.replace(
        "            \"\"\", recipientName",
        "          \"\"\", recipientName",
    );
    assert!(lay_out_as(&text, &moved_only, plugin).is_err());
    assert!(!compare(&text, &moved_only, 40).formatting_only);
    assert!(
        !compare(&text, &moved_only, 40)
            .rows
            .iter()
            .all(|row| { row.new.as_ref().is_none_or(|cell| !cell.changed) })
    );
}

#[test]
fn literal_string_text_survives_formatting_inside_an_interpolation() {
    let text = "class A\n{\n    string path = Combine(@\"C:\\Program Files\\App\", @\"multi\n  line \"\"quoted\"\"\", $@\"{root}\\bin\");\n    string greeting = Format($\"Hello {name,10:N2}, {(ok ? \"yes\" : \"no\")}\", culture, extra);\n}\n";
    for width in [40, 62, 128] {
        let laid_out = layout(text, width);
        for whole in [
            "@\"C:\\Program Files\\App\"",
            "@\"multi\n  line \"\"quoted\"\"\"",
            "$@\"{root}\\bin\"",
            "$\"Hello {name, 10:N2}, {(ok ? \"yes\" : \"no\")}\"",
        ] {
            assert!(laid_out.contains(whole), "{width}: {whole}\n{laid_out}");
        }
    }
    let new = text.replace("line \"\"quoted", "line \"\"cited");
    let result = compare(text, &new, 40);
    assert!(
        has_mark(&result, "cited", Mark::Added, 4),
        "{:?}",
        marked(&result)
    );
    let new = text.replace("{name,10:N2}", "{name,12:N2}");
    let result = compare(text, &new, 40);
    assert!(!result.formatting_only);
    assert!(
        marked(&result)
            .iter()
            .any(|(t, m, l, _)| t.contains("12") && *m == Mark::Added && *l == 5),
        "{:?}",
        marked(&result)
    );
    // Spaces inside a verbatim string are its text.
    let spaced = text.replace("multi\n  line", "multi\n    line");
    assert!(!compare(text, &spaced, 40).formatting_only);
}

const DIRECTIVES: &str = "#nullable enable\n#define TRACE_ALL\nusing System;\n\nnamespace Shop;\n\n#region Orders\nclass Orders\n{\n#pragma warning disable CS0168\n#if DEBUG && !NETSTANDARD2_0\n    void Log(string message) => Console.WriteLine(message, first, second, third);\n#elif NET6_0_OR_GREATER\n    void Log(string message) => Trace.WriteLine(message, first, second, third);\n#else\n    void Log(string message) { }\n#endif // logging\n}\n#endregion\n";

#[test]
fn directive_lines_stay_whole_on_their_own_lines() {
    for width in [40, 50, 62, 80, 100, 128] {
        let laid_out = layout(DIRECTIVES, width);
        let lines: Vec<&str> = laid_out.lines().collect();
        for directive in [
            "#nullable enable",
            "#define TRACE_ALL",
            "#region Orders",
            "#pragma warning disable CS0168",
            "#if DEBUG && !NETSTANDARD2_0",
            "#elif NET6_0_OR_GREATER",
            "#else",
            "#endif // logging",
            "#endregion",
        ] {
            assert!(
                lines.contains(&directive),
                "{width}: {directive}\n{laid_out}"
            );
        }
    }
    let plugin = Language::CSharp.plugin().unwrap();
    let source = plugin.read(DIRECTIVES);
    let words: Vec<&str> = (0..source.tokens.len())
        .map(|i| source.token_text(i))
        .collect();
    assert!(words.contains(&"#if DEBUG && !NETSTANDARD2_0"));
    assert!(words.contains(&"#pragma warning disable CS0168"));
    // Every branch is code to lay out, the one a build skips too.
    let laid_out = layout(DIRECTIVES, 40);
    assert!(laid_out.contains(
        "    void Log(string message) =>\n        Trace.WriteLine(\n            message,"
    ));
}

#[test]
fn an_edit_in_every_branch_shows() {
    let new = DIRECTIVES
        .replace(
            "first, second, third);\n#elif",
            "first, second, fourth);\n#elif",
        )
        .replace("Trace.WriteLine", "Debug.WriteLine")
        .replace("message) { }", "text) { }");
    for width in [40, 128] {
        let result = compare(DIRECTIVES, &new, width);
        assert_eq!(result.as_written, None);
        assert!(has_mark(&result, "fourth", Mark::Added, 12));
        assert!(has_mark(&result, "Debug", Mark::Added, 14));
        assert!(has_mark(&result, "text", Mark::Added, 16));
        assert_origins(&result, DIRECTIVES, &new);
    }
    assert_eq!(
        marked(&compare(DIRECTIVES, &new, 40)),
        marked(&compare(DIRECTIVES, &new, 128))
    );
}

#[test]
fn an_edit_inside_a_directive_shows() {
    for (from, to, word) in [
        (
            "#if DEBUG && !NETSTANDARD2_0",
            "#if DEBUG && !NET48",
            "NET48",
        ),
        (
            "#elif NET6_0_OR_GREATER",
            "#elif NET8_0_OR_GREATER",
            "NET8_0_OR_GREATER",
        ),
        ("#region Orders", "#region Baskets", "Baskets"),
        (
            "#pragma warning disable CS0168",
            "#pragma warning disable CS0219",
            "CS0219",
        ),
        ("#define TRACE_ALL", "#define TRACE_SOME", "TRACE_SOME"),
        ("#nullable enable", "#nullable disable", "disable"),
    ] {
        let new = DIRECTIVES.replace(from, to);
        let result = compare(DIRECTIVES, &new, 40);
        assert_eq!(result.as_written, None);
        assert!(!result.formatting_only);
        assert!(
            marked(&result)
                .iter()
                .any(|(t, m, ..)| t.contains(word) && *m == Mark::Added),
            "{to}: {:?}",
            marked(&result)
        );
    }
    // Spaces inside a directive are its own business, so they show too.
    let spaced = DIRECTIVES.replace("#region Orders", "#region  Orders");
    assert!(!compare(DIRECTIVES, &spaced, 40).formatting_only);
}

#[test]
fn a_directive_that_shares_its_line_shows_as_written() {
    let plugin = Language::CSharp.plugin().unwrap();
    let old = "class A\n{\n#if DEBUG\n    void F() { }\n#endif\n}\n";
    for (new, line) in [
        ("class A\n{ #if DEBUG\n    void F() { }\n#endif\n}\n", 2),
        (
            "class A\n{\n#if DEBUG\n    void F() { }\n#endif void G() { }\n}\n",
            5,
        ),
        (
            "class A\n{\n#if DEBUG\n    void F() { }\n#else void G() { }\n#endif\n}\n",
            5,
        ),
    ] {
        let why = lay_out(new, Language::CSharp, 40).as_written.expect(new);
        assert_eq!(
            (why.problem, why.from_line),
            (Problem::Unchecked, Some(line)),
            "{new}"
        );
        assert!(why.detail.contains('#'), "{}", why.detail);
        assert!(lay_out_as(old, new, plugin).is_err(), "{new}");
        let result = compare(old, new, 40);
        assert!(!result.formatting_only, "{new}");
        assert_eq!(result.as_written.expect("as written").side, TextSide::New);
    }
}

#[test]
fn conditional_code_that_cannot_be_read_shows_as_written() {
    // Each branch is half a call, which the grammar cannot read.
    let old = "class A\n{\n    void F()\n    {\n#if NET\n        Call(first,\n#else\n        Call(second,\n#endif\n            last);\n    }\n}\n";
    let new = old.replace("last", "final");
    let result = compare(old, &new, 40);
    let why = result
        .as_written
        .clone()
        .expect("cannot check the branches");
    assert_eq!(why.side, TextSide::Old);
    assert_eq!(why.reason.problem, Problem::Syntax);
    assert!(
        why.reason.detail.contains("#if on line 5"),
        "{}",
        why.reason
    );
    assert!(why.reason.from_line.is_some());
    assert_eq!(texts(&result, false), new.lines().collect::<Vec<_>>());
    assert!(has_mark(&result, "final", Mark::Added, 10));
}

#[test]
fn code_the_grammar_cannot_read_names_its_own_line() {
    // The parser still cannot read the C# 13 constraint `allows ref struct`.
    let text =
        "// Licensed to the .NET Foundation.\nclass A<T>\n    where T : allows ref struct\n{\n}\n";
    let why = lay_out(text, Language::CSharp, 40)
        .as_written
        .expect("cannot read allows ref struct");
    assert_eq!((why.problem, why.from_line), (Problem::Syntax, Some(3)));
    assert!(!why.detail.contains("Licensed"), "{}", why.detail);
    // Found there too: an `#if` round two enum members, which the grammar reads as
    // one at most. The reason names the `#if`, not a directive out of place.
    let members = "enum Ids\n{\n    First = 1,\n#if !TARGET_WASM\n    Second = 2,\n    Third = 3,\n#endif\n    Fourth = 4,\n}\n";
    let why = lay_out(members, Language::CSharp, 40)
        .as_written
        .expect("cannot read the #if");
    assert_eq!(why.problem, Problem::Syntax);
    assert!(why.detail.contains("#if on line 4"), "{}", why.detail);
    let new = members.replace("Third = 3", "Third = 30");
    let result = compare(members, &new, 40);
    assert!(
        has_mark(&result, "30", Mark::Added, 6),
        "{:?}",
        marked(&result)
    );
}

#[test]
fn a_word_the_grammar_skips_after_an_error_still_shows() {
    // Found in dotnet/runtime: after `#endif` in a parameter list, Tree-sitter
    // skipped `result` inside an error node without a leaf for it.
    let old = "class A\n{\n    private bool TryParse(\n#if NET\n        ReadOnlySpan<char> source,\n#else\n        string source,\n#endif\n        out T result)\n    {\n        return true;\n    }\n}\n";
    let new = old.replace("return true", "return false");
    let result = compare(old, &new, 40);
    assert!(result.as_written.is_some());
    for (old_side, text) in [(true, old), (false, new.as_str())] {
        let mut words = String::new();
        for cell in cells(&result, old_side) {
            for token in &cell.tokens {
                words.push_str(&cell.text[token.range.clone()]);
            }
        }
        let squeezed: String = text.split_whitespace().collect();
        assert_eq!(words, squeezed);
    }
    assert_origins(&result, old, &new);
    assert!(has_mark(&result, "false", Mark::Added, 11));
}

#[test]
fn utf8_positions_count_bytes_after_non_ascii_text() {
    let old = "class Café\n{\n    string naïve = \"Grüße\"; int größe = Résumé(ünë, two, three, four, five, six);\n}\n";
    let new = old.replace("three", "drei");
    for width in [40, 128] {
        let result = compare(old, &new, width);
        assert_eq!(result.as_written, None);
        let marks = marked(&result);
        // Columns count UTF-16 units.
        let line = old.lines().nth(2).unwrap();
        let column = line[..line.find("three").unwrap()].encode_utf16().count();
        assert_eq!(column, 57);
        assert!(
            marks.contains(&("three".to_string(), Mark::Removed, 3, column)),
            "{marks:?}"
        );
        assert!(
            marks.contains(&("drei".to_string(), Mark::Added, 3, column)),
            "{marks:?}"
        );
        assert_origins(&result, old, &new);
    }
}

#[test]
fn an_added_and_a_deleted_file() {
    let text = "class A\n{\n    void F() => Send(limits, standard, requestId, retryPolicy);\n}\n";
    let added = compare("", text, 40);
    assert!(added.rows.iter().all(|row| row.old.is_none()));
    assert!(added.as_written.is_none());
    assert!(texts(&added, false).len() > 4);
    assert!(has_mark(&added, "Send", Mark::Added, 3));
    let deleted = compare(text, "", 40);
    assert!(deleted.rows.iter().all(|row| row.new.is_none()));
    assert!(has_mark(&deleted, "Send", Mark::Removed, 3));
}

#[test]
fn a_trailing_comma_alone_folds() {
    let old = "class A\n{\n    int[] values = { 1, 2 };\n}\n";
    let new = "class A\n{\n    int[] values = { 1, 2, };\n}\n";
    let result = compare(old, new, 40);
    assert!(result.formatting_only);
    assert!(marked(&result).is_empty());
}

#[test]
fn a_comment_that_changes_place_does_not_fold() {
    let old = "class A\n{\n    int x = 1; // one\n}\n";
    let new = "class A\n{\n    int x = 1;\n    // one\n}\n";
    assert!(!compare(old, new, 40).formatting_only);
}

#[test]
fn sorted_usings_modifiers_and_wrapped_edits_keep_their_origins() {
    let old = "using Z; // last\nusing A; // first copy\nusing A; // second copy\nstatic\npublic class Invoice\n{\n    public static string Describe(int amount, int digits) => Render($\"gross {amount+digits: 00}\", defaultCurrency, roundingPolicy, customerSettings);\n    public enum Units { One = 1, Two = 2 }\n}\n";
    let new = old
        .replace("defaultCurrency", "invoiceCurrency")
        .replace("Two = 2", "Two = 9");
    for width in [40, 80] {
        let diff = compare(old, &new, width);
        assert_eq!(diff.as_written, None);
        for (side, original) in [(true, old), (false, new.as_str())] {
            let rows = cells(&diff, side);
            let lines: Vec<_> = rows[..3].iter().map(|r| r.lines.unwrap().first).collect();
            assert_eq!(lines, [2, 3, 1]);
            for (row, expected) in
                rows[..3]
                    .iter()
                    .zip(["// first copy", "// second copy", "// last"])
            {
                assert!(row.text.ends_with(expected));
                assert!(
                    row.tokens
                        .iter()
                        .all(|t| t.origin.unwrap().line == row.lines.unwrap().first)
                );
            }
            let class = rows
                .iter()
                .find(|r| r.text.contains("class Invoice"))
                .unwrap();
            for (word, line) in [("public", 5), ("static", 4)] {
                let token = class
                    .tokens
                    .iter()
                    .find(|t| &class.text[t.range.clone()] == word)
                    .unwrap();
                assert_eq!(token.origin.unwrap().line, line);
            }
            let laid = lay_out(original, Language::CSharp, width);
            for (shown, written) in [
                ("amount + digits", "amount+digits"),
                ("digits: 00", "digits: 00"),
                (": 00", ": 00"),
                ("roundingPolicy", "roundingPolicy"),
            ] {
                let byte = laid.source.text.find(shown).unwrap();
                let index = laid.pieces.partition_point(|piece| piece.to.end <= byte);
                let piece = &laid.pieces[index];
                assert!(piece.to.contains(&byte));
                let from = piece.from.start + byte - piece.to.start;
                assert_eq!(laid.origins[index].place.line, 7);
                assert_eq!(from, original.find(written).unwrap(), "{shown}");
            }
            let enum_row = rows.iter().find(|r| r.text.contains("Two =")).unwrap();
            let comma = enum_row
                .tokens
                .iter()
                .find(|t| &enum_row.text[t.range.clone()] == ",")
                .unwrap();
            assert_eq!(comma.origin, None);
            assert_eq!(enum_row.lines.unwrap().first, 8);
        }
        for (text, mark, line) in [
            ("defaultCurrency", Mark::Removed, 7),
            ("invoiceCurrency", Mark::Added, 7),
            ("2", Mark::Removed, 8),
            ("9", Mark::Added, 8),
        ] {
            assert!(has_mark(&diff, text, mark, line), "{:?}", marked(&diff));
        }
    }
}

#[test]
fn a_sorted_wrapped_using_and_a_written_trailing_comma_keep_their_columns() {
    let old = "using Zebra;\nusing System.Reflection.ReallyLongAssemblySegment.PortableExecutable.ProgramHeaders;\nenum E { A, B, }\n";
    let new = old.replace("ProgramHeaders", "ProgramNames");
    for width in [40, 80] {
        let diff = compare(old, &new, width);
        assert_eq!(diff.as_written, None);
        assert_origins(&diff, old, &new);
        assert!(has_mark(&diff, "ProgramHeaders", Mark::Removed, 2));
        assert!(has_mark(&diff, "ProgramNames", Mark::Added, 2));
        let rows = cells(&diff, false);
        let names = rows
            .iter()
            .find(|row| row.text.contains("ProgramNames"))
            .unwrap();
        assert!(names.text.starts_with("    ."));
        assert_eq!(names.lines.unwrap().first, 2);
        let comma = rows
            .iter()
            .find(|row| row.text.trim() == "B,")
            .unwrap()
            .tokens
            .last()
            .unwrap()
            .origin
            .unwrap();
        assert_eq!((comma.line, comma.column), (3, 13));
    }
}
