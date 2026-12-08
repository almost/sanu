//! Compares the library with what difft said about our samples when someone last
//! ran `bin/parity --save`. bin/parity checks that those answers are up to date.

mod answer;

use std::fs;
use std::path::{Path, PathBuf};

fn entries(folder: &Path) -> Vec<PathBuf> {
    let mut paths: Vec<PathBuf> = fs::read_dir(folder)
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .collect();
    paths.sort();
    paths
}

/// Languages with no difftastic grammar, whose samples have no `difft.txt`.
/// `html_samples.rs` checks them.
const NO_GRAMMAR: [&str; 1] = ["html"];

fn folders(folder: &Path) -> Vec<PathBuf> {
    let mut paths = entries(folder);
    paths.retain(|path| path.is_dir());
    paths
}

/// The one file in a sample called `old` or `new`.
fn version(sample: &Path, stem: &str) -> PathBuf {
    let mut paths = entries(sample);
    paths.retain(|path| path.file_stem().unwrap() == stem);
    assert_eq!(paths.len(), 1, "{sample:?} needs one file called {stem}.*");
    paths.remove(0)
}

#[test]
fn the_library_says_what_difft_says() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../samples");
    let mut languages = folders(&root);
    languages.retain(|path| !NO_GRAMMAR.iter().any(|name| path.ends_with(name)));
    // A language this build leaves out reads as plain text, so skip its samples.
    languages.retain(|path| {
        let name = path.file_name().unwrap().to_str().unwrap();
        sanu::language::by_name(name).is_some()
    });
    let samples: Vec<PathBuf> = languages.iter().flat_map(|l| folders(l)).collect();
    assert!(!samples.is_empty(), "there are no samples in {root:?}");

    let mut wrong = vec![];
    for sample in &samples {
        let (old, new) = (version(sample, "old"), version(sample, "new"));
        let saved = fs::read_to_string(sample.join("difft.txt"))
            .unwrap_or_else(|_| panic!("{sample:?} has no difft.txt: run bin/parity --save"));
        let read = |path: &Path| fs::read_to_string(path).unwrap();
        let ours = answer::answer(&new, &read(&old), &read(&new));
        if ours != saved {
            let same = ours.lines().zip(saved.lines()).take_while(|(a, b)| a == b);
            let line = same.count();
            wrong.push(format!(
                "{}, line {} of difft.txt\n  difft:   {}\n  library: {}",
                sample.strip_prefix(&root).unwrap().display(),
                line + 1,
                saved.lines().nth(line).unwrap_or("(nothing more)"),
                ours.lines().nth(line).unwrap_or("(nothing more)"),
            ));
        }
    }
    assert!(
        wrong.is_empty(),
        "{} of {} samples differ (if difftastic has moved, run bin/parity first):\n{}",
        wrong.len(),
        samples.len(),
        wrong.join("\n")
    );
}
