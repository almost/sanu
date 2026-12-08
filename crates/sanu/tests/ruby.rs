//! Ruby through the shared tree-sitter layout: wraps only where a statement must
//! go on, keeps the spaces that decide what a call means, heredocs, magic comments
//! and the data after `__END__` as written, and shows a file as written where it
//! cannot check a layout.

#![cfg(feature = "lang-ruby")]

use sanu::diff::{Diff, TextSide, diff};
use sanu::language::{Language, Problem};
use sanu::layout::{lay_out, lay_out_as};
use sanu::marks::Mark;
use sanu::matcher::MatchedBy;
use sanu::rows::Cell;

fn compare(old: &str, new: &str, width: u16) -> Diff {
    diff(old, new, Some(Language::Ruby), width)
}

fn layout(text: &str, width: u16) -> String {
    let result = lay_out(text, Language::Ruby, width);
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

/// The lines of the marked tokens on one side.
fn marked_lines(diff: &Diff, old: bool) -> Vec<usize> {
    let mark = if old { Mark::Removed } else { Mark::Added };
    let marks = marked(diff).into_iter();
    let lines = marks.filter(|(_, m, ..)| *m == mark);
    let mut lines: Vec<usize> = lines.map(|(_, _, line, _)| line).collect();
    lines.dedup();
    lines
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

/// A change that two layouts do not share: not folded, and something marked.
fn shows(old: &str, new: &str) -> Diff {
    let result = compare(old, new, 40);
    assert!(!result.formatting_only, "{old}\n---\n{new}");
    assert!(!marked(&result).is_empty(), "{old:?}\n---\n{new:?}");
    origins_hold(&result, old, new);
    result
}

const SEND_OLD: &str = "class Mail\n  def deliver\n    send(limits, standard, request_id, retry_policy, deadline)\n  end\nend\n";

#[test]
fn a_small_token_change_marks_only_that_token() {
    let new = SEND_OLD.replace("retry_policy", "backoff");
    let result = compare(SEND_OLD, &new, 128);
    assert_eq!(result.as_written, None);
    assert_eq!(result.matched_by, Some(MatchedBy::Difftastic));
    assert_eq!(
        marked(&result),
        [
            ("retry_policy".to_string(), Mark::Removed, 3, 39),
            ("backoff".to_string(), Mark::Added, 3, 39)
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
            "class Mail",
            "  def deliver",
            "    send(limits, priority, request_id,",
            "      retry_policy, deadline)",
            "  end",
            "end",
        ]
    );
    assert_eq!(texts(&wide, false), new.lines().collect::<Vec<_>>());
    assert_eq!(marked(&narrow), marked(&wide));
    assert_eq!(
        marked(&wide),
        [
            ("standard".to_string(), Mark::Removed, 3, 17),
            ("priority".to_string(), Mark::Added, 3, 17)
        ]
    );
    let rows = rows_and_lines(&narrow);
    assert!(rows[2..4].iter().all(|(_, lines)| *lines == Some((3, 3))));
    origins_hold(&narrow, SEND_OLD, &new);
}

#[test]
fn a_line_wraps_only_where_the_statement_must_go_on() {
    let text = "def f\n  total = first_value + second_value * third_value - fourth\n  list = [alpha, beta, gamma, delta, epsilon, zeta]\n  names = items.select(&:active?).map(&:name).sort.uniq\n  puts alpha, beta, gamma, delta, epsilon, zeta, eta\nend\n";
    let laid_out = layout(text, 40);
    assert_eq!(
        laid_out,
        "def f\n  total = first_value + second_value *\n    third_value - fourth\n  list = [alpha, beta, gamma, delta,\n    epsilon, zeta]\n  names = items.select(&:active?)\n    .map(&:name).sort.uniq\n  puts alpha, beta, gamma, delta,\n    epsilon, zeta, eta\nend\n"
    );
    // Never before an operator, which would start a new statement.
    for line in laid_out.lines() {
        let line = line.trim_start();
        for sign in ["+", "-", "*", "&&", "||", ","] {
            assert!(!line.starts_with(sign), "{line}");
        }
    }
    // A line that fits stays as written, odd spacing and all.
    let odd = "def f\n  x  =g( a ,b )\nend\n";
    assert_eq!(layout(odd, 40), odd);
}

#[test]
fn a_parameter_list_and_a_hash_wrap() {
    let text = "def connect(host, port, timeout: 30, retries: 3)\n  { host: host, port: port, timeout: timeout }\nend\n";
    assert_eq!(
        layout(text, 40),
        "def connect(host, port, timeout: 30,\n  retries: 3)\n  { host: host, port: port,\n    timeout: timeout }\nend\n"
    );
}

#[test]
fn a_statement_break_that_comes_or_goes_shows() {
    // `a` then `+ b` is two statements; `a + b` is one.
    let old = "def f\n  v = a\n  + b\nend\n";
    let new = "def f\n  v = a + b\nend\n";
    let result = shows(old, new);
    assert!(!result.used_safety_net);
    assert_eq!(
        marked(&result),
        [
            ("+".to_string(), Mark::Removed, 3, 2),
            ("+".to_string(), Mark::Added, 2, 8)
        ]
    );
    let plugin = Language::Ruby.plugin().unwrap();
    let why = lay_out_as(old, new, plugin).expect_err("not the same code");
    assert_eq!(why.problem, Problem::Meaning);
    // A return value on the next line is no return value.
    shows(
        "def f\n  return\n    compute\nend\n",
        "def f\n  return compute\nend\n",
    );
    // Before a chain's `.` a break means nothing, and after an operator, a comma,
    // an open bracket or an `=` neither does.
    let old = "def f\n  v = list.map { |it| it }\n    .sum\n  w =\n    a +\n    b\n  call(a,\n    b)\nend\n";
    let new = "def f\n  v = list.map { |it| it }.sum\n  w = a + b\n  call(a, b)\nend\n";
    assert!(compare(old, new, 40).formatting_only);
    // Inside brackets a line break can still end a statement.
    shows("def f\n  (a\n  + b)\nend\n", "def f\n  (a + b)\nend\n");
}

#[test]
fn a_statement_break_and_another_edit_both_show() {
    let old = "def f\n  v = a\n  - b\n  w = 1\nend\n";
    let new = "def f\n  v = a - b\n  w = 2\nend\n";
    for width in [40, 128] {
        let result = compare(old, new, width);
        assert!(!result.formatting_only);
        // Difftastic sees `a` start a new statement on the old side.
        assert_eq!(marked_lines(&result, true), [2, 4], "{width}");
        assert_eq!(marked_lines(&result, false), [2, 3], "{width}");
        origins_hold(&result, old, new);
    }
}

#[test]
fn the_layout_never_adds_or_drops_a_statement_break() {
    let text = "def f\n  total = alpha\n  + beta\n  return\n  compute(first_argument, second_argument, third)\nend\n";
    for width in [20, 40, 62, 128] {
        let laid_out = layout(text, width);
        assert!(laid_out.contains("alpha\n  + beta\n  return\n  compute("));
    }
}

/// `foo -1` passes `-1`, `foo - 1` subtracts; `foo [1]` passes an array, `foo[1]`
/// indexes; `foo (a), b` passes two arguments, `foo(a), b` is a list of two.
const SPACED: [(&str, &str); 6] = [
    ("foo -1", "foo - 1"),
    ("foo [1]", "foo[1]"),
    ("foo (a), b", "foo(a), b"),
    ("foo *args", "foo * args"),
    ("foo :name", "foo : name"),
    ("puts /a/", "puts / a /"),
];

#[test]
fn a_space_that_decides_a_call_shows() {
    for (spaced, other) in SPACED {
        let old = format!("def f\n  {spaced}\n  x = 1\nend\n");
        let new = format!("def f\n  {other}\n  x = 2\nend\n");
        let result = compare(&old, &new, 40);
        assert!(!result.formatting_only, "{spaced}");
        // Both edits show: the space and the number.
        assert_eq!(marked_lines(&result, true), [2, 3], "{spaced}");
        assert_eq!(marked_lines(&result, false), [2, 3], "{spaced}");
        origins_hold(&result, &old, &new);
    }
    // A layout keeps each such space, at any width.
    let text = "def f\n  foo -1, bar [1], baz (a), b, qux *rest, quux :name, run /x/, value\nend\n";
    for width in [20, 40, 62, 128] {
        let laid_out = layout(text, width);
        for kept in [
            "foo -1",
            "bar [1]",
            "baz (a)",
            "qux *rest",
            "quux :name",
            "run /x/",
        ] {
            assert!(laid_out.contains(kept), "{width}: {kept}\n{laid_out}");
        }
    }
    // Spaces round an operator that is plainly binary fold.
    let old = "def f\n  x = a+b\n  y = foo(1)\nend\n";
    let new = "def f\n  x = a + b\n  y = foo( 1 )\nend\n";
    assert!(compare(old, new, 40).formatting_only);
}

#[test]
fn a_space_after_a_question_mark_shows() {
    // `a ? b : c` is a choice; `a ?b :c` passes the character `b` as Ruby reads it,
    // which the grammar cannot read, so that side shows as written.
    let old = "def f\n  x = a ? b : c\nend\n";
    let new = "def f\n  x = a ?b :c\nend\n";
    let result = compare(old, new, 40);
    assert!(!result.formatting_only);
    assert_eq!(
        result.as_written.as_ref().map(|it| it.side),
        Some(TextSide::New)
    );
    assert!(!marked(&result).is_empty());
}

const HEREDOC: &str = "def message\n  deliver(<<~TEXT, recipient_address, sender_address, subject_line)\n    Dear #{name},\n\n      Your order is ready.\n  TEXT\nend\n";

#[test]
fn a_heredoc_and_the_line_that_opens_it_stay_whole() {
    for width in [20, 40, 62, 128] {
        assert_eq!(layout(HEREDOC, width), HEREDOC, "{width}");
    }
    for opener in ["<<-TEXT", "<<TEXT", "<<~'TEXT'", "<<~\"TEXT\""] {
        let text = HEREDOC
            .replace("<<~TEXT", opener)
            .replace("  TEXT\n", "TEXT\n");
        assert_eq!(layout(&text, 40), text, "{opener}");
    }
    // A long line after the body still wraps.
    let text = "def f\n  x = <<~A\n    body\n  A\n  send(limits, standard, request_id, retry_policy)\nend\n";
    assert!(layout(text, 40).contains("send(limits, standard, request_id,\n    retry_policy)"));
}

#[test]
fn an_edit_inside_a_heredoc_shows() {
    let new = HEREDOC.replace("ready", "late");
    let result = shows(HEREDOC, &new);
    assert_eq!(marked_lines(&result, false), [5]);
    // So does a change to the indentation of its first line, or a blank line.
    let new = HEREDOC.replace("    Dear", "      Dear");
    let result = shows(HEREDOC, &new);
    assert_eq!(marked_lines(&result, false), [3]);
    let new = HEREDOC.replace("\n\n", "\n");
    shows(HEREDOC, &new);
    // And a break added on the line that opens it, which moves the body.
    let new = HEREDOC.replace("TEXT, recipient", "TEXT,\n    recipient");
    let result = compare(HEREDOC, &new, 40);
    assert!(!result.formatting_only);
}

#[test]
fn magic_comments_keep_their_lines() {
    let text = "#!/usr/bin/env ruby\n# encoding: utf-8\n# frozen_string_literal: true\nputs format(template_string, first_argument, second_argument)\n";
    for width in [20, 40, 128] {
        assert!(layout(text, width).starts_with(
            "#!/usr/bin/env ruby\n# encoding: utf-8\n# frozen_string_literal: true\nputs "
        ));
    }
    // A blank line above `encoding` puts it where Ruby no longer reads it.
    let new = text.replace("ruby\n#", "ruby\n\n#");
    let result = shows(text, &new);
    assert!(
        marked_lines(&result, false).contains(&3),
        "{:?}",
        marked(&result)
    );
    // So does a line of code above `frozen_string_literal`.
    let old = "# frozen_string_literal: true\nx = 1\n";
    let new = "x = 1\n# frozen_string_literal: true\n";
    shows(old, new);
    // A change to its value shows as any comment does.
    shows(text, &text.replace(": true", ": false"));
    // Ordinary comments may move with blank lines.
    let old = "# Says hello.\n\ndef hello\n  1\nend\n";
    let new = "\n# Says hello.\ndef hello\n  1\nend\n";
    assert!(compare(old, new, 40).formatting_only);
}

const DATA: &str = "puts DATA.read\n__END__\n  first,  line\n\nlast line\n";

#[test]
fn the_data_after_end_stays_as_written() {
    let long = DATA.replace("first,  line", &"word, ".repeat(20));
    for width in [20, 128] {
        assert_eq!(layout(&long, width), long);
    }
    let new = DATA.replace("first,  line", "first, line");
    let result = shows(DATA, &new);
    assert!(marked_lines(&result, false).contains(&3));
    // A blank line at its end is data too.
    shows(DATA, &format!("{DATA}\n"));
    let new = DATA.replace("  first", "first");
    shows(DATA, &new);
}

#[test]
fn a_syntax_error_names_the_side_and_line() {
    let old = "def f\n  call(a, b)\nend\n";
    let new = "def f\n  call(a, b\nend\n";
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
            .is_some_and(|line| (1..=3).contains(&line))
    );
    assert!(!result.formatting_only);
    assert!(!marked(&result).is_empty());
    assert_eq!(texts(&result, false), new.lines().collect::<Vec<_>>());
    let swapped = compare(new, old, 40);
    assert_eq!(swapped.as_written.unwrap().side, TextSide::Old);
}

#[test]
fn a_spacing_only_edit_is_formatting_only() {
    let old = "def f(a,b)\n  return a+b\nend\n";
    let new = "def f(\n  a,\n  b\n)\n    return a + b\nend\n";
    for width in [40, 128] {
        let result = compare(old, new, width);
        assert!(result.formatting_only, "{width}");
        assert!(marked(&result).is_empty());
    }
}

#[test]
fn a_real_edit_beside_a_spacing_edit_does_not_fold() {
    let old = "def f(a,b)\n  return a+b\nend\n";
    let new = "def f(a, b)\n  return a-b\nend\n";
    let result = compare(old, new, 40);
    assert!(!result.formatting_only);
    let marks = marked(&result);
    assert!(marks.iter().all(|(text, ..)| text == "-" || text == "+"));
    assert_eq!(marks.len(), 2);
}

#[test]
fn a_moved_method_is_a_move() {
    let first = "  def first(value)\n    doubled = value * 2\n    total = doubled + offset(value)\n    return total if total.positive?\n    0\n  end\n";
    let second = "  def second(name)\n    greeting = \"Hello \" + name\n    greeting = greeting.strip\n    return greeting\n  end\n";
    let third = "  def third\n    puts \"third\"\n    puts \"done\"\n  end\n";
    let old = format!("class A\n{first}\n{second}\n{third}end\n");
    let new = format!("class A\n{second}\n{third}\n{first}end\n");
    let result = compare(&old, &new, 62);
    let moved: Vec<&str> = cells(&result, false)
        .iter()
        .filter(|c| c.moved.is_some())
        .map(|c| c.text.as_str())
        .collect();
    assert!(moved.contains(&"  def first(value)"), "{moved:?}");
}

#[test]
fn non_ascii_text_keeps_its_place() {
    let old = "def grüße\n  naïve = \"→ 😀\"; send(naïve, größe, other)\nend\n";
    let new = old.replace("other", "andere");
    for width in [20, 128] {
        let result = compare(old, &new, width);
        assert_eq!(result.as_written, None);
        let column = "  naïve = \"→ 😀\"; send(naïve, größe, "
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
    let text = "def main\n  puts \"hi\"\nend\n";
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
    let plugin = Language::Ruby.plugin().unwrap();
    let source = plugin
        .read("# doc\ns = \"a #{b + c} d\" + %w[x y].join + :\"q r\".to_s # end\nr = /a b/i\n");
    let words: Vec<&str> = (0..source.tokens.len())
        .map(|i| source.token_text(i))
        .collect();
    for whole in [
        "# doc",
        "\"a #{b + c} d\"",
        "%w[x y]",
        ":\"q r\"",
        "# end",
        "/a b/i",
    ] {
        assert!(words.contains(&whole), "{whole}: {words:?}");
    }
}
