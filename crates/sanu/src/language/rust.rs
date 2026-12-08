mod arm_marks;
mod blocks;
mod declarations;
mod relayout;
mod syntax;

use super::{Plugin, Problem, Refusal};
use crate::declarations::Declaration;
use crate::marks::Marks;
use crate::source::Source;
use crate::walk::Piece;

pub struct Rust;

/// Whether LAID_OUT keeps the meaning of SOURCE: the check Šanû runs on
/// another formatter's output, for a program that lays Rust out some other way. Gives
/// `Ok` or the refusal, with its reason and the lines.
pub fn keeps_meaning(source: &str, laid_out: &str) -> Result<(), Refusal> {
    syntax::map(&syntax::read(source), &syntax::read(laid_out)).map(|_| ())
}

impl Plugin for Rust {
    fn read(&self, text: &str) -> Source {
        syntax::read(text)
    }

    fn format(&self, text: &str, width: u16) -> Result<String, Refusal> {
        syntax::parse(text)?;
        sanu_format::rust(text, width).map_err(|error| Refusal {
            problem: Problem::Formatter,
            detail: error.reason,
            from_line: Some(error.line),
            to_line: None,
        })
    }

    fn same_meaning(&self, from: &Source, to: &Source) -> Result<(), Refusal> {
        syntax::map(from, to).map(drop)
    }

    fn map_layout(&self, from: &Source, to: &Source) -> Option<Result<Vec<Piece>, Refusal>> {
        Some(syntax::map(from, to))
    }

    fn declarations(&self, source: &Source) -> Vec<Declaration> {
        declarations::find(source)
    }

    fn blank_lines_count(&self) -> bool {
        false
    }

    fn settle_layout_marks(&self, old: &Source, new: &Source, marks: &mut Marks) {
        arm_marks::settle(old, new, marks);
    }

    fn relayout(&self, old: &Source, new: &Source, marks: &Marks, width: u16) -> Option<String> {
        Some(crate::relayout::relayout(self, old, new, marks, width))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::diff::{Diff, OldBreaks, Options, Pair, TextSide};
    use crate::language::Language;
    use crate::layout::{Lines, lay_out_as};
    use crate::marks::Mark;
    use crate::rows::Cell;
    use std::path::Path;

    fn check(a: &str, b: &str) -> Result<(), Refusal> {
        lay_out_as(a, b, &Rust).map(drop)
    }

    fn diff_at(old: &str, new: &str, width: u16) -> Diff {
        Pair::new(old, new, Some(Language::Rust), Options::default()).at(width)
    }

    /// Each row, with `[ ]` round the marks. A row that is the same on both sides has
    /// its text once.
    fn show(diff: &Diff) -> Vec<String> {
        let marked = |cell: &Cell| {
            let mut text = cell.text.clone();
            for token in cell.tokens.iter().rev() {
                if token.mark != Mark::Unchanged {
                    text.insert(token.range.end, ']');
                    text.insert(token.range.start, '[');
                }
            }
            text.replace("][", "").replace("] [", " ")
        };
        let rows = diff.rows.iter().map(|row| match (&row.old, &row.new) {
            (Some(old), Some(new)) if old.text == new.text && !old.changed && !new.changed => {
                format!("  {}", old.text)
            }
            (Some(old), Some(new)) => format!("~ {} => {}", marked(old), marked(new)),
            (Some(old), None) => format!("- {}", marked(old)),
            (None, Some(new)) => format!("+ {}", marked(new)),
            (None, None) => "an empty row".to_string(),
        });
        rows.collect()
    }

    /// The first source line of each old row.
    fn old_lines(diff: &Diff) -> Vec<Option<usize>> {
        let cells = diff.rows.iter().filter_map(|row| row.old.as_ref());
        cells
            .map(|cell| cell.lines.map(|lines| lines.first))
            .collect()
    }

    #[test]
    fn a_changed_match_arm_keeps_its_layout_signs_unmarked() {
        let old = r#"
fn run(wanted: Wanted, mut out: Out) -> Result<(), Failure> {
    match wanted {
        Wanted::Serve => return Ok(serve::run(io::stdin().lock(), &mut out)?),
        Wanted::Version => return Ok(out.flush()?),
    }
}
"#;
        let new = r#"
fn run(wanted: Wanted, mut out: Out) -> Result<(), Failure> {
    match wanted {
        Wanted::Serve => {
            return Ok(serve::run(
                serve::Mode::Serve,
                io::stdin().lock(),
                &mut out,
            )?);
        }
        Wanted::ServeOne => return Ok(serve::run(serve::Mode::One, io::stdin().lock(), &mut out)?),
        Wanted::Version => return Ok(out.flush()?),
    }
}
"#;
        let pair = Pair::new(old, new, Some(Language::Rust), Options::default());
        for width in [40, 62] {
            let diff = pair.at(width);
            assert_eq!(diff.as_written, None, "width {width}");
            // The new arm's braces and semicolon are layout: its row pairs with the
            // old arm's and neither is marked.
            let same_row = |old: &str, new: &str| {
                diff.rows.iter().any(|row| {
                    matches!((&row.old, &row.new), (Some(a), Some(b))
                        if a.text.trim() == old && b.text.trim() == new && !a.changed && !b.changed)
                })
            };
            assert!(same_row("Wanted::Serve =>", "Wanted::Serve => {"), "width {width}");
            assert!(same_row(")?),", ")?);"), "width {width}");
            assert!(
                diff.rows
                    .iter()
                    .filter_map(|row| row.new.as_ref())
                    .any(|cell| cell.text.contains("serve::Mode::Serve") && cell.changed)
            );
            assert!(
                diff.rows
                    .iter()
                    .filter_map(|row| row.new.as_ref())
                    .any(|cell| cell.text.contains("Wanted::ServeOne") && cell.changed)
            );
        }
    }

    #[test]
    fn accepts_only_the_listed_syntax_changes() {
        for (a, b) in [
            ("f(a,b)", "f(a,b,)"),
            ("((x))", "(x)"),
            ("loop { break }", "loop { break; }"),
            ("loop { continue }", "loop { continue; }"),
            ("if x { return }", "if x { return; }"),
            (
                "match x { 1 => f(x), _ => x }",
                "match x { 1 => { f(x) } _ => x, }",
            ),
            (
                "match x { 1 => return f(x), _ => x }",
                "match x { 1 => { return f(x); } _ => x, }",
            ),
            ("vec![a,b]", "vec![a,b,]"),
            ("m!(a, b)", "m!(a,\n b)"),
            ("g(|i| { i + 1 })", "g(|i| i + 1)"),
            ("g(move || { h(x) })", "g(move || h(x))"),
            (
                "match x { 1 => { f(x) }\n // c\n _ => x }",
                "match x { 1 => f(x),\n // c\n _ => x }",
            ),
        ] {
            let file = |s| format!("fn f() {{ {s} }}");
            for (a, b) in [(a, b), (b, a)] {
                assert_eq!(check(&file(a), &file(b)), Ok(()), "{a} / {b}");
            }
        }
    }

    #[test]
    fn a_trailing_comma_on_both_sides_stays_unmarked_beside_a_new_field() {
        let old = "fn f() { run(Settings { width: 80, colour: true }); }";
        let new = "fn f() { run(Settings { width: 80, colour: true, json: false }); }";
        let pair = Pair::new(old, new, Some(Language::Rust), Options::default());
        // Up to 80 both sides break the struct. At 128 only the new side does, and
        // the old side takes its line breaks.
        for width in [40, 62, 80, 128] {
            let diff = pair.at(width);
            assert_eq!(diff.as_written, None, "width {width}");
            let line = |text: &str, changed: bool| {
                diff.rows
                    .iter()
                    .filter_map(|row| row.new.as_ref())
                    .any(|cell| cell.text.trim() == text && cell.changed == changed)
            };
            assert!(line("colour: true,", false), "width {width}");
            assert!(line("json: false,", true), "width {width}");
            // Below width 100 the indent is 2.
            let i = if width < 100 { "  " } else { "    " };
            assert_eq!(
                show(&diff),
                [
                    "  fn f() {".to_string(),
                    format!("  {i}run(Settings {{"),
                    format!("  {i}{i}width: 80,"),
                    format!("  {i}{i}colour: true,"),
                    format!("+ {i}{i}[json: false,]"),
                    format!("  {i}}});"),
                    "  }".to_string(),
                ],
                "width {width}"
            );
        }
        let diff = pair.at(128);
        assert_eq!(diff.old_breaks, OldBreaks::Copied);
        // Every old row comes from the one line of the original.
        let lines = diff.rows.iter().filter_map(|row| row.old.as_ref());
        let lines: Vec<_> = lines.map(|cell| cell.lines).collect();
        assert_eq!(lines, [Some(Lines { first: 1, last: 1 }); 6]);
    }

    #[test]
    fn a_call_that_wraps_after_an_argument_is_added_keeps_the_others_unmarked() {
        let old = "fn f() {\n    compute(first_value, second_value);\n}\n";
        let new = "fn f() {\n    compute(first_value, second_value, third_value);\n}\n";
        let diff = diff_at(old, new, 40);
        assert_eq!(diff.old_breaks, OldBreaks::Copied);
        assert_eq!(
            show(&diff),
            [
                "  fn f() {",
                "    compute(",
                "      first_value,",
                "      second_value,",
                "+     [third_value,]",
                "    );",
                "  }",
            ]
        );
        assert_eq!(
            old_lines(&diff),
            [Some(1), Some(2), Some(2), Some(2), Some(2), Some(3)]
        );

        let old = "fn f() {\n    out.write(first_value, second);\n}\n";
        let new = "fn f() {\n    out.write(first_value, second, third_value);\n}\n";
        let diff = diff_at(old, new, 40);
        assert_eq!(diff.old_breaks, OldBreaks::Copied);
        assert_eq!(
            show(&diff),
            [
                "  fn f() {",
                "    out.write(",
                "      first_value,",
                "      second,",
                "+     [third_value,]",
                "    );",
                "  }",
            ]
        );
    }

    #[test]
    fn a_call_that_fits_after_an_argument_is_removed_joins_the_old_side() {
        let old = "fn f() {\n    compute(first_value, second_value, third);\n}\n";
        let new = "fn f() {\n    compute(first_value, second_value);\n}\n";
        let diff = diff_at(old, new, 40);
        assert_eq!(diff.old_breaks, OldBreaks::Copied);
        assert_eq!(
            show(&diff),
            [
                "  fn f() {",
                concat!(
                    "~   compute(first_value, second_value[, third]); => ",
                    "  compute(first_value, second_value);"
                ),
                "  }",
            ]
        );
    }

    #[test]
    fn an_old_struct_literal_stays_broken_when_joining_would_pass_the_limit() {
        // At 128 the limit is 160 columns. The joined line counts the spaces
        // inside `S { }`: without them the first would be 159 and join.
        let fields = (0..10).map(|n| format!("field_{n:02}: {n}"));
        let fields = fields.collect::<Vec<_>>().join(", ");
        for (name, joins) in [("aaaaaa", false), ("aaaa", true)] {
            let old = format!("fn f() {{\n    run(S {{ {name}: 1, b: 2, {fields} }});\n}}\n");
            let new = format!("fn f() {{\n    run(S {{ {name}: 1, b: 2 }});\n}}\n");
            let diff = diff_at(&old, &new, 128);
            let old_rows: Vec<_> = diff
                .rows
                .iter()
                .filter_map(|row| row.old.as_ref())
                .collect();
            if joins {
                assert_eq!(diff.old_breaks, OldBreaks::Copied);
                assert_eq!(old_rows[1].text.chars().count(), 159);
                assert!(
                    old_rows[1]
                        .text
                        .starts_with("    run(S { aaaa: 1, b: 2, field_00: 0,")
                );
                assert!(old_rows[1].text.ends_with(" field_09: 9 });"));
            } else {
                assert_eq!(diff.old_breaks, OldBreaks::Own);
                assert_eq!(old_rows[1].text, "    run(S {");
                assert_eq!(old_rows.len(), 16);
            }
        }
    }

    #[test]
    fn nested_calls_and_struct_literals_take_the_new_sides_breaks() {
        let old = "fn f() {\n    outer(inner(first, second), other);\n}\n";
        let new = "fn f() {\n    outer(inner(first, second, third_value), other);\n}\n";
        let diff = diff_at(old, new, 40);
        assert_eq!(diff.old_breaks, OldBreaks::Copied);
        assert_eq!(
            show(&diff),
            [
                "  fn f() {",
                "    outer(",
                "~     inner(first, second), =>     inner(first, second[, third_value]),",
                "      other,",
                "    );",
                "  }",
            ]
        );

        let old = "fn f() {\n    run(Settings { width: 80, ..base });\n}\n";
        let new = "fn f() {\n    run(Settings { width: 80, colour: true, ..base });\n}\n";
        let diff = diff_at(old, new, 40);
        assert_eq!(diff.old_breaks, OldBreaks::Copied);
        // No comma comes after `..base`.
        assert_eq!(
            show(&diff),
            [
                "  fn f() {",
                "    run(Settings {",
                "      width: 80,",
                "+     [colour: true,]",
                "      ..base",
                "    });",
                "  }",
            ]
        );
    }

    #[test]
    fn a_call_with_a_comment_in_its_arguments_keeps_its_own_layout() {
        let old = "fn f() {\n    compute(first, /* why */ second);\n}\n";
        let new = "fn f() {\n    compute(first, /* why */ second, third_value_name);\n}\n";
        let diff = diff_at(old, new, 40);
        assert_eq!(diff.old_breaks, OldBreaks::Own);
        let old_rows = diff.rows.iter().filter_map(|row| row.old.as_ref());
        let old_rows: Vec<_> = old_rows.map(|cell| cell.text.as_str()).collect();
        let own = Rust.format(old, 40).unwrap();
        assert_eq!(old_rows, own.lines().collect::<Vec<_>>());
    }

    #[test]
    fn strings_and_macro_input_stay_as_they_are() {
        let old = "fn f() {\n    compute(vec![1, 2], \"some text\");\n}\n";
        let new = "fn f() {\n    compute(vec![1, 2], \"some text\", third);\n}\n";
        let diff = diff_at(old, new, 40);
        assert_eq!(diff.old_breaks, OldBreaks::Copied);
        assert_eq!(
            show(&diff),
            [
                "  fn f() {",
                "    compute(",
                "      vec![1, 2],",
                "      \"some text\",",
                "+     [third,]",
                "    );",
                "  }",
            ]
        );

        // The arguments of a macro are its input, which takes no breaks.
        let old = "fn f() {\n    assert_eq!(compute(first, second), expected);\n}\n";
        let new = "fn f() {\n    assert_eq!(compute(first, second, third), expected);\n}\n";
        let diff = diff_at(old, new, 40);
        assert_eq!(diff.old_breaks, OldBreaks::Own);
        let old_rows = diff.rows.iter().filter_map(|row| row.old.as_ref());
        let old_rows: Vec<_> = old_rows.map(|cell| cell.text.as_str()).collect();
        let own = Rust.format(old, 40).unwrap();
        assert_eq!(old_rows, own.lines().collect::<Vec<_>>());
    }

    #[test]
    fn keeping_line_breaks_leaves_each_side_its_own_layout() {
        let old = "fn f() { run(Settings { width: 80, colour: true }); }";
        let new = "fn f() { run(Settings { width: 80, colour: true, json: false }); }";
        let options = Options {
            keep_line_breaks: true,
            ..Options::default()
        };
        let diff = Pair::new(old, new, Some(Language::Rust), options).at(128);
        assert_eq!(diff.old_breaks, OldBreaks::Own);
        let old_rows = diff.rows.iter().filter_map(|row| row.old.as_ref());
        let old_rows: Vec<_> = old_rows.map(|cell| cell.text.as_str()).collect();
        assert_eq!(
            old_rows,
            [
                "fn f() {",
                "    run(Settings { width: 80, colour: true });",
                "}"
            ]
        );
    }

    #[test]
    fn wrapping_a_match_arm_without_changing_its_body_is_formatting_only() {
        let old = "fn f(n: u8) { match n { 0 => return, _ => () } }";
        let new = "fn f(n: u8) { match n { 0 => { return; } _ => () } }";
        let pair = Pair::new(old, new, Some(Language::Rust), Options::default());
        assert!(pair.formatting_only());
        assert_eq!(pair.at(62).as_written, None);
    }

    #[test]
    fn refuses_changes_to_macro_input_literals_comments_and_grouping() {
        for (a, b) in [
            ("m!(a,b)", "m!(a,b,)"),
            ("m!(x<<y)", "m!(x< <y)"),
            ("m!(x+'token)", "m!(x+ 'token)"),
            ("m!(vec![1])", "m!(vec![1,])"),
            ("vec![[1,2]]", "vec![[1,2,]]"),
            ("other::vec![a,b]", "other::vec![a,b,]"),
            (
                "macro_rules! vec { () => {} } vec![x]",
                "macro_rules! vec { () => {} } vec![x,]",
            ),
            (
                "macro_rules! m { (x) => {x} }",
                "macro_rules! m { (x,) => {x} }",
            ),
            ("vec![x; n]", "vec![x; n,]"),
            ("r#\"x\"#", "\"x\""),
            ("b'x'", "'x'"),
            ("1_000", "1000"),
            ("\"one\\\n two\"", "\"one\\\n  two\""),
            ("f(a, /* between */ b)", "f(a /* between */, b)"),
            ("/* first\n text  */ x", "/* first\n  text */ x"),
            ("(x,)", "(x)"),
            ("(a+b)*c", "a+b*c"),
            ("match x { _ => { y; } }", "match x { _ => y }"),
            ("match x { _ => unsafe { y } }", "match x { _ => y }"),
            (
                "match x { _ => { y /* c */ } }",
                "match x { _ => y /* c */ }",
            ),
            ("match x { _ => y, // c\n }", "match x { _ => y // c\n, }"),
            ("g(|| { y; })", "g(|| y)"),
            ("g(|| { y; z })", "g(|| z)"),
            ("g(|| 'a: { y })", "g(|| y)"),
            ("g(|| unsafe { y })", "g(|| y)"),
            ("g(|| async { y })", "g(|| y)"),
            ("g(|| { #![allow(x)] y })", "g(|| y)"),
            ("g(|| { // c\n y })", "g(|| // c\n y)"),
            ("g(|| { y /* c */ })", "g(|| y /* c */)"),
            ("g(|| { return y; })", "g(|| return y)"),
            ("g(|| -> u8 { y })", "g(|| y)"),
            ("g(|| { y } + 1)", "g(|| y + 1)"),
            ("f();", "f()"),
        ] {
            let file = |s| format!("fn f() {{ {s} }}");
            assert!(check(&file(a), &file(b)).is_err(), "{a} / {b}");
        }
    }

    #[test]
    fn matching_uses_both_originals_when_one_side_fails() {
        let lang = Language::from_path(Path::new("run.rs"));
        // The formatter cannot read a default field value, which Šanû's parser
        // accepts.
        let old = "struct S { a: u8, b: u16 }\n";
        let new = "struct S { a: u8 = 1, c: u16 }\n";
        for (old, new, side, problem) in [
            (old, new, TextSide::New, Problem::Formatter),
            (new, old, TextSide::Old, Problem::Formatter),
            (old, "fn broken( {", TextSide::New, Problem::Syntax),
        ] {
            let diff = Pair::new(old, new, lang, Options::default()).at(40);
            let refusal = diff.as_written.unwrap();
            assert_eq!(refusal.side, side);
            assert_eq!(refusal.reason.problem, problem);
            for (side, original) in [(TextSide::Old, old), (TextSide::New, new)] {
                let cells: Vec<_> = diff
                    .rows
                    .iter()
                    .filter_map(|row| match side {
                        TextSide::Old => row.old.as_ref(),
                        TextSide::New => row.new.as_ref(),
                    })
                    .collect();
                assert_eq!(cells.len(), 1);
                assert_eq!(cells[0].text, original.trim_end());
                assert!(
                    cells[0]
                        .tokens
                        .iter()
                        .any(|token| token.mark != Mark::Unchanged)
                );
            }
        }
    }

    #[test]
    fn reflowing_a_call_is_formatting_only() {
        let lang = Language::from_path(Path::new("run.rs"));
        let pair = Pair::new(
            "fn run(){call(one,two)}",
            "fn run() {\n    call(one,\n two)\n}",
            lang,
            Options::default(),
        );
        for width in [40, 62, 80, 128] {
            let diff = pair.at(width);
            assert_eq!(diff.as_written, None);
            assert!(diff.formatting_only);
            assert!(
                diff.rows
                    .iter()
                    .flat_map(|r| [&r.old, &r.new])
                    .flatten()
                    .all(|cell| !cell.changed)
            );
        }
    }

    #[test]
    fn blank_lines_fold_only_outside_tokens_in_verified_layouts() {
        let lang = Some(Language::Rust);
        for (old, new, folds, fallback) in [
            (
                "fn a() {}\nfn b() {}",
                "fn a() {}\n\nfn b() {}",
                true,
                false,
            ),
            (
                "const S: &str = \"a\nb\";",
                "const S: &str = \"a\n\nb\";",
                false,
                false,
            ),
            ("fn broken( {", "fn broken( {\n\n", false, true),
        ] {
            let diff = Pair::new(old, new, lang, Options::default()).at(62);
            assert_eq!(diff.formatting_only, folds);
            assert_eq!(diff.as_written.is_some(), fallback);
        }
    }

    #[test]
    fn narrow_layouts_reflow_custom_macro_input_and_add_only_the_vec_comma() {
        let original = include_str!("../../../../samples/rust/format/old.rs");
        let formatted = Rust.format(original, 40).unwrap();
        let layout = lay_out_as(original, &formatted, &Rust).unwrap();
        assert!(formatted.contains("arguments!(\n"));
        assert!(formatted.contains("/* between */ second"));
        assert!(formatted.contains("/* Two lines\n     of text */"));
        assert!(formatted.contains("fourth_argument,\n  ];"));
        let mapped: std::collections::HashSet<_> =
            layout.pieces.iter().map(|p| p.to_token).collect();
        let added: Vec<_> = (0..layout.source.tokens.len())
            .filter(|i| !mapped.contains(i))
            .map(|i| layout.source.token_text(i))
            .collect();
        assert!(added.iter().all(|s| *s == ","));
    }

    #[test]
    fn maps_the_renamed_argument_back_to_the_file_at_every_width() {
        let old = include_str!("../../../../samples/rust/format/old.rs");
        let new = include_str!("../../../../samples/rust/format/new.rs");
        let lang = Language::from_path(Path::new("arguments.rs"));
        let pair = Pair::new(old, new, lang, Options::default());
        for width in [40, 62, 80, 128] {
            let diff = pair.at(width);
            assert_eq!(diff.as_written, None, "width {width}");
            for (side, name) in [
                (TextSide::Old, "fourth_argument"),
                (TextSide::New, "last_argument"),
            ] {
                let mut marked = vec![];
                for row in &diff.rows {
                    let cell = match side {
                        TextSide::Old => &row.old,
                        TextSide::New => &row.new,
                    };
                    let Some(cell) = cell else { continue };
                    for token in &cell.tokens {
                        if token.mark != Mark::Unchanged {
                            let origin = token.origin.unwrap();
                            assert_eq!(origin.line, 14);
                            marked.push(&cell.text[token.range.clone()]);
                        }
                    }
                }
                assert_eq!(marked, [name]);
            }
        }
    }
}
