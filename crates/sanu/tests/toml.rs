use sanu::diff::{Diff, OldBreaks, TextSide, diff};
use sanu::language::{Language, Problem};
use sanu::layout::{lay_out, lay_out_as};
use sanu::marks::Mark;
use sanu::matcher::MatchedBy;

fn compare(old: &str, new: &str, width: u16) -> Diff {
    diff(old, new, Some(Language::Toml), width)
}

fn layout(input: &str, width: u16) -> String {
    let result = lay_out(input, Language::Toml, width);
    assert_eq!(result.as_written, None);
    result.source.text
}

#[test]
fn grammar_tokens_and_marks() {
    let plugin = Language::Toml.plugin().unwrap();
    let input = "tool.'lint'.n=1979-05-27T07:32:00Z # keep\n";
    let source = plugin.read(input);
    let words: Vec<_> = (0..source.tokens.len())
        .map(|i| source.token_text(i))
        .collect();
    assert_eq!(
        words,
        [
            "tool",
            ".",
            "'lint'",
            ".",
            "n",
            "=",
            "1979-05-27T07:32:00Z",
            "# keep"
        ]
    );
    let result = compare(
        "tool.ruff.line-length = 88\n",
        "tool.lint.line-length = 88\n",
        40,
    );
    assert_eq!(result.matched_by, Some(MatchedBy::Difftastic));
    for (old, expected) in [(true, "ruff"), (false, "lint")] {
        let mut changed = String::new();
        for row in &result.rows {
            let cell = if old { &row.old } else { &row.new };
            if let Some(cell) = cell {
                for token in &cell.tokens {
                    if token.mark != Mark::Unchanged {
                        changed.push_str(&cell.text[token.range.clone()]);
                    }
                }
            }
        }
        assert_eq!(changed, expected);
    }
}

#[test]
fn arrays_break_outermost_first() {
    let input = "v=[[1111,2222],[3333,4444]]\n";
    assert_eq!(
        layout(input, 20),
        "v = [\n    [1111, 2222],\n    [3333, 4444],\n]\n"
    );
    assert!(layout(input, 12).contains("    [\n        1111,\n"));
    let table = "v = { key = [1111,2222,3333], other = 2 }\n";
    assert_eq!(
        layout(table, 20),
        "v = { key = [\n    1111,\n    2222,\n    3333,\n], other = 2 }\n"
    );
}

#[test]
fn comments_keep_their_place() {
    let input = "v = [1,  # one\n# between\n2, # two\n]\n";
    for width in [40, 62, 128] {
        assert_eq!(
            layout(input, width),
            "v = [\n    1,  # one\n    # between\n    2, # two\n]\n"
        );
    }
    assert_eq!(
        layout("v = [1 # final\n]\n", 40),
        "v = [\n    1, # final\n]\n"
    );
    let plugin = Language::Toml.plugin().unwrap();
    assert!(lay_out_as(input, "v = [1,\n# one\n# between\n2, # two\n]\n", plugin).is_err());
}

#[test]
fn only_layout_changes_are_hidden() {
    assert!(compare("a=1\nb=[1,\n2,]\n", "a = 1\nb = [1, 2]\n", 40).formatting_only);
    for (a, b) in [
        ("a=1\nb=2", "b=2\na=1"),
        ("[a]\nx=1\n[b]\ny=2", "[b]\ny=2\n[a]\nx=1"),
        ("a=1", "'a'=1"),
        ("a='one'", "a=\"one\""),
        ("a=1_000", "a=1000"),
        ("a=1 # old", "a=1 # new"),
        ("a=1 # keep", "a=1\n# keep"),
    ] {
        let result = compare(a, b, 40);
        assert!(!result.formatting_only, "{a}");
        assert!(
            result
                .rows
                .iter()
                .any(|r| r.old.as_ref().is_some_and(|c| c.changed)
                    || r.new.as_ref().is_some_and(|c| c.changed))
        );
    }
}

#[test]
fn array_breaks_follow_the_new_side() {
    let result = compare(
        "p = ['aa', 'bb']\n",
        "p = ['aa', 'much longer string than before']\n",
        25,
    );
    assert_eq!(result.old_breaks, OldBreaks::Copied);
    let old = result
        .rows
        .iter()
        .filter_map(|r| r.old.as_ref())
        .map(|c| c.text.as_str())
        .collect::<Vec<_>>();
    assert_eq!(old, ["p = [", "    'aa',", "    'bb',", "]"]);
}

#[test]
fn multiline_string_lines_and_bytes() {
    let input = "x = '''start  \n  \n\nend '''\ny = 2\n";
    for width in [40, 62, 128] {
        assert_eq!(layout(input, width), input);
        let result = compare("", input, width);
        let rows: Vec<_> = result.rows.iter().filter_map(|r| r.new.as_ref()).collect();
        assert_eq!(
            rows.iter().map(|c| c.text.as_str()).collect::<Vec<_>>(),
            input.lines().collect::<Vec<_>>()
        );
        for (i, cell) in rows.iter().enumerate() {
            let origin = cell.lines.unwrap();
            assert_eq!((origin.first, origin.last), (i + 1, i + 1));
        }
    }
}

#[test]
fn invalid_sides_keep_marks_and_reason() {
    let result = compare("v = [1, 2]\n", "v = [1, oops\n", 40);
    let refusal = result.as_written.unwrap();
    assert_eq!(refusal.side, TextSide::New);
    assert_eq!(refusal.reason.problem, Problem::Syntax);
    for (cells, mark, changed) in [
        (
            result
                .rows
                .iter()
                .filter_map(|row| row.new.as_ref())
                .collect::<Vec<_>>(),
            Mark::Added,
            "oops",
        ),
        (
            result
                .rows
                .iter()
                .filter_map(|row| row.old.as_ref())
                .collect(),
            Mark::Removed,
            "2",
        ),
    ] {
        assert!(cells.iter().any(|cell| {
            cell.tokens
                .iter()
                .any(|token| token.mark == mark && &cell.text[token.range.clone()] == changed)
        }));
    }
    let old_invalid = compare("v = [1, oops\n", "v = [1, 2]\n", 40);
    assert_eq!(old_invalid.as_written.unwrap().side, TextSide::Old);
    let neither = compare("v = [1, bad\n", "v = [1, oops\n", 40);
    assert!(matches!(
        neither.matched_by,
        Some(MatchedBy::PlainTokens(_))
    ));
}

#[test]
fn table_moves_have_line_origins() {
    let a = "[tool.ruff]\nline-length=90\npreview=true\ntarget-version='py311'\n";
    let b = "[tool.pytest]\noptions='testing'\ncollect=true\nmarkers=['sample']\n";
    let result = compare(&format!("{a}{b}"), &format!("{b}{a}"), 62);
    assert!(
        result
            .rows
            .iter()
            .filter_map(|r| r.new.as_ref())
            .any(|c| c.moved.is_some())
    );
}

#[test]
fn keeps_crlf_inside_strings() {
    let input = "v = \"\"\"start\r\n  \r\n\r\nend\"\"\"\r\n";
    for width in [40, 62, 128] {
        assert_eq!(layout(input, width), input);
    }
}

#[test]
fn rejects_layouts_that_change_tokens() {
    let plugin = Language::Toml.plugin().unwrap();
    for invalid in ["x = { a = 1, }", "x = { a = 1,\n b = 2 }"] {
        assert_eq!(
            lay_out(invalid, Language::Toml, 40)
                .as_written
                .unwrap()
                .problem,
            Problem::Syntax
        );
    }
    for (original, layout) in [
        ("a = [1, 2]", "a = [1 2]"),
        ("a = 1_000", "a = 1000"),
        ("a = 'abc'", "a = \"abc\""),
        ("a = { x = 1 }", "a = { x = 1, }"),
        ("a = 1 # before", "a = 1 # after"),
    ] {
        assert!(lay_out_as(original, layout, plugin).is_err(), "{layout}");
    }
}

#[test]
fn version_inside_an_inline_table_marks_one_value() {
    let old = "package = { version = '1.4', extras = ['alpha', 'beta'] }\n";
    let result = compare(old, &old.replace("1.4", "1.5"), 40);
    assert!(result.as_written.is_none());
    let mut changed = String::new();
    for cell in result.rows.iter().filter_map(|r| r.new.as_ref()) {
        for token in &cell.tokens {
            if token.mark == Mark::Added {
                changed.push_str(&cell.text[token.range.clone()]);
            }
        }
    }
    assert_eq!(changed, "'1.5'");
}

#[test]
fn respacing_at_the_widest_layout_is_formatting_only() {
    let long = "a".repeat(304);
    let old = format!("settings = [{{ x = '{long}' }}]\n");
    let new = format!("settings = [{{x='{long}'}}]\n");
    assert!(compare(&old, &new, 40).formatting_only);
}

#[test]
fn deeply_nested_input_can_still_be_shown() {
    let input = format!("v = {}1{}\n", "[".repeat(1200), "]".repeat(1200));
    let layout = lay_out(&input, Language::Toml, 40);
    assert_eq!(layout.source.text, input);
    assert_eq!(layout.as_written.unwrap().problem, Problem::Formatter);
}

#[test]
fn runs_of_three_keys_and_array_entries_move() {
    for (first, second) in [
        ("a=1\nb=2\nc=3\n", "d=4\ne=5\nf=6\n"),
        (
            "[[tool]]\nname='ruff'\nstrict=true\n",
            "[[tool]]\nname='pytest'\nquiet=true\n",
        ),
    ] {
        let result = compare(&format!("{first}{second}"), &format!("{second}{first}"), 62);
        assert!(
            result
                .rows
                .iter()
                .filter_map(|r| r.new.as_ref())
                .any(|c| c.moved.is_some()),
            "{first}"
        );
    }
}
