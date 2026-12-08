//! Go through the shared tree-sitter layout: wraps only where a line break cannot
//! end a statement, keeps strings, directives and the cgo preamble as written, and
//! shows the file as written where it cannot check a layout.

#![cfg(feature = "lang-go")]

use sanu::diff::{Diff, TextSide, diff};
use sanu::language::{Language, Problem};
use sanu::layout::{lay_out, lay_out_as};
use sanu::marks::Mark;
use sanu::matcher::MatchedBy;
use sanu::rows::Cell;

fn compare(old: &str, new: &str, width: u16) -> Diff {
    diff(old, new, Some(Language::Go), width)
}

fn layout(text: &str, width: u16) -> String {
    let result = lay_out(text, Language::Go, width);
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

fn marked_texts(diff: &Diff) -> Vec<String> {
    marked(diff).into_iter().map(|(text, ..)| text).collect()
}

/// Whether a laid-out line ends where Go reads no semicolon, or where a line of
/// the original ends.
fn ends_safely(line: &str, original: &str) -> bool {
    let line = line.trim_end();
    original.contains(&format!("{}\n", line.trim_start()))
        || line.ends_with([',', '(', '[', '{'])
        || [
            "&&", "||", "+", "-", "*", "/", "==", "!=", "<", ">", "<=", ">=", "=",
        ]
        .iter()
        .any(|op| line.ends_with(op))
}

const SEND_OLD: &str = "package mail\n\nfunc deliver() {\n\tsend(limits, standard, requestID, retryPolicy, deadlineMillis)\n}\n";

#[test]
fn a_long_call_wraps_at_40_and_stays_whole_at_128() {
    let new = SEND_OLD.replace("standard", "priority");
    let narrow = compare(SEND_OLD, &new, 40);
    let wide = compare(SEND_OLD, &new, 128);
    assert_eq!(narrow.as_written, None);
    assert_eq!(narrow.matched_by, Some(MatchedBy::Difftastic));
    assert_eq!(
        texts(&narrow, false),
        [
            "package mail",
            "",
            "func deliver() {",
            "\tsend(limits, priority,",
            "\t\trequestID, retryPolicy,",
            "\t\tdeadlineMillis)",
            "}",
        ]
    );
    assert_eq!(texts(&wide, false), new.lines().collect::<Vec<_>>());
    assert_eq!(marked(&narrow), marked(&wide));
    assert_eq!(
        marked(&wide),
        [
            ("standard".to_string(), Mark::Removed, 4, 14),
            ("priority".to_string(), Mark::Added, 4, 14)
        ]
    );
    // Every wrapped row comes from line 4 of both files.
    for old in [true, false] {
        let lines: Vec<_> = cells(&narrow, old)
            .iter()
            .map(|c| c.lines.map(|l| (l.first, l.last)))
            .collect();
        let expected =
            [Some(1), None, Some(3), Some(4), Some(4), Some(4), Some(5)].map(|l| l.map(|l| (l, l)));
        assert_eq!(lines, expected, "old: {old}");
    }
    // Every token shown is where the original has it.
    for (old, text) in [(true, SEND_OLD), (false, new.as_str())] {
        let lines: Vec<&str> = text.lines().collect();
        for cell in cells(&narrow, old) {
            for token in &cell.tokens {
                let place = token.origin.expect("every token comes from the original");
                let shown = &cell.text[token.range.clone()];
                assert!(lines[place.line - 1][place.column..].starts_with(shown));
            }
        }
    }
}

#[test]
fn a_small_token_change_marks_only_that_token() {
    let old = "package main\n\nfunc main() {\n\tfmt.Println(\"old\", 1)\n}\n";
    let new = old.replace('1', "2");
    let result = compare(old, &new, 80);
    assert_eq!(result.as_written, None);
    assert!(!result.formatting_only);
    assert_eq!(
        marked(&result),
        [
            ("1".to_string(), Mark::Removed, 4, 20),
            ("2".to_string(), Mark::Added, 4, 20)
        ]
    );
}

#[test]
fn a_parameter_list_and_its_results_wrap_at_their_commas() {
    let text = "package server\n\nfunc (s *Server) Handle(ctx context.Context, request *Request, options ...Option) (*Response, error) {\n\treturn nil, nil\n}\n";
    let laid_out = layout(text, 62);
    assert_eq!(
        laid_out,
        "package server\n\nfunc (s *Server) Handle(ctx context.Context, request *Request,\n\toptions ...Option) (*Response, error) {\n\treturn nil, nil\n}\n"
    );
    for width in [40, 50, 62, 80, 100] {
        let laid_out = layout(text, width);
        for line in laid_out.lines() {
            assert!(ends_safely(line, text), "{width}: {line:?}\n{laid_out}");
        }
        // A closing bracket never starts a line, so no list needs a trailing comma.
        assert!(!laid_out.lines().any(|l| l.trim_start().starts_with(')')));
    }
}

#[test]
fn a_composite_literal_and_a_condition_wrap_where_go_reads_no_semicolon() {
    let text = "package main\n\nfunc f() {\n\tif request.Method == method && request.URL.Path == path {\n\t\tvalues := []string{\"alpha\", \"beta\", \"gamma\", \"delta\"}\n\t\treturn values, fmt.Errorf(\"cannot read %s: %w\", name, err)\n\t}\n}\n";
    for width in [40, 50, 62] {
        let laid_out = layout(text, width);
        for line in laid_out.lines() {
            assert!(ends_safely(line, text), "{width}: {line:?}\n{laid_out}");
        }
    }
    assert!(
        layout(text, 62)
            .contains("\t\tvalues := []string{\"alpha\", \"beta\", \"gamma\",\n\t\t\t\"delta\"}\n")
    );
}

#[test]
fn a_reflowed_call_is_formatting_only() {
    let old = "package main\n\nfunc f(a int,b int) int {\n\treturn add(a,b)+ sum(a, b)\n}\n";
    let new = "package main\n\nfunc f(\n\ta int,\n\tb int) int {\n    return add(a, b) +\n\t\tsum(a, b)\n}\n";
    for width in [40, 128] {
        let result = compare(old, new, width);
        assert!(result.formatting_only, "{width}");
        assert!(marked(&result).is_empty());
    }
}

#[test]
fn a_real_edit_beside_a_spacing_edit_does_not_fold() {
    let old = "package main\n\nfunc f(a int,b int) int {\n\treturn a+b\n}\n";
    let new = "package main\n\nfunc f(a int, b int) int {\n\treturn a-b\n}\n";
    let result = compare(old, new, 40);
    assert!(!result.formatting_only);
    assert!(marked_texts(&result).iter().all(|t| t == "-" || t == "+"));
}

/// A line break after `b` ends the statement, so `a := b` then `(c)` is not
/// `a := b(c)`, though the tokens are the same.
#[test]
fn a_line_break_that_ends_a_statement_is_a_change() {
    let old = "package main\n\nfunc f() {\n\ta := b\n\t(c)\n\tx := 1\n}\n";
    let new = "package main\n\nfunc f() {\n\ta := b(c)\n\tx := 2\n}\n";
    let result = compare(old, new, 40);
    assert_eq!(result.as_written, None);
    assert!(!result.formatting_only);
    let marks = marked_texts(&result);
    assert!(marks.contains(&"b".to_string()), "{marks:?}");
    assert!(marks.contains(&"2".to_string()), "{marks:?}");
    assert!(texts(&result, true).contains(&"\t(c)".to_string()));
    // Alone it does not fold either, and the layout check refuses it.
    let alone = compare(old, &old.replace("a := b\n\t(c)", "a := b(c)"), 40);
    assert!(!alone.formatting_only);
    // The tokens are the same, so the break that went is what is marked.
    assert!(!marked(&alone).is_empty(), "{:?}", texts(&alone, false));
    let plugin = Language::Go.plugin().unwrap();
    let why = lay_out_as(
        old,
        "package main\n\nfunc f() {\n\ta := b(c)\n\tx := 1\n}\n",
        plugin,
    )
    .expect_err("the break ends a statement");
    assert_eq!(why.problem, Problem::Meaning);
    // So does `return` with what it returns on the next line.
    let back = "package main\n\nfunc f() int {\n\treturn\n\t1\n}\n";
    let joined = "package main\n\nfunc f() int {\n\treturn 1\n}\n";
    assert!(!compare(back, joined, 40).formatting_only);
}

#[test]
fn a_raw_string_stays_whole() {
    let raw = "`\n\t\tSELECT id, name, email\n\t\tFROM users, teams\n\t`";
    let text = format!(
        "package main\n\nfunc f() {{\n\trows, err := db.Query({raw}, identifier, teamName, limit, offset)\n}}\n"
    );
    for width in [40, 62, 128] {
        let laid_out = layout(&text, width);
        assert!(laid_out.contains(raw), "{width}:\n{laid_out}");
    }
    // What follows it wraps with the indentation of the line it started on.
    let narrow = layout(&text, 40);
    assert!(
        narrow.contains("\t`, identifier, teamName, limit,\n\t\toffset)"),
        "{narrow}"
    );
    // A change inside it marks a word of the string and keeps every line.
    let new = text.replace("FROM users", "FROM people");
    let result = compare(&text, &new, 40);
    assert_eq!(result.as_written, None);
    assert!(texts(&result, false).contains(&"\t\tFROM people, teams".to_string()));
    assert!(
        marked(&result)
            .iter()
            .any(|(text, mark, line, _)| text == "people" && *mark == Mark::Added && *line == 6)
    );
}

#[test]
fn a_long_value_starts_a_line_after_its_sign() {
    let text = "package main\n\nfunc f() {\n\tconfiguration := server.Settings.Defaults.Network\n\ttotal += order.Subtotal.Amount.Value\n}\n\nvar fallback = server.Settings.Defaults.Network\n";
    assert_eq!(
        layout(text, 40),
        "package main\n\nfunc f() {\n\tconfiguration :=\n\t\tserver.Settings.Defaults.Network\n\ttotal +=\n\t\torder.Subtotal.Amount.Value\n}\n\nvar fallback =\n\tserver.Settings.Defaults.Network\n"
    );
    // Formatting only both ways.
    let joined = compare(&layout(text, 40), text, 128);
    assert!(joined.formatting_only);
}

#[test]
fn a_long_selector_stays_whole() {
    // No comma, bracket or operator to break at, so the line overflows as written.
    let text = "package main\n\nfunc f() {\n\tserver.Configuration.Routes.Default.Handler.Middleware.Chain.Run()\n}\n";
    assert_eq!(layout(text, 40), text);
}

const BUILD: &str = "//go:build linux && (amd64 || arm64) && !purego && cgo\n// +build linux,amd64 linux,arm64\n\npackage fast\n\nfunc f() { call(alpha, beta, gamma, delta, epsilon, zeta) }\n";

#[test]
fn build_constraints_stay_on_their_lines() {
    for width in [40, 128] {
        let laid_out = layout(BUILD, width);
        assert!(laid_out.starts_with(
            "//go:build linux && (amd64 || arm64) && !purego && cgo\n// +build linux,amd64 linux,arm64\n\npackage fast\n"
        ));
    }
    // An edit inside one shows.
    let new = BUILD.replace("arm64)", "riscv64)");
    let result = compare(BUILD, &new, 40);
    assert!(!result.formatting_only);
    assert!(marked_texts(&result).iter().any(|t| t.contains("riscv64")));
    // Without the blank line it is the package's doc comment, not a constraint.
    let joined = BUILD.replace("arm64\n\npackage", "arm64\npackage");
    let result = compare(BUILD, &joined, 40);
    assert!(!result.formatting_only);
    let plugin = Language::Go.plugin().unwrap();
    let why = lay_out_as(BUILD, &joined, plugin).expect_err("the blank line counts");
    assert_eq!((why.problem, why.from_line), (Problem::Comment, Some(2)));
}

#[test]
fn directive_comments_stay_on_their_lines() {
    let text = "package main\n\nimport _ \"embed\"\n\n//go:generate stringer -type=Pill -output=pill_string.go -linecomment\n\n//go:embed templates/index.html templates/about.html\nvar page string\n\n//go:noinline\nfunc work(alpha, beta, gamma, delta int) int { return alpha }\n\n//export Callback\nfunc Callback(first, second, third C.int) C.int { return first }\n";
    for width in [40, 62, 128] {
        let laid_out = layout(text, width);
        for directive in [
            "\n//go:generate stringer -type=Pill -output=pill_string.go -linecomment\n\n",
            "\n//go:embed templates/index.html templates/about.html\nvar page string\n",
            "\n//go:noinline\nfunc work(",
            "\n//export Callback\nfunc Callback(",
        ] {
            assert!(
                laid_out.contains(directive),
                "{width}: {directive}\n{laid_out}"
            );
        }
    }
    // An edit inside one shows.
    let new = text.replace("about.html", "contact.html");
    let result = compare(text, &new, 40);
    assert!(!result.formatting_only);
    assert!(marked_texts(&result).iter().any(|t| t.contains("contact")));
    // A directive that leaves its declaration's line does not fold.
    let apart = text.replace("//go:noinline\nfunc", "//go:noinline\n\nfunc");
    assert!(!compare(text, &apart, 40).formatting_only);
    let indented = text.replace("//go:noinline\nfunc work", "//go:noinline\n func work");
    assert!(compare(text, &indented, 40).formatting_only);
}

const CGO: &str = "package audio\n\n/*\n#cgo LDFLAGS: -lportaudio -lm\n#include <portaudio.h>\nstatic int open_stream(int channels, int rate, int frames, void *data) { return 0; }\n*/\nimport \"C\"\n\nfunc Open(channels, rate, frames int) int { return int(C.open_stream(C.int(channels), C.int(rate), C.int(frames), nil)) }\n";

#[test]
fn the_cgo_preamble_stays_byte_for_byte() {
    let preamble = &CGO[CGO.find("/*").unwrap()..CGO.find("import").unwrap()];
    for width in [40, 62, 128] {
        let laid_out = layout(CGO, width);
        assert!(laid_out.contains(preamble), "{width}:\n{laid_out}");
        assert!(laid_out.contains("*/\nimport \"C\"\n"));
    }
    // An edit inside it shows.
    let new = CGO.replace("int rate", "long rate");
    let result = compare(CGO, &new, 40);
    assert!(!result.formatting_only);
    assert!(marked_texts(&result).iter().any(|t| t.contains("long")));
    // A blank line before `import "C"` ends the preamble, so it is a change.
    let apart = CGO.replace("*/\nimport", "*/\n\nimport");
    assert!(!compare(CGO, &apart, 40).formatting_only);
    // So does one between the line comments of a preamble.
    let line_comments =
        "package audio\n\n// #include <stdlib.h>\n// #include <string.h>\nimport \"C\"\n";
    let apart = line_comments.replace("stdlib.h>\n", "stdlib.h>\n\n");
    assert!(!compare(line_comments, &apart, 40).formatting_only);
}

#[test]
fn a_line_directive_shows_the_file_as_written() {
    let text = "package main\n\n//line parser.y:120\nfunc f() { call(alpha, beta, gamma, delta, epsilon) }\n";
    let result = lay_out(text, Language::Go, 40);
    assert_eq!(result.source.text, text);
    let why = result.as_written.expect("the directive stops the layout");
    assert_eq!((why.problem, why.from_line), (Problem::Unchecked, Some(3)));
    let new = text.replace("epsilon", "zeta");
    let diff = compare(text, &new, 40);
    assert_eq!(diff.as_written.clone().unwrap().side, TextSide::Old);
    assert!(marked_texts(&diff).contains(&"zeta".to_string()));
}

#[test]
fn a_syntax_error_names_the_side_and_line() {
    let old = "package main\n\nfunc f() {\n\tcall(a, b)\n}\n";
    let new = "package main\n\nfunc f() {\n\tcall(a, b\n}\n";
    let result = compare(old, new, 40);
    let why = result
        .as_written
        .clone()
        .expect("the new side does not parse");
    assert_eq!(why.side, TextSide::New);
    assert_eq!(why.reason.problem, Problem::Syntax);
    assert!(
        why.reason
            .from_line
            .is_some_and(|line| (4..=5).contains(&line))
    );
    assert!(!result.formatting_only);
    assert!(!marked(&result).is_empty());
    let swapped = compare(new, old, 40);
    assert_eq!(swapped.as_written.unwrap().side, TextSide::Old);
}

#[test]
fn a_moved_function_is_a_move() {
    let first = "func first(value int) int {\n\tdoubled := value * 2\n\treturn doubled + offset(value)\n}\n";
    let second = "func second(name string) string {\n\tgreeting := \"Hello \" + name\n\treturn strings.TrimSpace(greeting)\n}\n";
    let third = "func third() {\n\tfmt.Println(\"third\")\n}\n";
    let old = format!("package main\n\n{first}\n{second}\n{third}");
    let new = format!("package main\n\n{second}\n{third}\n{first}");
    let result = compare(&old, &new, 62);
    let moved: Vec<&str> = cells(&result, false)
        .iter()
        .filter(|c| c.moved.is_some())
        .map(|c| c.text.as_str())
        .collect();
    assert!(moved.contains(&"func first(value int) int {"), "{moved:?}");
}

#[test]
fn positions_count_past_non_ascii_text() {
    let old = "package main\n\nfunc f() {\n\tgrüße := \"héllo wörld\"; total := compute(grüße, firstArgument, oldValue)\n}\n";
    let new = old.replace("oldValue", "newValue");
    let narrow = compare(old, &new, 40);
    let wide = compare(old, &new, 128);
    assert_eq!(narrow.as_written, None);
    assert_eq!(marked(&narrow), marked(&wide));
    let line = old.lines().nth(3).unwrap();
    let column = line[..line.find("oldValue").unwrap()]
        .encode_utf16()
        .count();
    assert_eq!(
        marked(&wide),
        [
            ("oldValue".to_string(), Mark::Removed, 4, column),
            ("newValue".to_string(), Mark::Added, 4, column)
        ]
    );
}

#[test]
fn an_added_and_a_deleted_file() {
    let text = "package main\n\nfunc main() {\n\tsend(limits, standard, requestID, retryPolicy, deadlineMillis)\n}\n";
    let added = compare("", text, 40);
    assert!(added.rows.iter().all(|row| row.old.is_none()));
    assert!(texts(&added, false).contains(&"\t\trequestID, retryPolicy,".to_string()));
    assert!(marked_texts(&added).contains(&"deadlineMillis".to_string()));
    let gone = compare(text, "", 40);
    assert!(gone.rows.iter().all(|row| row.new.is_none()));
    assert!(marked_texts(&gone).contains(&"deadlineMillis".to_string()));
}

#[test]
fn the_reader_gives_whole_strings_and_comments() {
    let plugin = Language::Go.plugin().unwrap();
    let source =
        plugin.read("// Package a.\npackage a\n\nvar s, r, c = \"a b\", `x y`, 'z' // end\n");
    let words: Vec<&str> = (0..source.tokens.len())
        .map(|i| source.token_text(i))
        .collect();
    for word in ["// Package a.", "\"a b\"", "`x y`", "'z'", "// end"] {
        assert!(words.contains(&word), "{word}: {words:?}");
    }
}
