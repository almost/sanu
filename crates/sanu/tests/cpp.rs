//! C++ through the shared tree-sitter layout: wraps lists, long expressions and
//! call chains, keeps raw strings, template brackets and every preprocessor
//! directive as written, keeps the arguments of a call that may be a macro as
//! written, and shows the file as written where it cannot check a layout.

#![cfg(feature = "lang-cpp")]

use sanu::diff::{Diff, Present, TextSide, diff};
use sanu::language::{Language, Problem};
use sanu::layout::{lay_out, lay_out_as};
use sanu::marks::Mark;
use sanu::matcher::MatchedBy;
use sanu::rows::Cell;
use std::path::Path;

fn compare(old: &str, new: &str, width: u16) -> Diff {
    diff(old, new, Some(Language::Cpp), width)
}

fn layout(text: &str, width: u16) -> String {
    let result = lay_out(text, Language::Cpp, width);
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

const SEND: &str = "#include <vector>\n\nint Mailer::deliver(const Mail &m) {\n    return send(limits, standard, request_id, retry_policy, deadline);\n}\n";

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
            "#include <vector>",
            "",
            "int Mailer::deliver(const Mail &m) {",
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
    let text = "bool ready(const Order &o) {\n    return o.paid && o.address && !o.cancelled && o.items;\n}\n";
    assert_eq!(
        layout(text, 40),
        "bool ready(const Order &o) {\n    return o.paid && o.address &&\n        !o.cancelled && o.items;\n}\n"
    );
    // A line that fits stays as written, odd spacing and all.
    let odd = "int  x =f( a ,b );\n";
    assert_eq!(layout(odd, 40), odd);
}

#[test]
fn a_call_chain_wraps_before_its_dots_and_arrows() {
    let text = "auto r = builder.name(name).size(size).colour(colour)->finish();\n";
    assert_eq!(
        layout(text, 40),
        "auto r = builder.name(name).size(size)\n    .colour(colour)->finish();\n"
    );
    assert_eq!(
        layout(text, 30),
        "auto r = builder.name(name)\n    .size(size).colour(colour)\n    ->finish();\n"
    );
}

#[test]
fn parameters_templates_and_initialisers_wrap() {
    let text = "static const int primes[] = {2, 3, 5, 7, 11, 13, 17, 19, 23, 29, 31, 37};\nint fetch(const std::string &identifier, long version, bool include_deleted);\n";
    assert_eq!(
        layout(text, 40),
        "static const int primes[] = {2, 3, 5, 7,\n    11, 13, 17, 19, 23, 29, 31, 37};\nint fetch(const std::string &identifier,\n    long version, bool include_deleted);\n"
    );
    let members = "Widget::Widget(int a, int b) : alpha(a), beta(b), gamma_value(a + b) {}\n";
    assert_eq!(
        layout(members, 50),
        "Widget::Widget(int a, int b) : alpha(a), beta(b),\n    gamma_value(a + b) {}\n"
    );
    let map = "std::map<std::string, std::vector<Entry>> by_name;\n";
    assert_eq!(
        layout(map, 34),
        "std::map<std::string,\n    std::vector<Entry>> by_name;\n"
    );
}

#[test]
fn a_spacing_only_edit_is_formatting_only() {
    let old =
        "#include <vector>\n\nnamespace mail {\nint f(int a,int b) {\n    return a+b;\n}\n}\n";
    let new =
        "#include <vector>\n\nnamespace mail {\nint f(int a, int b)\n{\n  return a + b;\n}\n}\n\n";
    for width in [40, 128] {
        let result = compare(old, new, width);
        assert!(result.formatting_only, "{width}");
        assert!(marked(&result).is_empty());
    }
}

#[test]
fn a_moved_method_is_a_move() {
    let first = "    int first(int value) {\n        int doubled = value * 2;\n        return doubled + offset(value);\n    }\n";
    let second = "    std::string second(const std::string &name) {\n        auto length = name.size() + 7;\n        return greet(name, length);\n    }\n";
    let third = "    void third() {\n        std::puts(\"third\");\n    }\n";
    let old = format!("class Greeter {{\npublic:\n{first}\n{second}\n{third}}};\n");
    let new = format!("class Greeter {{\npublic:\n{second}\n{third}\n{first}}};\n");
    let result = compare(&old, &new, 62);
    let moved: Vec<&str> = cells(&result, false)
        .iter()
        .filter(|c| c.moved.is_some())
        .map(|c| c.text.as_str())
        .collect();
    assert!(moved.contains(&"    int first(int value) {"), "{moved:?}");
}

#[test]
fn a_syntax_error_names_the_side_and_line_and_keeps_marks() {
    let old = "int f() {\n    call(a, b);\n    return 1;\n}\n";
    let new = "int f() {\n    call(a, b;\n    return 2;\n}\n";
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
        "void f() {\n    std::puts(\"a message that is much longer than forty columns\");\n}\n";
    for width in [20, 40, 128] {
        let laid_out = layout(text, width);
        assert!(
            laid_out.contains("\"a message that is much longer than forty columns\""),
            "{width}:\n{laid_out}"
        );
    }
}

// Raw strings.

const RAW: &str = "void query(Db &db) {\n    db.run(first_argument, R\"sql(\n  SELECT a, b FROM t WHERE x = \")\" \\\n#define NOT_A_DIRECTIVE 1\n)sql\", u8R\"(short (raw) text)\", last_argument);\n}\n";

#[test]
fn a_raw_string_stays_whole_byte_for_byte() {
    let raw = &RAW[RAW.find("R\"sql(").unwrap()..RAW.find(", u8R").unwrap()];
    for width in [10, 40, 128] {
        let laid_out = layout(RAW, width);
        assert!(laid_out.contains(raw), "{width}:\n{laid_out}");
        assert!(laid_out.contains("u8R\"(short (raw) text)\""), "{width}");
    }
    // Its lines are no directive, and the argument list round it still wraps.
    assert!(layout(RAW, 30).contains("db.run(first_argument,\n"));
    let plugin = Language::Cpp.plugin().unwrap();
    let source = plugin.read(RAW);
    let words: Vec<&str> = (0..source.tokens.len())
        .map(|i| source.token_text(i))
        .collect();
    assert!(words.contains(&raw), "{words:?}");
}

#[test]
fn an_edit_inside_a_raw_string_shows() {
    let new = RAW.replace("SELECT a, b", "SELECT a,  b");
    for width in [40, 128] {
        let result = compare(RAW, &new, width);
        assert_eq!(result.as_written, None);
        assert!(!result.formatting_only, "{width}");
        assert!(!marked(&result).is_empty());
    }
    let plugin = Language::Cpp.plugin().unwrap();
    assert!(lay_out_as(RAW, &new, plugin).is_err());
    let reindented = RAW.replace("\n  SELECT", "\n    SELECT");
    assert!(!compare(RAW, &reindented, 40).formatting_only);
}

// Template brackets.

const NESTED: &str =
    "std::vector<std::vector<int>> grid = make<Matrix<Row<3>>>(first_argument, second_argument);\n";

#[test]
fn a_double_closing_angle_bracket_survives_layout() {
    for width in [10, 30, 40, 128] {
        let laid_out = layout(NESTED, width);
        assert!(laid_out.contains("int>> grid"), "{width}:\n{laid_out}");
        assert!(laid_out.contains("3>>>("), "{width}:\n{laid_out}");
    }
    assert_eq!(
        layout(NESTED, 40),
        "std::vector<std::vector<int>> grid =\n    make<Matrix<Row<3>>>(first_argument,\n        second_argument);\n"
    );
}

#[test]
fn a_space_between_closing_angle_brackets_counts_with_another_edit() {
    let new = NESTED
        .replace("<int>>", "<int> >")
        .replace("second_argument", "last_argument");
    for width in [40, 128] {
        let result = compare(NESTED, &new, width);
        assert_eq!(result.as_written, None);
        assert!(!result.formatting_only);
        assert!(marks_word(&result, Mark::Added, 1, ">"), "{width}");
        assert!(marks_word(&result, Mark::Added, 1, "last_argument"));
    }
    let only_space = NESTED.replace("<int>>", "<int> >");
    assert!(!compare(NESTED, &only_space, 40).formatting_only);
    let plugin = Language::Cpp.plugin().unwrap();
    assert!(lay_out_as(NESTED, &only_space, plugin).is_err());
    // A shift is one token, and stays one.
    let shift = "int y = value >> 2;\n";
    assert_eq!(layout(shift, 10), "int y =\n    value >>\n        2;\n");
}

// The preprocessor, shared with C.

const DEFINE: &str = "#define SWAP(a, b) do { auto swap_tmp = (a); \\\n        (a) = (b); (b) = swap_tmp; } while (0)\n#define LIMIT 1024 /* bytes */\n#pragma once\n";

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
    let spaced = DEFINE.replace("SWAP(a, b) do", "SWAP (a, b) do");
    assert!(!compare(DEFINE, &spaced, 40).formatting_only);
    let joined = DEFINE.replace("\\\n        ", "");
    assert!(!compare(DEFINE, &joined, 128).formatting_only);
}

const BRANCHES: &str = "int setup() {\n#if defined(HAVE_EPOLL) && !defined(FORCE_SELECT) && HAVE_EPOLL_VERSION > 2\n    use_epoll(events, max_events, timeout);\n#else\n    use_select(events, max_events, timeout);\n#endif\n    return 0;\n}\n";

#[test]
fn a_long_if_line_stays_whole_and_an_edit_in_every_branch_is_marked() {
    let laid_out = layout(BRANCHES, 40);
    assert!(laid_out.contains(
        "\n#if defined(HAVE_EPOLL) && !defined(FORCE_SELECT) && HAVE_EPOLL_VERSION > 2\n"
    ));
    assert!(laid_out.contains("    use_select(events, max_events,\n        timeout);\n"));
    let new = BRANCHES
        .replace("use_epoll(events", "use_epoll(fds")
        .replace("use_select(events", "use_select(fds");
    for width in [40, 128] {
        let result = compare(BRANCHES, &new, width);
        assert_eq!(result.as_written, None);
        for line in [3, 5] {
            assert!(marks_word(&result, Mark::Added, line, "fds"), "{line}");
        }
    }
}

#[test]
fn includes_that_change_order_are_an_edit() {
    let old = "#include <vector>\n#include \"server.hpp\"\n\nint x;\n";
    let new = "#include \"server.hpp\"\n#include <vector>\n\nint x;\n";
    let result = compare(old, new, 40);
    assert_eq!(result.as_written, None);
    assert!(!result.formatting_only);
    assert!(!marked(&result).is_empty());
    let plugin = Language::Cpp.plugin().unwrap();
    assert!(lay_out_as(old, new, plugin).is_err());
    assert_eq!(layout(old, 10), old);
}

#[test]
fn a_directive_not_alone_on_its_line_shows_as_written() {
    let text = "int y; #define Z 3\nint z;\n";
    let result = lay_out(text, Language::Cpp, 40);
    assert_eq!(result.source.text, text);
    let why = result.as_written.expect("the directive is not alone");
    assert_eq!((why.problem, why.from_line), (Problem::Unchecked, Some(1)));
}

const MACROS: &str = "void f() {\n    CHECK(first_condition && second_condition, \"a message to show\");\n    plain_call(first_argument, second_argument, third_argument);\n}\n";

#[test]
fn a_space_inside_macro_arguments_counts_with_another_edit() {
    let laid_out = layout(MACROS, 40);
    assert!(
        laid_out
            .contains("    CHECK(first_condition && second_condition, \"a message to show\");\n")
    );
    assert!(laid_out.contains("    plain_call(first_argument,\n"));
    let new = MACROS
        .replace("first_condition && second", "first_condition&&second")
        .replace("third_argument", "last_argument");
    for width in [40, 128] {
        let result = compare(MACROS, &new, width);
        assert_eq!(result.as_written, None);
        assert!(!result.formatting_only);
        assert!(marks_word(&result, Mark::Added, 2, "&&"), "{width}");
        assert!(marks_word(&result, Mark::Added, 3, "last_argument"));
    }
}

#[test]
fn utf8_before_a_mark_keeps_columns_in_utf16() {
    let old = "auto greeting = u8\"Grüße, 世界\"; int größe = 1;\n";
    let new = old.replace("größe = 1", "größe = 2");
    let result = compare(old, &new, 128);
    let found = marked(&result);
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
    let added = diff("", SEND, Some(Language::Cpp), 40);
    assert_eq!(added.as_written, None);
    assert!(cells(&added, true).is_empty());
    assert!(texts(&added, false).contains(&"        deadline);".to_string()));
    let deleted = diff(SEND, "", Some(Language::Cpp), 40);
    assert_eq!(deleted.as_written, None);
    assert!(cells(&deleted, false).is_empty());
    assert!(texts(&deleted, true).contains(&"        deadline);".to_string()));
}

// Headers, which C and C++ share.

fn header_language(path: &str, old: &str, new: &str) -> Option<Language> {
    let path = Path::new(path);
    let inferred = Language::from_path(path);
    Language::of_pair(inferred, path, old, new, Present::default())
}

#[test]
fn a_c_plus_plus_header_is_laid_out_as_c_plus_plus() {
    let old = "#pragma once\n#include <map>\ntemplate <typename Key>\nclass Index {\n  public:\n    bool insert(const Key &key, std::size_t position, bool replace_existing);\n};\n";
    let new = old.replace("replace_existing", "replace");
    for path in ["index.h", "index.hpp"] {
        let language = header_language(path, old, &new);
        assert_eq!(language, Some(Language::Cpp), "{path}");
        let result = diff(old, &new, language, 40);
        assert_eq!(result.as_written, None);
        let rows = texts(&result, false);
        assert!(
            rows.contains(&"    bool insert(const Key &key,".to_string()),
            "{rows:?}"
        );
        assert!(marks_word(&result, Mark::Removed, 6, "replace_existing"));
    }
}

#[test]
fn a_header_from_c_picks_c_only_when_c_plus_plus_rejects_it() {
    // `new` is a name in C and a keyword in C++.
    let c_only = "#ifndef MAIL_H\n#define MAIL_H\nint deliver(struct mail *m, int new, const char *recipient_name);\nstatic inline int fresh(int new) { return new; }\n#endif\n";
    let c_new = c_only.replace("recipient_name", "recipient");
    assert_eq!(header_language("mail.h", c_only, &c_new), Some(Language::C));
    // A C header that C++ reads too stays C++, and lays out as C would.
    let both = c_only.replace("new", "fresh");
    let both_new = both.replace("recipient_name", "recipient");
    let language = header_language("mail.h", &both, &both_new);
    assert_eq!(language, Some(Language::Cpp));
    let as_cpp = diff(&both, &both_new, language, 40);
    let as_c = diff(&both, &both_new, Some(Language::C), 40);
    assert_eq!(as_cpp.as_written, None);
    assert_eq!(texts(&as_cpp, false), texts(&as_c, false));
    assert_eq!(marked(&as_cpp), marked(&as_c));
}

#[test]
fn the_reader_gives_whole_strings_directives_and_comments() {
    let plugin = Language::Cpp.plugin().unwrap();
    let source = plugin.read("#include <a.h>\n#if AT_LEAST(2, 6)\n/* doc */\nauto s = \"a b\"; char c = 'x'; auto r = R\"(a b)\"; // end\n#endif\n");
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
        "R\"(a b)\"",
        "// end",
    ] {
        assert!(words.contains(&word), "{word}: {words:?}");
    }
}
