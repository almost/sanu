//! What the Python formatter may change, what it may not, and the original lines
//! of what it made. A change let through here would be missing from a diff.

use sanu::diff::{Options, Pair};
use sanu::language::{Language, Plugin, Problem, Refusal};
use sanu::layout::{Layout, Lines, lay_out, lay_out_indented};
use sanu::source::{BlockKind, Kind, Source};
use sanu::walk::walk;

fn python() -> &'static dyn Plugin {
    Language::Python.plugin().unwrap()
}

/// The texts of the two ends of each piece, for those that are not the same.
fn changed_pieces(from: &str, to: &str) -> Result<Vec<(String, String)>, Refusal> {
    let (from, to) = (python().read(from), python().read(to));
    let pieces = walk(python(), &from, &to)?;
    let texts = pieces.into_iter().map(|piece| {
        (
            from.text[piece.from].to_string(),
            to.text[piece.to].to_string(),
        )
    });
    Ok(texts.filter(|(x, y)| x != y).collect())
}

#[track_caller]
fn assert_allowed(from: &str, to: &str) {
    for (from, to) in [(from, to), (to, from)] {
        if let Err(refusal) = changed_pieces(from, to) {
            panic!("{from:?} to {to:?}: {refusal}");
        }
    }
}

/// Refused both ways round, as the wide text can be on either side.
#[track_caller]
fn assert_refused(problem: Problem, from: &str, to: &str) {
    for (from, to) in [(from, to), (to, from)] {
        match changed_pieces(from, to) {
            Ok(_) => panic!("{from:?} to {to:?} was allowed"),
            Err(refusal) => assert_eq!(refusal.problem, problem, "{from:?} to {to:?}"),
        }
    }
}

#[track_caller]
fn formatted(text: &str, width: u16) -> Layout {
    let layout = lay_out(text, Language::Python, width);
    assert_eq!(layout.as_written, None);
    layout
}

fn lines(first: usize, last: usize) -> Option<Lines> {
    Some(Lines { first, last })
}

#[test]
fn layout_changes_are_allowed() {
    // Spacing, line breaks and blank lines.
    assert_allowed("x=f(a,b)\ny=1\n", "x = f(\n    a,\n    b\n)\n\n\ny = 1\n");
    assert_allowed("if x: y()\n", "if x:\n\n    y()\n");
    // A comma at the end.
    assert_allowed("f(a, b)\n", "f(a, b,)\n");
    assert_allowed("x = [f(a), (b, c)]\n", "x = [f(a,), (b, c,),]\n");
    // Brackets that group what is a group already.
    assert_allowed("return_ = a + b\n", "return_ = ((a) + b)\n");
    assert_allowed("x = a, b\n", "x = (a, b)\n");
    assert_allowed("from a import b\n", "from a import (b,)\n");
    assert_allowed("with a as b, c: pass\n", "with (a as b, c): pass\n");
    assert_allowed("del a, b\n", "del (a, b)\n");
}

#[test]
fn quotes_number_letters_and_comment_signs_may_change() {
    let changed = |from, to| changed_pieces(from, to).unwrap();
    let pair = |from: &str, to: &str| (from.to_string(), to.to_string());

    assert_eq!(
        changed("x = 'a'\n", "x = \"a\"\n"),
        [pair("'", "\""), pair("'", "\"")]
    );
    assert_eq!(
        changed("x = 'it\\'s'\n", "x = \"it's\"\n"),
        [pair("'", "\""), pair("\\'", "'"), pair("'", "\"")]
    );
    assert_eq!(
        changed("x = f'{a[\"k\"]}'\n", "x = f\"{a['k']}\"\n"),
        [
            pair("f'", "f\""),
            pair("\"", "'"),
            pair("\"", "'"),
            pair("'", "\"")
        ]
    );
    assert_eq!(
        changed("x = 0XFF + 1E5 + 2J\n", "x = 0xff + 1e5 + 2j\n"),
        [pair("0XFF", "0xff"), pair("1E5", "1e5"), pair("2J", "2j")]
    );
    assert_eq!(changed("#a\n", "# a\n"), [pair("#", "# ")]);
}

#[test]
fn ruff_can_split_statements_and_update_literal_spellings() {
    assert_allowed(
        "x = 1.; y = 2.E5; z = 3.J\n",
        "x = 1.0\ny = 2.0e5\nz = 3.0j\n",
    );
    assert_allowed("if x: a(); b()\n", "if x:\n    a()\n    b()\n");
    assert_allowed("x = 'a'; 'b'\n", "x = 'a'\n'b'\n");
    assert_allowed("s = u'a'\nt = U'b'\n", "s = \"a\"\nt = \"b\"\n");
    assert_allowed(
        r#"x = "\xA6\u00AF\U000000CF"; y = b'\xFF'; z = f'\xFF{y}'"#,
        r#"x = "\xa6\u00af\U000000cf"; y = b'\xff'; z = f'\xff{y}'"#,
    );
    assert_allowed(r#"u"\xFF""#, r#""\xff""#);
}

#[test]
fn ruff_spellings_still_keep_values_and_statement_bodies() {
    assert_refused(
        Problem::Meaning,
        "if x: a(); b()\n",
        "if x:\n    a()\nb()\n",
    );
    assert_refused(Problem::Code, "x = 1.\n", "x = 1.1\n");
    assert_refused(Problem::Code, "x = 1.\n", "x = 1\n");
    assert_refused(Problem::Code, "x = 1.e1\n", "x = 1.0e2\n");
    assert_refused(Problem::String, r#"x = u"a""#, r#"x = "b""#);
    assert_refused(Problem::String, r#"x = "\xAF""#, r#"x = "\xA0""#);
    assert_refused(Problem::String, r#"x = "\u00AF""#, r#"x = "\U000000af""#);
    assert_refused(Problem::String, r#"x = r"\xAF""#, r#"x = r"\xaf""#);
    assert_refused(Problem::String, r#"x = "\\xAF""#, r#"x = "\\xaf""#);
    assert_refused(Problem::String, r#"x = b"\u00AF""#, r#"x = b"\u00af""#);
}

#[test]
fn joined_strings_keep_a_piece_for_each_part() {
    let from = python().read("x = (\n    'ab'\n    'cd'\n    f'{e}{{'\n)\n");
    let to = python().read("x = f\"abcd{e}{{\"\n");
    let pieces = walk(python(), &from, &to).unwrap();
    let texts: Vec<_> = pieces
        .iter()
        .map(|piece| (&from.text[piece.from.clone()], &to.text[piece.to.clone()]))
        .collect();
    assert_eq!(
        texts,
        [
            ("x", "x"),
            ("=", "="),
            ("'", "f\""),
            ("ab", "ab"),
            ("cd", "cd"),
            ("{", "{"),
            ("e", "e"),
            ("}", "}"),
            ("{{", "{{"),
            ("'", "\""),
        ]
    );
    assert_allowed("x = b'a' b'' b'b'\n", "x = b'ab'\n");
    // A brace doubles when its string joins an f-string.
    assert_allowed("x = '{' f'{a}'\n", "x = f'{{{a}'\n");
}

#[test]
fn a_docstring_may_move_in_or_out_as_a_whole() {
    let inner = "def f():\n  '''  One.\n\n  Two:\n    three  \n  '''\n";
    let outer = "def f():\n    \"\"\"One.\n\n    Two:\n      three\n    \"\"\"\n";
    assert_allowed(inner, outer);

    let line_moved = outer.replace("      three", "    three");
    assert_refused(Problem::String, inner, &line_moved);
    let word_changed = outer.replace("three", "four");
    assert_refused(Problem::String, inner, &word_changed);
    // The same string is data when it documents nothing.
    assert_refused(Problem::String, "x = '''a\n b'''\n", "x = '''a\n  b'''\n");
}

#[test]
fn a_comma_with_a_meaning_is_refused() {
    assert_refused(Problem::Meaning, "x = (a)\n", "x = (a,)\n");
    assert_refused(Problem::Meaning, "x = a\n", "x = a,\n");
    assert_refused(Problem::Meaning, "x[a]\n", "x[a,]\n");
    assert_refused(Problem::Meaning, "x[a:b]\n", "x[a:b,]\n");
    assert_refused(Problem::Meaning, "f((a))\n", "f((a,))\n");
}

#[test]
fn brackets_with_a_meaning_are_refused() {
    assert_refused(Problem::Meaning, "x = (a + b) * c\n", "x = a + b * c\n");
    assert_refused(Problem::Meaning, "x = f()\n", "x = f\n");
    assert_refused(Problem::Meaning, "f(a, b)\n", "f((a, b))\n");
    assert_refused(Problem::Meaning, "x = (a < b) < c\n", "x = a < b < c\n");
    assert_refused(Problem::Meaning, "x = (a, b), c\n", "x = a, b, c\n");
}

#[test]
fn a_comment_that_changes_or_goes_is_refused() {
    assert_refused(Problem::Comment, "x  # one\n", "x  # two\n");
    assert_refused(Problem::Comment, "x  # one\n", "x\n");
    assert_refused(Problem::Comment, "# a\n# b\nx\n", "# b\n# a\nx\n");
    assert_refused(Problem::Comment, "x  # a  b\n", "x  # a b\n");
}

#[test]
fn a_comment_may_move_past_a_comma_or_a_bracket() {
    assert_allowed("f(\n    a  # one\n    ,\n)\n", "f(\n    a,  # one\n)\n");
    assert_allowed("x = (  # one\n    a\n)\n", "x = a  # one\n");
}

#[test]
fn a_string_with_another_value_is_refused() {
    let refused = |from, to| assert_refused(Problem::String, from, to);
    refused("x = 'a'\n", "x = 'b'\n");
    refused("x = 'a  b'\n", "x = 'a b'\n");
    refused("x = 'a' 'b'\n", "x = 'a' 'c'\n");
    refused("x = 'ab'\n", "x = 'a'\n");
    refused("x = 'a'\n", "x = b'a'\n");
    refused("x = '\\n'\n", "x = r'\\n'\n");
    refused("x = f'a{b}'\n", "x = f'c{b}'\n");
    refused("x = f'{a:>3}'\n", "x = f'{a:>4}'\n");
    // The same value, but the reader would see other text.
    refused("x = '\\x41'\n", "x = 'A'\n");
    // Two strings in a list are not one string.
    refused("x = ['a', 'b']\n", "x = ['ab']\n");
}

#[test]
fn an_f_string_with_another_value_is_refused() {
    // `=` prints the spaces beside it.
    assert_refused(Problem::Meaning, "x = f'{a=}'\n", "x = f'{a = }'\n");
    assert_refused(Problem::Meaning, "x = f'a'\n", "x = 'a'\n");
    assert_refused(Problem::String, "x = f'{a}'\n", "x = '{a}'\n");
    assert_refused(Problem::Code, "x = f'{a!r}'\n", "x = f'{a!s}'\n");
}

#[test]
fn a_dropped_added_or_changed_token_is_refused() {
    assert_refused(Problem::Code, "x = a + b\n", "x = a\n");
    assert_refused(Problem::Code, "x = not a\n", "x = a\n");
    assert_refused(Problem::Code, "x = 10\n", "x = 11\n");
    // The same number written another way is still another text.
    assert_refused(Problem::Code, "x = 255\n", "x = 0xff\n");
    assert_refused(Problem::Code, "x = True\n", "x = true\n");
    assert_refused(
        Problem::Code,
        "import a\nimport b\n",
        "import b\nimport a\n",
    );
}

#[test]
fn a_statement_in_another_block_is_refused_where_it_starts() {
    let inside = "def f():\n    if a:\n        b()\n        c()\n";
    let outside = "def f():\n    if a:\n        b()\n    c()\n";
    assert_refused(Problem::Meaning, inside, outside);

    let other_else = [
        "if a:\n    if b:\n        c\n    else:\n        d\n",
        "if a:\n    if b:\n        c\nelse:\n        d\n",
    ];
    assert_refused(Problem::Meaning, other_else[0], other_else[1]);

    let refusal = changed_pieces("a\nif b:\n    c = (d)\n", "a\n\nif b:\n    c = (d,)\n");
    let refusal = refusal.unwrap_err();
    assert_eq!((refusal.from_line, refusal.to_line), (Some(3), Some(4)));
    let refusal = changed_pieces("a\nb\n", "a\n\nc\n").unwrap_err();
    assert_eq!((refusal.from_line, refusal.to_line), (Some(2), Some(3)));
}

#[test]
fn one_line_made_into_several_names_that_line() {
    let layout = formatted(
        "a = 1\n\nresult = compute(first_argument, second_argument, third)\n",
        40,
    );
    assert_eq!(
        layout.source.text,
        "\
a = 1

result = compute(
    first_argument,
    second_argument,
    third,
)
"
    );
    let third = lines(3, 3);
    assert_eq!(
        layout.lines,
        [lines(1, 1), None, third, third, third, third, third]
    );
}

#[test]
fn several_lines_made_into_one_name_the_first_and_the_last() {
    let layout = formatted("x = f(\n    a,\n    'b'\n    'c',\n)\ny = 2\n", 128);
    assert_eq!(layout.source.text, "x = f(a, \"bc\")\ny = 2\n");
    assert_eq!(layout.lines, [lines(1, 5), lines(6, 6)]);

    let string = layout
        .source
        .tokens
        .iter()
        .position(|t| t.kind == Kind::String);
    assert_eq!(
        layout.token_lines[string.unwrap()],
        Lines { first: 3, last: 4 }
    );
}

#[test]
fn lines_of_strings_and_added_brackets_have_original_lines() {
    let layout = formatted(
        "def f():\n  '''One.\n\n  Two.'''\n  return first_long_value, second_long_value\n",
        40,
    );
    assert_eq!(
        layout.source.text,
        "\
def f():
    \"\"\"One.

    Two.\"\"\"
    return (
        first_long_value,
        second_long_value,
    )
"
    );
    let originals = [1, 2, 3, 4, 5, 5, 5, 5];
    assert_eq!(layout.lines, originals.map(|line| lines(line, line)));
}

#[test]
fn a_wide_layout_walks_to_a_narrow_one() {
    let text = "total = add('first part ' 'second part', first_number, second_number)  # sum\n";
    let wide = formatted(text, 320).source;
    let narrow = formatted(text, 40).source;
    assert_ne!(wide.text, narrow.text);
    let pieces = walk(python(), &wide, &narrow).unwrap();
    let held: String = pieces.iter().map(|p| &narrow.text[p.to.clone()]).collect();
    // All but the comma that only the narrow one has.
    let written = narrow.text.replace([' ', '\n'], "").replace(",)", ")");
    assert_eq!(held.replace(' ', ""), written);
}

#[test]
fn a_tuple_looks_the_same_with_or_without_its_brackets() {
    let same = |with: &str, without: &str| {
        for width in [40, 320] {
            let [with, without] = [with, without].map(|text| formatted(text, width).source.text);
            assert_eq!(with, without);
        }
    };
    same("(a, b) = (c, d)\n", "a, b = c, d\n");
    same("x: T = (\n    a,\n    b,\n)\n", "x: T = a, b\n");
    same(
        "def f():\n    return(a, [\n        b\n    ])\n",
        "def f():\n    return a, [b]\n",
    );
    same(
        "def f():\n    x = yield (a, b)\n",
        "def f():\n    x = yield a, b\n",
    );

    same("x = ((a, b))\n", "x = a, b\n");
    same("del (a, b)\n", "del a, b\n");
    same(
        "x = (\n    \"a\"\n    \"b\",\n    c,\n)\n",
        "x = \"a\" \"b\", c\n",
    );
    same(
        "def f():\n    yield (\n        a\n        + b\n    )\n",
        "def f():\n    yield a + b\n",
    );

    let unchanged = |text: &str| assert_eq!(formatted(text, 320).source.text, text);
    unchanged("x = (a,)\n");
    unchanged("x = (a := 1, 2)\n");
    unchanged("def f():\n    yield (yield a)\n");
    unchanged("x = (\n    a,  # one\n    b,\n)\n");
    unchanged("# fmt: off\nx = (1,0,\n     0,1)\n# fmt: on\n");
    unchanged("x = (1,0,\n     0,1)  # fmt: skip\n");
}

#[test]
fn a_value_looks_the_same_with_or_without_brackets_that_mean_nothing() {
    for (with, without) in [
        (
            "raise (\n    first\n    + second\n) from (third)\n",
            "raise first + second from third\n",
        ),
        (
            "def f():\n    yield from (\n        first.one()\n        .two()\n    )\n",
            "def f():\n    yield from first.one().two()\n",
        ),
        ("(\n    first\n    + second\n)\n", "first + second\n"),
        ("@(\n    first\n)\ndef f(): ...\n", "@first\ndef f(): ...\n"),
    ] {
        for width in [20, 320] {
            let [with, without] = [with, without].map(|text| formatted(text, width).source.text);
            assert_eq!(with, without);
        }
    }
    for text in [
        "raise (first := second)\n",
        "raise (\n    first  # one\n    + second\n)\n",
        "(first + second) * third\n",
        "(first + second).third()\n",
    ] {
        assert_eq!(formatted(text, 320).source.text, text);
    }
}

#[test]
fn strings_that_cannot_be_one_look_the_same_on_one_line_or_several() {
    let one_line = "x = \"a\" r\"b\" f\"{c}\"\n";
    let several = "x = (\n    \"a\"\n    r\"b\"\n    f\"{c}\"\n)\n";
    for width in [20, 320] {
        let [a, b] = [one_line, several].map(|text| formatted(text, width).source.text);
        assert_eq!(a, b);
    }
    // A comment needs its line.
    let text = "x = (\n    \"a\"  # one\n    r\"b\"\n)\n";
    assert_eq!(formatted(text, 320).source.text, text);
}

/// Ruff leaves the choice between these two to the author, so a reformat would show
/// as lines that moved.
#[test]
fn a_string_that_is_all_a_call_has_looks_the_same_beside_its_bracket_or_below() {
    for (beside, below) in [
        (
            "x = f(\"\"\"a\nb\"\"\")\n",
            "x = f(\n    \"\"\"a\nb\"\"\"\n)\n",
        ),
        (
            "x = f(f\"\"\"{a}\nb\"\"\")\n",
            "x = f(\n    f\"\"\"{a}\nb\"\"\",\n)\n",
        ),
    ] {
        for width in [40, 320] {
            let [beside, below] = [beside, below].map(|text| formatted(text, width).source.text);
            assert_eq!(beside, below);
        }
    }
    // A comment needs its line, and so does code that the author laid out.
    for text in [
        "x = f(  # one\n    \"\"\"a\nb\"\"\"\n)\n",
        "# fmt: off\nx = f(\n  \"\"\"a\nb\"\"\")\n# fmt: on\n",
    ] {
        assert_eq!(formatted(text, 320).source.text, text);
    }
}

#[test]
fn a_file_we_cannot_format_stays_as_written_with_the_reason() {
    let layout = lay_out("a = 1\r\nif b\r\n", Language::Python, 40);
    let reason = layout.as_written.unwrap();
    assert_eq!(
        (reason.problem, reason.from_line),
        (Problem::Syntax, Some(2))
    );
    assert_eq!(layout.source.text, "a = 1\nif b\n");
    assert_eq!(layout.lines, [lines(1, 1), lines(2, 2)]);
    assert_eq!(layout.pieces.len(), layout.source.tokens.len());

    let layout = lay_out("x = .5\n", Language::Python, 40);
    assert_eq!(layout.as_written.unwrap().problem, Problem::Code);
    assert_eq!(layout.source.text, "x = .5\n");
}

#[test]
fn tokens_know_their_kind_and_their_bracket() {
    let source = python().read("f(f'a{b[0]}', 'c')  # d\n");
    let tokens: Vec<_> = (0..source.tokens.len())
        .map(|index| (source.token_text(index), source.tokens[index].kind))
        .collect();
    assert_eq!(
        tokens,
        [
            ("f", Kind::Name),
            ("(", Kind::Open),
            ("f'", Kind::StringStart),
            ("a", Kind::StringText),
            ("{", Kind::Open),
            ("b", Kind::Name),
            ("[", Kind::Open),
            ("0", Kind::Number),
            ("]", Kind::Close),
            ("}", Kind::Close),
            ("'", Kind::StringEnd),
            (",", Kind::Comma),
            ("'c'", Kind::String),
            (")", Kind::Close),
            ("# d", Kind::Comment),
        ]
    );
    let mates = [(1, 13), (4, 9), (6, 8)];
    for (open, close) in mates {
        assert_eq!(source.tokens[open].mate, Some(close));
        assert_eq!(source.tokens[close].mate, Some(open));
    }
}

#[test]
fn blocks_hold_their_header_and_their_parent() {
    let source = python().read(
        "\
@d
def f():
    try:
        a
    except E:  # why
        b; c
    # then
    finally:
        g
h
",
    );
    let text = |source: &Source, tokens: std::ops::Range<usize>| {
        let words: Vec<_> = tokens.map(|token| source.token_text(token)).collect();
        words.join(" ")
    };
    let blocks: Vec<_> = source
        .blocks
        .iter()
        .map(|block| {
            let header = text(&source, block.header.clone());
            let last = source.token_text(block.tokens.end - 1);
            (block.kind, header, last, block.parent)
        })
        .collect();
    let expected = [
        (BlockKind::Statement, "@ d def f ( ) :", "g", None),
        (BlockKind::Statement, "try :", "g", Some(0)),
        (BlockKind::Statement, "a", "a", Some(1)),
        (BlockKind::Clause, "except E :", "c", Some(1)),
        (BlockKind::Statement, "b", "b", Some(3)),
        (BlockKind::Statement, "c", "c", Some(3)),
        (BlockKind::Clause, "finally :", "g", Some(1)),
        (BlockKind::Statement, "g", "g", Some(6)),
        (BlockKind::Statement, "h", "h", None),
    ];
    assert_eq!(
        blocks,
        expected.map(|(kind, header, last, parent)| (kind, header.to_string(), last, parent))
    );
}

const NESTED: &str = "def f(items):\n  if items:\n    for item in items:\n      print(item, 'a long string to push the line past sixty-two columns')\n";

fn indented(text: &str, width: u16, indent: u8) -> String {
    let layout = lay_out_indented(text, Language::Python, width, indent);
    assert_eq!(layout.as_written, None);
    layout.source.text
}

#[test]
fn two_space_indent_lays_out_nested_blocks_with_two_spaces() {
    let two = indented(NESTED, 62, 2);
    assert!(
        two.contains("\n  if items:\n    for item in items:\n      print("),
        "{two}"
    );
    let four = indented(NESTED, 62, 4);
    assert!(
        four.contains("\n    if items:\n        for item in items:\n            print("),
        "{four}"
    );
    assert_eq!(four, lay_out(NESTED, Language::Python, 62).source.text);
}

#[test]
fn a_moved_comment_and_a_docstring_lay_out_with_two_spaces() {
    let text = "def f(items):\n    '''Doc.\n\n    More.\n    '''\n    if items:\n        for item in items:  # keep me\n            print(item)\n";
    let two = indented(text, 62, 2);
    assert!(
        two.contains("\n  \"\"\"Doc.\n\n  More.\n  \"\"\"\n"),
        "{two}"
    );
    assert!(
        two.contains("\n    for item in items:  # keep me\n      print(item)"),
        "{two}"
    );
    let moved = "def f(items):\n  if items:\n    for item in items:\n      print(\n        item,  # keep me\n      )\n";
    assert!(indented(moved, 62, 2).contains("# keep me"));
}

#[test]
fn a_pair_at_two_spaces_keeps_its_checks() {
    let new = NESTED.replace("print(item,", "print(item, item,");
    let pair = Pair::new(NESTED, &new, Some(Language::Python), Options::default());
    for width in [30, 62, 100] {
        let diff = pair.at_indented(width, 2);
        assert!(diff.as_written.is_none(), "{width}: {:?}", diff.as_written);
        assert!(!diff.rows.is_empty());
    }
}
