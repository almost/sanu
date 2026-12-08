//! The Rust test set: rustfmt's fixtures under `tests/rust/reference` and our
//! edge cases under `tests/rust/edge`.
//!
//! - Each edge case lays out at 24, 40 and 100 as its `NAME.expected.W.rs`
//!   says (`bin/format-compare rust --set edge --write-expected` writes them;
//!   at 100 each equals rustfmt's output or has an entry in
//!   `differences/rust.md`).
//! - Laying out the output again gives the same bytes, at 24, 40, 100 and 320,
//!   for every edge and reference file (each source, and each target with no
//!   source, as `bin/format-compare` counts them).
//! - At 24 and 40 no line runs over the width unless a string, a name or a
//!   comment that cannot break makes it.
//! - A report, which does not fail, of how many files match rustfmt at 100.
//!
//! The rate against rustfmt and Šanû's meaning check need rustfmt and the
//! `sanu` crate, so they stay in `bin/format-compare rust`.

use std::{
    fs,
    panic::{AssertUnwindSafe, catch_unwind},
    path::{Path, PathBuf},
};

use sanu_format::rust::width::overlong;

fn rs_files(dir: &Path, out: &mut Vec<PathBuf>) {
    for entry in fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            rs_files(&path, out);
        } else if path.extension().is_some_and(|e| e == "rs") {
            out.push(path);
        }
    }
}

#[derive(Default)]
struct Tally {
    total: usize,
    refused: usize,
    panicked: usize,
    identical: usize,
}

fn run(source: &Path, expected: &Path, tally: &mut Tally) {
    let (Ok(text), Ok(want)) = (fs::read_to_string(source), fs::read_to_string(expected)) else {
        return; // not UTF-8: left out of the count
    };
    tally.total += 1;
    match catch_unwind(|| sanu_format::rust(&text, 100)) {
        Err(_) => tally.panicked += 1,
        Ok(Err(_)) => tally.refused += 1,
        Ok(Ok(got)) => tally.identical += usize::from(got == want),
    }
}

#[test]
fn report_rust_test_set() {
    let tests = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/rust");
    let mut reference = Tally::default();
    let (source, target) = (
        tests.join("reference/source"),
        tests.join("reference/target"),
    );
    let mut sources = Vec::new();
    rs_files(&source, &mut sources);
    sources.sort();
    // A pair: source/X formats to target/X.
    for path in &sources {
        let expected = target.join(path.strip_prefix(&source).unwrap());
        run(path, &expected, &mut reference);
    }
    // A target with no source is already formatted: it must come out as it is.
    let mut targets = Vec::new();
    rs_files(&target, &mut targets);
    targets.sort();
    let lone = targets
        .iter()
        .filter(|path| !source.join(path.strip_prefix(&target).unwrap()).exists());
    let mut idempotent = Tally::default();
    for path in lone {
        run(path, path, &mut idempotent);
    }
    assert!(reference.total > 0 && idempotent.total > 0, "reference set is empty");

    let mut edge = Tally::default();
    let mut inputs = Vec::new();
    rs_files(&tests.join("edge"), &mut inputs);
    inputs.sort();
    for path in inputs.iter().filter(|p| !p.to_str().unwrap().contains(".expected.")) {
        let expected = path.with_extension("expected.100.rs");
        run(path, &expected, &mut edge);
    }
    assert!(edge.total > 0, "edge set is empty");

    for (name, t) in [
        ("reference pairs", &reference),
        ("reference target-only", &idempotent),
        ("edge", &edge),
    ] {
        println!(
            "rust {name}: {} files, {} identical to rustfmt at 100, {} refused, {} panicked",
            t.total, t.identical, t.refused, t.panicked
        );
    }
}

/// Which node kinds print through the stub over the reference fixtures and
/// the edge cases (and the files under `$SANU_RUST_EXTRA`) at widths 24, 40
/// and 100: any kind fails the test. Macro bodies that do not lay out and
/// `macro_rules!` keep their tokens, comments and all, through their own
/// rules, not the stub.
#[test]
fn report_stub_kinds() {
    let tests = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/rust");
    let mut files = Vec::new();
    rs_files(&tests.join("reference"), &mut files);
    rs_files(&tests.join("edge"), &mut files);
    // More files to count over, such as the real set written out to a
    // folder: `bin/format-compare` reads that one from git.
    if let Some(extra) = std::env::var_os("SANU_RUST_EXTRA") {
        rs_files(Path::new(&extra), &mut files);
    }
    files.sort();
    sanu_format::rust::stub_counts();
    for path in &files {
        let Ok(text) = fs::read_to_string(path) else {
            continue;
        };
        for width in [24, 40, 100] {
            let _ = catch_unwind(|| sanu_format::rust(&text, width));
        }
    }
    let counts = sanu_format::rust::stub_counts();
    for (kind, count) in &counts {
        println!("stub: {kind} {count}");
    }
    let claimed: Vec<&String> = counts.keys().collect();
    assert!(claimed.is_empty(), "kinds with no rule: {claimed:?}");
}

fn tests() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/rust")
}

/// The edge inputs, without their expected files.
fn edge_inputs() -> Vec<PathBuf> {
    let mut files = Vec::new();
    rs_files(&tests().join("edge"), &mut files);
    files.retain(|path| !path.to_str().unwrap().contains(".expected."));
    files.sort();
    assert!(!files.is_empty(), "edge set is empty");
    files
}

/// Every edge input and reference fixture that is UTF-8, as
/// `bin/format-compare` counts them: each source, and each target with no
/// source (a target with one is what its source should give).
fn all_inputs() -> Vec<(PathBuf, String)> {
    let mut files = edge_inputs();
    let (source, target) = (tests().join("reference/source"), tests().join("reference/target"));
    rs_files(&source, &mut files);
    let mut targets = Vec::new();
    rs_files(&target, &mut targets);
    files.extend(
        targets
            .into_iter()
            .filter(|path| !source.join(path.strip_prefix(&target).unwrap()).exists()),
    );
    files.sort();
    files
        .into_iter()
        .filter_map(|path| fs::read_to_string(&path).ok().map(|text| (path, text)))
        .collect()
}

/// The name of PATH under `tests/rust`.
fn name(path: &Path) -> String {
    path.strip_prefix(tests()).unwrap().display().to_string()
}

/// CHECK run over FILES on a few threads, each giving its failures as lines.
fn each(files: &[(PathBuf, String)], check: impl Fn(&Path, &str) -> Vec<String> + Sync) -> Vec<String> {
    let threads = std::thread::available_parallelism().map_or(4, |n| n.get()).min(8);
    let size = files.len().div_ceil(threads).max(1);
    std::thread::scope(|scope| {
        let check = &check;
        let handles: Vec<_> = files
            .chunks(size)
            .map(|chunk| {
                scope.spawn(move || {
                    chunk
                        .iter()
                        .flat_map(|(path, text)| check(path, text))
                        .collect::<Vec<_>>()
                })
            })
            .collect();
        handles.into_iter().flat_map(|handle| handle.join().unwrap()).collect()
    })
}

#[track_caller]
fn assert_none(failures: Vec<String>, what: &str) {
    assert!(
        failures.is_empty(),
        "{} {what}:\n{}",
        failures.len(),
        failures.iter().take(40).cloned().collect::<Vec<_>>().join("\n")
    );
}

#[test]
fn edge_cases_lay_out_as_their_expected_files() {
    let mut failures = Vec::new();
    for path in edge_inputs() {
        let text = fs::read_to_string(&path).unwrap();
        for width in [24, 40, 100] {
            let expected = path.with_extension(format!("expected.{width}.rs"));
            let Ok(want) = fs::read_to_string(&expected) else {
                failures.push(format!("{} has no expected file at {width}", name(&path)));
                continue;
            };
            match catch_unwind(|| sanu_format::rust(&text, width)) {
                Ok(Ok(got)) if got == want => {}
                Ok(Ok(_)) => failures.push(format!("{} differs at {width}", name(&path))),
                Ok(Err(why)) => failures.push(format!("{} refused at {width}: {}", name(&path), why.reason)),
                Err(_) => failures.push(format!("{} panicked at {width}", name(&path))),
            }
        }
    }
    assert_none(failures, "edge cases differ from their expected files (rerun `bin/format-compare rust --set edge --write-expected` and read the change)");
}

#[test]
fn a_second_pass_changes_nothing() {
    let failures = each(&all_inputs(), |path, text| {
        let mut failures = Vec::new();
        for width in [24, 40, 100, 320] {
            let once = match catch_unwind(AssertUnwindSafe(|| sanu_format::rust(text, width))) {
                Ok(Ok(once)) => once,
                Ok(Err(_)) => continue, // refused: shown as written
                Err(_) => {
                    failures.push(format!("{} panicked at {width}", name(path)));
                    continue;
                }
            };
            match catch_unwind(AssertUnwindSafe(|| sanu_format::rust(&once, width))) {
                Ok(Ok(twice)) if twice == once => {}
                _ => failures.push(format!("{} changes on a second pass at {width}", name(path))),
            }
        }
        failures
    });
    assert_none(failures, "files change on a second pass");
}

#[test]
fn no_line_runs_over_at_24_or_40_unless_it_cannot_break() {
    let failures = each(&all_inputs(), |path, text| {
        let mut failures = Vec::new();
        for width in [24, 40] {
            let Ok(Ok(out)) = catch_unwind(AssertUnwindSafe(|| sanu_format::rust(text, width))) else {
                continue; // a panic fails the second-pass test
            };
            match overlong(&out, width) {
                Ok(rows) => failures.extend(rows.iter().filter(|row| !row.cause.forced()).map(|row| {
                    format!("{} at {width}, line {}: {} columns", name(path), row.line, row.width)
                })),
                Err(why) => failures.push(format!("{} at {width}: {}", name(path), why.reason)),
            }
        }
        failures
    });
    assert_none(failures, "lines could break and run over the width");
}
