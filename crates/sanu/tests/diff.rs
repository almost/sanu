//! What a reader of a diff sees: which parts have a mark, which lines share a row,
//! and which original lines they name. A change without a mark would go unnoticed.

use sanu::diff::{Diff, Given, Options, Pair, Present, TextSide, diff};
use sanu::language::{Language, Problem};
use sanu::marks::Mark;
use sanu::matcher::{GaveUp, Limits, Match, MatchedBy, Matches};
use sanu::moves::Move;
use sanu::rows::{Cell, Row};
use sanu::source::Source;

const PYTHON: Option<Language> = Some(Language::Python);
const TYPESCRIPT: Option<Language> = Some(Language::TypeScript);
const TSX: Option<Language> = Some(Language::Tsx);

/// Each row, with its old and new original lines, and `[ ]` round the marks. A row
/// where nothing changed has its text once.
fn show(diff: &Diff) -> Vec<String> {
    let rows = diff.rows.iter().map(|row| match (&row.old, &row.new) {
        (Some(old), Some(new)) if old.text == new.text && !old.changed && !new.changed => {
            format!("  {} {} {}", numbers(old), numbers(new), old.text)
        }
        (Some(old), Some(new)) => format!(
            "~ {} {} {} => {}",
            numbers(old),
            numbers(new),
            with_marks(old),
            with_marks(new)
        ),
        (Some(old), None) => format!("- {} {}", numbers(old), with_marks(old)),
        (None, Some(new)) => format!("+ {} {}", numbers(new), with_marks(new)),
        (None, None) => "an empty row".to_string(),
    });
    rows.map(|row| row.trim_end().to_string()).collect()
}

fn numbers(cell: &Cell) -> String {
    match cell.lines {
        Some(lines) if lines.first == lines.last => lines.first.to_string(),
        Some(lines) => format!("{}-{}", lines.first, lines.last),
        None => "_".to_string(),
    }
}

fn with_marks(cell: &Cell) -> String {
    let mut text = cell.text.clone();
    for token in cell.tokens.iter().rev() {
        if token.mark != Mark::Unchanged {
            text.insert(token.range.end, ']');
            text.insert(token.range.start, '[');
        }
    }
    // Tokens next to each other read as one.
    text.replace("][", "").replace("] [", " ")
}

/// Every marked part of one side, in order.
fn marked(diff: &Diff, side: TextSide) -> Vec<String> {
    let cells = diff.rows.iter().filter_map(|row| match side {
        TextSide::Old => row.old.as_ref(),
        TextSide::New => row.new.as_ref(),
    });
    let mut found = vec![];
    for cell in cells {
        let tokens = cell.tokens.iter();
        let tokens = tokens.filter(|token| token.mark != Mark::Unchanged);
        found.extend(tokens.map(|token| cell.text[token.range.clone()].to_string()));
    }
    found
}

#[track_caller]
fn assert_rows(diff: &Diff, expected: &[&str]) {
    assert_eq!(show(diff), expected);
}

/// The marked parts of both sides, at every width that a page has and the widest.
/// They must be in the code and not come from the safety net.
#[track_caller]
fn assert_marks(language: Option<Language>, old: &str, new: &str, gone: &[&str], added: &[&str]) {
    let pair = Pair::new(old, new, language, Options::default());
    for width in [40, 62, 128, 320] {
        let diff = pair.at(width);
        assert!(!diff.formatting_only && !diff.used_safety_net);
        assert_eq!(marked(&diff, TextSide::Old), gone, "old at {width}");
        assert_eq!(marked(&diff, TextSide::New), added, "new at {width}");
    }
}

#[track_caller]
fn assert_formatting_only(language: Option<Language>, old: &str, new: &str) {
    for width in [40, 128] {
        let diff = diff(old, new, language, width);
        assert!(diff.formatting_only, "{old:?} and {new:?} at {width}");
        assert_eq!(diff.matched_by, None);
        assert!(diff.rows.iter().all(|row| match (&row.old, &row.new) {
            (Some(old), Some(new)) => old.text == new.text && !old.changed && !new.changed,
            // One side can have a blank line more.
            (old, new) => old.iter().chain(new).all(|cell| cell.text.is_empty()),
        }));
        assert!(!diff.rows.is_empty(), "a reader can ask to see it anyway");
    }
}

#[test]
fn reformatted_code_is_formatting_only() {
    assert_formatting_only(
        PYTHON,
        "x = f(first, second)\ny = 'a'\n",
        "x = f(\n    first,\n    second,\n)\n\n\ny = \"a\"\n",
    );
    assert_formatting_only(
        TYPESCRIPT,
        "const x = f(first, second)\nconst y = 'a'\n",
        "const x = f(\n  first,\n  second,\n);\n\nconst y = \"a\";\n",
    );
    assert_formatting_only(
        TSX,
        "const x = <b id='a'>one two{' '}<i/></b>;\n",
        "const x = (\n  <b id=\"a\">\n    one\n    two <i />\n  </b>\n);\n",
    );
}

#[test]
fn ruff_spellings_keep_original_lines_and_only_mark_real_edits() {
    let old = "count = 1.; label = u'\\xAF'\n";
    let new = "count = 1.0\nlabel = \"\\xaf\"\n";
    assert_formatting_only(PYTHON, old, new);
    assert_rows(
        &diff(old, new, PYTHON, 40),
        &["  1 1 count = 1.0", "  1 2 label = \"\\xaf\""],
    );
    let edited = "count = 2.0\nlabel = \"\\xaf\"\n";
    assert_marks(PYTHON, old, edited, &["1.0"], &["2.0"]);
}

#[test]
fn the_mark_for_the_byte_order_is_not_code() {
    for language in [PYTHON, TYPESCRIPT] {
        assert_formatting_only(language, "x = 1\n", "\u{feff}x = 1\n");
    }
}

#[test]
fn strings_that_join_at_one_width_only_still_pair_up() {
    // The quotes have a backslash in one layout and not in another, and what follows
    // has more bytes than letters.
    assert_marks(
        PYTHON,
        "x = \"🎉\" f\"{word:>{width}} 🎉\" 'it\"s é 🎉🎉'\n",
        "x = \"🎉\" f\"{another_longer_word:>{width}} 🎉\" 'it\"s é 🎉🎉'\n",
        &["word"],
        &["another_longer_word"],
    );
}

#[test]
fn a_blank_line_inside_a_string_is_a_change() {
    let old = "x = \"\"\"\na\nb\n\"\"\"\n";
    let new = "x = \"\"\"\na\n\nb\n\"\"\"\n";
    let diff = diff(old, new, PYTHON, 62);
    assert!(!diff.formatting_only && !diff.used_safety_net);
    let changed = diff.rows.iter().filter_map(|row| row.new.as_ref());
    let changed: Vec<usize> = changed
        .filter(|cell| cell.changed)
        .map(|cell| cell.lines.unwrap().first)
        .collect();
    assert_eq!(changed, [3]);
}

#[test]
fn a_one_word_change_marks_only_that_word() {
    let old = "result = compute(first, second)\n";
    let new = "result = compute(first, another_long_name)\n";
    let diff = diff(old, new, PYTHON, 40);
    assert_eq!(marked(&diff, TextSide::Old), ["second"]);
    assert_eq!(marked(&diff, TextSide::New), ["another_long_name"]);
}

#[test]
fn a_comma_that_makes_a_tuple_is_a_change() {
    assert_marks(PYTHON, "x = (1)\n", "x = (1,)\n", &[], &["(", ",", ")"]);
}

#[test]
fn a_line_that_leaves_an_if_is_a_change() {
    let old = "if a:\n    b()\n    c()\n";
    let new = "if a:\n    b()\nc()\n";
    assert_rows(
        &diff(old, new, PYTHON, 62),
        &["  1 1 if a:", "  2 2     b()", "~ 3 3     [c()] => [c()]"],
    );
    // The same for a clause, and for a compound statement without its body.
    let old = "for a in b:\n    if a:\n        c()\n    else:\n        d()\n";
    let new = "for a in b:\n    if a:\n        c()\nelse:\n    d()\n";
    // An `else` that is now shallower has a depth mark, which says it instead.
    let marks = diff(old, new, PYTHON, 62);
    assert_eq!(marked(&marks, TextSide::New), Vec::<&str>::new());
    let shallower = marks.rows.iter().filter_map(|row| row.new.as_ref());
    let shallower = shallower.filter(|cell| cell.indent_change == Some(-1));
    let shallower: Vec<&str> = shallower.map(|cell| cell.text.as_str()).collect();
    assert_eq!(shallower, ["else:", "    d()"]);
    let old = "if a:\n    b()\n    with c:\n        d()\n";
    let new = "if a:\n    b()\nwith c:\n    d()\n";
    let marks = diff(old, new, PYTHON, 62);
    assert_eq!(marked(&marks, TextSide::New), Vec::<&str>::new());
    let shallower = marks.rows.iter().filter_map(|row| row.new.as_ref());
    let shallower = shallower.filter(|cell| cell.indent_change == Some(-1));
    let shallower: Vec<&str> = shallower.map(|cell| cell.text.as_str()).collect();
    assert_eq!(shallower, ["with c:", "    d()"]);
}

#[test]
fn code_put_in_a_new_if_marks_only_the_if() {
    let old = "def f():\n    a()\n    b()\n";
    let new = "def f():\n    if c:\n        a()\n        b()\n";
    assert_rows(
        &diff(old, new, PYTHON, 62),
        &[
            "  1 1 def f():",
            "+ 2     [if c:]",
            "~ 2 3     a() =>         a()",
            "~ 3 4     b() =>         b()",
        ],
    );
}

#[test]
fn a_function_cut_in_two_marks_only_the_new_def() {
    let old = "def f():\n    a()\n    # why\n    b()\n";
    let new = "def f():\n    a()\n\n\ndef g():\n    # why\n    b()\n";
    let diff = diff(old, new, PYTHON, 62);
    assert!(marked(&diff, TextSide::Old).is_empty());
    assert_eq!(marked(&diff, TextSide::New).concat(), "defg():");
}

#[test]
fn a_comment_that_moves_is_a_change() {
    // Out of an `if`, to a line of its own, and past a statement.
    let comment = ["# why"];
    let old = "if a:\n    b()\n    # why\nc()\n";
    assert_marks(
        PYTHON,
        old,
        "if a:\n    b()\n# why\nc()\n",
        &comment,
        &comment,
    );
    let old = "a()  # why\nb()\n";
    assert_marks(PYTHON, old, "a()\n# why\nb()\n", &comment, &comment);
    let old = "# why\naaa()\nbbb()\n";
    assert_marks(PYTHON, old, "aaa()\n# why\nbbb()\n", &comment, &comment);
}

#[test]
fn a_space_in_jsx_is_a_change() {
    // On the word beside it.
    let (old, new) = ("x = <b><i>a</i> b</b>;\n", "x = <b><i>a</i>b</b>;\n");
    assert_marks(TSX, old, new, &["b"], &["b"]);
    assert_marks(TSX, new, old, &["b"], &["b"]);
    // On the tag when no word is there.
    let (old, new) = ("x = <b><i /> <u /></b>;\n", "x = <b><i /><u /></b>;\n");
    assert_marks(TSX, old, new, &["<", "u"], &["<", "u"]);

    // On the `{" "}` where the layout has one.
    let words = "some words that fill up the line";
    let old = format!("x = <b>{words} <i>a</i></b>;\n");
    let new = format!("x = <b>{words}<i>a</i></b>;\n");
    let narrow = diff(&old, &new, TSX, 40);
    assert_eq!(marked(&narrow, TextSide::Old), ["{\" \"}"]);
    assert!(!narrow.used_safety_net);

    // One that only the layout wrote out is none.
    let new = format!("x = <b>{words} <i>c</i></b>;\n");
    let narrow = diff(&old, &new, TSX, 40);
    assert_eq!(marked(&narrow, TextSide::Old), ["a"]);
    assert_eq!(marked(&narrow, TextSide::New), ["c"]);
}

#[test]
fn a_comma_goes_with_the_entry_before_it() {
    // Once each entry has a line, `second,` is the same line as before.
    let old = "result = call(first_thing, second_thing)\n";
    let new = "result = call(first_thing, second_thing, third)\n";
    assert_rows(
        &diff(old, new, PYTHON, 24),
        &[
            "  1 1 result = call(",
            "  1 1     first_thing,",
            "  1 1     second_thing,",
            "+ 1     [third,]",
            "  1 1 )",
        ],
    );
    let old = "type A = { first: string; second: string };\n";
    let new = "type A = { first: string; second: string; third: string };\n";
    assert_rows(
        &diff(old, new, TYPESCRIPT, 24),
        &[
            "  1 1 type A = {",
            "  1 1   first: string;",
            "  1 1   second: string;",
            "+ 1   [third: string;]",
            "  1 1 };",
        ],
    );
}

#[test]
fn brackets_that_only_hold_the_lines_have_no_mark() {
    let old = "x = first_name + second\n";
    let new = "x = first_name + second + third_name\n";
    assert_rows(
        &diff(old, new, PYTHON, 24),
        &[
            "  1 1 x = (",
            "  1 1     first_name",
            "  1 1     + second",
            "+ 1     [+ third_name]",
            "  1 1 )",
        ],
    );
}

#[test]
fn brackets_that_a_comment_holds_open_have_no_mark() {
    // The comment keeps the old side on several lines at every width.
    assert_marks(
        PYTHON,
        "if (\n    first  # why\n    and second\n):\n    pass\n",
        "if first and second:\n    pass\n",
        &["# why"],
        &[],
    );
    assert_marks(
        PYTHON,
        "from a import (\n    b,  # why\n    c,\n)\n",
        "from a import b, c\n",
        &["# why"],
        &[],
    );
    assert_marks(
        PYTHON,
        "assert (\n    first  # why\n    and second\n)\nx = 1\n",
        "assert first and second\nx = 1\n",
        &["# why"],
        &[],
    );
    // This one is always true.
    assert_marks(
        PYTHON,
        "assert (\n    first,  # why\n    second,\n)\nx = 1\n",
        "assert first, second\nx = 1\n",
        &["(", "# why", ")"],
        &[],
    );
}

#[test]
fn brackets_that_make_a_tuple_keep_their_mark_on_lines_of_their_own() {
    let diff = diff("f(first_name)\n", "f((first_name, 2, 3))\n", PYTHON, 20);
    assert_rows(
        &diff,
        &[
            "  1 1 f(",
            "+ 1     [(]",
            "~ 1 1     first_name =>         first_name[,]",
            "+ 1         [2,]",
            "+ 1         [3,]",
            "+ 1     [)]",
            "  1 1 )",
        ],
    );
}

#[test]
fn each_line_names_its_original_lines() {
    // One line became several, and several became one.
    let old = "a = 1\nresult = compute(first_value, second_value, third)\n";
    let new = "a = 1\nb = 2\nresult = compute(\n    first_value, second_value, third\n)\nc = (\n    3\n)\n";
    assert_rows(
        &diff(old, new, PYTHON, 40),
        &[
            "  1 1 a = 1",
            "+ 2 [b = 2]",
            "  2 3 result = compute(",
            "  2 4     first_value, second_value, third",
            "  2 5 )",
            "+ 6-7 [c = 3]",
        ],
    );
}

#[test]
fn marks_are_the_same_at_every_width() {
    let old = "def f(a, b):\n    return call(a, \"some words here\", [b, 1, 2], key=value)\n";
    let new = "def f(a, b):\n    return call(a, \"other words here\", [b, 1, 3], key=other)\n";
    assert_marks(
        PYTHON,
        old,
        new,
        &["some", "2", "value"],
        &["other", "3", "other"],
    );
    let old = "const a = <Card title=\"One\" onClick={() => open(first, second)}>Some text here</Card>;\n";
    let new = "const a = <Card title=\"Two\" onClick={() => open(first, third)}>Some more text here</Card>;\n";
    assert_marks(
        TSX,
        old,
        new,
        &["\"One\"", "second"],
        &["\"Two\"", "third", "more"],
    );

    // A fresh match at the width gives the same here.
    let options = Options {
        match_each_width: true,
        ..Options::default()
    };
    let fresh = Pair::new(old, new, TSX, options).at(40);
    assert_eq!(marked(&fresh, TextSide::New), ["\"Two\"", "third", "more"]);
}

#[test]
fn a_file_past_the_limit_still_has_marked_tokens() {
    let limits = Limits {
        steps: 1,
        ..Limits::default()
    };
    let options = Options {
        limits,
        ..Options::default()
    };
    let (old, new) = ("a = 1\nb = f(2)\n", "a = 1\nb = f(3)\n");
    let diff = Pair::new(old, new, PYTHON, options).at(62);
    let by = Some(MatchedBy::PlainTokens(GaveUp::TooManySteps));
    assert_eq!(diff.matched_by, by);
    assert_rows(&diff, &["  1 1 a = 1", "~ 2 2 b = f([2]) => b = f([3])"]);
}

#[test]
fn a_new_or_deleted_file_is_all_one_side() {
    for language in [PYTHON, TYPESCRIPT, TSX, None] {
        let new = diff("", "f(a, b)\n\ng()\n", language, 62);
        assert!(new.rows.iter().all(|row| row.old.is_none()));
        let marks = marked(&new, TextSide::New).concat().replace(';', "");
        assert_eq!(marks.replace(' ', ""), "f(a,b)g()", "{language:?}");
        let gone = diff("f(a, b)\n\ng()\n", "", language, 62);
        assert!(gone.rows.iter().all(|row| row.new.is_none()));
    }
    assert!(diff("", "", PYTHON, 62).rows.is_empty());
}

#[test]
fn an_empty_file_that_is_there_is_a_missing_one_but_for_json() {
    let there = Options {
        present: Present {
            old: Some(true),
            new: Some(true),
        },
        ..Options::default()
    };
    for language in [PYTHON, TYPESCRIPT, TSX, None] {
        for (old, new) in [("", "f(a, b)\n"), ("f(a, b)\n", ""), ("", "")] {
            let missing = Pair::new(old, new, language, Options::default()).at(40);
            let present = Pair::new(old, new, language, there).at(40);
            assert_eq!(
                format!("{missing:?}"),
                format!("{present:?}"),
                "{language:?}"
            );
        }
    }
    let json = Pair::new("", "[1]", Some(Language::Json), there).at(40);
    assert_eq!(json.as_written.unwrap().side, TextSide::Old);
}

#[test]
fn a_file_without_a_plug_in_shows_every_space() {
    let old = "jobs:\n  test:\n    run: make all\n";
    let new = "jobs:\n  test:\n  run: make   all\n";
    let changed = diff(old, new, None, 40);
    assert_eq!(
        changed.as_written.as_ref().unwrap().reason.problem,
        Problem::NoPlugin
    );
    assert_eq!(changed.matched_by, Some(MatchedBy::Words));
    assert_rows(
        &changed,
        &[
            "  1 1 jobs:",
            "  2 2   test:",
            "~ 3 3 [    ]run: make[ ]all => [  ]run: make[   ]all",
        ],
    );
    // A blank line can start a paragraph in Markdown.
    let blank = diff("one\ntwo\n", "one\n\ntwo\n", None, 40);
    let is_changed: Vec<bool> = blank
        .rows
        .iter()
        .map(|row| row.new.as_ref().is_some_and(|cell| cell.changed))
        .collect();
    assert_eq!(is_changed, [false, true, false]);
    assert!(diff("a\r\nb\r\n", "a\nb\n", None, 40).formatting_only);
}

#[test]
fn a_syntax_error_on_one_side_shows_both_as_written() {
    let old = "x = f( a )\ny = 'b'\n";
    let new = "x = f( a )\ny = 'b' c\n";
    let changed = diff(old, new, PYTHON, 62);
    let why = changed.as_written.as_ref().unwrap();
    assert_eq!(
        (why.side, why.reason.problem),
        (TextSide::New, Problem::Syntax)
    );
    assert_eq!(why.reason.from_line, Some(2));
    assert_rows(
        &changed,
        &["  1 1 x = f( a )", "~ 2 2 y = 'b' => y = 'b' [c]"],
    );
}

/// Nothing here has a token of its own, so the first difference stands for it.
#[test]
fn the_safety_net_shows_a_change_that_nothing_else_does() {
    let old = "x = f( a )\ny = b c\n";
    let new = "x = f(a )\ny = b c\n";
    let changed = diff(old, new, PYTHON, 62);
    assert!(changed.used_safety_net && !changed.formatting_only);
    assert_eq!(marked(&changed, TextSide::New), ["a"]);
}

/// Without this, a comparison with another matcher would show our own answer, or lose the rows of
/// code that only has something new round it.
#[test]
fn a_match_from_another_program_decides_the_marks() {
    let old = "first(value)\nsecond(value)\n";
    let new = "second(value)\nfirst(check(value))\n";
    let give = |old: &Source, new: &Source| {
        assert_eq!((old.tokens.len(), new.tokens.len()), (8, 11));
        let mut matches = Matches {
            old: vec![Match::Changed; 8],
            new: vec![Match::Changed; 11],
        };
        let first = [(0, 4), (1, 5), (2, 8), (3, 10)];
        let second = [(4, 0), (5, 1), (6, 2), (7, 3)];
        for (a, b) in first.into_iter().chain(second) {
            matches.old[a] = Match::Same(b);
            matches.new[b] = Match::Same(a);
        }
        let one = |old, new| vec![Move { old, new }];
        Given {
            matches,
            moves: one(4..8, 0..4),
            moved_in_place: one(2..3, 8..9),
        }
    };
    let pair = Pair::with_match(old, new, PYTHON, Options::default(), &give);
    for width in [40, 320] {
        let diff = pair.at(width);
        assert_eq!(
            show(&diff),
            [
                "+ 1 [second(value)]",
                "~ 1 2 first([value]) => first([check(value)])",
                "- 2 [second(value)]",
            ]
        );
        let moved = |row: &Row| row.old.as_ref().or(row.new.as_ref())?.moved;
        let moved = diff.rows.iter().map(|row| moved(row).map(|it| it.first));
        assert_eq!(moved.collect::<Vec<_>>(), [Some(2), None, Some(1)]);
    }
}
