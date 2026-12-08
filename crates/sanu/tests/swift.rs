//! Swift through the shared tree-sitter layout: wraps only where Swift must go
//! on, keeps the spaces that make an operator prefix, postfix or infix, keeps
//! statement breaks and multiline and extended-delimiter strings as written,
//! shows an edit in every `#if` branch, and shows a file as written where it
//! cannot check a layout.

#![cfg(feature = "lang-swift")]

use sanu::diff::{Diff, TextSide, diff};
use sanu::language::{Language, Problem};
use sanu::layout::{lay_out, lay_out_as};
use sanu::marks::Mark;
use sanu::matcher::MatchedBy;
use sanu::rows::Cell;

fn compare(old: &str, new: &str, width: u16) -> Diff {
    diff(old, new, Some(Language::Swift), width)
}

fn layout(text: &str, width: u16) -> String {
    let result = lay_out(text, Language::Swift, width);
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

/// Whether a layout of `old` as `new` is refused as a change of meaning.
fn refused(old: &str, new: &str) -> bool {
    let plugin = Language::Swift.plugin().unwrap();
    lay_out_as(old, new, plugin).is_err_and(|why| why.problem == Problem::Meaning)
}

const SEND_OLD: &str = "class Mail {\n    func deliver() {\n        send(limits, standard, requestId, retryPolicy, deadline)\n    }\n}\n";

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
            "    func deliver() {",
            "        send(limits, priority,",
            "            requestId, retryPolicy,",
            "            deadline)",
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
fn a_line_wraps_only_where_swift_must_go_on() {
    let text = "func f() {\n    let total = firstValue + secondValue * thirdValue - fourth\n    let name = user?.profile ?? fallbackName ?? \"anonymous\"\n    let list = [alpha, beta, gamma, delta, epsilon, zeta]\n    let names = items.filter { $0.active }.map { $0.name }.sorted()\n}\n";
    let laid_out = layout(text, 40);
    assert_eq!(
        laid_out,
        "func f() {\n    let total = firstValue +\n        secondValue * thirdValue -\n        fourth\n    let name = user?.profile ??\n        fallbackName ?? \"anonymous\"\n    let list = [alpha, beta, gamma,\n        delta, epsilon, zeta]\n    let names =\n        items.filter { $0.active }\n            .map { $0.name }.sorted()\n}\n"
    );
    // A line that fits stays as written, odd spacing and all.
    let odd = "func f() {\n  let  x =g( a ,b )\n}\n";
    assert_eq!(layout(odd, 40), odd);
}

#[test]
fn a_function_signature_wraps_at_its_commas() {
    let text = "func combine<T>(first: T, second: T, third: [T: T]) -> T {\n    first\n}\n";
    assert_eq!(
        layout(text, 40),
        "func combine<T>(first: T, second: T,\n    third: [T: T]) -> T {\n    first\n}\n"
    );
}

/// Found in the trial on Alamofire: a narrow layout once broke before the `{` of
/// an `if`, as the grammar reads `!= nil` as a custom operator, and after a `<`
/// before a `[`, which then started a line, and a break after a comma before an
/// implicit member such as `.put` was taken for a change of space.
#[test]
fn a_condition_and_a_generic_type_wrap_without_starting_a_line_with_a_bracket() {
    let text = "func f() {\n    if urlRequest.headers.value(for: \"Content-Encoding\") != nil {\n        g()\n    }\n}\nfunc makeIterator() -> IndexingIterator<[HTTPHeaderName]> {\n    g()\n}\nlet validators = Protected<[@Sendable () -> Void]>([])\nlet methods: Set<Method> = [.get, .head, .put, .delete, .options, .trace]\nassert(code(response?.error as? URLError)?.code, .timedOut)\n";
    for width in [20, 40, 50, 62, 80] {
        let laid_out = layout(text, width);
        assert!(laid_out.contains("!= nil {\n"), "{width}:\n{laid_out}");
        let new = text.replace("g()", "h()");
        assert_eq!(compare(text, &new, width).as_written, None, "{width}");
    }
}

/// The grammar reads a forcing `!` as a node of its own in one build and round a
/// `!` in another, so it is one sign of one kind.
#[test]
fn a_forcing_bang_is_one_sign() {
    let plugin = Language::Swift.plugin().unwrap();
    let source = plugin.read("let x = try! f()\nlet y = (z)!\nlet w = v!.u\n");
    let bangs: Vec<_> = (0..source.tokens.len())
        .filter(|&i| source.token_text(i) == "!")
        .map(|i| source.tokens[i].kind)
        .collect();
    assert_eq!(bangs.len(), 3);
    assert!(
        bangs
            .iter()
            .all(|kind| *kind == sanu::source::Kind::Punctuation)
    );
}

#[test]
fn the_layout_never_touches_the_spaces_round_an_operator() {
    // With no space on either side, an operator cannot take a line break, which
    // would make it postfix.
    let text = "let total = firstValue+secondValue-thirdValue*fourthValue+fifth\nlet more = [gamma, -delta, epsilon,-zeta, eta, theta, iota]\n";
    for width in [10, 20, 40, 62, 128] {
        let laid_out = layout(text, width);
        assert!(
            laid_out.contains("firstValue+secondValue-thirdValue*fourthValue+fifth"),
            "{width}:\n{laid_out}"
        );
        assert!(laid_out.contains(",-zeta"), "{width}");
        assert!(!laid_out.contains("-\n"), "{width}");
    }
    // An optional chain keeps its `?.` and a forced value its `!.`.
    let chain = "let v = first.load()?.second.load()!.third.load()?.fourth.load()\n";
    for width in [10, 40] {
        let laid_out = layout(chain, width);
        assert!(laid_out.contains("()?.second"), "{laid_out}");
        assert!(laid_out.contains("()!.third"), "{laid_out}");
    }
}

#[test]
fn a_change_of_space_round_an_operator_shows() {
    // `a - b` is a subtraction, `a -b` is `a` then `-b`, and `a- b` is `a-` then `b`.
    for (old, new) in [
        ("let v = a - b\n", "let v = a -b\n"),
        ("let v = a - b\n", "let v = a- b\n"),
        ("let v = a-b\n", "let v = a - b\n"),
        ("let v = x!.y\n", "let v = x! .y\n"),
        ("let v = x.y\n", "let v = x .y\n"),
        ("let v = x.y\n", "let v = x. y\n"),
    ] {
        for width in [40, 128] {
            let result = compare(old, new, width);
            assert!(!result.formatting_only, "{old:?} {new:?}");
            assert!(!marked(&result).is_empty(), "{old:?} {new:?}");
        }
        assert!(refused(old, new), "{old:?} {new:?}");
    }
    let result = compare("let v = a - b\n", "let v = a -b\n", 40);
    assert_eq!(marked_texts(&result), ["b", "b"]);
    // A line break before a chain's `.` means nothing.
    let old = "let v = list.map { $0 }\n    .reduce(0, +)\n";
    let new = "let v = list.map { $0 }.reduce(0, +)\n";
    assert!(compare(old, new, 40).formatting_only);
}

#[test]
fn a_space_edit_and_another_edit_both_show() {
    let old = "func f() {\n    let v = a - b\n    let w = 1\n}\n";
    let new = "func f() {\n    let v = a -b\n    let w = 2\n}\n";
    for width in [40, 128] {
        let result = compare(old, new, width);
        assert!(!result.formatting_only);
        assert_eq!(marked_texts(&result), ["b", "1", "b", "2"], "{width}");
        origins_hold(&result, old, new);
    }
}

#[test]
fn a_statement_break_that_comes_or_goes_shows() {
    // `a` then `+b` is two statements; `a +b` is one, to the grammar at least.
    let old = "func f() {\n    let v = a\n    +b\n}\n";
    let new = "func f() {\n    let v = a +b\n}\n";
    let result = compare(old, new, 40);
    assert!(!result.formatting_only);
    assert!(!marked(&result).is_empty());
    assert!(refused(old, new));
    // A return value on the next line is no return value.
    let old = "func f() -> Int {\n    return\n        compute()\n}\n";
    let new = "func f() -> Int {\n    return compute()\n}\n";
    assert!(!compare(old, new, 40).formatting_only);
    // `a` then `(b)` on the next line is no call, even inside brackets.
    let old = "func f() {\n    g(a\n        (b))\n}\n";
    let new = "func f() {\n    g(a(b))\n}\n";
    assert!(!compare(old, new, 40).formatting_only);
    assert!(refused(old, new));
    // Nor is `[0]` a subscript, or `{ }` a closure passed to `a`.
    for (old, new) in [
        ("g(a\n    [0])\n", "g(a[0])\n"),
        ("g(a\n    { 0 })\n", "g(a { 0 })\n"),
    ] {
        let result = compare(old, new, 40);
        assert!(!result.formatting_only, "{old:?}");
        assert!(!marked(&result).is_empty(), "{old:?}");
        assert!(refused(old, new), "{old:?}");
    }
    // After an infix operator or an `=`, a break means nothing.
    let old = "func f() {\n    let v =\n        a +\n        b\n}\n";
    let new = "func f() {\n    let v = a + b\n}\n";
    assert!(compare(old, new, 40).formatting_only);
    // Nor after an opening bracket or a comma, or before a closing one.
    let old = "func f() {\n    call(\n        a,\n        b\n    )\n}\n";
    let new = "func f() {\n    call(a, b)\n}\n";
    assert!(compare(old, new, 40).formatting_only);
}

#[test]
fn the_layout_never_adds_or_drops_a_statement_break() {
    let text = "func f() {\n    let total = alpha\n    +beta\n    return\n    compute(firstArgument, secondArgument, third)\n}\n";
    for width in [20, 40, 62, 128] {
        let laid_out = layout(text, width);
        assert!(laid_out.contains("alpha\n    +beta\n    return\n    compute("));
    }
}

#[test]
fn a_multiline_string_keeps_its_indentation() {
    let block = "\"\"\"\n        Dear \\(name),\n          indented \\(line)\n        \"\"\"";
    let text = format!(
        "func letter(name: String) -> String {{\n    format({block}, recipientName, senderName, signature)\n}}\n"
    );
    for width in [20, 40, 62, 128] {
        let laid_out = layout(&text, width);
        assert!(laid_out.contains(block), "{width}:\n{laid_out}");
    }
    // An edit to the spaces inside it shows and keeps every line.
    let new = text.replace("          indented", "            indented");
    let result = compare(&text, &new, 40);
    assert!(!result.formatting_only);
    assert!(!marked(&result).is_empty());
    let rows = texts(&result, false);
    assert!(rows.contains(&"            indented \\(line)".to_string()));
    origins_hold(&result, &text, &new);
    // So does a move of the closing delimiter, which strips its indentation from
    // every line.
    let new = text.replace("        \"\"\",", "      \"\"\",");
    assert_ne!(new, text);
    let result = compare(&text, &new, 40);
    assert!(!result.formatting_only);
    assert!(!marked(&result).is_empty());
    origins_hold(&result, &text, &new);
}

#[test]
fn an_extended_delimiter_string_stays_whole() {
    let raw = "#\"a \"quoted\" \\#(value)   and \\n\"#";
    let fenced = "##\"\"\"\n    first \"\"\" line\n      \\##(x)\n    \"\"\"##";
    let text = format!("let message = describe({raw}, {fenced}, another, yetAnother, more)\n");
    for width in [20, 40, 62, 128] {
        let laid_out = layout(&text, width);
        assert!(laid_out.contains(raw), "{width}:\n{laid_out}");
        assert!(laid_out.contains(fenced), "{width}:\n{laid_out}");
    }
    let new = text.replace("value)   and", "value) and");
    let result = compare(&text, &new, 40);
    assert!(!result.formatting_only);
    assert!(!marked(&result).is_empty());
    origins_hold(&result, &text, &new);
    let new = text.replace("      \\##(x)", "    \\##(x)");
    let result = compare(&text, &new, 40);
    assert!(!result.formatting_only);
    assert!(!marked(&result).is_empty());
}

#[test]
fn an_edit_in_every_conditional_branch_shows() {
    let old = "func f() {\n#if os(iOS)\n    run(phone, first)\n#elseif os(macOS)\n    run(desktop, second)\n#else\n    run(other, third)\n#endif\n}\n";
    for (from, to) in [
        ("first", "one"),
        ("second", "two"),
        ("third", "three"),
        ("macOS", "tvOS"),
    ] {
        let new = old.replace(from, to);
        for width in [20, 40, 128] {
            let result = compare(old, &new, width);
            assert_eq!(result.as_written, None);
            assert!(!result.formatting_only);
            let marks = marked(&result);
            assert!(
                marks
                    .iter()
                    .any(|(text, mark, ..)| text == to && *mark == Mark::Added),
                "{to} {width}: {marks:?}"
            );
            origins_hold(&result, old, &new);
        }
    }
    // The directive lines stay as written at any width.
    let long =
        "#if os(iOS) || os(macOS) || os(tvOS) || os(watchOS) || os(visionOS)\nlet x = 1\n#endif\n";
    assert_eq!(layout(long, 20), long);
}

#[test]
fn a_branch_the_grammar_cannot_read_shows_as_written() {
    // An `#if` inside a chain of calls, which the grammar cannot read.
    let old = "let v = view\n    .padding()\n#if os(iOS)\n    .frame(width: 1)\n#endif\n";
    let new = old.replace("width: 1", "width: 2");
    let result = compare(old, &new, 40);
    let why = result.as_written.clone().expect("no grammar for this");
    assert_eq!(why.reason.problem, Problem::Unchecked);
    assert_eq!(why.reason.from_line, Some(3));
    assert!(!result.formatting_only);
    assert!(marked_texts(&result).contains(&"2".to_string()));
    assert_eq!(texts(&result, false), new.lines().collect::<Vec<_>>());
    // Nor one round the members of a type.
    let old = "class A {\n#if os(iOS)\n    var x = 1\n#endif\n}\n";
    let new = old.replace('1', "2");
    let result = compare(old, &new, 40);
    let why = result.as_written.clone().expect("no grammar for this");
    assert_eq!(why.reason.problem, Problem::Syntax);
    assert!(why.reason.from_line.is_some());
    assert!(!result.formatting_only);
    assert!(marked_texts(&result).contains(&"2".to_string()));
    assert_eq!(texts(&result, false), new.lines().collect::<Vec<_>>());
}

#[test]
fn a_syntax_error_names_the_side_and_line() {
    let old = "func f() {\n    call(a, b)\n}\n";
    let new = "func f() {\n    call(a, b\n}\n";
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
    let old = "func f(a: Int,b: Int) -> Int {\n    return g(a,b)\n}\n";
    let new = "func f(a: Int,\n  b: Int) -> Int {\n  return g(\n    a,\n    b\n  )\n}\n";
    for width in [40, 128] {
        let result = compare(old, new, width);
        assert!(result.formatting_only, "{width}");
        assert!(marked(&result).is_empty());
    }
}

#[test]
fn a_real_edit_beside_a_spacing_edit_does_not_fold() {
    let old = "func f(a: Int,b: Int) -> Int {\n    return a + b\n}\n";
    let new = "func f(a: Int, b: Int) -> Int {\n    return a - b\n}\n";
    let result = compare(old, new, 40);
    assert!(!result.formatting_only);
    assert_eq!(marked_texts(&result), ["+", "-"]);
}

#[test]
fn a_moved_function_is_a_move() {
    let first = "    func first(value: Int) -> Int {\n        let doubled = value * 2\n        return doubled + offset(value)\n    }\n";
    let second = "    func second(name: String) -> String {\n        let greeting = \"Hello \" + name\n        return greeting.trimmed()\n    }\n";
    let third = "    func third() {\n        print(\"third\")\n        print(\"done\")\n    }\n";
    let old = format!("struct A {{\n{first}\n{second}\n{third}}}\n");
    let new = format!("struct A {{\n{second}\n{third}\n{first}}}\n");
    let result = compare(&old, &new, 62);
    let moved: Vec<&str> = cells(&result, false)
        .iter()
        .filter(|c| c.moved.is_some())
        .map(|c| c.text.as_str())
        .collect();
    assert!(
        moved.contains(&"    func first(value: Int) -> Int {"),
        "{moved:?}"
    );
}

#[test]
fn non_ascii_text_keeps_its_place() {
    let old = "func grüße() {\n    let naïve = \"→ 😀\"; send(naïve, größe, other)\n}\n";
    let new = old.replace("other", "andere");
    for width in [20, 128] {
        let result = compare(old, &new, width);
        assert_eq!(result.as_written, None);
        let column = "    let naïve = \"→ 😀\"; send(naïve, größe, "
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
    let text = "func main() {\n    print(\"hi\")\n}\n";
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
    let plugin = Language::Swift.plugin().unwrap();
    let source = plugin.read(
        "#!/usr/bin/swift\n/** doc */\nlet s = \"a \\(b + c) d\"\nlet r = #\"x\"# // end\nlet m = \"\"\"\n  q\n  \"\"\"\n",
    );
    let words: Vec<&str> = (0..source.tokens.len())
        .map(|i| source.token_text(i))
        .collect();
    for word in [
        "#!/usr/bin/swift",
        "/** doc */",
        "\"a \\(b + c) d\"",
        "#\"x\"#",
        "// end",
        "\"\"\"\n  q\n  \"\"\"",
    ] {
        assert!(words.contains(&word), "{word:?} in {words:?}");
    }
}
