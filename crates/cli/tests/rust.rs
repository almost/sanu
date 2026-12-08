//! CLI and server entry points for Rust.
mod common;

use common::{SANU, folder, program, text};
use serde_json::{Value, json};
use std::io::Write;
use std::path::Path;
use std::process::Stdio;

fn serve_widths(dir: &Path, requests: &[Value]) -> Vec<Value> {
    let mut child = program(SANU, dir)
        .arg("serve")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let mut stdin = child.stdin.take().unwrap();
    for request in requests {
        writeln!(stdin, "{request}").unwrap();
    }
    drop(stdin);
    let out = text(&child.wait_with_output().unwrap());
    out.lines()
        .map(|line| serde_json::from_str::<Value>(line).unwrap()["widths"].clone())
        .collect()
}

fn serve(dir: &Path, requests: &[Value]) -> Vec<Value> {
    serve_widths(dir, requests)
        .into_iter()
        .map(|widths| widths["80"].clone())
        .collect()
}

fn request(path: &str, old: &str, new: &str) -> Value {
    json!({"id":1, "path": path, "old":old, "new":new, "widths":[80]})
}

#[test]
fn cli_and_both_server_selectors_format_rust_in_a_project_with_its_own_config() {
    let dir = folder("rust-selectors");
    std::fs::write(dir.join("rustfmt.toml"), "this is invalid TOML").unwrap();
    let old = "fn run(){ old_name() }";
    let new = "fn run(){ new_name() }";
    std::fs::write(dir.join("old.rs"), old).unwrap();
    std::fs::write(dir.join("new.rs"), new).unwrap();
    let cli = program(SANU, &dir)
        .args(["--json", "old.rs", "new.rs"])
        .output()
        .unwrap();
    let cli: Value = serde_json::from_str(&text(&cli)).unwrap();
    let by_path = request("file.rs", old, new);
    let mut by_language = request("file.txt", old, new);
    by_language["language"] = json!("rust");
    for file in std::iter::once(cli).chain(serve(&dir, &[by_path, by_language])) {
        assert_eq!(file["language"], "rust");
        assert_eq!(file["as_written"], Value::Null);
        assert_eq!(file["matched_by"]["name"], "difftastic");
        assert!(
            file["rows"]
                .as_array()
                .unwrap()
                .iter()
                .any(|r| r["new"]["changed"] == true)
        );
    }
}

/// The formatter cannot read a default field value, which Šanû's parser accepts.
const UNREADABLE: &str = "struct S { a: u8 = 1 }";

#[test]
fn a_formatter_failure_affects_only_rust() {
    let dir = folder("rust-formatter-fails-alone");
    let requests = [
        request("a.rs", "struct S { a: u8 }", UNREADABLE),
        request("a.py", "value=1", "value=2"),
        request("a.ts", "let value=1", "let value=2"),
    ];
    let results = serve(&dir, &requests);
    assert_eq!(results[0]["as_written"]["side"], "new");
    assert!(
        results[0]["as_written"]["reason"]
            .as_str()
            .unwrap()
            .contains("the formatter failed")
    );
    assert_eq!(results[0]["rows"][0]["new"]["text"], UNREADABLE);
    for file in &results[1..] {
        assert_eq!(file["as_written"], Value::Null);
    }
}

#[test]
fn formatter_errors_name_the_failing_side_and_keep_both_originals() {
    let dir = folder("rust-formatter-fails");
    let [file]: [Value; 1] = serve(&dir, &[request("a.rs", "fn old(){}", UNREADABLE)])
        .try_into()
        .unwrap();
    assert_eq!(file["as_written"]["side"], "new");
    assert!(
        file["as_written"]["reason"]
            .as_str()
            .unwrap()
            .contains("the formatter failed at line 1")
    );
    let rows = file["rows"].as_array().unwrap();
    for (side, original) in [("old", "fn old(){}"), ("new", UNREADABLE)] {
        let texts: Vec<_> = rows.iter().filter_map(|row| row[side]["text"].as_str()).collect();
        assert_eq!(texts, [original]);
    }
}

#[test]
fn a_failure_matches_the_originals_at_each_width() {
    let dir = folder("rust-formatter-fails-widths");
    let old = "struct S { old_name: u8 = 1 }";
    let new = "struct S { new_name: u8 = 1 }";
    let mut request = request("a.rs", old, new);
    request["widths"] = json!([62, 80]);
    let widths = serve_widths(&dir, &[request]).pop().unwrap();
    for width in ["62", "80"] {
        let at = &widths[width];
        assert_eq!(at["as_written"]["side"], "old", "width {width}");
        let row = &at["rows"][0];
        assert_eq!(row["old"]["text"], old);
        assert_eq!(row["new"]["text"], new);
        for (side, mark) in [("old", "removed"), ("new", "added")] {
            let marked: Vec<_> = row[side]["tokens"]
                .as_array()
                .unwrap()
                .iter()
                .filter(|t| t["mark"] == mark)
                .collect();
            assert_eq!(marked.len(), 1);
            assert_eq!(marked[0]["col"], 11);
        }
    }
}
