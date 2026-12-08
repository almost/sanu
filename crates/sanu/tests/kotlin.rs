//! Kotlin through the shared tree-sitter layout: wraps only where the grammar must
//! go on, keeps statement breaks, string templates and triple-quoted strings as
//! written, reads `.kts` scripts with a shebang, and shows a file as written where
//! it cannot check a layout.

#![cfg(feature = "lang-kotlin")]

use sanu::diff::{Diff, TextSide, diff};
use sanu::language::{Language, Problem};
use sanu::layout::{lay_out, lay_out_as};
use sanu::marks::Mark;
use sanu::matcher::MatchedBy;
use sanu::rows::Cell;

fn compare(old: &str, new: &str, width: u16) -> Diff {
    diff(old, new, Some(Language::Kotlin), width)
}

fn layout(text: &str, width: u16) -> String {
    let result = lay_out(text, Language::Kotlin, width);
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

/// The new side's rows, each with the original lines it shows.
fn rows_and_lines(diff: &Diff) -> Vec<(String, Option<(usize, usize)>)> {
    let cells = cells(diff, false);
    let lines = cells
        .iter()
        .map(|c| (c.text.clone(), c.lines.map(|l| (l.first, l.last))));
    lines.collect()
}

/// Checks that every shown token starts where its origin says, in both originals.
fn origins_hold(diff: &Diff, old: &str, new: &str) {
    for (side, text) in [(true, old), (false, new)] {
        let lines: Vec<&str> = text.lines().collect();
        for cell in cells(diff, side) {
            for token in &cell.tokens {
                let place = token.origin.expect("every token comes from the original");
                let line = lines[place.line - 1];
                let units: Vec<u16> = line.encode_utf16().collect();
                let rest = String::from_utf16(&units[place.column..]).unwrap();
                let shown = &cell.text[token.range.clone()];
                assert!(rest.starts_with(shown), "{shown:?} at {place:?}");
            }
        }
    }
}

const SEND_OLD: &str = "class Mail {\n    fun deliver() {\n        send(limits, standard, requestId, retryPolicy, deadlineMillis)\n    }\n}\n";

#[test]
fn a_small_token_change_marks_only_that_token() {
    let new = SEND_OLD.replace("retryPolicy", "backoff");
    let result = compare(SEND_OLD, &new, 128);
    assert_eq!(result.as_written, None);
    assert_eq!(result.matched_by, Some(MatchedBy::Difftastic));
    assert_eq!(
        marked(&result),
        [
            ("retryPolicy".to_string(), Mark::Removed, 3, 42),
            ("backoff".to_string(), Mark::Added, 3, 42)
        ]
    );
}

#[test]
fn a_long_call_wraps_at_40_and_stays_whole_at_128() {
    let new = SEND_OLD.replace("standard", "priority");
    let narrow = compare(SEND_OLD, &new, 40);
    let wide = compare(SEND_OLD, &new, 128);
    assert_eq!(narrow.as_written, None);
    assert_eq!(
        texts(&narrow, false),
        [
            "class Mail {",
            "    fun deliver() {",
            "        send(limits, priority,",
            "            requestId, retryPolicy,",
            "            deadlineMillis)",
            "    }",
            "}",
        ]
    );
    assert_eq!(texts(&wide, false), new.lines().collect::<Vec<_>>());
    assert_eq!(marked(&narrow), marked(&wide));
    assert_eq!(
        marked(&wide),
        [
            ("standard".to_string(), Mark::Removed, 3, 21),
            ("priority".to_string(), Mark::Added, 3, 21)
        ]
    );
    let rows = rows_and_lines(&narrow);
    assert!(rows[2..5].iter().all(|(_, lines)| *lines == Some((3, 3))));
    origins_hold(&narrow, SEND_OLD, &new);
}

#[test]
fn a_line_wraps_only_where_the_grammar_must_go_on() {
    let text = "fun f() {\n    val total = firstValue + secondValue * thirdValue - fourth\n    val name = user?.profile?.displayName ?: fallbackName ?: \"anonymous\"\n    val list = listOf(alpha, beta, gamma, delta, epsilon, zeta)\n    val names = items.filter { it.active }.map { it.name }.sorted()\n}\n";
    let laid_out = layout(text, 40);
    assert_eq!(
        laid_out,
        "fun f() {\n    val total = firstValue +\n        secondValue * thirdValue -\n        fourth\n    val name =\n        user?.profile?.displayName ?:\n            fallbackName ?: \"anonymous\"\n    val list = listOf(alpha, beta,\n        gamma, delta, epsilon, zeta)\n    val names =\n        items.filter { it.active }\n            .map { it.name }.sorted()\n}\n"
    );
    // Never before an operator, which would start a new statement.
    for line in laid_out.lines() {
        let line = line.trim_start();
        for sign in ["+", "-", "*", "?:", "&&", "||"] {
            assert!(!line.starts_with(sign), "{line}");
        }
    }
    // A member taken from a member is no chain to break.
    let print = "fun f() {\n    System.out.println(\"a long message for the reader\" + count)\n}\n";
    assert!(layout(print, 40).contains("    System.out.println(\n"));
    // A line that fits stays as written, odd spacing and all.
    let odd = "fun f() {\n  val  x =g( a ,b )\n}\n";
    assert_eq!(layout(odd, 40), odd);
}

#[test]
fn a_parameter_list_and_a_constructor_wrap() {
    let text = "class Point(val x: Int, val y: Int, val label: String)\nfun <T> combine(first: T, second: T, third: Map<T, T>): T = first\n";
    assert_eq!(
        layout(text, 40),
        "class Point(val x: Int, val y: Int,\n    val label: String)\nfun <T> combine(first: T, second: T,\n    third: Map<T, T>): T = first\n"
    );
}

#[test]
fn a_statement_break_that_comes_or_goes_shows() {
    // `a` then `+ b` is two statements; `a + b` is one.
    let old = "fun f() {\n    val v = a\n        + b\n}\n";
    let new = "fun f() {\n    val v = a + b\n}\n";
    let result = compare(old, new, 40);
    assert!(!result.formatting_only);
    assert!(!result.used_safety_net);
    assert_eq!(
        marked(&result),
        [
            ("+".to_string(), Mark::Removed, 3, 8),
            ("+".to_string(), Mark::Added, 2, 14)
        ]
    );
    let plugin = Language::Kotlin.plugin().unwrap();
    let why = lay_out_as(old, new, plugin).expect_err("not the same code");
    assert_eq!(why.problem, Problem::Meaning);
    // A return value on the next line is no return value.
    let old = "fun f(): Int {\n    return\n        compute()\n}\n";
    let new = "fun f(): Int {\n    return compute()\n}\n";
    assert!(!compare(old, new, 40).formatting_only);
    // Before a chain's `.` a break means nothing.
    let old = "fun f() {\n    val v = list.map { it }\n        .sum()\n}\n";
    let new = "fun f() {\n    val v = list.map { it }.sum()\n}\n";
    assert!(compare(old, new, 40).formatting_only);
    // After the `=` of a property or an assignment a break means nothing.
    let old = "fun f() {\n    val v =\n        compute()\n    v =\n        other()\n}\n";
    let new = "fun f() {\n    val v = compute()\n    v = other()\n}\n";
    assert!(compare(old, new, 40).formatting_only);
    // Inside `(` or `[` Kotlin skips line breaks, so one there means nothing.
    let old = "fun f() {\n    call(a\n        + b, items[i\n        * 2])\n}\n";
    let new = "fun f() {\n    call(a + b, items[i * 2])\n}\n";
    assert!(compare(old, new, 40).formatting_only);
    // But not inside a lambda within them.
    let old = "fun f() {\n    call({ a\n        + b })\n}\n";
    let new = "fun f() {\n    call({ a + b })\n}\n";
    assert!(!compare(old, new, 40).formatting_only);
}

#[test]
fn a_statement_break_and_another_edit_both_show() {
    let old = "fun f() {\n    val v = a\n        - b\n    val w = 1\n}\n";
    let new = "fun f() {\n    val v = a - b\n    val w = 2\n}\n";
    for width in [40, 128] {
        let result = compare(old, new, width);
        assert!(!result.formatting_only);
        let marks = marked(&result);
        let texts: Vec<&str> = marks.iter().map(|(text, ..)| text.as_str()).collect();
        assert_eq!(texts, ["-", "1", "-", "2"], "{width}");
        origins_hold(&result, old, new);
    }
}

#[test]
fn the_layout_never_adds_or_drops_a_statement_break() {
    let text = "fun f() {\n    val total = alpha\n    + beta\n    return\n    compute(firstArgument, secondArgument, third)\n}\n";
    for width in [20, 40, 62, 128] {
        let laid_out = layout(text, width);
        assert!(laid_out.contains("alpha\n    + beta\n    return\n    compute("));
    }
}

#[test]
fn a_string_template_stays_whole() {
    let template = "\"Dear ${user.firstName} ${user.lastName}, your order $orderId is ready\"";
    let text = format!("fun f() {{\n    notify(recipient, {template}, channel)\n}}\n");
    for width in [20, 40, 62, 128] {
        assert!(layout(&text, width).contains(template), "{width}");
    }
    // An edit inside a template's expression shows.
    let new = text.replace("user.lastName", "user.surname");
    let result = compare(&text, &new, 40);
    assert_eq!(result.as_written, None);
    assert!(!result.formatting_only);
    let marks = marked(&result);
    assert!(
        marks
            .iter()
            .any(|(_, mark, line, _)| *mark == Mark::Added && *line == 2)
    );
    origins_hold(&result, &text, &new);
}

#[test]
fn a_triple_quoted_string_keeps_its_indentation() {
    let block = "\"\"\"\n        |Dear $name,\n        |  indented ${line.trim()}\n        \"\"\"";
    let text = format!(
        "fun letter(name: String) =\n    format({block}.trimMargin(), recipientName, senderName, signature)\n"
    );
    for width in [40, 62, 128] {
        let laid_out = layout(&text, width);
        assert!(laid_out.contains(block), "{width}:\n{laid_out}");
    }
    // An edit to the spaces inside it shows, and keeps every line.
    let new = text.replace("|  indented", "|    indented");
    let result = compare(&text, &new, 40);
    assert!(!result.formatting_only);
    assert!(!marked(&result).is_empty());
    let rows = texts(&result, false);
    assert!(rows.contains(&"        |    indented ${line.trim()}".to_string()));
    origins_hold(&result, &text, &new);
    // trimIndent sees the same text too.
    let indent = "val s = \"\"\"\n    first\n      second\n\"\"\".trimIndent()\n";
    assert_eq!(layout(indent, 20), indent);
}

#[test]
fn a_script_with_a_shebang_lays_out() {
    let text = "#!/usr/bin/env kotlin\n\nimport java.io.File\n\nval files = File(directoryName).listFiles().filter { it.isFile }\nprintln(\"found ${files.size} files\")\n";
    let laid_out = layout(text, 40);
    assert!(laid_out.starts_with("#!/usr/bin/env kotlin\n\nimport java.io.File\n"));
    assert!(
        laid_out.contains("File(directoryName)\n    .listFiles().filter { it.isFile }\n"),
        "{laid_out}"
    );
    let new = text.replace("env kotlin", "env -S kotlin -howtorun .main.kts");
    let result = compare(text, &new, 40);
    assert_eq!(result.as_written, None);
    assert!(!result.formatting_only);
    assert!(
        marked(&result)
            .iter()
            .any(|(_, mark, line, _)| *mark == Mark::Added && *line == 1)
    );
    let plugin = Language::Kotlin.plugin().unwrap();
    let source = plugin.read(text);
    assert_eq!(source.token_text(0), "#!/usr/bin/env kotlin");
}

#[test]
fn a_gradle_script_lays_out() {
    let text = "plugins {\n    kotlin(\"jvm\") version \"2.0.0\"\n}\n\ndependencies {\n    implementation(\"com.squareup.okhttp3:okhttp:4.12.0\")\n    testImplementation(kotlin(\"test\"), libs.junit, libs.assertj.core)\n}\n";
    let laid_out = layout(text, 40);
    assert!(laid_out.contains(
        "    testImplementation(kotlin(\"test\"),\n        libs.junit, libs.assertj.core)\n"
    ));
    let new = text.replace("2.0.0", "2.1.0");
    let result = compare(text, &new, 40);
    assert_eq!(result.as_written, None);
    assert_eq!(marked(&result).len(), 2);
}

#[test]
fn a_syntax_error_names_the_side_and_line() {
    let old = "fun f() {\n    call(a, b)\n}\n";
    let new = "fun f() {\n    call(a, b\n}\n";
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
            .is_some_and(|line| (2..=3).contains(&line))
    );
    assert!(!result.formatting_only);
    assert!(!marked(&result).is_empty());
    assert_eq!(texts(&result, false), new.lines().collect::<Vec<_>>());
    let swapped = compare(new, old, 40);
    assert_eq!(swapped.as_written.unwrap().side, TextSide::Old);
}

#[test]
fn a_spacing_only_edit_is_formatting_only() {
    let old = "fun f(a: Int,b: Int): Int {\n    return a+b\n}\n";
    let new = "fun f(\n  a: Int,\n  b: Int\n): Int {\n  return a + b\n}\n";
    for width in [40, 128] {
        let result = compare(old, new, width);
        assert!(result.formatting_only, "{width}");
        assert!(marked(&result).is_empty());
    }
}

#[test]
fn a_real_edit_beside_a_spacing_edit_does_not_fold() {
    let old = "fun f(a: Int,b: Int): Int {\n    return a+b\n}\n";
    let new = "fun f(a: Int, b: Int): Int {\n    return a-b\n}\n";
    let result = compare(old, new, 40);
    assert!(!result.formatting_only);
    let marks = marked(&result);
    assert!(marks.iter().all(|(text, ..)| text == "-" || text == "+"));
    assert_eq!(marks.len(), 2);
}

#[test]
fn a_moved_function_is_a_move() {
    let first = "    fun first(value: Int): Int {\n        val doubled = value * 2\n        return doubled + offset(value)\n    }\n";
    let second = "    fun second(name: String): String {\n        val greeting = \"Hello \" + name\n        return greeting.trim()\n    }\n";
    let third = "    fun third() {\n        println(\"third\")\n        println(\"done\")\n    }\n";
    let old = format!("class A {{\n{first}\n{second}\n{third}}}\n");
    let new = format!("class A {{\n{second}\n{third}\n{first}}}\n");
    let result = compare(&old, &new, 62);
    let moved: Vec<&str> = cells(&result, false)
        .iter()
        .filter(|c| c.moved.is_some())
        .map(|c| c.text.as_str())
        .collect();
    assert!(
        moved.contains(&"    fun first(value: Int): Int {"),
        "{moved:?}"
    );
}

#[test]
fn non_ascii_text_keeps_its_place() {
    let old = "fun grüße() {\n    val naïve = \"→ 😀\"; send(naïve, größe, other)\n}\n";
    let new = old.replace("other", "andere");
    for width in [20, 128] {
        let result = compare(old, &new, width);
        assert_eq!(result.as_written, None);
        let column = "    val naïve = \"→ 😀\"; send(naïve, größe, "
            .encode_utf16()
            .count();
        assert_eq!(
            marked(&result),
            [
                ("other".to_string(), Mark::Removed, 2, column),
                ("andere".to_string(), Mark::Added, 2, column)
            ],
            "{width}"
        );
        origins_hold(&result, old, &new);
    }
}

#[test]
fn an_added_and_a_deleted_file() {
    let text = "fun main() {\n    println(\"hi\")\n}\n";
    let added = compare("", text, 40);
    assert!(cells(&added, true).is_empty());
    assert_eq!(texts(&added, false).len(), 3);
    assert!(
        cells(&added, false)
            .iter()
            .all(|cell| cell.tokens.iter().all(|token| token.mark == Mark::Added))
    );
    let deleted = compare(text, "", 40);
    assert!(cells(&deleted, false).is_empty());
    assert!(
        cells(&deleted, true)
            .iter()
            .all(|cell| cell.tokens.iter().all(|token| token.mark == Mark::Removed))
    );
}

#[test]
fn the_reader_gives_whole_strings_and_comments() {
    let plugin = Language::Kotlin.plugin().unwrap();
    let source = plugin.read("/** doc */\nval s = \"a ${b + c} d\"\nval c = 'x' // end\n");
    let words: Vec<&str> = (0..source.tokens.len())
        .map(|i| source.token_text(i))
        .collect();
    assert!(words.contains(&"/** doc */"));
    assert!(words.contains(&"\"a ${b + c} d\""));
    assert!(words.contains(&"'x'"));
    assert!(words.contains(&"// end"));
}

/// The grammar hides the dots of an import, and every byte still needs a token.
#[test]
fn the_dots_of_an_import_are_tokens() {
    let plugin = Language::Kotlin.plugin().unwrap();
    let source = plugin.read("import okhttp3.internal.platform\n");
    let words: Vec<&str> = (0..source.tokens.len())
        .map(|i| source.token_text(i))
        .collect();
    assert_eq!(
        words,
        ["import", "okhttp3", ".", "internal", ".", "platform"]
    );
    let old = "import okhttp3.internal.platform\n";
    let new = "import okhttp3.internal.platforms\n";
    let result = compare(old, new, 128);
    assert_eq!(texts(&result, false), ["import okhttp3.internal.platforms"]);
    origins_hold(&result, old, new);
    // Difftastic has no token for them, and an unchanged one has no mark.
    let marks = marked(&result);
    assert!(
        marks.iter().all(|(text, ..)| text.starts_with("platform")),
        "{marks:?}"
    );
    let old = "fun f() {\n    val a = 1; send(a)\n}\n";
    let new = "fun f() {\n    val a = 1; send(b)\n}\n";
    for width in [12, 128] {
        let texts: Vec<String> = marked(&compare(old, new, width))
            .into_iter()
            .map(|(text, ..)| text)
            .collect();
        assert_eq!(texts, ["a", "b"], "{width}");
    }
}
