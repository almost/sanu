//! C through the shared tree-sitter layout: wraps lists and long expressions,
//! keeps every preprocessor directive whole and alone on its lines, keeps the
//! arguments of a call that may be a macro as written, and shows the file as
//! written where it cannot check a layout.

#![cfg(feature = "lang-c")]

use sanu::diff::{Diff, Present, TextSide, diff};
use sanu::language::{Language, Problem};
use sanu::layout::{lay_out, lay_out_as};
use sanu::marks::Mark;
use sanu::matcher::MatchedBy;
use sanu::rows::Cell;
use std::path::Path;

fn compare(old: &str, new: &str, width: u16) -> Diff {
    diff(old, new, Some(Language::C), width)
}

fn layout(text: &str, width: u16) -> String {
    let result = lay_out(text, Language::C, width);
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

/// Whether some marked text on this side and original line holds `word`.
fn marks_word(diff: &Diff, mark: Mark, line: usize, word: &str) -> bool {
    marked(diff)
        .iter()
        .any(|(text, m, l, _)| *m == mark && *l == line && text.contains(word))
}

/// Every row's text and original lines, on one side.
fn rows_and_lines(diff: &Diff, old: bool) -> Vec<(String, Option<(usize, usize)>)> {
    let cells = cells(diff, old);
    let lines = cells
        .iter()
        .map(|c| (c.text.clone(), c.lines.map(|l| (l.first, l.last))));
    lines.collect()
}

/// Every token shown is where its origin says in the original text.
fn assert_origins(diff: &Diff, old_text: &str, new_text: &str) {
    for (old, text) in [(true, old_text), (false, new_text)] {
        let lines: Vec<&str> = text.lines().collect();
        for cell in cells(diff, old) {
            for token in &cell.tokens {
                let place = token.origin.expect("every token comes from the original");
                let line = lines[place.line - 1];
                let mut units = 0;
                let at = line
                    .char_indices()
                    .find(|(_, c)| {
                        let here = units;
                        units += c.len_utf16();
                        here == place.column
                    })
                    .map_or(line.len(), |(at, _)| at);
                let original = &line[at..];
                let shown = &cell.text[token.range.clone()];
                assert!(original.starts_with(shown), "{shown:?} at {place:?}");
            }
        }
    }
}

const SEND: &str = "#include <stdio.h>\n\nint deliver(struct mail *m) {\n    return send(limits, standard, request_id, retry_policy, deadline);\n}\n";

#[test]
fn a_small_token_change_is_marked() {
    let new = SEND.replace("retry_policy", "retries");
    let result = compare(SEND, &new, 128);
    assert_eq!(result.as_written, None);
    assert_eq!(result.matched_by, Some(MatchedBy::Difftastic));
    assert!(!result.formatting_only);
    assert_eq!(
        marked(&result),
        [
            ("retry_policy".to_string(), Mark::Removed, 4, 46),
            ("retries".to_string(), Mark::Added, 4, 46)
        ]
    );
}

#[test]
fn a_long_call_wraps_at_40_and_stays_whole_at_128_with_the_same_marks() {
    let new = SEND.replace("standard", "priority");
    let narrow = compare(SEND, &new, 40);
    let wide = compare(SEND, &new, 128);
    assert_eq!(narrow.as_written, None);
    assert_eq!(
        texts(&narrow, false),
        [
            "#include <stdio.h>",
            "",
            "int deliver(struct mail *m) {",
            "    return send(limits, priority,",
            "        request_id, retry_policy,",
            "        deadline);",
            "}",
        ]
    );
    assert_eq!(texts(&wide, false), new.lines().collect::<Vec<_>>());
    assert_eq!(marked(&narrow), marked(&wide));
    assert_eq!(
        marked(&wide),
        [
            ("standard".to_string(), Mark::Removed, 4, 24),
            ("priority".to_string(), Mark::Added, 4, 24)
        ]
    );
    for old in [true, false] {
        let lines: Vec<_> = rows_and_lines(&narrow, old)
            .into_iter()
            .map(|(_, lines)| lines)
            .collect();
        let expected = [1, 0, 3, 4, 4, 4, 5].map(|l| (l > 0).then_some((l, l)));
        assert_eq!(lines, expected, "old: {old}");
    }
    assert_origins(&narrow, SEND, &new);
}

#[test]
fn a_long_condition_wraps_after_its_operators() {
    let text = "int ready(struct order *o) {\n    return o->paid && o->address && !o->cancelled && o->items;\n}\n";
    assert_eq!(
        layout(text, 40),
        "int ready(struct order *o) {\n    return o->paid && o->address &&\n        !o->cancelled && o->items;\n}\n"
    );
    // A line that fits stays as written, odd spacing and all.
    let odd = "int  x =f( a ,b );\n";
    assert_eq!(layout(odd, 40), odd);
}

#[test]
fn parameters_and_initialisers_wrap() {
    let text = "static const int primes[] = {2, 3, 5, 7, 11, 13, 17, 19, 23, 29, 31, 37};\nint fetch(const char *identifier, long version, int include_deleted);\n";
    assert_eq!(
        layout(text, 40),
        "static const int primes[] = {2, 3, 5, 7,\n    11, 13, 17, 19, 23, 29, 31, 37};\nint fetch(const char *identifier,\n    long version, int include_deleted);\n"
    );
}

#[test]
fn a_spacing_only_edit_is_formatting_only() {
    let old = "#include <stdio.h>\n\nint f(int a,int b) {\n    return a+b;\n}\n";
    let new = "#include <stdio.h>\n\nint f(int a, int b)\n{\n  return a + b;\n}\n\n";
    for width in [40, 128] {
        let result = compare(old, new, width);
        assert!(result.formatting_only, "{width}");
        assert!(marked(&result).is_empty());
    }
}

#[test]
fn a_moved_function_is_a_move() {
    let first = "int first(int value) {\n    int doubled = value * 2;\n    return doubled + offset(value);\n}\n";
    let second = "const char *second(const char *name) {\n    size_t length = strlen(name) + 7;\n    return greet(name, length);\n}\n";
    let third = "void third(void) {\n    puts(\"third\");\n}\n";
    let old = format!("{first}\n{second}\n{third}");
    let new = format!("{second}\n{third}\n{first}");
    let result = compare(&old, &new, 62);
    let moved: Vec<&str> = cells(&result, false)
        .iter()
        .filter(|c| c.moved.is_some())
        .map(|c| c.text.as_str())
        .collect();
    assert!(moved.contains(&"int first(int value) {"), "{moved:?}");
}

#[test]
fn a_syntax_error_names_the_side_and_line_and_keeps_marks() {
    let old = "int f(void) {\n    call(a, b);\n    return 1;\n}\n";
    let new = "int f(void) {\n    call(a, b;\n    return 2;\n}\n";
    let result = compare(old, new, 40);
    let why = result
        .as_written
        .clone()
        .expect("the new side does not parse");
    assert_eq!(why.side, TextSide::New);
    assert_eq!(why.reason.problem, Problem::Syntax);
    assert_eq!(why.reason.from_line, Some(2));
    assert!(why.reason.to_string().contains("line 2"), "{}", why.reason);
    assert!(!result.formatting_only);
    assert!(marks_word(&result, Mark::Added, 3, "2"));
    let swapped = compare(new, old, 40);
    assert_eq!(swapped.as_written.unwrap().side, TextSide::Old);
}

#[test]
fn a_string_stays_whole() {
    let text =
        "void f(void) {\n    puts(\"a message that is much longer than forty columns\");\n}\n";
    for width in [20, 40, 128] {
        let laid_out = layout(text, width);
        assert!(
            laid_out.contains("\"a message that is much longer than forty columns\""),
            "{width}:\n{laid_out}"
        );
    }
}

// The preprocessor.

const DEFINE: &str = "#define SWAP(a, b) do { int swap_tmp = (a); \\\n        (a) = (b); (b) = swap_tmp; } while (0)\n#define LIMIT 1024 /* bytes */\n#pragma once\n";

#[test]
fn a_directive_stays_whole_with_its_continuations() {
    for width in [10, 40, 128] {
        assert_eq!(layout(DEFINE, width), DEFINE, "{width}");
    }
    let new = DEFINE.replace("(b) = swap_tmp", "(b) = tmp");
    let result = compare(DEFINE, &new, 40);
    assert_eq!(result.as_written, None);
    assert!(marks_word(&result, Mark::Removed, 2, "swap_tmp"));
    assert!(marks_word(&result, Mark::Added, 2, "tmp"));
    // A change of space in a definition can change what it means.
    let spaced = DEFINE.replace("SWAP(a, b) do", "SWAP (a, b) do");
    assert!(!compare(DEFINE, &spaced, 40).formatting_only);
    let joined = DEFINE.replace("\\\n        ", "");
    assert!(!compare(DEFINE, &joined, 128).formatting_only);
}

const BRANCHES: &str = "int setup(void) {\n#if defined(HAVE_EPOLL) && !defined(FORCE_SELECT) && HAVE_EPOLL_VERSION > 2\n    use_epoll(events, max_events, timeout);\n#elif defined(HAVE_KQUEUE)\n    use_kqueue(events, max_events, timeout);\n#else\n    use_select(events, max_events, timeout);\n#endif\n    return 0;\n}\n";

#[test]
fn a_long_if_line_stays_whole_and_its_branches_wrap() {
    let laid_out = layout(BRANCHES, 40);
    assert!(laid_out.contains(
        "\n#if defined(HAVE_EPOLL) && !defined(FORCE_SELECT) && HAVE_EPOLL_VERSION > 2\n"
    ));
    assert!(laid_out.contains("    use_kqueue(events, max_events,\n        timeout);\n"));
    assert_eq!(layout(BRANCHES, 128), BRANCHES);
}

#[test]
fn an_edit_in_every_branch_is_marked() {
    let new = BRANCHES
        .replace("use_epoll(events", "use_epoll(fds")
        .replace("use_kqueue(events", "use_kqueue(fds")
        .replace("use_select(events", "use_select(fds")
        .replace("> 2", "> 3");
    for width in [40, 128] {
        let result = compare(BRANCHES, &new, width);
        assert_eq!(result.as_written, None);
        for line in [3, 5, 7] {
            assert!(marks_word(&result, Mark::Added, line, "fds"), "{line}");
            assert!(marks_word(&result, Mark::Removed, line, "events"), "{line}");
        }
        assert!(marks_word(&result, Mark::Added, 2, "3"));
    }
    // A change of space inside the `#if` line is not a change of layout.
    let spaced = BRANCHES.replace("#elif defined", "#elif  defined");
    assert!(!compare(BRANCHES, &spaced, 40).formatting_only);
}

#[test]
fn branches_the_grammar_cannot_read_show_as_written_with_marks() {
    let old = "int f(int x) {\n#ifdef FAST\n    if (x > 0) {\n#else\n    if (x >= 0) {\n#endif\n        return 1;\n    }\n    return 0;\n}\n";
    let new = old.replace("x > 0", "x > 1").replace("x >= 0", "x >= 1");
    let result = compare(old, &new, 40);
    let why = result
        .as_written
        .clone()
        .expect("the branches split a statement");
    assert_eq!(why.side, TextSide::Old);
    assert_eq!(why.reason.problem, Problem::Syntax);
    assert!(why.reason.from_line.is_some());
    assert!(marks_word(&result, Mark::Added, 3, "1"));
    assert!(marks_word(&result, Mark::Added, 5, "1"));
}

#[test]
fn includes_that_change_order_are_an_edit() {
    let old = "#include <stdio.h>\n#include \"server.h\"\n\nint x;\n";
    let new = "#include \"server.h\"\n#include <stdio.h>\n\nint x;\n";
    let result = compare(old, new, 40);
    assert_eq!(result.as_written, None);
    assert!(!result.formatting_only);
    assert!(!marked(&result).is_empty());
    let plugin = Language::C.plugin().unwrap();
    assert!(lay_out_as(old, new, plugin).is_err());
    assert_eq!(layout(old, 10), old);
}

#[test]
fn a_directive_not_alone_on_its_line_shows_as_written() {
    for (text, line) in [
        ("int y; #define Z 3\nint z;\n", 1),
        ("int a;\n#ifdef K int k;\n#endif\n", 2),
    ] {
        let result = lay_out(text, Language::C, 40);
        assert_eq!(result.source.text, text);
        let why = result.as_written.expect("the directive is not alone");
        assert_eq!(
            (why.problem, why.from_line),
            (Problem::Unchecked, Some(line))
        );
    }
    // A comment after a directive is fine.
    let comment = "#ifdef K /* keys */\nint k;\n#endif // K\n";
    assert_eq!(layout(comment, 10), comment);
}

const MACROS: &str = "#define log_at(level, ...) printf(#__VA_ARGS__)\nvoid f(void) {\n    CHECK(first_condition && second_condition, \"a message to show\");\n    log_at(LOG_WARNING, first_argument, second_argument, third);\n    plain_call(first_argument, second_argument, third_argument);\n}\n";

#[test]
fn the_arguments_of_a_macro_never_wrap() {
    let laid_out = layout(MACROS, 40);
    assert!(
        laid_out
            .contains("    CHECK(first_condition && second_condition, \"a message to show\");\n")
    );
    assert!(
        laid_out.contains("    log_at(LOG_WARNING, first_argument, second_argument, third);\n")
    );
    // A call that is no macro of the file still wraps.
    assert!(
        laid_out.contains("    plain_call(first_argument,\n"),
        "{laid_out}"
    );
}

#[test]
fn a_space_inside_macro_arguments_counts_with_another_edit() {
    let new = MACROS
        .replace("first_condition && second", "first_condition&&second")
        .replace("third_argument", "last_argument");
    for width in [40, 128] {
        let result = compare(MACROS, &new, width);
        assert_eq!(result.as_written, None);
        assert!(!result.formatting_only);
        // The macro's arguments are marked, and so is the other edit.
        assert!(marks_word(&result, Mark::Added, 3, "&&"), "{width}");
        assert!(marks_word(&result, Mark::Added, 5, "last_argument"));
    }
    let only_space = MACROS.replace("first_condition && second", "first_condition&&second");
    assert!(!compare(MACROS, &only_space, 40).formatting_only);
    let plugin = Language::C.plugin().unwrap();
    assert!(lay_out_as(MACROS, &only_space, plugin).is_err());
}

#[test]
fn utf8_before_a_mark_keeps_columns_in_bytes() {
    let old = "const char *greeting = \"Grüße, 世界\"; int count = 1;\n";
    let new = old.replace("count = 1", "count = 2");
    let result = compare(old, &new, 128);
    let found = marked(&result);
    // Columns count UTF-16 units.
    let column = old[..old.find("1;").unwrap()].encode_utf16().count();
    assert!(
        found.contains(&("2".to_string(), Mark::Added, 1, column)),
        "{found:?}"
    );
    let narrow = compare(old, &new, 40);
    assert_eq!(marked(&narrow), found);
    assert_origins(&narrow, old, &new);
}

#[test]
fn an_added_and_a_deleted_file() {
    let added = diff("", SEND, Some(Language::C), 40);
    assert_eq!(added.as_written, None);
    assert!(cells(&added, true).is_empty());
    assert!(texts(&added, false).contains(&"        deadline);".to_string()));
    let deleted = diff(SEND, "", Some(Language::C), 40);
    assert_eq!(deleted.as_written, None);
    assert!(cells(&deleted, false).is_empty());
    assert!(texts(&deleted, true).contains(&"        deadline);".to_string()));
}

#[test]
fn a_c_style_header_is_laid_out_as_c() {
    let old = "#ifndef MAIL_H\n#define MAIL_H\nint deliver(struct mail *m, int new, const char *recipient_name);\nstatic inline int fresh(int new) { return new; }\n#endif\n";
    let new = old.replace("recipient_name", "recipient");
    let path = Path::new("mail.h");
    let present = Present::default();
    let language = Language::of_pair(Language::from_path(path), path, old, &new, present);
    assert_eq!(language, Some(Language::C));
    let result = diff(old, &new, language, 40);
    assert_eq!(result.as_written, None);
    assert!(texts(&result, false).contains(&"int deliver(struct mail *m, int new,".to_string()));
    assert!(marks_word(&result, Mark::Removed, 3, "recipient_name"));
}

#[test]
fn the_reader_gives_whole_strings_directives_and_comments() {
    let plugin = Language::C.plugin().unwrap();
    let source = plugin.read("#include <a.h>\n#if AT_LEAST(2, 6)\n/* doc */\nchar *s = \"a b\"; char c = 'x'; // end\n#endif\n");
    let words: Vec<&str> = (0..source.tokens.len())
        .map(|i| source.token_text(i))
        .collect();
    for word in [
        "#include <a.h>",
        "#if AT_LEAST(2, 6)",
        "#endif",
        "/* doc */",
        "\"a b\"",
        "'x'",
        "// end",
    ] {
        assert!(words.contains(&word), "{word}: {words:?}");
    }
}

#[test]
fn a_definition_with_a_trailing_space_reads_as_one_token() {
    // From redis's redismodule.h, where the matcher crashed on overlapping tokens:
    // the space after `(1<<5)` is inside the node.
    let old = "#define EXPIRE_TIME (1<<5) \n#define DEFAULT 0\nint broken(;\n";
    let new = old.replace("DEFAULT 0", "DEFAULT 1");
    let result = compare(old, &new, 40);
    assert!(result.as_written.is_some());
    assert!(marks_word(&result, Mark::Added, 2, "1"));
    let plugin = Language::C.plugin().unwrap();
    let source = plugin.read(old);
    assert_eq!(source.token_text(0), "#define EXPIRE_TIME (1<<5)");
    let tokens = &source.tokens;
    assert!(
        tokens
            .windows(2)
            .all(|t| t[0].range.end <= t[1].range.start)
    );
}

#[test]
fn a_long_value_wraps_after_its_equals_sign() {
    let text = "static const char *greeting_for_the_reader = \"a message that is long\";\n";
    let laid_out = layout(text, 40);
    assert!(
        laid_out.contains(" =\n    \"a message that is long\";"),
        "{laid_out}"
    );
}

#[test]
fn a_backslash_line_ending_is_a_token_once() {
    // In code the grammar hides it; in a directive it is part of the directive.
    for text in [
        "int total = first + \\\n    second;\n",
        "#if \\\n    defined(A)\nint a;\n#endif\n",
    ] {
        let source = Language::C.plugin().unwrap().read(text);
        let tokens = &source.tokens;
        assert!(
            tokens
                .windows(2)
                .all(|t| t[0].range.end <= t[1].range.start)
        );
        let spelled: String = (0..tokens.len()).map(|i| source.token_text(i)).collect();
        let spelled: String = spelled.split_whitespace().collect();
        let squeezed: String = text.split_whitespace().collect();
        assert_eq!(spelled, squeezed, "{text:?}");
    }
}
