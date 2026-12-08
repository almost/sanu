//! A Python line that moved into a block carries `indent_change` in `--json` and
//! in `sanu serve`, and a file with only that change counts as changed.

mod common;

use common::{SANU, folder, program, text};
use serde_json::{Value, json};
use std::io::{BufRead, BufReader, Write};
use std::process::Stdio;

const OLD: &str = "import os\nfirst()\nsecond()\nlast()\n";
const NEW: &str = "import os\nif ready:\n    first()\n    second()\nlast()\n";

/// Checks the rows of one file: the two wrapped lines have `indent_change` 1 on
/// both cells, and no other cell has the key.
fn check(file: &Value) {
    assert_eq!(file["status"], "changed");
    assert_eq!(file["formatting_only"], false);
    let rows = file["rows"].as_array().unwrap();
    let mut found = vec![];
    for row in rows {
        let cells = [&row["old"], &row["new"]];
        let depth: Vec<bool> = cells
            .iter()
            .filter(|cell| !cell.is_null())
            .map(|cell| cell.get("indent_change") == Some(&json!(1)))
            .collect();
        for cell in cells.iter().filter(|cell| !cell.is_null()) {
            assert!(
                cell.get("indent_change").is_none_or(|v| v == &json!(1)),
                "{cell}"
            );
        }
        if depth.contains(&true) {
            assert!(depth.iter().all(|d| *d), "both cells: {row}");
            assert_eq!(depth.len(), 2, "{row}");
            // A row whose only change is depth is not marked changed.
            assert_eq!(row["new"]["changed"], false, "{row}");
            found.push(row["new"]["text"].as_str().unwrap().trim().to_string());
        }
    }
    assert_eq!(found, ["first()", "second()"]);
}

#[test]
fn json_carries_indent_change() {
    let folder = folder("depth-json");
    std::fs::write(folder.join("old.py"), OLD).unwrap();
    std::fs::write(folder.join("new.py"), NEW).unwrap();
    let mut command = program(SANU, &folder);
    let output = command
        .env("COLUMNS", "80")
        .args(["--json", "old.py", "new.py"])
        .output()
        .unwrap();
    let file: Value = serde_json::from_str(&text(&output)).unwrap();
    check(&file);
}

#[test]
fn serve_carries_indent_change() {
    let folder = folder("depth-serve");
    let mut child = program(SANU, &folder)
        .arg("serve")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let mut answers = BufReader::new(child.stdout.take().unwrap());
    let request = json!({"id": 1, "path": "a.py", "old": OLD, "new": NEW, "widths": [80]});
    let input = child.stdin.as_mut().unwrap();
    writeln!(input, "{request}").unwrap();
    input.flush().unwrap();
    let mut line = String::new();
    answers.read_line(&mut line).unwrap();
    let answer: Value = serde_json::from_str(&line).unwrap();
    check(&answer["widths"]["80"]);
    drop(child.stdin.take());
    let output = child.wait_with_output().unwrap();
    assert!(output.status.success(), "{output:?}");
}
