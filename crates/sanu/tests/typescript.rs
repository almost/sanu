//! What the TypeScript and TSX formatter may change, what it may not, and the
//! original lines of what it made. A change let through here would be missing from a diff.

use sanu::language::typescript::{Extra, TypeScript};
use sanu::language::{Language, Plugin, Problem, Refusal};
use sanu::layout::{Layout, Lines, lay_out};
use sanu::source::{BlockKind, Kind, Source};
use sanu::walk::walk;

/// Every sample but a type assertion reads the same as TSX.
fn tsx() -> &'static dyn Plugin {
    Language::Tsx.plugin().unwrap()
}

/// Extra changes that Biome makes. Each is off unless the plug-in lists it.
const EXTRAS: [(Extra, &str, &str); 8] = [
    (
        Extra::LeadingSign,
        "type A = B | C\n",
        "type A =\n  | B\n  | C\n",
    ),
    (Extra::LeadingSign, "type A = B & C\n", "type A = & B & C\n"),
    (
        Extra::CommaInType,
        "type A = { b: 1, c: 2 }\n",
        "type A = { b: 1; c: 2 }\n",
    ),
    (Extra::NewBrackets, "x = new A\n", "x = new A()\n"),
    (Extra::EmptyStatement, "a();;\n", "a();\n"),
    (
        Extra::EmptyStatement,
        "class A { b() {}; }\n",
        "class A { b() {} }\n",
    ),
    (
        Extra::CommentStars,
        "/**\n* a\n*/\nx()\n",
        "/**\n * a\n */\nx()\n",
    ),
    (
        Extra::ImportQuotes,
        "import a from 'b' with { 'type': 'json' }\n",
        "import a from 'b' with { type: 'json' }\n",
    ),
];

/// The texts of the two ends of each piece, for those that are not the same.
fn changed_pieces(from: &str, to: &str) -> Result<Vec<(String, String)>, Refusal> {
    let (from, to) = (tsx().read(from), tsx().read(to));
    let pieces = walk(tsx(), &from, &to)?;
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
    let layout = lay_out(text, Language::Tsx, width);
    assert_eq!(layout.as_written, None);
    layout
}

fn line(number: usize) -> Option<Lines> {
    lines(number, number)
}

fn lines(first: usize, last: usize) -> Option<Lines> {
    Some(Lines { first, last })
}

#[test]
fn layout_changes_are_allowed() {
    // Spacing, line breaks and blank lines.
    assert_allowed("x=f(a,b)\ny=1\n", "x = f(\n  a,\n  b\n)\n\ny = 1\n");
    // A comma at the end.
    assert_allowed("f(a, [b, c], {d})\n", "f(a, [b, c,], {d,},)\n");
    assert_allowed("function f<T>(a: T) {}\n", "function f<T,>(a: T,) {}\n");
    assert_allowed("enum A { b, c }\n", "enum A { b, c, }\n");
    // Brackets that group what is a group already.
    assert_allowed("x = a * b + c\n", "x = ((a * b) + (c))\n");
    assert_allowed("x = a && b && c\n", "x = a && (b && c)\n");
    assert_allowed("type A = B[] | C | D\n", "type A = (B[]) | (C | D)\n");
    assert_allowed("return_ = <a />\n", "return_ = (\n  <a />\n)\n");
}

#[test]
fn semicolons_may_come_and_go_at_the_end_of_a_statement() {
    assert_allowed("a()\nb()\n", "a();\nb();\n");
    assert_allowed(
        "class A { b = 1\n c() {} }\n",
        "class A { b = 1; c() {} }\n",
    );
    assert_allowed("type A = { b: 1\n c: 2 }\n", "type A = { b: 1; c: 2; }\n");
    assert_allowed("type A = { b: 1, c: 2 }\n", "type A = { b: 1, c: 2, }\n");
}

#[test]
fn quotes_number_letters_and_arrow_brackets_may_change() {
    let changed = |from, to| changed_pieces(from, to).unwrap();
    let pair = |from: &str, to: &str| (from.to_string(), to.to_string());

    assert_eq!(
        changed("x = 'it\\'s'\n", "x = \"it's\"\n"),
        [pair("'", "\""), pair("\\'", "'"), pair("'", "\"")]
    );
    assert_eq!(
        changed("x = <a b='c' />\n", "x = <a b=\"c\" />\n"),
        [pair("'", "\""), pair("'", "\"")]
    );
    assert_eq!(changed("x = 0XFF\n", "x = 0xff\n"), [pair("0XFF", "0xff")]);
    assert_allowed("x = { 'a': 1, b: 2 }\n", "x = { a: 1, \"b\": 2 }\n");
    assert_allowed("type A = { 'b': 1 }\n", "type A = { b: 1 }\n");
    assert_allowed("f(x => x, async y => y)\n", "f((x) => x, async (y) => y)\n");
}

#[test]
fn a_comment_with_stars_may_move_with_its_code() {
    let inner = "{\n/**\n * One.\n *  Two.\n */\nx()\n}\n";
    let outer = "{\n  /**\n   * One.  \n   *  Two.\n   */\n  x()\n}\n";
    assert_allowed(inner, outer);
    assert_refused(Problem::Comment, inner, &outer.replace("*  Two", "* Two"));
    // Without stars, the spaces are the author's.
    assert_refused(
        Problem::Comment,
        "/*\n  One.\n*/\nx()\n",
        "/*\n    One.\n*/\nx()\n",
    );
}

#[test]
fn an_extra_change_is_refused_until_it_is_switched_on() {
    let all = [
        (
            Extra::LeadingSign,
            &[Extra::LeadingSign] as &'static [Extra],
        ),
        (Extra::CommaInType, &[Extra::CommaInType]),
        (Extra::NewBrackets, &[Extra::NewBrackets]),
        (Extra::EmptyStatement, &[Extra::EmptyStatement]),
        (Extra::CommentStars, &[Extra::CommentStars]),
        (Extra::ImportQuotes, &[Extra::ImportQuotes]),
    ];
    for (extra, from, to) in EXTRAS {
        for (from, to) in [(from, to), (to, from)] {
            let off = TypeScript::new(true, &[]);
            assert!(
                walk(&off, &off.read(from), &off.read(to)).is_err(),
                "{from:?} to {to:?}"
            );
            assert_eq!(
                changed_pieces(from, to).is_ok(),
                extra == Extra::LeadingSign
            );
            for (on, allowed) in all {
                let plugin = TypeScript::new(true, allowed);
                let pieces = walk(&plugin, &plugin.read(from), &plugin.read(to));
                assert_eq!(pieces.is_ok(), on == extra, "{on:?}: {from:?} to {to:?}");
            }
        }
    }
}

#[test]
fn what_biome_changes_beyond_the_spec_is_put_back() {
    for (_, from, to) in EXTRAS {
        for text in [from, to] {
            for width in [10, 40, 320] {
                formatted(text, width);
            }
        }
    }
    let same = |width, text: &str| assert_eq!(formatted(text, width).source.text, text);
    same(40, "type A = B | C;\n");
    same(12, "type A =\n  | Bbbb\n  | Cccc;\n");
    same(40, "type A = { b: 1, c: { d: 2; e: 3 } };\n");
    same(12, "type A = {\n  bbb: 1,\n  ccc: 2,\n};\n");
    same(40, "x = [new A, (new B).c, new C()];\n");
    same(40, ";a();;;\nfunction b() {;}\n(c || d)();\n");
    same(40, "class A {\n  b() {};\n  c = 1;;\n}\n");
    same(40, "import a from \"b\" with { \"type\": \"json\" };\n");

    let comment = "{\n/**\n  * a\n  */\nx();\n}\n";
    let moved = "{\n  /**\n    * a\n    */\n  x();\n}\n";
    assert_eq!(formatted(comment, 40).source.text, moved);
}

#[test]
fn a_comma_with_a_meaning_is_refused() {
    let refused = |from, to| assert_refused(Problem::Meaning, from, to);
    refused("x = [a, b]\n", "x = [a, , b]\n");
    refused("x = [a]\n", "x = [a, ,]\n");
    refused("x = [,]\n", "x = []\n");
    refused("const [a, b] = c\n", "const [a, , b] = c\n");
}

#[test]
fn brackets_with_a_meaning_are_refused() {
    let refused = |from, to| assert_refused(Problem::Meaning, from, to);
    refused("x = (a + b) * c\n", "x = a + b * c\n");
    refused("x = a + (b + c)\n", "x = a + b + c\n");
    refused("f(a, b)\n", "f((a, b))\n");
    refused("x = f()\n", "x = f\n");
    refused("x = new (a())\n", "x = new a()\n");
    refused("x = (a?.b).c\n", "x = a?.b.c\n");
    refused("x = (a?.b)!.c()\n", "x = a?.b!.c()\n");
    refused("type A = (B | C)[]\n", "type A = B | C[]\n");
    refused("type A = (() => B) | C\n", "type A = () => B | C\n");
    // A directive turns on strict mode, and a string in brackets does not.
    refused("('use strict')\n", "'use strict'\n");
}

#[test]
fn an_arrow_function_with_another_body_is_refused() {
    assert_refused(Problem::Meaning, "f = () => ({})\n", "f = () => {}\n");
    assert_refused(Problem::Meaning, "f = () => (a, b)\n", "f = () => a, b\n");
}

#[test]
fn a_line_break_that_ends_a_statement_is_refused() {
    let refused = |from, to| assert_refused(Problem::Meaning, from, to);
    refused(
        "function f() { return a }\n",
        "function f() { return\na }\n",
    );
    refused("a\n++b\n", "a++\nb\n");
    refused("a = b\n;(c)\n", "a = b\n(c)\n");
    refused("a = b\n;[c]\n", "a = b\n[c]\n");
    refused("if (a) b()\n", "if (a);b()\n");
    refused("for (a; ; ) {}\n", "for (; a; ) {}\n");
}

#[test]
fn a_space_in_jsx_is_a_space_by_the_rules_of_jsx() {
    // These say "a space goes here", at the end of a line or in it.
    assert_allowed("x = <p>a <b /></p>\n", "x = <p>a{\" \"}<b /></p>\n");
    assert_allowed("x = <p>a <b /></p>\n", "x = <p>\n  a{' '}\n  <b />\n</p>\n");
    assert_allowed("x = <p> </p>\n", "x = <p>{\" \"}</p>\n");
    assert_allowed("x = <p>a b c</p>\n", "x = <p>\n  a\n  b c\n</p>\n");
    // And these are nothing at all.
    assert_allowed(
        "x = <p>a<b />{c}</p>\n",
        "x = <p>\n  a\n  <b />\n\n  {c}\n</p>\n",
    );

    let refused = |from, to| assert_refused(Problem::Meaning, from, to);
    refused("x = <p>a <b /></p>\n", "x = <p>a<b /></p>\n");
    refused("x = <p>a <b /></p>\n", "x = <p>a\n<b /></p>\n");
    refused("x = <p>{a} {b}</p>\n", "x = <p>{a}{b}</p>\n");
    refused("x = <p>{a}{\" \"}{b}</p>\n", "x = <p>{a}\n{b}</p>\n");
    refused("x = <p><b />{\" \"}</p>\n", "x = <p><b /></p>\n");
    refused("x = <p> a</p>\n", "x = <p>a</p>\n");
    refused("x = <p> </p>\n", "x = <p></p>\n");
    refused("x = <p>a  b</p>\n", "x = <p>a b</p>\n");
    refused("x = <p>a{\" \"} b</p>\n", "x = <p>a b</p>\n");
    assert_refused(Problem::Code, "x = <p>a b</p>\n", "x = <p>ab</p>\n");
}

#[test]
fn a_string_with_another_value_is_refused() {
    let refused = |from, to| assert_refused(Problem::String, from, to);
    refused("x = 'a'\n", "x = 'b'\n");
    refused("x = '\\x41'\n", "x = 'A'\n");
    refused("x = `a${b}`\n", "x = `c${b}`\n");
    refused("x = `a\n  b`\n", "x = `a\n    b`\n");

    let refused = |from, to| assert_refused(Problem::Meaning, from, to);
    refused("x = `a`\n", "x = 'a'\n");
    // A backslash is a character of its own here.
    refused("x = <a b='\\\"' />\n", "x = <a b='\"' />\n");
    refused("x = String.raw`\\'`\n", "x = String.raw`'`\n");
    refused("'a\\'b'\n", "\"a'b\"\n");
}

#[test]
fn a_dropped_added_or_changed_token_is_refused() {
    let refused = |from, to| assert_refused(Problem::Code, from, to);
    refused("x = a + b\n", "x = a\n");
    refused("x = 10\n", "x = 11\n");
    refused("x = .5\n", "x = 0.5\n");
    refused("x = /a/g\n", "x = /a/i\n");
    refused("x = { a: a }\n", "x = { a }\n");
    refused("x = { 'a-b': 1 }\n", "x = { 'a-c': 1 }\n");
    refused("x = { [a]: 1 }\n", "x = { a: 1 }\n");
    refused("x = a | b\n", "x = a & b\n");
    refused("import { a, b } from 'c'\n", "import { b, a } from 'c'\n");
    refused("x = <a b />\n", "x = <a c />\n");
    refused("if (a) b()\n", "if (a) { b() }\n");
    assert_refused(Problem::Comment, "x() // one\n", "x() // two\n");
    assert_refused(
        Problem::Comment,
        "x = <a>{/* b */}</a>\n",
        "x = <a>{/* c */}</a>\n",
    );
}

#[test]
fn code_round_a_syntax_error_is_formatted_and_the_error_is_not() {
    let text = "\
const a = {b:1,
  c:2}
function f() {
  g(1,
       2
}
const d = <p  e={} >f</p>
const h = 'i'
";
    let expected = "\
const a = { b: 1, c: 2 };
function f() {
  g(1,
       2
}
const d = <p  e={} >f</p>
const h = \"i\";
";
    let layout = formatted(text, 80);
    assert_eq!(layout.source.text, expected);
    let originals = [
        lines(1, 2),
        line(3),
        line(4),
        line(5),
        line(6),
        line(7),
        line(8),
    ];
    assert_eq!(layout.lines, originals);
}

#[test]
fn a_change_to_a_syntax_error_is_refused() {
    let refused = |from: &str, to: &str| assert_refused(Problem::Syntax, from, to);
    // The bracket that would mend it, and one more comma.
    refused("g(1\n", "g(1)\n");
    // The same when another error stays.
    let refused_with_another = |from: &str, to: &str| {
        refused(
            &format!("{from}\nfunction f() {{ g(1 }}\n"),
            &format!("{to}\nfunction f() {{ g(1 }}\n"),
        );
    };
    refused_with_another("{ x = (a }", "{ x = (a) }");
    refused_with_another("{ x = new A( }", "{ x = new A() }");
    refused_with_another("a b", "a; b");
    refused("{ g(1, 2 }\n", "{ g(1 2 }\n");
    refused("{ g(1, 2 }\n", "{ g(1, 2, }\n");
    assert_refused(Problem::Code, "a b )\n", "a c )\n");
}

#[test]
fn one_line_made_into_several_names_that_line() {
    let layout = formatted(
        "a = 1\n\nresult = compute(firstArgument, secondArgument, third)\n",
        40,
    );
    assert_eq!(
        layout.source.text,
        "\
a = 1;

result = compute(
  firstArgument,
  secondArgument,
  third,
);
"
    );
    let third = line(3);
    assert_eq!(
        layout.lines,
        [line(1), None, third, third, third, third, third]
    );
}

#[test]
fn several_lines_made_into_one_name_the_first_and_the_last() {
    let layout = formatted("x = f(\n  a,\n  {\n    b: 1,\n  },\n)\ny = 2\n", 80);
    assert_eq!(layout.source.text, "x = f(a, { b: 1 });\ny = 2;\n");
    assert_eq!(layout.lines, [lines(1, 6), line(7)]);
}

#[test]
fn words_of_jsx_that_move_keep_their_lines() {
    let layout = formatted(
        "\
const a = (
  <p>
    One two
    three four five six{' '}
    <b>seven</b> eight nine ten eleven
  </p>
)
",
        32,
    );
    assert_eq!(
        layout.source.text,
        "\
const a = (
  <p>
    One two three four five six{\" \"}
    <b>seven</b> eight nine ten
    eleven
  </p>
);
"
    );
    let originals = [
        line(1),
        line(2),
        lines(3, 4),
        line(5),
        line(5),
        line(6),
        line(7),
    ];
    assert_eq!(layout.lines, originals);
}

#[test]
fn layout_does_not_depend_on_the_author() {
    let same = |texts: &[&str]| {
        for width in [40, 320] {
            let first = formatted(texts[0], width).source.text;
            for text in texts {
                assert_eq!(formatted(text, width).source.text, first, "{text:?}");
            }
        }
    };
    same(&["x = { a: 1, b: 2 };", "x = {\n  a: 1,\n\n  b: 2,\n}"]);
    same(&["f(a, b);", "f(\n  a,\n\n  b,\n)"]);
    same(&["a.b().c().d()", "a\n  .b()\n\n  .c()\n  .d()"]);
    same(&["type A = { [K in B]: C }", "type A = {\n  [K in B]: C\n}"]);
    same(&["type A = { b: 1; c: 2 }", "type A = {\n  b: 1\n\n  c: 2\n}"]);
    same(&["type A = B | C", "type A =\n  | B\n  | C"]);
    same(&["type A = B & C", "type A = & B & C"]);
    same(&[
        "export { a, b } from 'c'",
        "export {\n  a,\n  b,\n} from 'c'",
    ]);
    same(&["class A { @B() c = 1 }", "class A {\n  @B()\n  c = 1\n}"]);
    same(&["x = `a ${b.c} d`", "x = `a ${\n  b.c\n} d`"]);
    same(&[
        "x = <p>a b<i>c</i>{d}</p>",
        "x = (\n  <p>\n    a\n    b\n    <i>c</i>\n\n    {d}\n  </p>\n)",
    ]);
    same(&[
        "// biome-ignore lint: why\nf(a, b)",
        "// biome-ignore lint: why\nf(\n  a,\n\n  b,\n)",
    ]);
    same(&["x = <p>{`a`}</p>", "x = <p>\n  {`a`}\n</p>"]);
}

#[test]
fn blank_lines_between_statements_members_and_elements_stay() {
    let text = "\
a();

b();
class C {
  d = 1;

  e = 2;
}
const f = (
  <p>
    <b />

    {g}
  </p>
);
";
    assert_eq!(formatted(text, 80).source.text, text);
}

#[test]
fn a_wide_layout_walks_to_a_narrow_one() {
    let text = "const total = items.filter(item => item.price > 0).map(item => <li key={item.id}>Costs <b>{item.price}</b> each, or less</li>)\n";
    let wide = formatted(text, 320).source;
    let narrow = formatted(text, 40).source;
    assert_ne!(wide.text, narrow.text);
    let pieces = walk(tsx(), &wide, &narrow).unwrap();
    let held = |kind: Kind| {
        let pieces = pieces.iter();
        let of_kind = pieces.filter(|piece| narrow.tokens[piece.to_token].kind == kind);
        let words: Vec<_> = of_kind
            .map(|piece| &narrow.text[piece.to.clone()])
            .collect();
        words.join(" ")
    };
    assert_eq!(held(Kind::JsxText), "Costs each, or less");
    assert_eq!(
        held(Kind::Name),
        "total items filter item item price map item li key item id b item price b li"
    );
}

#[test]
fn tokens_know_their_kind_and_their_bracket() {
    let source =
        tsx().read("f<T>(/a\"/g, `b${c}`, { 'd': 1 }) // e\nx = <p q='r'>s, t{\" \"}</p>\n");
    let tokens: Vec<_> = (0..source.tokens.len())
        .map(|index| (source.token_text(index), source.tokens[index].kind))
        .collect();
    assert_eq!(
        tokens,
        [
            ("f", Kind::Name),
            ("<", Kind::Open),
            ("T", Kind::Name),
            (">", Kind::Close),
            ("(", Kind::Open),
            ("/a\"/g", Kind::Regex),
            (",", Kind::Comma),
            ("`", Kind::StringStart),
            ("b", Kind::StringText),
            ("${", Kind::Open),
            ("c", Kind::Name),
            ("}", Kind::Close),
            ("`", Kind::StringEnd),
            (",", Kind::Comma),
            ("{", Kind::Open),
            ("'d'", Kind::Property),
            (":", Kind::Punctuation),
            ("1", Kind::Number),
            ("}", Kind::Close),
            (")", Kind::Close),
            ("// e", Kind::Comment),
            ("x", Kind::Name),
            ("=", Kind::Punctuation),
            ("<", Kind::Open),
            ("p", Kind::Name),
            ("q", Kind::Name),
            ("=", Kind::Punctuation),
            ("'r'", Kind::String),
            (">", Kind::Close),
            ("s,", Kind::JsxText),
            ("t", Kind::JsxText),
            ("{\" \"}", Kind::JsxSpace),
            ("<", Kind::Open),
            ("/", Kind::Punctuation),
            ("p", Kind::Name),
            (">", Kind::Close),
        ]
    );
    for (open, close) in [(1, 3), (4, 19), (9, 11), (14, 18), (23, 28), (32, 35)] {
        assert_eq!(source.tokens[open].mate, Some(close));
        assert_eq!(source.tokens[close].mate, Some(open));
    }
}

#[test]
fn an_angle_bracket_that_compares_is_not_a_bracket() {
    let source = tsx().read("x = a < b && c > d\n");
    assert!(source.tokens.iter().all(|token| token.mate.is_none()));
}

#[test]
fn blocks_hold_their_header_and_their_parent() {
    let source = tsx().read(
        "\
export class A {
  b() {
    if (c) { // why
      d()
    } else e()
  }
}
const f = () => {
  return <p q={1}>r <s /></p>
}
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
            (block.kind, header, block.tokens.len(), block.parent)
        })
        .collect();
    let expected = [
        (BlockKind::Statement, "export class A {", 24, None),
        (BlockKind::Statement, "b ( ) {", 19, Some(0)),
        (BlockKind::Statement, "if ( c ) {", 14, Some(1)),
        (BlockKind::Statement, "d ( )", 3, Some(2)),
        (BlockKind::Clause, "else", 4, Some(2)),
        (BlockKind::Statement, "e ( )", 3, Some(4)),
        (
            BlockKind::Statement,
            "const f = ( ) => { return < p q = { 1 } > r < s / > < / p > }",
            26,
            None,
        ),
        (
            BlockKind::Statement,
            "return < p q = { 1 } > r < s / > < / p >",
            18,
            Some(6),
        ),
        (BlockKind::Element, "< p q = { 1 } >", 17, Some(7)),
        (BlockKind::Element, "< s / >", 4, Some(8)),
    ];
    assert_eq!(
        blocks,
        expected.map(|(kind, header, length, parent)| (kind, header.to_string(), length, parent))
    );
    // The closing tag starts at the mate of the last token.
    let last = source.blocks[8].tokens.end - 1;
    let closing = source.tokens[last].mate.unwrap();
    assert_eq!(text(&source, closing..last + 1), "< / p >");
}
