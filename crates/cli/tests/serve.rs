//! `sanu serve` answers a line of JSON for each request, in one process.

mod common;

use common::{SANU, folder, program, text};
use serde_json::{Value, json};
use std::io::{BufRead, BufReader, Write};
use std::process::{Child, ChildStdout, Stdio};
use std::time::{Duration, Instant};

const OLD: &str = "def total(items):\n    return sum(item.price for item in items)\n";
const NEW: &str = "def total(items, tax):\n    return sum(item.price * tax for item in items)\n";

/// A running `sanu serve`, which we send requests to one at a time.
struct Server {
    child: Child,
    answers: BufReader<ChildStdout>,
}

impl Server {
    fn start(name: &str, faults: bool) -> Server {
        let folder = folder(&format!("serve-{name}"));
        let mut command = program(SANU, &folder);
        if faults {
            command.env("SANU_FAULTS", "1");
        }
        let mut child = command
            .arg("serve")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        let answers = BufReader::new(child.stdout.take().unwrap());
        Server { child, answers }
    }

    fn send_line(&mut self, line: &str) -> Value {
        let input = self.child.stdin.as_mut().unwrap();
        writeln!(input, "{line}").unwrap();
        input.flush().unwrap();
        let mut answer = String::new();
        self.answers.read_line(&mut answer).unwrap();
        serde_json::from_str(&answer).unwrap_or_else(|_| panic!("not JSON: {answer:?}"))
    }

    fn send(&mut self, request: Value) -> Value {
        self.send_line(&request.to_string())
    }

    /// Ends stdin, and checks that the process ends well with nothing more to say.
    fn stop(mut self) {
        drop(self.child.stdin.take());
        let mut rest = String::new();
        std::io::Read::read_to_string(&mut self.answers, &mut rest).unwrap();
        assert_eq!(rest, "");
        let output = self.child.wait_with_output().unwrap();
        assert!(output.status.success(), "{output:?}");
        assert!(output.stderr.is_empty(), "{output:?}");
    }
}

fn request(id: Value, old: &str, new: &str, widths: &[u16]) -> Value {
    json!({"id": id, "path": "src/total.py", "old": old, "new": new, "widths": widths})
}

/// The text of each row's new cell.
fn new_lines(file: &Value) -> Vec<String> {
    let rows = file["rows"].as_array().unwrap().iter();
    let cells = rows.filter_map(|row| row["new"]["text"].as_str());
    cells.map(String::from).collect()
}

#[test]
fn one_process_answers_requests_in_turn() {
    let mut server = Server::start("in-turn", false);
    for id in 0..3 {
        let new = NEW.replace("tax", &format!("tax_{id}"));
        let answer = server.send(request(json!(id), OLD, &new, &[80]));
        assert_eq!(answer["id"], json!(id));
        let file = &answer["widths"]["80"];
        assert_eq!(file["status"], "changed");
        assert_eq!(file["language"], "python");
        assert_eq!(file["width"], 80);
        assert!(new_lines(file)[0].contains(&format!("tax_{id}")), "{file}");
    }
    server.stop();
}

#[test]
fn each_width_has_its_own_layout() {
    let mut server = Server::start("widths", false);
    let answer = server.send(request(json!({"pr": 7}), OLD, NEW, &[30, 60, 100]));
    assert_eq!(answer["id"], json!({"pr": 7}));
    let widths = answer["widths"].as_object().unwrap();
    assert_eq!(widths.len(), 3);
    for (key, file) in widths {
        assert_eq!(file["width"].to_string(), *key);
        let longest = new_lines(file)
            .iter()
            .map(|line| line.chars().count())
            .max();
        assert!(longest.unwrap() <= key.parse().unwrap(), "{file}");
    }
    assert_ne!(new_lines(&widths["30"]), new_lines(&widths["100"]));
    assert_eq!(new_lines(&widths["60"]), new_lines(&widths["100"]));
    server.stop();
}

/// Each width is what `sanu --json --width` writes for the same pair.
#[test]
fn a_width_is_what_json_gives() {
    let folder = folder("serve-same-as-json");
    std::fs::write(folder.join("old.py"), OLD).unwrap();
    std::fs::write(folder.join("new.py"), NEW).unwrap();
    let mut server = Server::start("same-as-json-server", false);
    let mut asked = request(json!(1), OLD, NEW, &[20, 62]);
    asked["path"] = json!("new.py");
    asked["old_path"] = json!("old.py");
    let answer = server.send(asked);
    for width in ["20", "62"] {
        let output = program(SANU, &folder)
            .args(["--json", "--width", width, "old.py", "new.py"])
            .output()
            .unwrap();
        let mut expected: Value = serde_json::from_str(&text(&output)).unwrap();
        // The command cannot know these are the names of one file, so no rename.
        assert_eq!(expected["status"], "changed");
        expected["status"] = json!("renamed");
        assert_eq!(answer["widths"][width], expected);
    }
    server.stop();
}

#[test]
fn an_empty_side_is_an_added_or_deleted_file() {
    let mut server = Server::start("added-deleted", false);
    let added = server.send(request(json!("added"), "", NEW, &[80]));
    let added = &added["widths"]["80"];
    assert_eq!(added["status"], "added");
    assert_eq!(added["old_path"], Value::Null);
    let rows = added["rows"].as_array().unwrap();
    assert!(
        rows.iter()
            .all(|row| row["old"].is_null() && row["new"]["changed"] == true)
    );

    let deleted = server.send(request(json!("deleted"), OLD, "", &[80]));
    let deleted = &deleted["widths"]["80"];
    assert_eq!(deleted["status"], "deleted");
    assert_eq!(deleted["path"], "src/total.py");
    let rows = deleted["rows"].as_array().unwrap();
    assert!(
        rows.iter()
            .all(|row| row["new"].is_null() && row["old"]["changed"] == true)
    );
    server.stop();
}

#[test]
fn a_bad_request_gets_an_error_and_the_next_one_an_answer() {
    let mut server = Server::start("bad", false);
    let answer = server.send_line("not json");
    assert_eq!(answer["id"], Value::Null);
    assert!(
        answer["error"].as_str().unwrap().contains("JSON"),
        "{answer}"
    );

    let answer = server.send(json!({"id": 2, "path": "a.py", "new": NEW, "widths": [80]}));
    assert_eq!(answer, json!({"id": 2, "error": "old is missing"}));

    let mut wrong = request(json!(3), OLD, NEW, &[80]);
    wrong["language"] = json!("cobol");
    let answer = server.send(wrong);
    assert_eq!(
        answer,
        json!({"id": 3, "error": "there is no language cobol"})
    );
    // A language this build leaves out is as unknown as cobol.
    #[cfg(not(feature = "lang-go"))]
    {
        let mut left_out = request(json!(3), OLD, NEW, &[80]);
        left_out["language"] = json!("go");
        let answer = server.send(left_out);
        assert_eq!(answer, json!({"id": 3, "error": "there is no language go"}));
    }

    let answer = server.send(request(json!(4), OLD, NEW, &[0]));
    assert_eq!(answer["id"], 4);
    assert!(answer["error"].is_string(), "{answer}");

    let answer = server.send(request(json!(5), OLD, NEW, &[80]));
    assert_eq!(answer["widths"]["80"]["language"], "python");
    server.stop();
}

#[cfg(feature = "lang-cpp")]
#[test]
fn a_header_picks_c_or_c_plus_plus_and_an_explicit_language_wins() {
    let mut server = Server::start("header", false);
    let old = "int f(int new) { return new; }\n";
    let new = "int f(int new) { return new + 1; }\n";
    let mut asked = request(json!(1), old, new, &[80]);
    asked["path"] = json!("value.h");
    let answer = server.send(asked.clone());
    assert_eq!(answer["widths"]["80"]["language"], "c");
    asked["language"] = json!("cpp");
    let answer = server.send(asked.clone());
    assert_eq!(answer["widths"]["80"]["language"], "cpp");
    asked["language"] = json!("c");
    asked["old"] = json!("class Box {};\n");
    asked["new"] = json!("class Box { int a; };\n");
    let answer = server.send(asked.clone());
    assert_eq!(answer["widths"]["80"]["language"], "c");
    asked.as_object_mut().unwrap().remove("language");
    let answer = server.send(asked);
    assert_eq!(answer["widths"]["80"]["language"], "cpp");
    server.stop();
}

#[test]
fn the_language_can_be_given() {
    let mut server = Server::start("language", false);
    let mut asked = request(json!(1), "let a = 1\n", "let a = 2\n", &[80]);
    asked["path"] = json!("notes.txt");
    let answer = server.send(asked.clone());
    assert_eq!(answer["widths"]["80"]["language"], Value::Null);
    asked["language"] = json!("typescript");
    let answer = server.send(asked);
    assert_eq!(answer["widths"]["80"]["language"], "typescript");
    assert_eq!(answer["widths"]["80"]["as_written"], Value::Null);
    server.stop();
}

#[test]
fn toml_path_and_override() {
    let mut server = Server::start("toml", false);
    for (old, new, path, old_path, status) in [
        ("", "a = 1\n", "new.toml", None, "added"),
        ("a = 1\n", "", "old.toml", None, "deleted"),
        (
            "a = 1\n",
            "a = 2\n",
            "new.toml",
            Some("old.toml"),
            "renamed",
        ),
        ("a = 1\n", "a = 2\n", "new.txt", Some("old.toml"), "renamed"),
    ] {
        let answer = server.send(json!({"id": 1, "old": old, "new": new, "path": path, "old_path": old_path, "widths": [80]}));
        assert_eq!(answer["widths"]["80"]["language"], "toml");
        assert_eq!(answer["widths"]["80"]["status"], status);
    }
    let answer = server.send(json!({"id": 2, "old": "a = 1\n", "new": "a = 2\n", "path": "notes.txt", "language": "toml", "widths": [80]}));
    assert_eq!(answer["widths"]["80"]["language"], "toml");
    server.stop();
}

#[test]
fn the_language_can_be_css() {
    let mut server = Server::start("language-css", false);
    let mut asked = request(json!(1), "a { color: red }\n", "a { color: blue }\n", &[80]);
    asked["path"] = json!("notes.txt");
    asked["language"] = json!("css");
    let answer = server.send(asked);
    assert_eq!(answer["widths"]["80"]["language"], "css");
    server.stop();
}

/// The marked tokens of each side, in order, without the layout.
fn marks(file: &Value) -> [Vec<String>; 2] {
    ["old", "new"].map(|side| {
        let mut found = vec![];
        for row in file["rows"].as_array().unwrap() {
            let cell = &row[side];
            let Some(tokens) = cell["tokens"].as_array() else {
                continue;
            };
            let text: Vec<u16> = cell["text"].as_str().unwrap().encode_utf16().collect();
            for token in tokens.iter().filter(|token| token["mark"] != "unchanged") {
                let start = token["start"].as_u64().unwrap() as usize;
                let end = token["end"].as_u64().unwrap() as usize;
                let place = (&token["line"], &token["col"]);
                let part = String::from_utf16(&text[start..end]).unwrap();
                found.push(format!(
                    "{part:?} {} at {}:{}",
                    token["mark"], place.0, place.1
                ));
            }
        }
        found
    })
}

/// One request with all of the viewers' widths: each lays the stylesheet out at its
/// width, and the edit has the same marks at every one.
#[test]
fn a_css_request_has_the_same_marks_at_every_width() {
    let old = "\
.card-header .navigation-list > .item:is(.active, .current) .icon {
  box-shadow: 0 0 0 1px var(--border), inset 0 1px 2px rgba(0, 0, 0, 0.2);
  color: red;
}
";
    let new = "\
.card-header .navigation-list .item:is(.active, .current) .icon {
  box-shadow: 0 0 0 1px var(--border), inset 0 1px 3px rgba(0, 0, 0, 0.2);
  color: blue;
  gap: 1px;
}
";
    let mut server = Server::start("css-widths", false);
    let widths = [40, 50, 62, 80, 100, 128];
    let mut asked = request(json!("css"), old, new, &widths);
    asked["path"] = json!("styles/cards.txt");
    asked["language"] = json!("css");
    let answer = server.send(asked);
    let files = answer["widths"].as_object().unwrap();
    assert_eq!(files.len(), widths.len());
    let expected = [
        vec![
            "\">\" \"removed\" at 1:30".to_string(),
            "\"2\" \"removed\" at 2:51".to_string(),
            // Difftastic reads `2px` as one, so its unit has a mark too.
            "\"px\" \"removed\" at 2:52".to_string(),
            "\"red\" \"removed\" at 3:9".to_string(),
        ],
        [
            "\" \" \"added\" at 1:29",
            "\"3\" \"added\" at 2:51",
            "\"px\" \"added\" at 2:52",
            "\"blue\" \"added\" at 3:9",
            "\"gap\" \"added\" at 4:2",
            "\":\" \"added\" at 4:5",
            "\"1\" \"added\" at 4:7",
            "\"px\" \"added\" at 4:8",
            "\";\" \"added\" at 4:10",
        ]
        .map(String::from)
        .to_vec(),
    ];
    for (width, file) in files {
        assert_eq!(file["language"], "css");
        assert_eq!(file["as_written"], Value::Null, "{width}");
        assert_eq!(file["formatting_only"], false);
        assert_eq!(marks(file), expected, "at {width}");
    }
    // The narrowest wraps the selector at its combinators and the shadow at its
    // comma; the widest has each on one line.
    let narrow = new_lines(&files["40"]);
    assert_eq!(
        narrow[..4],
        [
            ".card-header",
            "  .navigation-list",
            "  .item:is(.active, .current)",
            "  .icon {"
        ]
    );
    let wide = new_lines(&files["128"]);
    assert_eq!(
        wide[0],
        ".card-header .navigation-list .item:is(.active, .current) .icon {"
    );
    server.stop();
}

/// A Java pair at all of the viewers' widths: the call wraps where it must, and the
/// edit has the same marks and original positions at every width.
#[cfg(feature = "lang-java")]
#[test]
fn a_java_request_has_the_same_marks_at_every_width() {
    let old = "class Mail {\n    void deliver() {\n        send(limits, standard, requestID, retryPolicy, deadlineMillis);\n    }\n}\n";
    let new = old.replace("standard", "priority");
    let mut server = Server::start("java-widths", false);
    let widths = [40, 50, 62, 80, 100, 128];
    let mut asked = request(json!("java"), old, &new, &widths);
    asked["path"] = json!("src/Mail.java");
    let answer = server.send(asked);
    let files = answer["widths"].as_object().unwrap();
    assert_eq!(files.len(), widths.len());
    let expected = [
        vec!["\"standard\" \"removed\" at 3:21".to_string()],
        vec!["\"priority\" \"added\" at 3:21".to_string()],
    ];
    for (width, file) in files {
        assert_eq!(file["language"], "java");
        assert_eq!(file["as_written"], Value::Null, "{width}");
        assert_eq!(marks(file), expected, "at {width}");
    }
    assert_eq!(new_lines(&files["40"]).len(), 7);
    assert_eq!(new_lines(&files["128"]).len(), 5);
    server.stop();
}

#[cfg(feature = "lang-csharp")]
#[test]
fn csharp_sorts_usings_and_keeps_edit_origins_at_both_widths() {
    let old = "using Zebra;\nusing Aardvark;\nclass Mail { void Send() { Deliver(limits, standard, requestId, retryPolicy, deadline); } }\n";
    let new = old.replace("standard", "priority");
    let column = old.lines().nth(2).unwrap().find("standard").unwrap();
    let expected = [
        vec![format!("\"standard\" \"removed\" at 3:{column}")],
        vec![format!("\"priority\" \"added\" at 3:{column}")],
    ];
    let files = folder("csharp-command");
    std::fs::write(files.join("old.cs"), old).unwrap();
    std::fs::write(files.join("new.cs"), &new).unwrap();
    let mut server = Server::start("csharp", false);
    let answer = server.send(json!({
        "id": 1, "path": "new.cs", "old_path": "old.cs", "old": old, "new": new, "widths": [40, 80]
    }));
    for width in ["40", "80"] {
        let file = &answer["widths"][width];
        assert_eq!(file["language"], "csharp");
        assert!(file["as_written"].is_null(), "{file}");
        assert_eq!(marks(file), expected, "{width}");
        let mut using_lines = file["rows"]
            .as_array()
            .unwrap()
            .iter()
            .map(|row| &row["new"])
            .filter(|cell| {
                cell["text"]
                    .as_str()
                    .is_some_and(|text| text.starts_with("using "))
            });
        for (using, first_line) in [("using Aardvark;", 2), ("using Zebra;", 1)] {
            let cell = using_lines.next().unwrap();
            assert_eq!(cell["text"], using);
            assert_eq!(cell["first_line"], first_line);
        }
        assert!(using_lines.next().is_none());
        let output = program(SANU, &files)
            .args(["--json", "--width", width, "old.cs", "new.cs"])
            .output()
            .unwrap();
        let mut command: Value = serde_json::from_str(&text(&output)).unwrap();
        command["status"] = json!("renamed");
        assert_eq!(file, &command);
    }
    assert!(new_lines(&answer["widths"]["40"]).len() > new_lines(&answer["widths"]["80"]).len());

    let invalid = "class Mail { void Send( { } }";
    let answer = server.send(json!({
        "id": 2, "path": "Mail.cs", "old": old, "new": invalid, "widths": [40, 80]
    }));
    for width in ["40", "80"] {
        let file = &answer["widths"][width];
        assert_eq!(file["as_written"]["side"], "new", "{file}");
        assert!(
            file["as_written"]["reason"]
                .as_str()
                .is_some_and(|reason| !reason.is_empty())
        );
        assert_eq!(new_lines(file), [invalid]);
    }
    server.stop();
}

#[test]
fn a_crash_gives_the_text_as_written_and_the_next_request_works() {
    let mut server = Server::start("crash", true);
    let crashing = format!("{NEW}# sanu-fault: panic\n");
    let answer = server.send(request(json!(1), OLD, &crashing, &[40, 80]));
    for width in ["40", "80"] {
        let file = &answer["widths"][width];
        let reason = &file["as_written"]["reason"];
        assert_eq!(reason, "the formatter or the matcher crashed", "{file}");
        assert_eq!(file["matched_by"]["name"], "words");
    }
    let answer = server.send(request(json!(2), OLD, NEW, &[80]));
    assert_eq!(answer["widths"]["80"]["as_written"], Value::Null);
    assert_eq!(answer["widths"]["80"]["matched_by"]["name"], "difftastic");
    server.stop();
}

#[test]
fn fault_lines_do_nothing_without_the_setting() {
    let mut server = Server::start("no-faults", false);
    let new = format!("{NEW}# sanu-fault: panic\n");
    let answer = server.send(request(json!(1), OLD, &new, &[80]));
    assert_eq!(answer["widths"]["80"]["as_written"], Value::Null);
    server.stop();
}

#[test]
fn a_sleep_fault_delays_the_answer() {
    let mut server = Server::start("sleep", true);
    let new = format!("{NEW}# sanu-fault: sleep 400\n");
    let start = Instant::now();
    let answer = server.send(request(json!(1), OLD, &new, &[80]));
    assert!(start.elapsed() >= Duration::from_millis(400));
    assert_eq!(answer["widths"]["80"]["as_written"], Value::Null);
    server.stop();
}

/// Over the 50,000 bytes that send a request to `sanu serve-one`.
fn big(change: &str) -> String {
    let lines = (0..3000).map(|n| format!("value_{n} = compute({n}, {change})\n"));
    let text: String = lines.collect();
    assert!(text.len() > 50_000);
    text
}

#[test]
fn a_big_file_gets_an_answer_from_a_child() {
    let mut server = Server::start("big", false);
    let answer = server.send(request(json!(1), &big("1"), &big("2"), &[40, 80]));
    for width in ["40", "80"] {
        let file = &answer["widths"][width];
        assert_eq!(file["as_written"], Value::Null, "{width}");
        // Past difftastic's limits, but formatted, so not words as for a crash.
        assert_eq!(file["matched_by"]["name"], "plain_tokens");
        assert!(file["rows"].as_array().unwrap().len() >= 3000);
    }
    server.stop();
}

/// The overflow ends the child, and the server goes on.
#[test]
fn a_big_file_that_overflows_the_stack_is_shown_as_written() {
    let mut server = Server::start("big-overflow", true);
    let new = format!("{}# sanu-fault: overflow\n", big("2"));
    let answer = server.send(request(json!(1), &big("1"), &new, &[40, 80]));
    assert_eq!(answer["id"], 1);
    for width in ["40", "80"] {
        let file = &answer["widths"][width];
        let reason = &file["as_written"]["reason"];
        assert_eq!(reason, "the formatter or the matcher crashed", "{width}");
        assert_eq!(file["width"], width.parse::<u16>().unwrap());
    }
    let answer = server.send(request(json!(2), OLD, NEW, &[80]));
    assert_eq!(answer["widths"]["80"]["as_written"], Value::Null);
    server.stop();
}

#[test]
fn a_big_file_that_crashes_is_shown_as_written() {
    let mut server = Server::start("big-panic", true);
    let new = format!("{}# sanu-fault: panic\n", big("2"));
    let answer = server.send(request(json!(1), &big("1"), &new, &[80]));
    let reason = &answer["widths"]["80"]["as_written"]["reason"];
    assert_eq!(reason, "the formatter or the matcher crashed");
    let answer = server.send(request(json!(2), &big("1"), &big("2"), &[80]));
    assert_eq!(answer["widths"]["80"]["as_written"], Value::Null);
    server.stop();
}

#[test]
fn the_languages_op_lists_the_table() {
    let mut server = Server::start("languages-op", false);
    let answer = server.send(json!({"op": "languages"}));
    let list = answer.as_array().unwrap();
    let find = |name: &str| list.iter().find(|entry| entry["name"] == name).unwrap();
    assert_eq!(find("rust")["extensions"], json!([".rs"]));
    assert_eq!(find("rust")["viewers"], "on");
    assert_eq!(find("python")["extensions"], json!([".py", ".pyi"]));
    assert_eq!(find("typescript")["viewers"], "on");
    assert_eq!(find("tsx")["extensions"], json!([".tsx"]));
    assert_eq!(find("python")["viewers"], "on");
    #[cfg(feature = "lang-markdown")]
    {
        assert_eq!(find("markdown")["extensions"], json!([".md", ".markdown"]));
        assert_eq!(find("markdown")["viewers"], "as-written");
    }
    assert_eq!(find("tsx")["viewers"], "on");
    assert_eq!(
        find("javascript")["extensions"],
        json!([".js", ".mjs", ".cjs"])
    );
    assert_eq!(find("jsx")["extensions"], json!([".jsx"]));
    assert_eq!(find("javascript")["viewers"], "on");
    assert_eq!(find("jsx")["viewers"], "on");
    assert_eq!(find("toml")["viewers"], "on");
    assert_eq!(find("json")["viewers"], "on");
    #[cfg(feature = "all-languages")]
    {
        assert_eq!(find("java")["viewers"], "off");
        assert_eq!(find("cpp")["extensions"].as_array().unwrap().len(), 10);
    }
    #[cfg(not(feature = "lang-go"))]
    assert!(list.iter().all(|entry| entry["name"] != "go"));
    // A request without an op is answered as before.
    let answer = server.send(request(json!(1), OLD, NEW, &[80]));
    assert_eq!(answer["widths"]["80"]["status"], "changed");
    server.stop();
}

#[test]
fn a_present_empty_side_is_a_changed_file() {
    let mut server = Server::start("present", false);
    let mut asked = request(json!("new"), "", NEW, &[80]);
    asked["old_present"] = json!(true);
    let file = &server.send(asked)["widths"]["80"];
    assert_eq!(file["status"], "changed");
    let rows = file["rows"].as_array().unwrap();
    assert!(rows.iter().all(|row| row["old"].is_null()), "{file}");
    assert!(rows.iter().all(|row| row["new"]["changed"] == true));

    let mut asked = request(json!("old"), OLD, "", &[80]);
    asked["new_present"] = json!(true);
    let file = &server.send(asked)["widths"]["80"];
    assert_eq!(file["status"], "changed");
    assert_eq!(file["path"], "src/total.py");

    let mut asked = request(json!("flag"), "", NEW, &[80]);
    asked["old_present"] = json!(false);
    assert_eq!(server.send(asked)["widths"]["80"]["status"], "added");
    let mut asked = request(json!("bad"), "", NEW, &[80]);
    asked["old_present"] = json!("yes");
    assert!(server.send(asked)["error"].is_string());
    server.stop();
}

const HTML_OLD: &str =
    "<div>\n  <a class=\"button\" href=\"{{ url }}\" title=\"Save\">Go</a>\n</div>\n";
const HTML_NEW: &str =
    "<div>\n  <a class=\"button\" href=\"{{ url }}\" title=\"Save it\">Go</a>\n</div>\n";

#[test]
fn an_html_path_needs_no_override_and_a_path_with_no_extension_can_give_one() {
    let mut server = Server::start("html", false);
    let mut asked = request(json!(1), HTML_OLD, HTML_NEW, &[40, 80]);
    asked["path"] = json!("templates/card.html");
    let answer = server.send(asked.clone());
    for width in ["40", "80"] {
        assert_eq!(answer["widths"][width]["language"], "html");
        assert_eq!(answer["widths"][width]["as_written"], Value::Null);
    }

    asked["path"] = json!("templates/card");
    let answer = server.send(asked.clone());
    assert_eq!(answer["widths"]["80"]["language"], Value::Null);
    asked["language"] = json!("html");
    let answer = server.send(asked.clone());
    assert_eq!(answer["widths"]["80"]["language"], "html");
    assert_eq!(answer["widths"]["80"]["matched_by"]["name"], "words");

    // A rename keeps the language of the new path, and the override beats the path.
    asked["path"] = json!("templates/card.htm");
    asked["old_path"] = json!("templates/old.htm");
    asked["language"] = json!("typescript");
    let answer = server.send(asked.clone());
    assert_eq!(answer["widths"]["80"]["language"], "typescript");
    asked["language"] = Value::Null;
    let answer = server.send(asked);
    assert_eq!(answer["widths"]["80"]["language"], "html");
    assert_eq!(answer["widths"]["80"]["status"], "renamed");

    // The other languages go on as they did.
    let answer = server.send(request(json!(2), OLD, NEW, &[80]));
    assert_eq!(answer["widths"]["80"]["language"], "python");
    server.stop();
}

#[test]
fn javascript_names_and_matching_override_keep_the_path_mode() {
    let mut server = Server::start("javascript-modes", false);
    for (path, language) in [
        ("test.JS", "javascript"),
        ("test.MJS", "javascript"),
        ("test.CJS", "javascript"),
        ("test.JSX", "jsx"),
    ] {
        let text = "const value = 1;\n";
        let answer = server.send(json!({"id": path, "path": path, "language": language, "old": text, "new": "const value = 2;\n", "widths": [80]}));
        assert_eq!(answer["widths"]["80"]["language"], language, "{answer}");
    }
    let text = "with (object) { value = 1; }\n";
    let base = json!({"id": 1, "path": "test.cjs", "old": text, "new": "with (object) { value = 2; }\n", "widths": [80]});
    let inferred = server.send(base.clone());
    let mut overridden = base;
    overridden["language"] = json!("javascript");
    let explicit = server.send(overridden);
    assert_eq!(inferred["widths"], explicit["widths"]);
    assert!(
        explicit["widths"]["80"]["as_written"].is_null(),
        "{explicit}"
    );
    let module = server.send(json!({"id": 2, "path": "test.mjs", "language": "javascript", "old": text, "new": "with (object) { value = 2; }\n", "widths": [80]}));
    assert!(module["widths"]["80"]["as_written"].is_object(), "{module}");
    server.stop();
}

const OLD_JSON: &str = "{\"retries\": 2, \"hosts\": [\"alpha\", \"beta\"], \"log\": true}\n";
const NEW_JSON: &str =
    "{\n  \"retries\": 3,\n  \"hosts\": [\"alpha\", \"gamma\", \"beta\"],\n  \"log\": true\n}\n";

fn json_request(id: &str, path: &str, old: &str, new: &str) -> Value {
    json!({"id": id, "path": path, "old": old, "new": new, "widths": [40]})
}

#[test]
fn json_goes_by_the_path_in_any_case_or_by_its_name() {
    let mut server = Server::start("json-language", false);
    for path in ["config/a.json", "A.JSON"] {
        let answer = server.send(json_request(path, path, OLD_JSON, NEW_JSON));
        assert_eq!(answer["widths"]["40"]["language"], "json", "{path}");
        assert_eq!(answer["widths"]["40"]["as_written"], Value::Null, "{path}");
    }
    let mut asked = json_request("notes", "notes.txt", OLD_JSON, NEW_JSON);
    assert_eq!(
        server.send(asked.clone())["widths"]["40"]["language"],
        Value::Null
    );
    asked["language"] = json!("json");
    let file = &server.send(asked)["widths"]["40"];
    assert_eq!(file["language"], "json");
    assert_eq!(file["as_written"], Value::Null);
    server.stop();
}

#[test]
fn an_empty_json_file_that_is_there_is_a_syntax_error() {
    let mut server = Server::start("json-present", false);
    for (side, mut asked) in [
        ("old", json_request("old", "a.json", "", NEW_JSON)),
        ("new", json_request("new", "a.json", OLD_JSON, "")),
    ] {
        asked[format!("{side}_present")] = json!(true);
        let file = &server.send(asked)["widths"]["40"];
        assert_eq!(file["status"], "changed");
        assert_eq!(file["as_written"]["side"], side);
        let reason = file["as_written"]["reason"].as_str().unwrap();
        assert!(reason.contains("syntax error at line 1"), "{reason}");
    }
    // Left out, or false, an empty side is a file that is not there.
    for present in [Value::Null, json!(false)] {
        let mut asked = json_request("added", "a.json", "", NEW_JSON);
        asked["old_present"] = present;
        let file = &server.send(asked)["widths"]["40"];
        assert_eq!(file["status"], "added");
        assert_eq!(file["as_written"], Value::Null);
        assert_eq!(new_lines(file)[1], "  \"retries\": 3,");
    }
    let file = &server.send(json_request("deleted", "a.json", OLD_JSON, ""))["widths"]["40"];
    assert_eq!(file["status"], "deleted");
    assert_eq!(file["as_written"], Value::Null);
    server.stop();
}

/// Each row's text and marked tokens on both sides, from what `--json` writes.
fn marked_rows(file: &Value) -> Vec<[(String, Vec<String>); 2]> {
    let cell = |cell: &Value| {
        if cell.is_null() {
            return (String::from("-"), vec![]);
        }
        let text = cell["text"].as_str().unwrap();
        let units: Vec<u16> = text.encode_utf16().collect();
        let tokens = cell["tokens"].as_array().unwrap().iter();
        let marked = tokens
            .filter(|token| token["mark"] != "unchanged")
            .map(|token| {
                let at = |name: &str| token[name].as_u64().unwrap() as usize;
                String::from_utf16(&units[at("start")..at("end")]).unwrap()
            });
        (text.to_string(), marked.collect())
    };
    let rows = file["rows"].as_array().unwrap().iter();
    rows.map(|row| [cell(&row["old"]), cell(&row["new"])])
        .collect()
}

#[test]
fn the_library_the_command_and_serve_agree_on_json() {
    use sanu::diff::{Options, Pair};
    use sanu::language::Language;
    use sanu::marks::Mark;
    use sanu::rows::Cell;

    let old = "{\"name\": \"šanû 😀\", \"sizes\": [1, 2, 3], \"lid\": {\"open\": false}}\n";
    let new = "{\"name\": \"šanû 😀\", \"sizes\": [1, 2, 3, 4], \"lid\": {\"open\": true}}\n";
    let width = 40;
    let pair = Pair::new(old, new, Some(Language::Json), Options::default());
    let library = pair.at(width);
    let cell = |cell: &Option<Cell>| match cell {
        None => (String::from("-"), vec![]),
        Some(cell) => {
            let tokens = cell.tokens.iter();
            let marked = tokens.filter(|token| token.mark != Mark::Unchanged);
            let marked = marked.map(|token| cell.text[token.range.clone()].to_string());
            (cell.text.clone(), marked.collect())
        }
    };
    let library: Vec<[(String, Vec<String>); 2]> = library
        .rows
        .iter()
        .map(|row| [cell(&row.old), cell(&row.new)])
        .collect();
    assert!(library.len() > 3, "{library:?}");

    let folder = folder("json-agree");
    std::fs::write(folder.join("old.json"), old).unwrap();
    std::fs::write(folder.join("new.json"), new).unwrap();
    let output = program(SANU, &folder)
        .args([
            "--json",
            "--width",
            &width.to_string(),
            "old.json",
            "new.json",
        ])
        .output()
        .unwrap();
    let command: Value = serde_json::from_str(&text(&output)).unwrap();

    let mut server = Server::start("json-agree", false);
    let mut asked = json_request("agree", "new.json", old, new);
    asked["widths"] = json!([width]);
    let served = server.send(asked);
    let served = &served["widths"][width.to_string()];
    server.stop();

    for name in [
        "language",
        "formatting_only",
        "as_written",
        "matched_by",
        "rows",
    ] {
        assert_eq!(command[name], served[name], "{name}");
    }
    assert_eq!(command["language"], "json");
    assert_eq!(marked_rows(&command), library);
}

#[cfg(feature = "lang-markdown")]
#[test]
fn markdown_files_work_by_name_and_by_path() {
    let mut server = Server::start("markdown-serve", false);
    for (old, new, path, status) in [
        ("", "A paragraph", "new.md", "added"),
        ("Gone", "", "gone.markdown", "deleted"),
        ("Old title", "New title", "new.md", "renamed"),
        ("Old title", "New title", "notes.txt", "changed"),
    ] {
        let mut asked = request(json!(status), old, new, &[40, 62]);
        asked["path"] = json!(path);
        if status == "renamed" {
            asked["old_path"] = json!("old.markdown");
        }
        if status == "changed" {
            asked["language"] = json!("markdown");
        }
        let answer = server.send(asked);
        for width in ["40", "62"] {
            let file = &answer["widths"][width];
            assert_eq!(file["status"], status);
            assert_eq!(file["language"], "markdown");
            assert!(file["as_written"].is_null());
        }
    }
    server.stop();
}

const NESTED: &str = "def f(items):\n    if items:\n        for item in items:\n            print(item, 'a long string that goes past sixty-two columns')\n";

#[test]
fn indent_sets_the_spaces_to_a_python_level() {
    let mut server = Server::start("indent", false);
    let mut two = request(json!(1), NESTED, NESTED, &[62]);
    two["indent"] = json!(2);
    let answer = server.send(two);
    let lines = new_lines(&answer["widths"]["62"]);
    assert!(
        lines.iter().any(|line| line.starts_with("    for item")),
        "{lines:?}"
    );
    assert!(
        lines.iter().any(|line| line.starts_with("      print(")),
        "{lines:?}"
    );

    let answer = server.send(request(json!(2), NESTED, NESTED, &[62]));
    let lines = new_lines(&answer["widths"]["62"]);
    assert!(
        lines
            .iter()
            .any(|line| line.starts_with("        for item")),
        "{lines:?}"
    );

    for bad in [json!(3), json!("2"), json!(-2)] {
        let mut wrong = request(json!(3), NESTED, NESTED, &[62]);
        wrong["indent"] = bad;
        let answer = server.send(wrong);
        assert_eq!(answer, json!({"id": 3, "error": "indent must be 2 or 4"}));
    }
    server.stop();
}
