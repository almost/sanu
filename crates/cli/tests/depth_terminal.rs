//! How the terminal shows Python code that went deeper or shallower in its blocks.

mod common;

use common::{SANU, folder, lines, program, text};
use std::path::PathBuf;
use std::process::Output;

struct Pair {
    folder: PathBuf,
    names: [String; 2],
}

fn pair(test: &str, old: &str, new: &str) -> Pair {
    let folder = folder(test);
    let names = ["old", "new"].map(|side| format!("{side}.py"));
    std::fs::write(folder.join(&names[0]), old).unwrap();
    std::fs::write(folder.join(&names[1]), new).unwrap();
    Pair { folder, names }
}

impl Pair {
    fn run(&self, columns: usize, options: &[&str]) -> Output {
        let mut command = program(SANU, &self.folder);
        command.env("COLUMNS", columns.to_string());
        command.args(options).args(&self.names);
        command.output().unwrap()
    }
}

const PLAIN: &str = "\
import os

send()
done()
";

const WRAPPED: &str = "\
import os

if ready:
    send()
done()
";

fn split(left: &[&str], right: &[&str]) -> Vec<String> {
    let rows = left.iter().zip(right);
    rows.map(|(left, right)| format!("{left:<63} │ {right}").trim_end().to_string())
        .collect()
}

fn trimmed(output: &Output) -> Vec<String> {
    lines(output)
        .iter()
        .map(|line| line.trim_end().to_string())
        .collect()
}

#[test]
fn a_wrapped_line_has_an_arrow_on_both_sides() {
    let pair = pair("depth_wrapped_two", PLAIN, WRAPPED);
    let left = ["  1   import os", "", "", "  3 → send()", "  4   done()"];
    let right = [
        "  1   import os",
        "",
        "  3 + if ready:",
        "  4 →     send()",
        "  5   done()",
    ];
    assert_eq!(trimmed(&pair.run(130, &[])), split(&left, &right));
}

#[test]
fn an_unwrapped_line_has_a_left_arrow_on_both_sides() {
    let pair = pair("depth_unwrapped_two", WRAPPED, PLAIN);
    let left = [
        "  1   import os",
        "",
        "  3 - if ready:",
        "  4 ←     send()",
        "  5   done()",
    ];
    let right = ["  1   import os", "", "", "  3 ← send()", "  4   done()"];
    assert_eq!(trimmed(&pair.run(130, &[])), split(&left, &right));
}

#[test]
fn one_column_shows_a_line_that_only_went_deeper_once_with_both_numbers() {
    let pair = pair("depth_wrapped_one", PLAIN, WRAPPED);
    let expected = [
        "  1   1   import os",
        "",
        "      3 + if ready:",
        "  3   4 →     send()",
        "  4   5   done()",
    ];
    assert_eq!(lines(&pair.run(80, &[])), expected);
}

#[test]
fn one_column_shows_a_line_that_only_went_shallower_once_with_both_numbers() {
    let pair = pair("depth_unwrapped_one", WRAPPED, PLAIN);
    let expected = [
        "  1   1   import os",
        "",
        "  3     - if ready:",
        "  4   3 ← send()",
        "  5   4   done()",
    ];
    assert_eq!(lines(&pair.run(80, &[])), expected);
}

#[test]
fn a_line_that_also_changed_keeps_its_edit_sign_and_marks() {
    let pair = pair(
        "depth_and_edit",
        &PLAIN.replace("send()", "send(1)"),
        &WRAPPED.replace("send()", "send(2)"),
    );
    let expected = [
        "  1   1   import os",
        "",
        "  3     -→send(1)",
        "               ^",
        "      3 + if ready:",
        "      4 +→    send(2)",
        "                   ^",
        "  4   5   done()",
    ];
    assert_eq!(lines(&pair.run(80, &[])), expected);
}

#[test]
fn colour_puts_a_quiet_band_behind_the_indentation() {
    let pair = pair("depth_colour", PLAIN, WRAPPED);
    let coloured = text(&pair.run(80, &["--color=always"]));
    assert!(
        coloured.contains("\x1b[2m  3   4\x1b[0m\x1b[34m →\x1b[0m \x1b[100m    \x1b[0msend()"),
        "{coloured}"
    );
    // Neither red nor green: the line did not change.
    let line = coloured.lines().find(|line| line.contains("send")).unwrap();
    assert!(!line.contains("31m") && !line.contains("32m"), "{line}");
    // Without colour the arrow still says it, and the code is as it was written.
    let plain = lines(&pair.run(80, &["--color=never"]));
    assert!(
        plain.contains(&"  3   4 →     send()".to_string()),
        "{plain:?}"
    );
    let coloured = lines(&pair.run(130, &["--color=always"]));
    assert!(
        coloured
            .iter()
            .any(|line| line.contains("\x1b[100m    \x1b[0msend()"))
    );
}

#[test]
fn hidden_context_keeps_every_line_that_went_deeper() {
    let filler = |from: usize| -> String {
        (from..from + 20)
            .map(|at| format!("value_{at} = {at}\n"))
            .collect()
    };
    let body: String = (0..10).map(|at| format!("call_{at}()\n")).collect();
    let indented: String = body.lines().map(|line| format!("    {line}\n")).collect();
    let old = format!("{}{body}{}", filler(0), filler(20));
    let new = format!("{}if ready:\n{indented}{}", filler(0), filler(20));
    let pair = pair("depth_hidden_context", &old, &new);
    let shown = lines(&pair.run(80, &[]));
    assert_eq!(shown[0], "··· 17 lines with no change", "{shown:?}");
    assert_eq!(shown.last().unwrap(), "··· 17 lines with no change");
    for at in 0..10 {
        let line = format!("{:>3} {:>3} →     call_{at}()", 21 + at, 22 + at);
        assert!(shown.contains(&line), "{line} in {shown:?}");
    }
    // Three rows of context after the last line that went deeper.
    assert_eq!(shown[shown.len() - 2], " 33  34   value_22 = 22");
}
