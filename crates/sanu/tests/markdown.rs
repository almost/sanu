//! Markdown through the public diff and language entry points.

#![cfg(feature = "lang-markdown")]
use sanu::diff::{Diff, Options, Pair, TextSide, diff};
use sanu::language::{Language, MatcherKind, Viewers};
use sanu::layout::Place;
use sanu::marks::Mark;
use sanu::matcher::MatchedBy;
use sanu::rows::Cell;
use std::path::Path;

const MD: Option<Language> = Some(Language::Markdown);
const WORDS: &str = include_str!("fixtures/markdown/old.md");

fn cells(diff: &Diff, side: TextSide) -> impl Iterator<Item = &Cell> {
    diff.rows.iter().filter_map(move |row| match side {
        TextSide::Old => row.old.as_ref(),
        TextSide::New => row.new.as_ref(),
    })
}

fn marked(diff: &Diff, side: TextSide) -> Vec<(&str, Place)> {
    cells(diff, side)
        .flat_map(|cell| {
            cell.tokens
                .iter()
                .filter(|t| t.mark != Mark::Unchanged)
                .map(|t| (&cell.text[t.range.clone()], t.origin.unwrap()))
        })
        .collect()
}

#[test]
fn name_and_paths_select_markdown_as_written_in_viewers() {
    assert_eq!(Language::from_name("markdown"), MD);
    for path in ["README.md", "a/b.MARKDOWN"] {
        assert_eq!(Language::from_path(Path::new(path)), MD);
    }
    let entry = Language::Markdown.entry();
    assert_eq!(entry.matcher, MatcherKind::Tokens);
    assert_eq!(entry.viewers, Viewers::AsWritten);
}

#[test]
fn rewraps_fold_but_markup_hard_breaks_and_code_changes_show() {
    for (a, b) in [
        ("one two", "one\ntwo"),
        ("- one two", "- one\n  two"),
        ("> one two", "> one\n> two"),
    ] {
        assert!(diff(a, b, MD, 40).formatting_only, "{b}");
    }
    for (a, b) in [
        ("one  \ntwo", "one\ntwo"),
        ("one\\\ntwo", "one\ntwo"),
        ("- one", "* one"),
        ("- one\n  - two", "- one\n- two"),
        (
            "\x60\x60\x60\na b\n\x60\x60\x60",
            "\x60\x60\x60\na  b\n\x60\x60\x60",
        ),
    ] {
        assert!(!diff(a, b, MD, 40).formatting_only, "{b}");
    }
}

#[test]
fn a_word_keeps_its_marks_and_position_at_every_width() {
    let new = include_str!("fixtures/markdown/new.md");
    let pair = Pair::new(WORDS, new, MD, Options::default());
    for width in [20, 40, 62, 128, 320] {
        let d = pair.at(width);
        assert_eq!(d.as_written, None);
        assert_eq!(d.matched_by, Some(MatchedBy::Tokens));
        for (side, word) in [(TextSide::Old, "reader"), (TextSide::New, "author")] {
            assert_eq!(
                marked(&d, side),
                [(
                    word,
                    Place {
                        line: 1,
                        column: WORDS.find("reader").unwrap()
                    }
                )]
            );
            for c in cells(&d, side) {
                assert!(c.text.len() <= width.into());
                assert_eq!(c.lines.unwrap().first, 1);
                assert_eq!(c.lines.unwrap().last, 1);
            }
        }
    }
}

#[test]
fn only_changed_markup_or_url_parts_get_marks() {
    let old = "See [the guide](https://docs/a?x=one) for more.";
    for (new, expected) in [
        (old.replace("guide", "book"), vec!["book"]),
        (old.replace("one", "two"), vec!["two"]),
        (old.replace("more", "**more**"), vec!["**", "**"]),
    ] {
        let d = diff(old, &new, MD, 25);
        assert_eq!(d.as_written, None);
        assert_eq!(
            marked(&d, TextSide::New)
                .iter()
                .map(|(s, _)| *s)
                .collect::<Vec<_>>(),
            expected
        );
    }
}

#[test]
fn unsafe_break_keeps_that_side_and_its_marks() {
    let unsafe_text = r"These words make a line pretty full \ followed by more words to wrap.";
    let rewrapped = unsafe_text.replace("more words", "more\nwords");
    let only = diff(unsafe_text, &rewrapped, MD, 40);
    assert!(only.formatting_only);
    assert!(only.as_written.is_some());
    assert!(!only.used_safety_net);
    let safe_text = unsafe_text.replace('\\', "instead");
    for (a, b, refused) in [
        (unsafe_text, safe_text.as_str(), TextSide::Old),
        (safe_text.as_str(), unsafe_text, TextSide::New),
    ] {
        let d = diff(a, b, MD, 40);
        let why = d.as_written.as_ref().unwrap();
        assert_eq!(
            (why.side, why.width, why.reason.from_line),
            (refused, 40, Some(1))
        );
        assert!(!why.reason.detail.is_empty());
        assert_eq!(
            cells(&d, refused)
                .map(|c| c.text.as_str())
                .collect::<Vec<_>>(),
            [unsafe_text]
        );
        assert_eq!(
            marked(&d, refused),
            [(
                "\\",
                Place {
                    line: 1,
                    column: unsafe_text.find('\\').unwrap()
                }
            )]
        );
        let other = if refused == TextSide::Old {
            TextSide::New
        } else {
            TextSide::Old
        };
        assert!(cells(&d, other).count() > 1);
        assert_eq!(marked(&d, other)[0].0, "instead");
        assert!(!d.used_safety_net);
    }
}

#[test]
fn a_wrap_preserves_potential_block_markers() {
    for marker in ["- item", "1. item", "# title", "> quote", "---"] {
        let text = format!("Some text which fills this row {marker} with more text");
        let d = diff("", &text, MD, 30);
        assert_eq!(d.as_written, None, "{marker}");
        assert!(cells(&d, TextSide::New).all(|c| !c.text.starts_with(marker)));
    }
}

#[test]
fn old_lines_follow_the_new_breaks_where_words_match() {
    let old = "One tiny red bird sat on a branch next to a quiet river.";
    let new = old.replace("tiny", "enormous");
    let d = diff(old, &new, MD, 20);
    assert_eq!(d.old_breaks, sanu::diff::OldBreaks::Copied);
    assert_eq!(
        cells(&d, TextSide::Old)
            .map(|cell| cell.text.as_str())
            .collect::<Vec<_>>(),
        [
            "One tiny red",
            "bird sat on a branch",
            "next to a quiet",
            "river."
        ]
    );
}

#[test]
fn substantial_edits_shade_only_their_paragraph_at_each_width() {
    for (before, after, shaded) in [
        ("solo", "alone", false),
        ("one two", "red blue", true),
        ("one two three keep", "red blue green keep", false),
        (
            "one two three four keep these words here",
            "red blue green gold keep these words here",
            true,
        ),
        (
            "one two three four keep these five words here",
            "red blue green gold keep these five words here",
            false,
        ),
        ("keep *these words*", "keep **these words**", false),
    ] {
        let old = format!("{before}\n\nUntouched paragraph.");
        let new = format!("{after}\n\nUntouched paragraph.");
        let pair = Pair::new(&old, &new, MD, Options::default());
        for width in [7, 25, 320] {
            let d = pair.at(width);
            for side in [TextSide::Old, TextSide::New] {
                let mut found = false;
                for cell in cells(&d, side) {
                    let first = cell.lines.is_some_and(|l| l.first == 1);
                    found |= first;
                    assert_eq!(
                        cell.paragraph_changed,
                        first && shaded,
                        "{before}, width {width}: {cell:?}"
                    );
                    assert_eq!(
                        cell.changed,
                        cell.tokens.iter().any(|t| t.mark != Mark::Unchanged)
                    );
                }
                assert!(found);
            }
        }
    }
}

#[test]
fn rewritten_paragraphs_follow_original_lines_and_exclude_headings_and_code() {
    let old = "# Old heading\n\nfirst two\nthree four\n\n    old code\n";
    let new = "# New title\n\nred blue\ngreen yellow\n\n    new block\n";
    let pair = Pair::new(old, new, MD, Options::default());
    for width in [6, 320] {
        let d = pair.at(width);
        for side in [TextSide::Old, TextSide::New] {
            let mut count = 0;
            for cell in cells(&d, side) {
                let in_paragraph = cell.lines.is_some_and(|l| l.first >= 3 && l.last <= 4);
                assert_eq!(cell.paragraph_changed, in_paragraph, "{cell:?}");
                count += usize::from(in_paragraph);
            }
            if width == 320 {
                assert_eq!(count, 1);
            } else {
                assert!(count > 1);
            }
        }
    }
}
