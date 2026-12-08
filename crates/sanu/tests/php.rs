//! PHP through the shared tree-sitter layout: keeps the template text outside the
//! tags byte for byte with the newline after a `?>`, keeps heredocs and nowdocs
//! whole, leaves a region of PHP that shares a line with template text as written,
//! and shows a file as written where it cannot check a layout.

#![cfg(feature = "lang-php")]

use sanu::diff::{Diff, TextSide, diff};
use sanu::language::{Language, Problem};
use sanu::layout::{lay_out, lay_out_as};
use sanu::marks::Mark;
use sanu::matcher::MatchedBy;
use sanu::rows::Cell;

fn compare(old: &str, new: &str, width: u16) -> Diff {
    diff(old, new, Some(Language::Php), width)
}

fn layout(text: &str, width: u16) -> String {
    let result = lay_out(text, Language::Php, width);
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

const SEND_OLD: &str = "<?php\n\nclass Mail\n{\n    public function deliver()\n    {\n        send($limits, $standard, $requestId, $retryPolicy, $deadline);\n    }\n}\n";

#[test]
fn a_small_token_change_marks_only_that_token() {
    let new = SEND_OLD.replace("retryPolicy", "backoff");
    let result = compare(SEND_OLD, &new, 128);
    assert_eq!(result.as_written, None);
    assert_eq!(result.matched_by, Some(MatchedBy::Difftastic));
    assert_eq!(
        marked(&result),
        [
            ("retryPolicy".to_string(), Mark::Removed, 7, 46),
            ("backoff".to_string(), Mark::Added, 7, 46)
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
            "<?php",
            "",
            "class Mail",
            "{",
            "    public function deliver()",
            "    {",
            "        send($limits, $priority,",
            "            $requestId, $retryPolicy,",
            "            $deadline);",
            "    }",
            "}"
        ]
    );
    assert_eq!(texts(&wide, false), new.lines().collect::<Vec<_>>());
    assert_eq!(marked(&narrow), marked(&wide));
    let rows = rows_and_lines(&narrow);
    assert!(rows[6..9].iter().all(|(_, lines)| *lines == Some((7, 7))));
    origins_hold(&narrow, SEND_OLD, &new);
}

#[test]
fn chains_operators_and_assignments_wrap() {
    let text = "<?php\n$total = $firstValue + $secondValue * $thirdValue - $fourth;\n$users = $query->where('active', true)->orderBy('name')->get();\n$message = 'Dear ' . $user->firstName . ' ' . $user->lastName;\n";
    assert_eq!(
        layout(text, 40),
        "<?php\n$total = $firstValue + $secondValue *\n    $thirdValue - $fourth;\n$users = $query->where('active', true)\n    ->orderBy('name')->get();\n$message = 'Dear ' . $user->firstName .\n    ' ' . $user->lastName;\n"
    );
    // Operators stay at the end of a line, and arrows start one.
    for line in layout(text, 20).lines() {
        let line = line.trim_start();
        assert!(!line.starts_with(['+', '*', '.']), "{line}");
        assert!(!line.starts_with("- "), "{line}");
        assert!(!line.ends_with("->"), "{line}");
    }
    // A member taken from a member is no chain to break.
    let push = "<?php\n$this->items->push(\"a long message for the reader\");\n";
    assert!(layout(push, 40).contains("$this->items->push(\n"));
    // A line that fits stays as written, odd spacing and all.
    let odd = "<?php\n  $x =g( $a ,$b );\n";
    assert_eq!(layout(odd, 40), odd);
}

#[test]
fn template_text_and_its_newlines_never_change() {
    let text = "<!DOCTYPE html>\n<ul>\n<?php foreach ($items as $item): ?>\n    <li class=\"item\"><?= htmlspecialchars($item->title, ENT_QUOTES, 'UTF-8') ?></li>\n<?php endforeach; ?>\n</ul>\n<?php\nrender_footer($site, $year, $copyrightHolder, $privacyLink, $termsLink);\n?>\n\n";
    for width in [20, 40, 62, 128] {
        let laid_out = layout(text, width);
        assert!(laid_out.starts_with("<!DOCTYPE html>\n<ul>\n<?php foreach ($items as $item): ?>\n    <li class=\"item\"><?= htmlspecialchars($item->title, ENT_QUOTES, 'UTF-8') ?></li>\n<?php endforeach; ?>\n</ul>\n<?php\n"), "{width}:\n{laid_out}");
        assert!(laid_out.ends_with(");\n?>\n\n"), "{width}");
    }
    assert!(layout(text, 40).ends_with(
        "<?php\nrender_footer($site, $year,\n    $copyrightHolder, $privacyLink,\n    $termsLink);\n?>\n\n"
    ));
}

#[test]
fn an_edit_to_template_text_shows() {
    let old = "<div>\n<?php echo $a; ?>\n<p>hello</p>\n";
    let new = old.replace("hello", "goodbye");
    let result = compare(old, &new, 40);
    assert!(!result.formatting_only);
    assert!(!marked(&result).is_empty());
    origins_hold(&result, old, &new);
    // The newline straight after `?>`, which PHP eats.
    let old = "<?php echo $a; ?>\n<p>x</p>\n";
    let new = "<?php echo $a; ?>\n\n<p>x</p>\n";
    let result = compare(old, new, 40);
    assert!(!result.formatting_only);
    assert_eq!(
        marked(&result),
        [
            ("?>".to_string(), Mark::Removed, 1, 15),
            ("<p>x</p>".to_string(), Mark::Removed, 2, 0),
            ("?>".to_string(), Mark::Added, 1, 15),
            ("<p>x</p>".to_string(), Mark::Added, 3, 0)
        ]
    );
    // Spaces after the last `?>` are printed too.
    let old = "<?php\necho $a;\n?>\n";
    let new = "<?php\necho $a;\n?>\n\n";
    let result = compare(old, new, 40);
    assert!(!result.formatting_only);
    assert!(!marked(&result).is_empty());
    // And so are those before the first tag.
    let old = "<?php\necho $a;\n";
    let new = "\n<?php\necho $a;\n";
    let result = compare(old, new, 40);
    assert!(!result.formatting_only);
    assert!(!marked(&result).is_empty());
    let plugin = Language::Php.plugin().unwrap();
    assert!(lay_out_as(old, new, plugin).is_err());
}

#[test]
fn the_tags_are_template_tokens() {
    let plugin = Language::Php.plugin().unwrap();
    let source = plugin.read("<p><?= $a ?></p>\n<?php if ($b): ?>x<?php endif ?>\n");
    let words: Vec<&str> = (0..source.tokens.len())
        .map(|i| source.token_text(i))
        .collect();
    assert_eq!(
        words,
        [
            "<p><?=",
            "$",
            "a",
            "?></p>\n<?php",
            "if",
            "(",
            "$",
            "b",
            ")",
            ":",
            "?>x<?php",
            "endif",
            "?>\n"
        ]
    );
    // An edit to a tag shows.
    let old = "<p><?= $a ?></p>\n";
    let new = "<p><?php echo $a ?></p>\n";
    let result = compare(old, new, 40);
    assert!(!result.formatting_only);
    assert!(!marked(&result).is_empty());
}

#[test]
fn php_on_a_line_with_template_text_stays_as_written() {
    let text = "<p class=\"total\"><?php echo format_money($order->total(), $order->currency(), $locale); ?></p>\n";
    for width in [20, 40, 128] {
        assert_eq!(layout(text, width), text, "{width}");
    }
    let text = "<?php echo format_money($order->total(), $order->currency(), $locale); ?> items\n";
    assert_eq!(layout(text, 40), text);
    // A region on lines of its own wraps.
    let text =
        "<p>\n<?php echo format_money($order->total(), $order->currency(), $locale); ?>\n</p>\n";
    assert_ne!(layout(text, 40), text);
}

#[test]
fn a_heredoc_and_a_nowdoc_stay_whole() {
    let heredoc =
        "<<<EOT\n        Dear {$user->name},\n          your order $orderId is ready\n        EOT";
    let nowdoc = "<<<'SQL'\n    SELECT * FROM users WHERE id = :id\n    SQL";
    let text = format!(
        "<?php\nfunction letter($user, $orderId)\n{{\n    return sprintf({heredoc}, $recipientName, $senderName, $signature);\n}}\n$query = {nowdoc};\n"
    );
    for width in [20, 40, 62, 128] {
        let laid_out = layout(&text, width);
        assert!(laid_out.contains(heredoc), "{width}:\n{laid_out}");
        assert!(laid_out.contains(nowdoc), "{width}:\n{laid_out}");
    }
    // An edit to the indentation of the closing marker shows, and keeps every line.
    let new = text.replace("        EOT", "          EOT");
    let result = compare(&text, &new, 40);
    assert_eq!(result.as_written, None);
    assert!(!result.formatting_only);
    assert!(!marked(&result).is_empty());
    origins_hold(&result, &text, &new);
    // So does an edit inside a nowdoc.
    let new = text.replace("WHERE id", "WHERE  id");
    let result = compare(&text, &new, 40);
    assert!(!result.formatting_only);
    assert!(!marked(&result).is_empty());
}

#[test]
fn halt_compiler_shows_the_file_as_written() {
    let text = "<?php\necho load(__FILE__);\n__halt_compiler();\nfoo(1, 2)\n";
    let result = lay_out(text, Language::Php, 40);
    let why = result.as_written.expect("data after it");
    assert_eq!(why.problem, Problem::Unchecked);
    assert_eq!(why.from_line, Some(3));
}

#[test]
fn a_syntax_error_names_the_side_and_line() {
    let old = "<?php\nfunction f()\n{\n    call($a, $b);\n}\n";
    let new = "<?php\nfunction f()\n{\n    call($a, $b;\n}\n";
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
    assert_eq!(texts(&result, false), new.lines().collect::<Vec<_>>());
    let swapped = compare(new, old, 40);
    assert_eq!(swapped.as_written.unwrap().side, TextSide::Old);
}

#[test]
fn a_spacing_only_edit_is_formatting_only() {
    let old = "<?php\nfunction f($a,$b)\n{\n    return $a+$b;\n}\n";
    let new = "<?php\nfunction f(\n  $a,\n  $b\n) {\n  return $a + $b;\n}\n";
    for width in [40, 128] {
        let result = compare(old, new, width);
        assert!(result.formatting_only, "{width}");
        assert!(marked(&result).is_empty());
    }
}

#[test]
fn a_template_edit_and_a_code_edit_both_show() {
    let old = "<?php if ($a): ?>\n<b>x</b>\n<?php endif; ?>\n<?php\n$w = 1;\n";
    let new = "<?php if ($a): ?>\n<b>x</b>\n\n<?php endif; ?>\n<?php\n$w = 2;\n";
    for width in [40, 128] {
        let result = compare(old, new, width);
        assert!(!result.formatting_only);
        let marks = marked(&result);
        assert!(marks.iter().any(|(text, ..)| text == "2"), "{marks:?}");
        assert!(
            marks.iter().any(|(text, ..)| text.contains("<?php")),
            "{marks:?}"
        );
        origins_hold(&result, old, new);
    }
}

#[test]
fn a_real_edit_beside_a_spacing_edit_does_not_fold() {
    let old = "<?php\nfunction f($a,$b)\n{\n    return $a+$b;\n}\n";
    let new = "<?php\nfunction f($a, $b)\n{\n    return $a-$b;\n}\n";
    let result = compare(old, new, 40);
    assert!(!result.formatting_only);
    let marks = marked(&result);
    assert!(marks.iter().all(|(text, ..)| text == "-" || text == "+"));
    assert_eq!(marks.len(), 2);
}

#[test]
fn a_moved_method_is_a_move() {
    let first = "    public function first($value)\n    {\n        $doubled = $value * 2;\n        return $doubled + $this->offset($value);\n    }\n";
    let second = "    public function second($name)\n    {\n        $greeting = 'Hello ' . $name;\n        return trim($greeting);\n    }\n";
    let third =
        "    public function third()\n    {\n        echo 'third';\n        echo 'done';\n    }\n";
    let old = format!("<?php\n\nclass A\n{{\n{first}\n{second}\n{third}}}\n");
    let new = format!("<?php\n\nclass A\n{{\n{second}\n{third}\n{first}}}\n");
    let result = compare(&old, &new, 62);
    let moved: Vec<&str> = cells(&result, false)
        .iter()
        .filter(|c| c.moved.is_some())
        .map(|c| c.text.as_str())
        .collect();
    assert!(
        moved.contains(&"    public function first($value)"),
        "{moved:?}"
    );
}

#[test]
fn non_ascii_text_keeps_its_place() {
    let old = "<p>Grüße → 😀</p>\n<?php\n$naïve = \"→ 😀\"; send($naïve, $größe, $other);\n";
    let new = old.replace("other", "andere");
    for width in [20, 128] {
        let result = compare(old, &new, width);
        assert_eq!(result.as_written, None);
        let column = "$naïve = \"→ 😀\"; send($naïve, $größe, $"
            .encode_utf16()
            .count();
        assert_eq!(
            marked(&result),
            [
                ("other".to_string(), Mark::Removed, 3, column),
                ("andere".to_string(), Mark::Added, 3, column)
            ],
            "{width}"
        );
        origins_hold(&result, old, &new);
    }
}

#[test]
fn an_added_and_a_deleted_file() {
    let text = "<?php\n\nfunction main()\n{\n    echo 'hi';\n}\n";
    let added = compare("", text, 40);
    assert!(cells(&added, true).is_empty());
    assert_eq!(texts(&added, false).len(), 6);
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
    let plugin = Language::Php.plugin().unwrap();
    let source = plugin
        .read("<?php\n/** doc */\n$s = \"a {$b} d\";\n$c = 'x'; // end\n$d = `ls -l`; # hash\n");
    let words: Vec<&str> = (0..source.tokens.len())
        .map(|i| source.token_text(i))
        .collect();
    for word in [
        "/** doc */",
        "\"a {$b} d\"",
        "'x'",
        "// end",
        "`ls -l`",
        "# hash",
    ] {
        assert!(words.contains(&word), "{word} in {words:?}");
    }
}
