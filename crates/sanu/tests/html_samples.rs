//! The pairs in `samples/html/`. Difftastic has no HTML grammar, so they have no
//! `difft.txt`: each is checked here against what we expect of our own diff.

use sanu::diff::{Diff, TextSide, diff};
use sanu::language::Language;
use sanu::marks::Mark;
use sanu::source::Kind;
use std::fs;
use std::path::Path;

fn pair(name: &str) -> (String, String) {
    let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../samples/html");
    let read = |side: &str| fs::read_to_string(folder.join(name).join(side)).unwrap();
    (read("old.html"), read("new.html"))
}

fn at(name: &str, width: u16) -> Diff {
    let (old, new) = pair(name);
    diff(&old, &new, Some(Language::Html), width)
}

/// The marked tokens of one side that are not spaces.
fn marked(found: &Diff, side: TextSide) -> Vec<String> {
    let rows = found.rows.iter();
    let cells = rows.filter_map(|row| match side {
        TextSide::Old => row.old.as_ref(),
        TextSide::New => row.new.as_ref(),
    });
    let mut marked = vec![];
    for cell in cells {
        let tokens = cell.tokens.iter();
        let tokens = tokens.filter(|it| it.mark != Mark::Unchanged && it.kind != Kind::Space);
        marked.extend(tokens.map(|it| cell.text[it.range.clone()].to_string()));
    }
    marked
}

#[test]
fn every_sample_has_a_pair_and_nothing_else() {
    let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../samples/html");
    let mut names: Vec<String> = fs::read_dir(&folder)
        .unwrap()
        .map(|entry| entry.unwrap().file_name().into_string().unwrap())
        .collect();
    names.sort();
    assert_eq!(
        names,
        [
            "formatting-only",
            "layout-change",
            "syntax-error",
            "token-change"
        ]
    );
    for name in &names {
        let mut files: Vec<String> = fs::read_dir(folder.join(name))
            .unwrap()
            .map(|entry| entry.unwrap().file_name().into_string().unwrap())
            .collect();
        files.sort();
        assert_eq!(files, ["new.html", "old.html"], "{name}");
    }
}

#[test]
fn a_layout_change_marks_only_the_new_tag() {
    for width in [40, 80] {
        let found = at("layout-change", width);
        assert_eq!(found.as_written, None);
        assert!(!found.formatting_only);
        assert!(marked(&found, TextSide::Old).is_empty(), "{width}");
        let new = marked(&found, TextSide::New);
        assert!(new.contains(&"About".to_string()), "{width}: {new:?}");
    }
}

#[test]
fn a_token_change_marks_only_the_filter() {
    for width in [40, 80] {
        let found = at("token-change", width);
        assert_eq!(found.as_written, None);
        assert_eq!(marked(&found, TextSide::Old), ["title"], "{width}");
        assert_eq!(marked(&found, TextSide::New), ["upper"], "{width}");
    }
}

#[test]
fn a_syntax_error_is_an_ordinary_change() {
    for width in [40, 80] {
        let found = at("syntax-error", width);
        assert!(!found.formatting_only);
        assert!(!marked(&found, TextSide::New).is_empty(), "{width}");
    }
}

#[test]
fn a_change_of_wrapping_alone_shows_no_change() {
    for width in [40, 80] {
        let found = at("formatting-only", width);
        assert!(found.formatting_only, "{width}");
        assert_eq!(found.as_written, None);
    }
}
