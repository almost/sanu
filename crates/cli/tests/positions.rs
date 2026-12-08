//! Each token in the JSON says where it starts in the original file.

mod common;

use common::{SANU, folder, program, text};
use serde_json::Value;
use std::path::Path;

/// Runs `sanu --json` on two texts and gives back the answer.
fn json_of(name: &str, extension: &str, old: &str, new: &str, width: u16) -> Value {
    let folder = folder(&format!("positions-{name}-{width}"));
    let (old_path, new_path) = (format!("old.{extension}"), format!("new.{extension}"));
    std::fs::write(folder.join(&old_path), old).unwrap();
    std::fs::write(folder.join(&new_path), new).unwrap();
    let output = program(SANU, &folder)
        .args([
            "--json",
            "--width",
            &width.to_string(),
            &old_path,
            &new_path,
        ])
        .output()
        .unwrap();
    serde_json::from_str(&text(&output)).unwrap()
}

/// A token of a cell, with the original text from where it says it starts.
struct Found {
    kind: String,
    text: String,
    place: Option<(usize, usize)>,
    /// The rest of the original line from `place`.
    original: Option<String>,
}

/// Every token on one side, with what the original has at its place.
fn tokens(answer: &Value, side: &str, original: &str) -> Vec<Found> {
    let original = original.strip_prefix('\u{feff}').unwrap_or(original);
    let original = original.replace("\r\n", "\n");
    let lines: Vec<Vec<u16>> = original
        .split('\n')
        .map(|line| line.encode_utf16().collect())
        .collect();
    let mut found = vec![];
    for row in answer["rows"].as_array().unwrap() {
        let cell = &row[side];
        if cell.is_null() {
            continue;
        }
        let units: Vec<u16> = cell["text"].as_str().unwrap().encode_utf16().collect();
        for token in cell["tokens"].as_array().unwrap() {
            let range =
                token["start"].as_u64().unwrap() as usize..token["end"].as_u64().unwrap() as usize;
            let place = match (token.get("line"), token.get("col")) {
                (Some(line), Some(col)) => Some((
                    line.as_u64().unwrap() as usize,
                    col.as_u64().unwrap() as usize,
                )),
                (None, None) => None,
                _ => panic!("line without col: {token}"),
            };
            let original = place.map(|(line, col)| {
                let line = &lines[line - 1];
                assert!(col <= line.len(), "{token} is past the end of its line");
                String::from_utf16(&line[col..]).unwrap()
            });
            found.push(Found {
                kind: token["kind"].as_str().unwrap().to_string(),
                text: String::from_utf16(&units[range]).unwrap(),
                place,
                original,
            });
        }
    }
    found
}

/// The tokens with a place where the original does not start with their text.
fn wrong(found: &[Found]) -> Vec<String> {
    let wrong = found.iter().filter(|it| {
        it.original
            .as_ref()
            .is_some_and(|original| !original.starts_with(&it.text))
    });
    let wrong = wrong.map(|it| {
        format!(
            "{} {:?} at {:?}: {:?}",
            it.kind, it.text, it.place, it.original
        )
    });
    wrong.collect()
}

/// Only a comma that the formatter added has no place.
#[track_caller]
fn assert_all_right(answer: &Value, side: &str, original: &str) {
    let found = tokens(answer, side, original);
    let mut without = found.iter().filter(|it| it.place.is_none());
    assert!(without.all(|it| it.text == ","), "a token has no place");
    let wrong = wrong(&found);
    assert!(wrong.is_empty(), "{wrong:#?}");
}

fn place_of(found: &[Found], text: &str) -> Option<(usize, usize)> {
    let token = found.iter().find(|it| it.text == text);
    token.unwrap_or_else(|| panic!("no {text:?}")).place
}

#[test]
fn a_long_call_split_over_rows_keeps_its_places() {
    let old = "result = compute(first_argument, second_argument, third_argument, fourth)\n";
    let new = "result = compute(first_argument, second_argument, third_argument, fifth)\n";
    let answer = json_of("long-call", "py", old, new, 40);
    assert!(answer["rows"].as_array().unwrap().len() > 3, "{answer}");
    // The formatter adds a comma after the last argument.
    for (side, text) in [("old", old), ("new", new)] {
        assert_all_right(&answer, side, text);
    }
    let found = tokens(&answer, "old", old);
    assert_eq!(place_of(&found, "third_argument"), Some((1, 50)));
    assert_eq!(place_of(&found, "fourth"), Some((1, 66)));
}

#[test]
fn short_lines_joined_into_one_row_keep_their_lines() {
    let old = "const total = add(\n  first,\n  second,\n);\n";
    let new = "const total = add(\n  first,\n  third,\n);\n";
    let answer = json_of("joined", "ts", old, new, 80);
    let rows = answer["rows"].as_array().unwrap();
    assert_eq!(rows[0]["old"]["text"], "const total = add(first, second);");
    for (side, text) in [("old", old), ("new", new)] {
        assert_all_right(&answer, side, text);
    }
    let found = tokens(&answer, "old", old);
    assert_eq!(place_of(&found, "first"), Some((2, 2)));
    assert_eq!(place_of(&found, "second"), Some((3, 2)));
    assert_eq!(place_of(&found, ";"), Some((4, 1)));
}

/// Every CSS token has a place where the original starts with its text, but the last
/// `;` of a block, which Biome may add. A combinator written as a line break or a tab
/// has the place of that byte.
#[track_caller]
fn assert_css_right(answer: &Value, side: &str, original: &str) -> Vec<Found> {
    let found = tokens(answer, side, original);
    let mut without = found.iter().filter(|it| it.place.is_none());
    assert!(without.all(|it| it.text == ";"), "a token has no place");
    let is_combinator = |it: &Found| {
        let original = it.original.as_deref().unwrap_or_default();
        it.text == " " && (original.is_empty() || original.starts_with('\t'))
    };
    let mut found = found;
    let combinators: Vec<_> = found.extract_if(.., |it| is_combinator(it)).collect();
    let wrong = wrong(&found);
    assert!(wrong.is_empty(), "{wrong:#?}");
    found.extend(combinators);
    found
}

#[test]
fn css_tokens_after_wide_characters_keep_their_places() {
    let old = "/* ünïcode “quotes” 😀 */ .é .ü { content: \"→ 😀\"; color: red }\n";
    let new = "/* ünïcode “quotes” 😀 */ .é .ü { content: \"→ 😀\"; color: blue }\n";
    for width in [40, 80] {
        let answer = json_of("css-utf16", "css", old, new, width);
        assert_css_right(&answer, "old", old);
        let found = assert_css_right(&answer, "new", new);
        // The picture is two units, and each curly quote and letter with an accent one.
        let column = |before: &str| before.encode_utf16().count();
        assert_eq!(
            place_of(&found, "é"),
            Some((1, column("/* ünïcode “quotes” 😀 */ .")))
        );
        assert_eq!(
            place_of(&found, " "),
            Some((1, column("/* ünïcode “quotes” 😀 */ .é")))
        );
        assert_eq!(
            place_of(&found, "ü"),
            Some((1, column("/* ünïcode “quotes” 😀 */ .é .")))
        );
        let content = "/* ünïcode “quotes” 😀 */ .é .ü { content: ";
        assert_eq!(place_of(&found, "\"→ 😀\""), Some((1, column(content))));
        let color = format!("{content}\"→ 😀\"; color: ");
        assert_eq!(place_of(&found, "blue"), Some((1, column(&color))));
    }
}

#[test]
fn a_css_rule_wrapped_over_rows_keeps_its_places() {
    let old = ".card-header .title, .card-footer > .title { box-shadow: 0 0 0 1px red, inset 0 1px 2px blue; color: red }\n";
    let new = ".card-header .title, .card-footer > .title { box-shadow: 0 0 0 1px red, inset 0 1px 2px green; color: red }\n";
    let answer = json_of("css-wrapped", "css", old, new, 40);
    let rows = answer["rows"].as_array().unwrap();
    assert!(rows.len() > 5, "{answer}");
    assert_css_right(&answer, "old", old);
    let found = assert_css_right(&answer, "new", new);
    let column = |text: &str| Some((1, new.find(text).unwrap()));
    for text in ["card-footer", ">", "box-shadow", "inset", "green", "}"] {
        assert_eq!(place_of(&found, text), column(text), "{text}");
    }
    // Each row of the new side comes from line 1.
    let lines = rows
        .iter()
        .filter_map(|row| row["new"]["first_line"].as_u64());
    assert!(lines.clone().count() == rows.len() && lines.into_iter().all(|line| line == 1));
}

#[test]
fn a_css_combinator_of_a_line_break_has_its_place() {
    let old = ".a\n.b,\n.c\t.d {\n  color: red;\n}\n";
    let new = ".a\n.b,\n.c\t.d {\n  color: blue;\n}\n";
    let answer = json_of("css-combinator", "css", old, new, 80);
    assert_eq!(answer["as_written"], Value::Null);
    assert_eq!(answer["rows"][0]["new"]["text"], ".a .b,");
    assert_eq!(answer["rows"][1]["new"]["text"], ".c .d {");
    let found = assert_css_right(&answer, "new", new);
    let spaces: Vec<_> = found
        .iter()
        .filter(|it| it.text == " ")
        .map(|it| it.place)
        .collect();
    assert_eq!(spaces, [Some((1, 2)), Some((3, 2))]);
}

#[test]
fn columns_count_utf16_units() {
    let old = "def greet(): return say(\"🙂 é\", name)\n";
    let new = "def greet(): return say(\"🙂 é\", other)\n";
    let answer = json_of("utf16", "py", old, new, 80);
    for (side, text) in [("old", old), ("new", new)] {
        assert_all_right(&answer, side, text);
    }
    // The picture is two units and the accent one.
    let found = tokens(&answer, "old", old);
    assert_eq!(place_of(&found, "name"), Some((1, 32)));
    let found = tokens(&answer, "new", new);
    assert_eq!(place_of(&found, "other"), Some((1, 32)));
}

#[test]
fn a_file_with_crlf_and_a_byte_order_mark_counts_lines_without_them() {
    let old = "\u{feff}x = 1\r\ny = call(a,\r\n  b)\r\n";
    let new = "\u{feff}x = 1\r\ny = call(a,\r\n  c)\r\n";
    let answer = json_of("crlf", "py", old, new, 80);
    for (side, text) in [("old", old), ("new", new)] {
        assert_all_right(&answer, side, text);
    }
    let found = tokens(&answer, "old", old);
    assert_eq!(place_of(&found, "x"), Some((1, 0)));
    assert_eq!(place_of(&found, "y"), Some((2, 0)));
    assert_eq!(place_of(&found, "b"), Some((3, 2)));
}

#[test]
fn a_sign_the_formatter_added_has_no_place() {
    let old = "items = [\n    'first_item_name', 'second_item_name', 'third_item_name'\n]\n";
    let new = "items = [\n    'first_item_name', 'second_item_name', 'fourth_item_name'\n]\n";
    let answer = json_of("added-sign", "py", old, new, 30);
    let found = tokens(&answer, "old", old);
    let without: Vec<&Found> = found.iter().filter(|it| it.place.is_none()).collect();
    assert_eq!(without.len(), 1, "{answer}");
    assert_eq!(
        (without[0].kind.as_str(), without[0].text.as_str()),
        ("comma", ",")
    );
    let token = &answer["rows"][3]["old"]["tokens"][1];
    assert_eq!(token["kind"], "comma", "{answer}");
    assert!(token.get("line").is_none() && token.get("col").is_none());
    // The formatter changed the quotes, so the original has other ones.
    let quoted = found
        .iter()
        .find(|it| it.text == "\"third_item_name\"")
        .unwrap();
    assert_eq!(quoted.place, Some((2, 43)));
    assert_eq!(quoted.original.as_deref(), Some("'third_item_name'"));
}

/// Every sample, at a few widths: only a token whose spelling changed may differ from
/// the original, and only a sign may lack a place.
#[test]
fn every_sample_has_right_places() {
    let samples = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../samples");
    let mut problems = vec![];
    for language in std::fs::read_dir(&samples).unwrap() {
        let language = language.unwrap().path();
        if !language.is_dir() {
            continue;
        }
        for sample in std::fs::read_dir(&language).unwrap() {
            let sample = sample.unwrap().path();
            let files: Vec<_> = std::fs::read_dir(&sample)
                .unwrap()
                .map(|it| it.unwrap().path())
                .collect();
            let side = |name: &str| {
                files
                    .iter()
                    .find(|it| it.file_stem().is_some_and(|stem| stem == name))
            };
            let (Some(old), Some(new)) = (side("old"), side("new")) else {
                continue;
            };
            let extension = new.extension().unwrap().to_str().unwrap();
            let read = |path: &Path| String::from_utf8(std::fs::read(path).unwrap()).ok();
            let (Some(old_text), Some(new_text)) = (read(old), read(new)) else {
                continue;
            };
            let name = format!(
                "{}-{}",
                language.file_name().unwrap().to_str().unwrap(),
                sample.file_name().unwrap().to_str().unwrap()
            );
            for width in [40, 80] {
                let answer = json_of(&name, extension, &old_text, &new_text, width);
                for (side, text) in [("old", &old_text), ("new", &new_text)] {
                    for found in tokens(&answer, side, text) {
                        let respelt = matches!(
                            found.kind.as_str(),
                            "string"
                                | "string_start"
                                | "docstring"
                                | "number"
                                | "property"
                                | "jsx_space"
                        );
                        let right = match &found.original {
                            None => matches!(
                                found.kind.as_str(),
                                "open" | "close" | "comma" | "punctuation" | "jsx_space"
                            ),
                            Some(original) => original.starts_with(&found.text) || respelt,
                        };
                        if !right {
                            problems.push(format!(
                                "{name} {width} {side}: {} {:?} at {:?}: {:?}",
                                found.kind, found.text, found.place, found.original
                            ));
                        }
                    }
                }
            }
        }
    }
    assert!(problems.is_empty(), "{problems:#?}");
}
