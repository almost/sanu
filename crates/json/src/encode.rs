use crate::compare::{Answer, why_as_written, why_plain_tokens};
use crate::{Change, Mode, Status};
use sanu::diff::{Diff, TextSide};
use sanu::language::{Language, Problem};
use sanu::layout::Lines;
use sanu::marks::Mark;
use sanu::matcher::MatchedBy;
use sanu::rows::{Cell, Row};
use sanu::source::Kind;
use serde_json::{Value, json};
use std::io::{self, Write};

/// Not the terminal's, so that the same files give the same JSON everywhere.
pub const WIDTH: u16 = 80;

/// One line, so that `git diff` gives a line for each file.
pub fn write(change: &Change, answer: &Answer, width: u16, out: &mut impl Write) -> io::Result<()> {
    write_file(change, answer, width, out)?;
    out.write_all(b"\n")
}

/// What `--json` writes for a pair of files at one width.
pub fn file(change: &Change, answer: &Answer, width: u16) -> Value {
    let mut object = head(change, answer, width);
    if let Answer::Diff { diff, .. } = answer {
        let rows = diff.rows.iter();
        let rows = rows.map(|row| json!({"old": cell(&row.old), "new": cell(&row.new)}));
        object["rows"] = rows.collect();
    }
    object
}

/// The same bytes as `file` gives to `serde_json`, without making the `Value`
/// first, which for a long file takes longer than the diff.
pub fn write_file(
    change: &Change,
    answer: &Answer,
    width: u16,
    out: &mut impl Write,
) -> io::Result<()> {
    let Value::Object(head) = head(change, answer, width) else {
        unreachable!("the head is an object");
    };
    // The keys in the order that `Value` writes them.
    out.write_all(b"{")?;
    for (index, (key, value)) in head.iter().enumerate() {
        if index > 0 {
            out.write_all(b",")?;
        }
        serde_json::to_writer(&mut *out, key)?;
        out.write_all(b":")?;
        match answer {
            Answer::Diff { diff, .. } if key == "rows" => write_rows(&diff.rows, out)?,
            _ => serde_json::to_writer(&mut *out, value)?,
        }
    }
    out.write_all(b"}")
}

/// Everything but the rows, which are empty.
fn head(change: &Change, answer: &Answer, width: u16) -> Value {
    let mode = |mode: &Option<Mode>| mode.as_ref().map(|mode| mode.0.clone());
    let mut object = json!({
        "path": change.path().to_string_lossy(),
        "old_path": match change.status() {
            Status::Added => None,
            _ => Some(change.old_path.to_string_lossy()),
        },
        "status": match change.status() {
            Status::Changed => "changed",
            Status::Added => "added",
            Status::Deleted => "deleted",
            Status::Renamed => "renamed",
        },
        "old_mode": mode(&change.old_mode),
        "new_mode": mode(&change.new_mode),
        "width": width,
        "language": null,
        "not_shown": null,
        "formatting_only": false,
        "as_written": null,
        "matched_by": null,
        "rows": [],
    });
    match answer {
        Answer::NotShown(why) => object["not_shown"] = json!(why),
        Answer::Diff {
            diff,
            language,
            crashed,
            ..
        } => {
            object["language"] = json!(language.map(language_name));
            object["formatting_only"] = json!(diff.formatting_only);
            object["as_written"] = as_written(diff, *crashed);
            object["matched_by"] = matched_by(diff);
            if diff.declarations.iter().any(|side| !side.is_empty()) {
                let side = |items: &[sanu::diff::DeclarationLines]| {
                    items
                        .iter()
                        .map(|item| {
                            json!({
                                "name": item.name,
                                "first_line": item.first_line,
                                "last_line": item.last_line,
                            })
                        })
                        .collect::<Vec<_>>()
                };
                object["declarations"] =
                    json!({"old": side(&diff.declarations[0]), "new": side(&diff.declarations[1])});
            }
        }
    }
    object
}

fn as_written(diff: &Diff, crashed: bool) -> Value {
    let Some(as_written) = &diff.as_written else {
        return Value::Null;
    };
    let no_side = crashed || as_written.reason.problem == Problem::NoPlugin;
    json!({
        "reason": why_as_written(as_written, crashed),
        "side": match as_written.side {
            _ if no_side => None,
            TextSide::Old => Some("old"),
            TextSide::New => Some("new"),
        },
    })
}

fn matched_by(diff: &Diff) -> Value {
    let Some(matched_by) = diff.matched_by else {
        return Value::Null;
    };
    json!({
        "name": match matched_by {
            MatchedBy::Difftastic => "difftastic",
            MatchedBy::PlainTokens(_) | MatchedBy::Tokens => "plain_tokens",
            MatchedBy::Words => "words",
        },
        "reason": why_plain_tokens(diff),
    })
}

fn language_name(language: Language) -> &'static str {
    language.name()
}

fn cell(cell: &Option<Cell>) -> Value {
    let Some(cell) = cell else {
        return Value::Null;
    };
    let mut positions = Positions::new(&cell.text);
    let tokens = cell.tokens.iter().map(|token| {
        let mut json = json!({
            "start": positions.at(token.range.start),
            "end": positions.at(token.range.end),
            "kind": kind_name(token.kind),
            "mark": mark_name(token.mark),
        });
        // Where it starts in the original file. A sign that the formatter added has none.
        if let Some(origin) = token.origin {
            json["line"] = json!(origin.line);
            json["col"] = json!(origin.column);
        }
        json
    });
    let tokens: Vec<Value> = tokens.collect();
    let mut json = json!({
        "text": cell.text,
        "first_line": cell.lines.map(|lines| lines.first),
        "last_line": cell.lines.map(|lines| lines.last),
        "changed": cell.changed,
        "moved": cell.moved.map(|lines| json!({
            "first_line": lines.first,
            "last_line": lines.last,
        })),
        "tokens": tokens,
    });
    if cell.paragraph_changed {
        json["paragraph_changed"] = json!(true);
    }
    if let Some(change) = cell.indent_change {
        json["indent_change"] = json!(change);
    }
    json
}

/// The rows as `file` has them: each an object of `new` and `old`, in that order.
fn write_rows(rows: &[Row], out: &mut impl Write) -> io::Result<()> {
    out.write_all(b"[")?;
    for (index, row) in rows.iter().enumerate() {
        if index > 0 {
            out.write_all(b",")?;
        }
        out.write_all(b"{\"new\":")?;
        write_cell(&row.new, out)?;
        out.write_all(b",\"old\":")?;
        write_cell(&row.old, out)?;
        out.write_all(b"}")?;
    }
    out.write_all(b"]")
}

/// The same as `cell`, with its keys in order.
fn write_cell(cell: &Option<Cell>, out: &mut impl Write) -> io::Result<()> {
    let Some(cell) = cell else {
        return out.write_all(b"null");
    };
    let line = |line: Option<usize>| line.map_or("null".to_string(), |line| line.to_string());
    let lines = |lines: Option<Lines>| {
        let first = line(lines.map(|lines| lines.first));
        let last = line(lines.map(|lines| lines.last));
        (first, last)
    };
    let (first, last) = lines(cell.lines);
    write!(out, "{{\"changed\":{},\"first_line\":{first}", cell.changed)?;
    if let Some(change) = cell.indent_change {
        write!(out, ",\"indent_change\":{change}")?;
    }
    write!(out, ",\"last_line\":{last},\"moved\":")?;
    match cell.moved {
        Some(moved) => {
            let (first, last) = lines(Some(moved));
            write!(out, "{{\"first_line\":{first},\"last_line\":{last}}}")?;
        }
        None => out.write_all(b"null")?,
    }
    if cell.paragraph_changed {
        out.write_all(b",\"paragraph_changed\":true")?;
    }
    out.write_all(b",\"text\":")?;
    serde_json::to_writer(&mut *out, cell.text.as_str())?;
    out.write_all(b",\"tokens\":[")?;
    let mut positions = Positions::new(&cell.text);
    for (index, token) in cell.tokens.iter().enumerate() {
        if index > 0 {
            out.write_all(b",")?;
        }
        let start = positions.at(token.range.start);
        let end = positions.at(token.range.end);
        let (kind, mark) = (kind_name(token.kind), mark_name(token.mark));
        match token.origin {
            Some(origin) => write!(
                out,
                "{{\"col\":{},\"end\":{end},\"kind\":\"{kind}\",\"line\":{},\"mark\":\"{mark}\",\"start\":{start}}}",
                origin.column, origin.line
            )?,
            None => write!(
                out,
                "{{\"end\":{end},\"kind\":\"{kind}\",\"mark\":\"{mark}\",\"start\":{start}}}"
            )?,
        }
    }
    out.write_all(b"]}")
}

/// Turns bytes into UTF-16 units. Only ever asked for later places, so that a very
/// long line does not take the square of its length.
struct Positions<'a> {
    text: &'a str,
    byte: usize,
    unit: usize,
}

impl Positions<'_> {
    fn new(text: &str) -> Positions<'_> {
        Positions {
            text,
            byte: 0,
            unit: 0,
        }
    }

    fn at(&mut self, byte: usize) -> usize {
        self.unit += self.text[self.byte..byte].encode_utf16().count();
        self.byte = byte;
        self.unit
    }
}

fn mark_name(mark: Mark) -> &'static str {
    match mark {
        Mark::Unchanged => "unchanged",
        Mark::Added => "added",
        Mark::Removed => "removed",
        Mark::Moved => "moved",
    }
}

fn kind_name(kind: Kind) -> &'static str {
    match kind {
        Kind::Name => "name",
        Kind::Keyword => "keyword",
        Kind::Number => "number",
        Kind::String => "string",
        Kind::Docstring => "docstring",
        Kind::StringStart => "string_start",
        Kind::StringText => "string_text",
        Kind::StringEnd => "string_end",
        Kind::Regex => "regex",
        Kind::Property => "property",
        Kind::JsxText => "jsx_text",
        Kind::JsxSpace => "jsx_space",
        Kind::Comment => "comment",
        Kind::Open => "open",
        Kind::Close => "close",
        Kind::Comma => "comma",
        Kind::Punctuation => "punctuation",
        Kind::Text => "text",
        Kind::Space => "space",
    }
}

/// The table of languages, in its order, for `sanu languages --json` and the serve op.
pub fn languages() -> serde_json::Value {
    let list = sanu::language::LANGUAGES.iter().map(|entry| {
        let extensions: Vec<String> = entry
            .extensions
            .iter()
            .map(|extension| format!(".{}", extension.to_ascii_lowercase()))
            .collect();
        let viewers = match entry.viewers {
            sanu::language::Viewers::On => "on",
            sanu::language::Viewers::AsWritten => "as-written",
            sanu::language::Viewers::Off => "off",
        };
        serde_json::json!({"name": entry.name, "extensions": extensions, "viewers": viewers})
    });
    serde_json::Value::Array(list.collect())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::compare::{Content, Formats};

    #[test]
    fn declarations_use_original_lines_at_every_width() {
        let old = "@decorator\ndef outer(argument_with_a_long_name):\n    def inner():\n        return 1\n    return inner()\n";
        let new = old.replace("return 1", "return 2");
        let change = Change::between("a.py", "a.py");
        let content = Content::Texts {
            old: old.into(),
            new,
        };
        let expected = json!({"old": [
            {"name": "outer", "first_line": 1, "last_line": 5},
            {"name": "inner", "first_line": 3, "last_line": 4}
        ], "new": [
            {"name": "outer", "first_line": 1, "last_line": 5},
            {"name": "inner", "first_line": 3, "last_line": 4}
        ]});
        for width in [12, 80, 320] {
            let answer = Answer::new(
                &content,
                change.language(),
                change.present(),
                Formats::Yes,
                |_| width,
            );
            let value = file(&change, &answer, width);
            assert_eq!(value["declarations"], expected);
            let mut written = vec![];
            write_file(&change, &answer, width, &mut written).unwrap();
            assert_eq!(written, serde_json::to_vec(&value).unwrap());
        }
    }

    #[test]
    fn declarations_on_the_same_line_list_the_outer_one_first() {
        let old = "function outer() { function inner() { return 1; } return inner(); }\n";
        let new = old.replace('1', "2");
        let value = crate::diff_texts(Some(old), Some(&new), "nested.ts", "nested.ts", None, 40);
        assert_eq!(value["declarations"]["new"][0]["name"], "outer");
        assert_eq!(value["declarations"]["new"][1]["name"], "inner");
    }

    /// `write_file` writes what `serde_json` makes of `file`, byte for byte.
    #[test]
    fn writes_the_same_as_the_value() {
        let pairs = [
            (
                "a.py",
                "def f():\n    return 'é'\n\nx = 1\n",
                "x = 1\n\n\ndef f():\n    return \"é\\n\"  # ü\n",
            ),
            (
                "a.css",
                ".a .b{color:#FFF}\n",
                ".a  .b {\n  color: #fff;\n  margin: 0\n}\n",
            ),
            ("a.txt", "one\ttwo\n", "one \"two\"\n"),
            ("a.json", "{\"a\": [1, 2,]}", "{\"a\": [1, 2]}"),
            ("a.md", "one two", "three four"),
            ("a.py", "", "x = 1\n"),
            (
                "a.py",
                "a = 1\nb = 2\n",
                "if ready:\n    a = 1\n    b = 2\n",
            ),
        ];
        let not_shown = Content::NotShown("a binary file".to_string());
        let contents = pairs.iter().map(|(path, old, new)| {
            let texts = Content::Texts {
                old: old.to_string(),
                new: new.to_string(),
            };
            (*path, texts)
        });
        for (path, content) in contents.chain([("b.bin", not_shown)]) {
            let change = Change::between(path, path);
            for width in [12, 80] {
                let answer = Answer::new(
                    &content,
                    change.language(),
                    change.present(),
                    Formats::Yes,
                    |_| width,
                );
                let file = file(&change, &answer, width);
                let has_depth = file["rows"].as_array().unwrap().iter().any(|row| {
                    row["new"]["indent_change"] == 1 && row["old"]["indent_change"] == 1
                });
                let wraps =
                    matches!(&content, Content::Texts { new, .. } if new.starts_with("if ready"));
                assert_eq!(has_depth, wraps, "{path}");
                for row in file["rows"].as_array().unwrap() {
                    for cell in [&row["old"], &row["new"]]
                        .into_iter()
                        .filter(|c| !c.is_null())
                    {
                        assert_eq!(
                            cell.get("paragraph_changed"),
                            (path == "a.md" && cfg!(feature = "lang-markdown"))
                                .then_some(&Value::Bool(true))
                        );
                    }
                }
                let value = serde_json::to_vec(&file).unwrap();
                let mut written = vec![];
                write_file(&change, &answer, width, &mut written).unwrap();
                assert_eq!(
                    String::from_utf8(written),
                    String::from_utf8(value),
                    "{path}"
                );
            }
        }
    }
}
