//! What the CSS formatter makes of a stylesheet, what it may not change, and where
//! each token came from.

use sanu::language::css::CSS;
use sanu::language::{Plugin, Problem};
use sanu::layout::{Layout, Place, lay_out_as};
use sanu::source::{BlockKind, Kind};

const WIDTHS: [u16; 6] = [40, 50, 62, 80, 100, 128];

/// The text at a width, checked against the original.
#[track_caller]
fn formatted(text: &str, width: u16) -> String {
    let laid_out = CSS
        .format(text, width)
        .unwrap_or_else(|refusal| panic!("{refusal}"));
    if let Err(refusal) = lay_out_as(text, &laid_out, &CSS) {
        panic!("{refusal} at width {width}:\n{laid_out}");
    }
    laid_out
}

#[track_caller]
fn layout(text: &str, width: u16) -> Layout {
    lay_out_as(text, &formatted(text, width), &CSS).unwrap()
}

fn texts(text: &str) -> Vec<(String, Kind)> {
    let source = CSS.read(text);
    let tokens = source.tokens.iter();
    tokens
        .map(|token| (text[token.range.clone()].to_string(), token.kind))
        .collect()
}

const SHEET: &str = "\
@import url(\"base.css\") screen;
@layer base, components;

/* Cards */
.card .title, .card > .subtitle { color: red; margin: 0 auto }

@media screen and (min-width: 40em) {
  .card { padding: 1rem 2rem; }
}
@supports (display: grid) { .grid { display: grid } }
@container sidebar (min-width: 400px) { .c { gap: 1px } }
@font-face { font-family: \"X\"; src: url(a.woff2) format(\"woff2\"), url(b.woff) format(\"woff\") }
@keyframes spin { from { transform: rotate(0deg) } to { transform: rotate(360deg) } }
.p {
  color: blue;
  & .q { color: green }
  &:hover { color: navy; }
  .r & { color: teal }
}
";

#[test]
fn formats_at_each_width() {
    for width in WIDTHS.into_iter().chain([320]) {
        let text = formatted(SHEET, width);
        assert!(
            text.contains(
                "@media screen and (min-width: 40em) {\n  .card {\n    padding: 1rem 2rem;\n  }\n}"
            ),
            "{text}"
        );
        assert!(
            text.contains("  & .q {\n    color: green;\n  }\n"),
            "{text}"
        );
        assert!(text.contains("@keyframes spin {\n  from {\n"), "{text}");
    }
}

#[test]
fn a_long_rule_wraps_at_selectors_declarations_and_values() {
    let text = ".card-header .title, .card-footer .title, .card-body > .text { margin: 0; box-shadow: 0 0 0 1px color-mix(in srgb, var(--accent) 40%, transparent), inset 0 1px 2px rgba(0, 0, 0, 0.2) }\n";
    assert_eq!(
        formatted(text, 40),
        "\
.card-header .title,
.card-footer .title,
.card-body > .text {
  margin: 0;
  box-shadow:
    0 0 0 1px
    color-mix(
      in srgb,
      var(--accent) 40%,
      transparent
    ),
    inset 0 1px 2px rgba(0, 0, 0, 0.2);
}
"
    );
    assert_eq!(
        formatted(text, 128),
        "\
.card-header .title,
.card-footer .title,
.card-body > .text {
  margin: 0;
  box-shadow:
    0 0 0 1px color-mix(in srgb, var(--accent) 40%, transparent),
    inset 0 1px 2px rgba(0, 0, 0, 0.2);
}
"
    );
    for width in WIDTHS {
        let text = formatted(text, width);
        let longest = text.lines().map(|line| line.chars().count()).max();
        assert!(longest <= Some(usize::from(width)), "{width}:\n{text}");
    }
}

#[test]
fn a_line_break_of_the_author_does_not_decide() {
    let text = ".a {\n  grid-template-areas: \"a b\"\n    \"c d\";\n}\n";
    assert_eq!(
        formatted(text, 80),
        ".a {\n  grid-template-areas: \"a b\" \"c d\";\n}\n"
    );
}

#[test]
fn a_long_string_url_or_custom_property_stays_whole() {
    let string = "\"a string that is longer than forty columns on its own\"";
    let url = "url(images/a-path-that-is-longer-than-forty-columns.png)";
    let custom = "--long: a custom property value that is longer than forty columns";
    let text = format!(".a {{ content: {string}; background: {url}; {custom} }}\n");
    let laid_out = formatted(&text, 40);
    for whole in [string, url, custom] {
        let line = laid_out.lines().find(|line| line.contains(whole));
        assert!(line.is_some(), "{whole} in\n{laid_out}");
    }
}

#[test]
fn spelling_is_kept() {
    let text = "\
.A:HOVER, DIV[data-x=y] { COLOR: RED !IMPORTANT; Margin: 0.50PX .5em 1E3px -0.0px +.5e-3px; content: 'it\\'s'; background: URL( a.png ) #FFF; border-color: #AbCdEf }
@MEDIA screen AND (min-width: 10PX) { .a { font-family: 'X' } }
@keyframes spin { FROM { transform: rotate(0DEG) } }
";
    for width in WIDTHS {
        let laid_out = formatted(text, width);
        for kept in [
            ".A:HOVER",
            "DIV[data-x=y]",
            "COLOR: RED !IMPORTANT",
            "Margin: 0.50PX",
            " .5em 1E3px -0.0px",
            "+.5e-3px;",
            "content: 'it\\'s'",
            "URL(a.png) #FFF",
            "#AbCdEf",
            "@MEDIA screen AND (min-width: 10PX)",
            "font-family: 'X'",
            "FROM {",
            "rotate(0DEG)",
        ] {
            assert!(laid_out.contains(kept), "{kept} in\n{laid_out}");
        }
    }
}

#[test]
fn a_custom_property_keeps_its_raw_text() {
    let text = ".a {\n  --x:  a   /* c */  b ;\n  --shadow:\n      0 1px red,\n      0 2px blue;\n  color: var(--x);\n}\n";
    let laid_out = formatted(text, 80);
    assert_eq!(
        laid_out,
        ".a {\n  --x: a   /* c */  b;\n  --shadow: 0 1px red,\n      0 2px blue;\n  color: var(--x);\n}\n"
    );
}

#[test]
fn a_descendant_combinator_is_a_token() {
    let spaced = texts(".a .b {}\n");
    let joined = texts(".a.b {}\n");
    assert_ne!(spaced, joined);
    assert!(spaced.contains(&(" ".to_string(), Kind::Punctuation)));
    // Many spaces or a line break are the same combinator.
    let mut wide = texts(".a  \n  .b {}\n");
    assert_eq!(wide, spaced);
    wide = texts(".a > .b {}\n");
    assert!(!wide.contains(&(" ".to_string(), Kind::Punctuation)));
    assert_eq!(
        formatted(".a\n  .b { color: red }\n", 80),
        ".a .b {\n  color: red;\n}\n"
    );
}

#[test]
fn a_change_of_combinator_is_refused() {
    let refusal = lay_out_as(".a .b { color: red }\n", ".a.b {\n  color: red;\n}\n", &CSS);
    assert!(refusal.is_err());
    let refusal = lay_out_as(
        ".a, .b { color: red }\n",
        ".a .b {\n  color: red;\n}\n",
        &CSS,
    );
    assert!(refusal.is_err());
}

#[test]
fn only_the_last_semicolon_of_a_block_may_come_or_go() {
    assert!(lay_out_as(".a { color: red }\n", ".a {\n  color: red;\n}\n", &CSS).is_ok());
    let dropped = lay_out_as(
        ".a { color: red; margin: 0 }\n",
        ".a {\n  color: red margin: 0\n}\n",
        &CSS,
    );
    assert!(dropped.is_err());
    let comma = lay_out_as(
        ".a { margin: 0, 1px }\n",
        ".a {\n  margin: 0 1px;\n}\n",
        &CSS,
    );
    assert!(comma.is_err());
    let brackets = lay_out_as(
        ".a { width: calc((1px)) }\n",
        ".a {\n  width: calc(1px);\n}\n",
        &CSS,
    );
    assert!(brackets.is_err());
}

#[test]
fn rules_at_rules_and_declarations_are_blocks() {
    let source = CSS.read(".a { color: red; & .b { margin: 0 } }\n@media print { .c { d: e } }\n");
    let blocks: Vec<_> = source
        .blocks
        .iter()
        .map(|block| {
            assert_eq!(block.kind, BlockKind::Statement);
            let header = block.header.clone();
            let text = |token: usize| source.token_text(token);
            let header: Vec<_> = header.map(text).collect();
            (header.concat(), block.parent)
        })
        .collect();
    assert_eq!(
        blocks,
        [
            (".a{".to_string(), None),
            ("color:red;".to_string(), Some(0)),
            ("& .b{".to_string(), Some(0)),
            ("margin:0".to_string(), Some(2)),
            ("@mediaprint{".to_string(), None),
            (".c{".to_string(), Some(4)),
            ("d:e".to_string(), Some(5)),
        ]
    );
}

#[test]
fn comments_are_tokens() {
    let tokens = texts("/* a */ .a { /* b */ color: red /* c */; }\n");
    let comments: Vec<_> = tokens
        .iter()
        .filter(|(_, kind)| *kind == Kind::Comment)
        .map(|(text, _)| text.as_str())
        .collect();
    assert_eq!(comments, ["/* a */", "/* b */", "/* c */"]);
}

#[test]
fn non_ascii_text_has_its_place() {
    let text = "/* ünïcode “quotes” 😀 */ .é { content: \"→ 😀\"; color: red }\n";
    let layout = layout(text, 40);
    let place = |wanted: &str| {
        let index = layout
            .pieces
            .iter()
            .position(|piece| layout.source.text[piece.to.clone()] == *wanted);
        layout.origins[index.unwrap()].place
    };
    let column = |before: &str| before.encode_utf16().count();
    let line = |column| Place { line: 1, column };
    assert_eq!(place("é"), line(column("/* ünïcode “quotes” 😀 */ .")));
    assert_eq!(
        place("color"),
        line(column("/* ünïcode “quotes” 😀 */ .é { content: \"→ 😀\"; "))
    );
    assert_eq!(
        place("red"),
        line(column(
            "/* ünïcode “quotes” 😀 */ .é { content: \"→ 😀\"; color: "
        ))
    );
    let source = CSS.read(text);
    let strings: Vec<_> = (0..source.tokens.len())
        .filter(|token| source.tokens[*token].kind == Kind::String)
        .map(|token| source.token_text(token))
        .collect();
    assert_eq!(strings, ["\"→ 😀\""]);
}

#[test]
fn a_syntax_error_is_refused() {
    for text in [".a { color: red;\n", ".a { color: red; } }\n", ".a { : }\n"] {
        let refusal = CSS.format(text, 80).unwrap_err();
        assert_eq!(refusal.problem, Problem::Syntax, "{text}");
    }
}

#[test]
fn the_sheet_passes_its_check_at_every_width() {
    for width in WIDTHS {
        let laid_out = formatted(SHEET, width);
        // And a second time round it stays the same.
        assert_eq!(formatted(&laid_out, width), laid_out, "{width}");
    }
}

/// Checks the layout against the original at each viewer width and the wide one.
#[track_caller]
fn passes_at_every_width(text: &str) {
    for width in WIDTHS.into_iter().chain([320]) {
        formatted(text, width);
    }
}

/// Whether the meaning check takes two texts as the same code.
fn same_meaning(from: &str, to: &str) -> Result<(), sanu::language::Refusal> {
    CSS.same_meaning(&CSS.read(from), &CSS.read(to))
}

#[track_caller]
fn refused(from: &str, to: &str) {
    let refusal = same_meaning(from, to).expect_err(&format!("{from:?} against {to:?}"));
    assert_eq!(refusal.problem, Problem::Meaning, "{from:?} against {to:?}");
}

#[test]
fn the_same_tree_in_another_layout_is_accepted() {
    for (from, to) in [
        (".a{color:red}", ".a {\n  color: red;\n}\n"),
        (".a  .b,.c>.d{x:y;}", ".a .b,\n.c > .d {\n  x: y;\n}\n"),
        (".a\n  .b {}", ".a .b {\n}\n"),
        (
            "@media print{.a{x:y}}",
            "@media print {\n  .a {\n    x: y;\n  }\n}\n",
        ),
        (
            ".a { width: calc(1px - 2px) }",
            ".a {\n  width: calc(1px - 2px);\n}\n",
        ),
        (
            ".a { width: calc(1px  -  2px) }",
            ".a {\n  width: calc(1px - 2px);\n}\n",
        ),
    ] {
        assert!(same_meaning(from, to).is_ok(), "{from:?} against {to:?}");
    }
}

#[test]
fn order_is_kept() {
    // Rules, selectors in a list, and declarations, duplicates and all.
    refused(".a { x: 1 }\n.b { x: 2 }\n", ".b { x: 2 }\n.a { x: 1 }\n");
    refused(".a, .b { x: 1 }\n", ".b, .a { x: 1 }\n");
    refused(
        ".a { color: red; color: blue }\n",
        ".a { color: blue; color: red }\n",
    );
    refused(
        ".a { margin: 0; margin-top: 1px }\n",
        ".a { margin-top: 1px; margin: 0 }\n",
    );
    let text = ".a { color: red; color: blue; margin: 0; margin-top: 1px }\n.a { color: green }\n";
    passes_at_every_width(text);
}

#[test]
fn combinators_are_kept() {
    refused(".card .title {}\n", ".card.title {}\n");
    refused(".card.title {}\n", ".card .title {}\n");
    for (a, b) in [(">", "+"), ("+", "~"), ("~", ">"), (">", " ")] {
        refused(&format!(".a {a} .b {{}}\n"), &format!(".a {b} .b {{}}\n"));
    }
    passes_at_every_width(
        ".card .title, .card.title, .a > .b, .a+.b, .a ~ .b, .a   .b, .a\n    .b { x: y }\n",
    );
}

#[test]
fn a_comment_between_a_combinator_and_a_selector() {
    passes_at_every_width(".a /* x */ .b { color: red }\n.c > /* y */ .d { color: red }\n");
    passes_at_every_width(".a /* x */.b { color: red }\n.a/* x */ .b { color: red }\n");
    refused(".a /* x */ .b {}\n", ".a/* x */.b {}\n");
    // With no space, the comment is inside one compound selector. Biome puts a
    // space before it, which makes a combinator, so the layout is refused.
    let text = ".a/* x */.b { color: red }\n";
    let laid_out = CSS.format(text, 80).unwrap();
    assert_eq!(laid_out, ".a /* x */.b {\n  color: red;\n}\n");
    assert!(lay_out_as(text, &laid_out, &CSS).is_err());
}

#[test]
fn a_custom_property_keeps_its_raw_text_byte_for_byte() {
    refused(".a { --x: a  b }\n", ".a { --x: a b }\n");
    refused(".a { --x: a\n  b }\n", ".a { --x: a b }\n");
    refused(".a { --x: a /* c */ b }\n", ".a { --x: a b /* c */ }\n");
    assert!(same_meaning(".a { --x:   a  b ; }\n", ".a {\n  --x: a  b;\n}\n").is_ok());
    passes_at_every_width(
        ".a {\n  --x:  a   /* c */  b ;\n  --shadow:\n      0 1px red,\n      0 2px blue;\n  --empty:;\n  color: var(--x, 1px  2px);\n}\n",
    );
}

#[test]
fn spaces_in_math_functions_are_kept() {
    refused(
        ".a { width: calc(1px - 2px) }\n",
        ".a { width: calc(1px -2px) }\n",
    );
    refused(
        ".a { width: calc(1px -2px) }\n",
        ".a { width: calc(1px - 2px) }\n",
    );
    refused(
        ".a { width: calc(1px+2px) }\n",
        ".a { width: calc(1px +2px) }\n",
    );
    refused(
        ".a { width: calc((1px)-(2px)) }\n",
        ".a { width: calc((1px) - (2px)) }\n",
    );
    for function in ["min", "max", "clamp"] {
        refused(
            &format!(".a {{ width: {function}(1px, 2px - 1px) }}\n"),
            &format!(".a {{ width: {function}(1px, 2px -1px) }}\n"),
        );
    }
    passes_at_every_width(
        ".a { width: calc(1px - 2px); height: calc(100% -  var(--gap)*2); top: min(1px,2px - 1px); left: clamp(1rem, 2vw + 1rem, 3rem); right: max(1px -2px, 3px); bottom: calc((1px + 2px) / 3) }\n",
    );
}

#[test]
fn strings_escapes_and_urls_are_kept() {
    refused(".a { content: \"a\" }\n", ".a { content: \"b\" }\n");
    refused(".a { content: \"\\41\" }\n", ".a { content: \"A\" }\n");
    refused(".\\31 a {}\n", ".\\31a {}\n");
    refused(
        ".a { background: url(a.png) }\n",
        ".a { background: url(b.png) }\n",
    );
    refused(
        ".a { background: url(\"a.png\") }\n",
        ".a { background: url(a.png) }\n",
    );
    passes_at_every_width(
        ".\\31 a, .b\\:c { content: \"\\201C it\\'s \\\"x\\\"\"; quotes: '\\'' '\"'; background: url(a.png), url( \"b c.png\" ), url('d.png') }\n",
    );
}

#[test]
fn only_the_last_semicolon_may_go() {
    assert!(same_meaning(".a { x: y; }\n", ".a { x: y }\n").is_ok());
    assert!(same_meaning(".a { x: y }\n", ".a { x: y; }\n").is_ok());
}

const AT_RULES: [&str; 12] = [
    "@charset \"utf-8\";\n.a { color: red }\n",
    "@import url(\"base.css\") layer(base) supports(display: grid) screen and (min-width: 10em);\n@import 'x.css';\n",
    "@namespace svg url(http://www.w3.org/2000/svg);\nsvg|a { color: red }\n",
    "@layer base, components;\n@layer base { .a { color: red } }\n@layer { .b { color: blue } }\n",
    "@media screen and (min-width: 40em), print and (orientation: landscape) { .a { color: red } }\n@media (400px <= width <= 700px) { .b { margin: 0 } }\n",
    "@supports (display: grid) and (not (display: inline-grid)) { .a { display: grid } }\n@supports selector(:has(a)) { .b { color: red } }\n",
    "@container sidebar (min-width: 400px) { .a { gap: 1px } }\n@container (width > 30em) and style(--x: y) { .b { gap: 2px } }\n",
    "@font-face { font-family: \"X\"; src: url(a.woff2) format(\"woff2\"), url(b.woff) format(\"woff\"); unicode-range: U+0000-00FF, U+0131 }\n",
    "@keyframes spin { from { transform: rotate(0deg) } 50% { opacity: 0.5 } to { transform: rotate(360deg) } }\n",
    "@page { margin: 1in }\n@page :first { margin-top: 2in; @top-left { content: \"x\" } }\n",
    ".p {\n  color: blue;\n  & .q { color: green }\n  &:hover { color: navy; }\n  .r & { color: teal }\n  > .s { color: red }\n  & + & { margin: 0 }\n  @media print { color: black; .t { x: y } }\n}\n",
    ".a { .b { .c { color: red } } &.d { color: blue } }\n@media print { .e { & .f { color: red } } }\n",
];

#[test]
fn each_at_rule_and_nesting_passes_at_every_width() {
    for text in AT_RULES {
        passes_at_every_width(text);
    }
}

#[test]
fn an_unknown_or_unchecked_at_rule_is_refused_with_a_reason() {
    for (text, name) in [
        ("@foo bar;\n", "@foo"),
        ("@unknown x { .a { color: red } }\n", "@unknown"),
        ("@scope (.a) { .b { color: red } }\n", "@scope"),
        (
            "@property --x { syntax: '<length>'; inherits: false; initial-value: 0px }\n",
            "@property",
        ),
        ("@starting-style { .a { opacity: 0 } }\n", "@starting-style"),
        ("@counter-style x { system: cyclic }\n", "@counter-style"),
        (".a { color: red; @foo { color: blue } }\n", "@foo"),
    ] {
        let refusal = CSS.format(text, 80).unwrap_err();
        assert_eq!(refusal.problem, Problem::Meaning, "{text}");
        assert!(refusal.detail.contains(name), "{text}: {refusal}");
        assert_eq!(refusal.from_line, Some(1), "{text}");
        let refusal = same_meaning(text, text).unwrap_err();
        assert_eq!(refusal.problem, Problem::Meaning, "{text}");
        assert!(refusal.detail.contains(name), "{text}: {refusal}");
    }
}

#[test]
fn malformed_input_is_refused_with_a_reason() {
    for text in [
        ".a { color: red;\n",
        ".a { color: red; } }\n",
        ".a { : }\n",
        ".a { --x: a {b} ; }\n",
        ".a{b:c}d{",
        "@media { .a { color: red }\n",
    ] {
        let refusal = CSS.format(text, 80).unwrap_err();
        assert_eq!(refusal.problem, Problem::Syntax, "{text}");
        assert!(refusal.from_line.is_some(), "{text}");
        let refusal = same_meaning(text, ".a { color: red }\n").unwrap_err();
        assert_eq!(refusal.problem, Problem::Syntax, "{text}");
        let refusal = same_meaning(".a { color: red }\n", text).unwrap_err();
        assert_eq!(refusal.problem, Problem::Syntax, "{text}");
        assert!(refusal.to_line.is_some(), "{text}");
    }
}

/// The parser makes a token of the first byte of the space of `.a .b`, and Biome
/// writes one space. With no space at all in the run, the token is a line break or
/// a tab, which the walk takes for Biome's space. Its place is that byte.
#[test]
fn a_combinator_of_line_breaks_alone_passes() {
    for (text, at) in [
        (".a\n.b { color: red }\n", 2),
        (".a\n\t.b { color: red }\n", 2),
        (".a\t.b { color: red }\n", 2),
    ] {
        let laid_out = layout(text, 80);
        assert_eq!(
            laid_out.source.text, ".a .b {\n  color: red;\n}\n",
            "{text:?}"
        );
        let space = laid_out.source.tokens[2].range.clone();
        let piece = laid_out.pieces.iter().position(|piece| piece.to == space);
        let place = laid_out.origins[piece.unwrap()].place;
        assert_eq!(
            place,
            Place {
                line: 1,
                column: at
            },
            "{text:?}"
        );
        passes_at_every_width(text);
    }
    // A line break where there was no combinator is still a change of meaning.
    assert!(
        lay_out_as(
            ".a.b { color: red }\n",
            ".a\n.b {\n  color: red;\n}\n",
            &CSS
        )
        .is_err()
    );
}
