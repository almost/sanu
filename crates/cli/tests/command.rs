//! What someone sees who runs `sanu OLD NEW`.

mod common;

use common::{SANU, folder, lines, program, text};
use serde_json::{Value, json};
use std::io::Read;
use std::path::PathBuf;
use std::process::{Command, Output, Stdio};

struct Pair {
    folder: PathBuf,
    names: [String; 2],
}

fn pair(test: &str, ending: &str, old: &str, new: &str) -> Pair {
    let folder = folder(test);
    let names = ["old", "new"].map(|side| format!("{side}.{ending}"));
    std::fs::write(folder.join(&names[0]), old).unwrap();
    std::fs::write(folder.join(&names[1]), new).unwrap();
    Pair { folder, names }
}

impl Pair {
    fn command(&self, columns: usize, options: &[&str]) -> Command {
        let mut command = program(SANU, &self.folder);
        command.env("COLUMNS", columns.to_string());
        command.args(options).args(&self.names);
        command
    }

    fn run(&self, columns: usize, options: &[&str]) -> Output {
        self.command(columns, options).output().unwrap()
    }
}

const OLD: &str = "\
import os


def greet(name):
    return 'Hello ' + name


def area(width, height):
    return width * height


def paint(wall):
    size = area(wall.width, wall.height)
    return size * COATS
";

const NEW: &str = "\
import os


def greet(name):
    return \"Hello \" + name


def area(width, height):
    return width * height


def paint(wall):
    size = area(wall.width, wall.depth)
    log(size)
    return size * COATS
";

#[test]
fn toml_shows_a_line_ending_change_inside_a_string() {
    let old = "label = '''first\r\nsecond'''\r\n";
    let pair = pair("toml-string-crlf", "toml", old, &old.replace("\r\n", "\n"));
    let output = text(&pair.run(80, &[]));
    assert!(output.contains("first"), "{output}");
}

#[test]
fn toml_command_and_json_detect_both_sides() {
    let pair = pair("toml-command", "toml", "a=1\n", "a = 1\n");
    assert_eq!(lines(&pair.run(80, &[])), ["Formatting only"]);
    for paths in [["/dev/null", "new.toml"], ["old.toml", "/dev/null"]] {
        let output = program(SANU, &pair.folder)
            .args(["--json", paths[0], paths[1]])
            .output()
            .unwrap();
        let file: Value = serde_json::from_str(&text(&output)).unwrap();
        assert_eq!(file["language"], "toml");
    }
}

#[test]
fn one_column_shows_the_change_and_what_is_round_it() {
    let pair = pair("one_column", "py", OLD, NEW);
    let expected = [
        "··· 9 lines with no change",
        "",
        "",
        " 12  12   def paint(wall):",
        " 13     -     size = area(wall.width, wall.height)",
        "                                           ^^^^^^",
        "     13 +     size = area(wall.width, wall.depth)",
        "                                           ^^^^^",
        "     14 +     log(size)",
        " 14  15       return size * COATS",
    ];
    assert_eq!(lines(&pair.run(80, &[])), expected);
}

#[test]
fn a_wide_terminal_shows_both_sides() {
    let pair = pair("both_sides", "py", OLD, NEW);
    let left = [
        "",
        "",
        " 12   def paint(wall):",
        " 13 -     size = area(wall.width, wall.height)",
        "                                       ^^^^^^",
        "",
        " 14       return size * COATS",
    ];
    let right = [
        "",
        "",
        "  12   def paint(wall):",
        "  13 +     size = area(wall.width, wall.depth)",
        "                                        ^^^^^",
        "  14 +     log(size)",
        "  15       return size * COATS",
    ];
    let rows = left.iter().zip(right);
    let rows = rows.map(|(left, right)| format!("{left:<63} │{right}"));
    let expected: Vec<String> = ["··· 9 lines with no change".to_string()]
        .into_iter()
        .chain(rows)
        .collect();
    assert_eq!(lines(&pair.run(130, &[])), expected);
}

#[test]
fn a_width_is_for_the_code_and_gives_two_sides_only_when_they_fit() {
    let old = "call(first_argument, second_argument, 1)\n";
    let pair = pair("width", "py", old, &old.replace('1', "2"));
    let narrow = lines(&pair.run(60, &["--width", "30"]));
    assert_eq!(
        narrow,
        [
            "  1   1   call(",
            "  1   1       first_argument,",
            "  1   1       second_argument,",
            "  1     -     1,",
            "      1 +     2,",
            "  1   1   )",
        ]
    );
    let is_split = |columns, options: &[&str]| text(&pair.run(columns, options)).contains('│');
    // Two sides of 30 take 60 columns of code, 12 of numbers and signs, and 3 between.
    assert!(!is_split(74, &["--width=30"]));
    assert!(is_split(75, &["--width=30"]));
}

#[test]
fn a_change_of_layout_takes_one_line() {
    let pair = pair("layout", "py", "x = [1,\n  2]\n", "x = [1, 2]\n");
    assert_eq!(lines(&pair.run(80, &[])), ["Formatting only"]);
    let same = [&pair.names[0], &pair.names[0]];
    let same = program(SANU, &pair.folder).args(same).output().unwrap();
    assert_eq!(lines(&same), ["No changes"]);
}

#[test]
fn line_endings_are_not_called_the_same() {
    let pair = pair("line_endings", "txt", "a\r\nb\r\n", "a\nb\n");
    assert_eq!(lines(&pair.run(80, &[])), ["Only the line endings changed"]);
}

#[test]
fn a_file_that_we_cannot_format_says_why() {
    let broken = pair("broken", "py", "x = 1\n", "x = (2\n");
    let shown = lines(&broken.run(80, &[]));
    assert!(
        shown[0].starts_with("Shown as written: new side, syntax error at line 2"),
        "{shown:?}"
    );
    assert_eq!(
        shown[1..],
        [
            "  1     - x = 1",
            "              ^",
            "      1 + x = (2",
            "              ^^"
        ]
    );

    let unknown = pair("unknown", "txt", "one two\n", "one three\n");
    let shown = lines(&unknown.run(80, &[]));
    assert_eq!(shown[0], "Shown as written: we cannot format this language");
}

#[test]
fn a_plain_match_says_why() {
    let sum = |count| format!("x = {}1\n", "a + ".repeat(count));
    let pair = pair("plain_match", "ts", &sum(5000), &sum(5001));
    let shown = lines(&pair.run(80, &[]));
    assert_eq!(
        shown[0],
        "Matched by a plain token diff: the code is nested too deeply"
    );
}

#[test]
fn colour_is_for_people() {
    let pair = pair("colour", "py", "x = old\n", "x = new\n");
    let has_colour = |options: &[&str], variables: &[(&str, &str)]| {
        let mut command = pair.command(80, options);
        command.envs(variables.iter().copied());
        text(&command.output().unwrap()).contains('\x1b')
    };
    assert!(!has_colour(&[], &[]), "the output goes to a file");
    assert!(has_colour(&[], &[("GIT_PAGER_IN_USE", "true")]));
    let no_colour = [("GIT_PAGER_IN_USE", "true"), ("NO_COLOR", "1")];
    assert!(!has_colour(&[], &no_colour));
    assert!(has_colour(&["--color=always"], &no_colour));
    assert!(!has_colour(&["--color=never"], &no_colour[..1]));
    let coloured = text(&pair.run(80, &["--color", "always"]));
    assert!(
        coloured.contains("x = \x1b[1;4;31mold\x1b[0m"),
        "{coloured}"
    );
    assert!(
        coloured.contains("x = \x1b[1;4;32mnew\x1b[0m"),
        "{coloured}"
    );
}

#[test]
fn a_space_that_changed_can_be_seen() {
    let pair = pair("space", "txt", "a b\n", "a  b\n");
    let coloured = text(&pair.run(80, &["--color=always"]));
    assert!(coloured.contains("a\x1b[42m  \x1b[0mb"), "{coloured}");
}

#[test]
fn wide_characters_and_tabs_keep_the_sides_apart() {
    let pair = pair("wide", "txt", "日本語\tx\n", "日本語\ty\n");
    let shown = lines(&pair.run(130, &[]));
    let space = " ".repeat(48);
    assert_eq!(
        shown[1..],
        [
            format!("  1 - 日本語  x{space} │   1 + 日本語  y"),
            format!("              ^{space} │               ^"),
        ]
    );
}

#[test]
fn a_long_line_wraps_under_its_own_side() {
    let old = "# one two three four five six seven eight\n";
    let pair = pair("wrap", "py", old, &old.replace("six", "6"));
    assert_eq!(
        lines(&pair.run(60, &["--width", "20"])),
        [
            "  1 - # one two three      │   1 + # one two three ",
            "        four five six      │         four five 6 seven ",
            "                  ^^^      │                   ^",
            "        seven eight        │         eight",
        ]
    );
    // Even where a character is wider than the side, nothing is lost and nothing hangs.
    let narrowest = text(&pair.run(60, &["--width=1"]));
    assert_eq!(narrowest.matches('v').count(), 4);
}

#[test]
fn codes_in_a_file_do_not_reach_the_terminal() {
    let pair = pair("codes", "txt", "a\n", "a \x1b[2J\u{202e}b\n");
    let shown = text(&pair.run(80, &[]));
    assert!(shown.contains("a ␛[2J\u{fffd}b"), "{shown}");
}

#[test]
fn a_new_file_has_one_column_and_every_line() {
    let pair = pair("new_file", "py", "", NEW);
    let shown = program(SANU, &pair.folder)
        .env("COLUMNS", "200")
        .args(["/dev/null", "new.py"])
        .output();
    let shown = lines(&shown.unwrap());
    assert_eq!(shown[0], "  1 + import os");
    assert_eq!(shown.last().unwrap(), " 15 +     return size * COATS");
    assert!(shown.iter().all(|line| line.contains('+')), "{shown:#?}");
}

#[test]
fn json_has_positions_that_a_web_page_can_use() {
    let pair = pair(
        "json",
        "py",
        "x = ['🙂', 1,\n  2]\n",
        "x = [\"🙂\", 3, 2]\n",
    );
    let shown = text(&pair.run(80, &["--json"]));
    assert_eq!(shown.lines().count(), 1);
    let shown: Value = serde_json::from_str(&shown).unwrap();
    let expected = json!({
        "path": "new.py",
        "old_path": "old.py",
        "status": "changed",
        "old_mode": null,
        "new_mode": null,
        "width": 80,
        "language": "python",
        "not_shown": null,
        "formatting_only": false,
        "as_written": null,
        "matched_by": {"name": "difftastic", "reason": null},
    });
    for (name, value) in expected.as_object().unwrap() {
        assert_eq!(&shown[name], value, "{name}");
    }
    let row = &shown["rows"][0];
    assert_eq!(row["old"]["text"], "x = [\"🙂\", 1, 2]");
    assert_eq!(row["old"]["first_line"], 1);
    assert_eq!(row["old"]["last_line"], 2);
    assert_eq!(row["new"]["last_line"], 1);
    assert_eq!(
        row["old"]["tokens"].as_array().unwrap()[3..6],
        [
            // The picture is two units.
            // Each also says where it starts in the file as written.
            json!({"start": 5, "end": 9, "kind": "string", "mark": "unchanged", "line": 1, "col": 5}),
            json!({"start": 9, "end": 10, "kind": "comma", "mark": "unchanged", "line": 1, "col": 9}),
            json!({"start": 11, "end": 12, "kind": "number", "mark": "removed", "line": 1, "col": 11}),
        ]
    );
    assert_eq!(row["new"]["tokens"][5]["mark"], "added");
}

const CHECK: &str = "\
def check(order):
    if not order.lines:
        raise ValueError('An order needs a line')
    for line in order.lines:
        if line.count < 1:
            raise ValueError(line)
    return order
";

const SEND: &str = "\
def send(order, address):
    parcel = pack(order.lines, address)
    courier = nearest(couriers, address)
    courier.collect(parcel)
    order.sent = True
    order.save()
    return courier.receipt(parcel)
";

#[cfg(feature = "lang-java")]
const JAVA_OLD: &str = "class Mail {\n    void deliver() {\n        send(limits, standard, requestID, retryPolicy, deadlineMillis);\n    }\n}\n";

#[cfg(feature = "lang-java")]
#[test]
fn json_wraps_java_and_keeps_its_original_positions() {
    let new = JAVA_OLD.replace("standard", "priority");
    let pair = pair("json_java", "java", JAVA_OLD, &new);
    let narrow: Value =
        serde_json::from_str(&text(&pair.run(80, &["--json", "--width", "40"]))).unwrap();
    let wide: Value =
        serde_json::from_str(&text(&pair.run(80, &["--json", "--width", "128"]))).unwrap();
    for answer in [&narrow, &wide] {
        assert_eq!(answer["language"], "java");
        assert_eq!(answer["as_written"], Value::Null);
        assert_eq!(answer["formatting_only"], false);
        assert_eq!(answer["matched_by"]["name"], "difftastic");
        assert_eq!(
            marked(answer),
            [
                "old \"standard\" name removed",
                "new \"priority\" name added"
            ]
        );
    }
    let rows = narrow["rows"].as_array().unwrap();
    let new_rows: Vec<&Value> = rows.iter().map(|row| &row["new"]).collect();
    assert_eq!(new_rows[2]["text"], "        send(limits, priority,");
    assert_eq!(new_rows[3]["text"], "            requestID, retryPolicy,");
    // A wrapped row says where its code is in the file as written.
    for row in &new_rows[2..5] {
        assert_eq!(
            (&row["first_line"], &row["last_line"]),
            (&json!(3), &json!(3))
        );
    }
    let first = &new_rows[3]["tokens"][0];
    assert_eq!((&first["line"], &first["col"]), (&json!(3), &json!(31)));
    assert_eq!(wide["rows"].as_array().unwrap().len(), 5);
}

#[cfg(feature = "lang-java")]
#[test]
fn a_java_file_that_does_not_parse_says_which_side_and_line() {
    let new = JAVA_OLD.replace("deadlineMillis);", "deadlineMillis;");
    let pair = pair("json_java_error", "java", JAVA_OLD, &new);
    let answer: Value = serde_json::from_str(&text(&pair.run(80, &["--json"]))).unwrap();
    assert_eq!(answer["as_written"]["side"], "new");
    let reason = answer["as_written"]["reason"].as_str().unwrap();
    assert!(
        reason.starts_with("new side, syntax error at line 3"),
        "{reason}"
    );
}

#[test]
fn json_names_css() {
    let pair = pair(
        "json_css",
        "css",
        "a { color: red }\n",
        "a { color: blue }\n",
    );
    let shown: Value = serde_json::from_str(&text(&pair.run(80, &["--json"]))).unwrap();
    assert_eq!(shown["path"], "new.css");
    assert_eq!(shown["language"], "css");
    assert_eq!(shown["status"], "changed");
    assert_eq!(shown["matched_by"]["name"], "difftastic");
}

/// Each marked token of a JSON answer as its side, text, kind and mark.
fn marked(answer: &Value) -> Vec<String> {
    let mut found = vec![];
    for row in answer["rows"].as_array().unwrap() {
        for side in ["old", "new"] {
            let cell = &row[side];
            let Some(tokens) = cell["tokens"].as_array() else {
                continue;
            };
            let text: Vec<u16> = cell["text"].as_str().unwrap().encode_utf16().collect();
            for token in tokens.iter().filter(|token| token["mark"] != "unchanged") {
                let range = token["start"].as_u64().unwrap() as usize
                    ..token["end"].as_u64().unwrap() as usize;
                let part = String::from_utf16(&text[range]).unwrap();
                found.push(format!(
                    "{side} {part:?} {} {}",
                    token["kind"].as_str().unwrap(),
                    token["mark"].as_str().unwrap()
                ));
            }
        }
    }
    found
}

#[test]
fn json_marks_css_edits() {
    let old = ".card .title,\n.card.subtitle {\n  color: red;\n  font-family: Inter Roboto;\n}\n";
    let new = ".card > .title,\n.card .subtitle {\n  color: blue;\n  font-family: Inter, Roboto;\n  gap: 1px;\n}\n";
    let pair = pair("json_css_edits", "css", old, new);
    let answer: Value = serde_json::from_str(&text(&pair.run(80, &["--json"]))).unwrap();
    assert_eq!(answer["formatting_only"], false);
    assert_eq!(answer["as_written"], Value::Null);
    assert_eq!(
        marked(&answer),
        [
            // The combinator that became `>`, and the one that came.
            "old \" \" punctuation removed",
            "new \">\" punctuation added",
            "new \" \" punctuation added",
            "old \"red\" name removed",
            "new \"blue\" name added",
            "new \",\" comma added",
            "new \"gap\" name added",
            "new \":\" punctuation added",
            "new \"1\" number added",
            "new \"px\" name added",
            "new \";\" punctuation added",
        ]
    );
    let row = &answer["rows"][0];
    assert_eq!(row["old"]["text"], ".card .title,");
    assert_eq!(
        row["new"]["tokens"].as_array().unwrap()[1..4],
        [
            json!({"start": 1, "end": 5, "kind": "name", "mark": "unchanged", "line": 1, "col": 1}),
            json!({"start": 6, "end": 7, "kind": "punctuation", "mark": "added", "line": 1, "col": 6}),
            json!({"start": 8, "end": 9, "kind": "punctuation", "mark": "unchanged", "line": 1, "col": 8}),
        ]
    );
}

#[test]
fn json_says_when_css_changed_only_its_layout_or_cannot_be_read() {
    let layout = pair(
        "json_css_layout",
        "css",
        ".a{color:red}\n.b .c{margin:0}\n",
        ".a {\n  color: red;\n}\n.b\n.c {\n  margin: 0;\n}\n",
    );
    let answer: Value = serde_json::from_str(&text(&layout.run(80, &["--json"]))).unwrap();
    assert_eq!(answer["formatting_only"], true);
    assert_eq!(answer["as_written"], Value::Null);
    assert_eq!(marked(&answer), Vec::<String>::new());

    let broken = pair(
        "json_css_broken",
        "css",
        ".a { color: red }\n",
        ".a { color: blue\n",
    );
    let answer: Value = serde_json::from_str(&text(&broken.run(80, &["--json"]))).unwrap();
    assert_eq!(answer["formatting_only"], false);
    assert_eq!(answer["as_written"]["side"], "new");
    assert_eq!(
        answer["as_written"]["reason"],
        "new side, syntax error at line 2"
    );
    assert_eq!(answer["rows"][0]["new"]["text"], ".a { color: blue");

    let unchecked = pair(
        "json_css_unchecked",
        "css",
        ".a { color: red }\n",
        "@property --x { syntax: '<length>'; inherits: false; initial-value: 0px }\n",
    );
    let answer: Value = serde_json::from_str(&text(&unchecked.run(80, &["--json"]))).unwrap();
    let reason = answer["as_written"]["reason"].as_str().unwrap();
    assert!(reason.contains("we do not check @property"), "{reason}");
}

#[test]
fn json_has_every_line_of_an_added_or_deleted_css_file() {
    let folder = folder("json_css_added");
    std::fs::write(folder.join("new.css"), ".a{color:red}\n").unwrap();
    for (names, status, side) in [
        (["/dev/null", "new.css"], "added", "new"),
        (["new.css", "/dev/null"], "deleted", "old"),
    ] {
        let output = program(SANU, &folder)
            .args(["--json"])
            .args(names)
            .output()
            .unwrap();
        let answer: Value = serde_json::from_str(&text(&output)).unwrap();
        assert_eq!(answer["status"], status);
        assert_eq!(answer["language"], "css");
        let rows = answer["rows"].as_array().unwrap();
        let texts: Vec<_> = rows
            .iter()
            .map(|row| row[side]["text"].as_str().unwrap())
            .collect();
        assert_eq!(texts, [".a {", "  color: red;", "}"]);
        assert!(rows.iter().all(|row| row[side]["changed"] == true));
    }
}

#[test]
fn moved_code_says_where_its_other_end_is() {
    let pair_of = |name, check: &str| {
        pair(
            name,
            "py",
            &format!("{CHECK}\n\n{SEND}"),
            &format!("{SEND}\n\n{check}"),
        )
    };
    let edited = CHECK.replace("raise ValueError(line)", "raise TypeError(line)");
    assert_eq!(
        lines(&pair_of("moved-edited", &edited).run(70, &[])),
        [
            "        < moved to line 10",
            "  1     < def check(order):",
            "  2     <     if not order.lines:",
            "  3     <         raise ValueError(\"An order needs a line\")",
            "  4     <     for line in order.lines:",
            "  5     <         if line.count < 1:",
            "  6     <             raise ValueError(line)",
            "                            ^^^^^^^^^^",
            "  7     <     return order",
            "",
            "",
            " 10   1   def send(order, address):",
            "··· 5 lines with no change",
            " 16   7       return courier.receipt(parcel)",
            "",
            "",
            "        > moved from line 1",
            "     10 > def check(order):",
            "     11 >     if not order.lines:",
            "     12 >         raise ValueError(\"An order needs a line\")",
            "     13 >     for line in order.lines:",
            "     14 >         if line.count < 1:",
            "     15 >             raise TypeError(line)",
            "                            ^^^^^^^^^",
            "     16 >     return order",
        ]
    );

    let same = pair_of("moved-same", CHECK);
    let shown = lines(&same.run(140, &[]));
    assert_eq!(
        shown[..5],
        [
            "    < moved to line 10                                               │",
            "  1 < def check(order):                                              │",
            "  2 <     if not order.lines:                                        │",
            "  3 <         raise ValueError(\"An order needs a line\")              │",
            "··· 4 more lines that moved",
        ]
    );
    assert!(text(&same.run(70, &["--color", "always"])).contains("\x1b[36mdef check(order):"));

    let shown: Value = serde_json::from_str(&text(&same.run(80, &["--json"]))).unwrap();
    let rows = shown["rows"].as_array().unwrap();
    let last = &rows[rows.len() - 1];
    assert_eq!(last["old"], Value::Null);
    assert_eq!(
        last["new"]["moved"],
        json!({"first_line": 1, "last_line": 7})
    );
    assert_eq!(last["new"]["changed"], true);
    assert_eq!(last["new"]["tokens"][0]["mark"], "moved");
    let stayed = rows
        .iter()
        .find(|row| row["new"]["first_line"] == 1)
        .unwrap();
    assert_eq!(stayed["new"]["moved"], Value::Null);
}

#[test]
fn json_says_why_a_file_is_not_formatted() {
    let broken = pair("json_broken", "py", "x = 1\n", "x = (2\n");
    let shown: Value = serde_json::from_str(&text(&broken.run(80, &["--json"]))).unwrap();
    assert_eq!(shown["as_written"]["side"], "new");
    let reason = shown["as_written"]["reason"].as_str().unwrap();
    assert!(reason.contains("syntax error at line 2"), "{reason}");
}

#[test]
fn bad_use_and_unreadable_files_exit_with_2_and_a_message() {
    let pair = pair("bad_use", "py", "x = 1\n", "x = 2\n");
    for (arguments, message) in [
        (&["old.py"][..], "give it two files, OLD and NEW, not 1"),
        (&["old.py", "gone.py"], "cannot read gone.py"),
        (&["old.py", "."], "cannot read ."),
        (&["--wide", "old.py", "new.py"], "there is no option --wide"),
        (
            &["--width", "0", "old.py", "new.py"],
            "from 1 to 320, not 0",
        ),
        (&["--color=red", "old.py", "new.py"], "not red"),
        (&["old.py", "new.py", "--width"], "--width needs a value"),
    ] {
        let mut command = program(SANU, &pair.folder);
        let output = command.args(arguments).output().unwrap();
        assert_eq!(output.status.code(), Some(2), "{arguments:?}");
        assert!(output.stdout.is_empty());
        let error = String::from_utf8(output.stderr).unwrap();
        assert!(
            error.starts_with("sanu: ") && error.contains(message),
            "{error}"
        );
    }
}

#[test]
fn a_reader_that_stops_early_is_no_error() {
    let numbers = |from| -> String {
        (from..from + 3000)
            .map(|n| format!("x{n} = {n}\n"))
            .collect()
    };
    let pair = pair("closed_pipe", "py", &numbers(0), &numbers(5000));
    let mut command = pair.command(80, &[]);
    command.stdout(Stdio::piped()).stderr(Stdio::piped());
    let mut running = command.spawn().unwrap();
    let mut start = [0; 10];
    running
        .stdout
        .take()
        .unwrap()
        .read_exact(&mut start)
        .unwrap();
    let output = running.wait_with_output().unwrap();
    assert!(
        output.status.success() && output.stderr.is_empty(),
        "{output:?}"
    );
}

#[test]
fn code_too_deep_for_the_stack_is_shown_as_written() {
    let deep = |value| format!("x = {}{value}\n", "-".repeat(1_000_000));
    let pair = pair("overflow", "py", &deep(1), &deep(2));
    let shown = lines(&pair.run(80, &[]));
    assert_eq!(
        shown[0],
        "Shown as written: the formatter or the matcher crashed"
    );
}

#[test]
fn version_is_one_line_with_the_crate_version_and_a_commit() {
    let output = program(SANU, &folder("version"))
        .arg("--version")
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(0));
    assert!(output.stderr.is_empty());
    let line = String::from_utf8(output.stdout).unwrap();
    let prefix = concat!("sanu ", env!("CARGO_PKG_VERSION"), " (");
    let commit = line
        .strip_prefix(prefix)
        .and_then(|rest| rest.strip_suffix(")\n"));
    let commit = commit.unwrap_or_else(|| panic!("{line:?}"));
    let hash = commit.strip_suffix("-dirty").unwrap_or(commit);
    let is_hash = !hash.is_empty() && hash.chars().all(|c| c.is_ascii_hexdigit());
    assert!(is_hash || commit == "unknown", "{line:?}");
    assert_eq!(line.lines().count(), 1);
}

#[test]
fn languages_json_lists_the_table() {
    let folder = folder("languages-json");
    let output = program(SANU, &folder)
        .args(["languages", "--json"])
        .output()
        .unwrap();
    assert!(output.status.success(), "{output:?}");
    let list: Value = serde_json::from_str(&text(&output)).unwrap();
    let list = list.as_array().unwrap();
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
    assert_eq!(find("toml")["extensions"], json!([".toml"]));
    assert_eq!(find("toml")["viewers"], "on");
    assert_eq!(find("json")["viewers"], "on");
    #[cfg(feature = "all-languages")]
    {
        assert_eq!(find("java")["extensions"], json!([".java"]));
        assert_eq!(find("java")["viewers"], "off");
        assert_eq!(find("kotlin")["extensions"], json!([".kt", ".kts"]));
    }
    let help = program(SANU, &folder).arg("--help").output().unwrap();
    assert!(text(&help).contains("sanu languages --json"));
    let bare = program(SANU, &folder).arg("languages").output().unwrap();
    assert_eq!(bare.status.code(), Some(2));
}

/// The names a build has with no features, in the order of the table.
#[cfg(not(any(
    feature = "lang-c",
    feature = "lang-cpp",
    feature = "lang-csharp",
    feature = "lang-go",
    feature = "lang-java",
    feature = "lang-kotlin",
    feature = "lang-markdown",
    feature = "lang-php",
    feature = "lang-ruby",
    feature = "lang-swift"
)))]
#[test]
fn with_no_features_go_and_markdown_are_plain_text() {
    let folder = folder("core-languages");
    let output = program(SANU, &folder)
        .args(["languages", "--json"])
        .output()
        .unwrap();
    let list: Value = serde_json::from_str(&text(&output)).unwrap();
    let names: Vec<&str> = list
        .as_array()
        .unwrap()
        .iter()
        .map(|entry| entry["name"].as_str().unwrap())
        .collect();
    let core = [
        "rust",
        "python",
        "typescript",
        "tsx",
        "html",
        "javascript",
        "jsx",
        "toml",
        "css",
        "json",
    ];
    assert_eq!(names, core);
    let help = text(&program(SANU, &folder).arg("--help").output().unwrap());
    assert!(!help.contains("markdown") && !help.contains("kotlin"));
    let old = "package main\n\nfunc f() { a(1) }\n";
    let new = "package main\n\nfunc f() { a(2) }\n";
    let plain = pair("core-languages-txt", "txt", old, new).run(80, &["--json"]);
    let plain: Value = serde_json::from_str(&text(&plain)).unwrap();
    assert_eq!(plain["language"], Value::Null);
    for ending in ["go", "md"] {
        let output = pair("core-languages-other", ending, old, new).run(80, &["--json"]);
        let file: Value = serde_json::from_str(&text(&output)).unwrap();
        assert_eq!(file["language"], Value::Null, "{ending}");
        assert_eq!(file["rows"], plain["rows"], "{ending}");
        assert_eq!(file["matched_by"], plain["matched_by"], "{ending}");
    }
}

const HTML_OLD: &str = "<div>\n  <a class=\"button\" href=\"{{ url }}\" title=\"{{ name|default:'none'|title }}\">Go</a>\n</div>\n";
const HTML_NEW: &str = "<div>\n  <a class=\"button\" href=\"{{ url }}\" title=\"{{ name|default:'none'|upper }}\">Go</a>\n</div>\n";

fn json_of(output: &Output) -> Value {
    serde_json::from_str(&text(output)).unwrap()
}

#[test]
fn html_and_htm_files_are_html_in_json() {
    for ending in ["html", "htm"] {
        let pair = pair(&format!("html_json_{ending}"), ending, HTML_OLD, HTML_NEW);
        let shown = json_of(&pair.run(80, &["--json"]));
        assert_eq!(shown["language"], "html", "{ending}");
        assert_eq!(shown["status"], "changed");
        assert_eq!(shown["matched_by"]["name"], "words");
        assert_eq!(shown["as_written"], Value::Null);
    }
}

#[test]
fn an_html_file_added_or_deleted_shows_every_line() {
    let pair = pair("html_added_deleted", "html", HTML_OLD, HTML_NEW);
    for (names, status, sign) in [
        (["/dev/null", "new.html"], "added", '+'),
        (["old.html", "/dev/null"], "deleted", '-'),
    ] {
        let run = |options: &[&str]| {
            let mut command = program(SANU, &pair.folder);
            command.env("COLUMNS", "200").args(options).args(names);
            command.output().unwrap()
        };
        let shown = json_of(&run(&["--json"]));
        assert_eq!(shown["status"], status);
        assert_eq!(shown["language"], "html");
        let plain = lines(&run(&[]));
        assert_eq!(plain.len(), 3, "{plain:#?}");
        assert!(plain.iter().all(|line| line.contains(sign)), "{plain:#?}");
    }
}

#[test]
fn a_change_to_one_django_filter_marks_only_that_filter_at_width_40() {
    let pair = pair("html_filter", "html", HTML_OLD, HTML_NEW);
    let shown = json_of(&pair.run(80, &["--json", "--width", "40"]));
    assert_eq!(shown["width"], 40);
    let mut marked = vec![];
    for row in shown["rows"].as_array().unwrap() {
        for side in ["old", "new"] {
            let cell = &row[side];
            for token in cell["tokens"].as_array().into_iter().flatten() {
                if token["mark"] != "unchanged" && token["kind"] != "space" {
                    let text: Vec<u16> = cell["text"].as_str().unwrap().encode_utf16().collect();
                    let (start, end) = (
                        token["start"].as_u64().unwrap(),
                        token["end"].as_u64().unwrap(),
                    );
                    let word = String::from_utf16(&text[start as usize..end as usize]).unwrap();
                    marked.push((side, word));
                }
            }
        }
    }
    assert_eq!(
        marked,
        [("old", "title".to_string()), ("new", "upper".to_string())]
    );
}

#[test]
fn javascript_extensions_select_public_names() {
    for (extension, language) in [
        ("JS", "javascript"),
        ("MJS", "javascript"),
        ("CJS", "javascript"),
        ("JSX", "jsx"),
    ] {
        let pair = pair(
            &format!("javascript-{extension}"),
            extension,
            "const value = 1;\n",
            "const value = 2;\n",
        );
        let output = pair.run(80, &["--json"]);
        let answer: Value = serde_json::from_str(&text(&output)).unwrap();
        assert_eq!(answer["language"], language);
    }
}

const OLD_JSON: &str = "{\"retries\": 2, \"hosts\": [\"alpha\", \"beta\"], \"log\": true}\n";
const NEW_JSON: &str =
    "{\n  \"retries\": 3,\n  \"hosts\": [\"alpha\", \"gamma\", \"beta\"],\n  \"log\": true\n}\n";

#[test]
fn a_json_file_is_json_whatever_the_case_of_its_extension() {
    let pair = pair("json-case", "json", OLD_JSON, NEW_JSON);
    std::fs::write(pair.folder.join("A.JSON"), NEW_JSON).unwrap();
    for new in ["new.json", "A.JSON"] {
        let output = program(SANU, &pair.folder)
            .args(["--json", "old.json", new])
            .output()
            .unwrap();
        let shown: Value = serde_json::from_str(&text(&output)).unwrap();
        assert_eq!(shown["language"], "json", "{new}");
        assert_eq!(shown["as_written"], Value::Null, "{new}");
        assert_eq!(shown["matched_by"]["name"], "difftastic", "{new}");
    }
    let output = program(SANU, &pair.folder)
        .args(["languages", "--json"])
        .output()
        .unwrap();
    let list: Value = serde_json::from_str(&text(&output)).unwrap();
    let json = list
        .as_array()
        .unwrap()
        .iter()
        .find(|it| it["name"] == "json");
    let json = json.expect("json is in the table");
    assert_eq!(json["extensions"], json!([".json"]));
    assert_eq!(json["viewers"], "on");
}

#[test]
fn an_empty_json_file_is_a_syntax_error_and_dev_null_is_no_file() {
    let pair = pair("json-empty", "json", "", NEW_JSON);
    let run = |old: &str| {
        let output = program(SANU, &pair.folder)
            .args(["--json", "--width", "40", old, "new.json"])
            .output()
            .unwrap();
        serde_json::from_str::<Value>(&text(&output)).unwrap()
    };
    let empty = run("old.json");
    assert_eq!(empty["status"], "changed");
    assert_eq!(empty["as_written"]["side"], "old");
    let reason = empty["as_written"]["reason"].as_str().unwrap();
    assert!(reason.contains("syntax error at line 1"), "{reason}");
    // As written, the rows are the lines of the file.
    let rows = empty["rows"].as_array().unwrap();
    assert_eq!(rows.len(), NEW_JSON.lines().count());

    let missing = run("/dev/null");
    assert_eq!(missing["status"], "added");
    assert_eq!(missing["as_written"], Value::Null);
    let rows = missing["rows"].as_array().unwrap();
    assert!(rows.iter().all(|row| row["old"].is_null()), "{missing}");
    assert!(rows.iter().all(|row| row["new"]["changed"] == true));
    let new: Vec<&str> = rows
        .iter()
        .map(|row| row["new"]["text"].as_str().unwrap())
        .collect();
    assert_eq!(
        new,
        [
            "{",
            "  \"retries\": 3,",
            "  \"hosts\": [\"alpha\", \"gamma\", \"beta\"],",
            "  \"log\": true",
            "}"
        ]
    );
}

#[cfg(feature = "lang-markdown")]
#[test]
fn markdown_paragraphs_show_the_edited_word_in_the_terminal_and_json() {
    let old = include_str!("../../sanu/tests/fixtures/markdown/old.md");
    let new = include_str!("../../sanu/tests/fixtures/markdown/new.md");
    let pair = pair("markdown-cli", "md", old, new);
    let terminal = text(&pair.run(80, &["--width", "40"]));
    assert!(terminal.contains("reader") && terminal.contains("author"));
    let output = pair.run(80, &["--json", "--width", "40"]);
    let file: Value = serde_json::from_str(&text(&output)).unwrap();
    assert_eq!(file["language"], "markdown");
    assert_eq!(file["matched_by"]["name"], "plain_tokens");
    assert!(file["as_written"].is_null());
    assert!(file["rows"].as_array().unwrap().len() > 1);
}
