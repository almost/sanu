//! `sanu serve`: one line of JSON in for each pair of texts, one line out, for a
//! program that keeps sanu running. The README describes the fields.

use crate::overflow;
use sanu::diff::{Diff, Options, Pair, WIDEST};
use sanu::language::Language;
use sanu_json::{Answer, Change, Same};
use serde_json::value::RawValue;
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::io::{self, BufRead, Write};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::time::Duration;

/// Whether the process answers every request, or one that `serve` gave it.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    Serve,
    /// `sanu serve-one`, the child that a big request goes to.
    One,
}

/// Answers each line of `input` until it ends, or only the first for `Mode::One`.
/// Only a failure to write stops it.
pub fn run(mode: Mode, mut input: impl BufRead, out: &mut impl Write) -> io::Result<()> {
    let faults = std::env::var_os("SANU_FAULTS").is_some_and(|value| value == "1");
    let mut line = vec![];
    loop {
        line.clear();
        if input.read_until(b'\n', &mut line)? == 0 {
            return Ok(());
        }
        // A blank line is no request, and gets no answer.
        if line.iter().all(u8::is_ascii_whitespace) {
            continue;
        }
        let answer = match read(&line) {
            Ok(Read::Languages) => Reply::Value(sanu_json::languages()),
            Ok(Read::Request(request)) if mode == Mode::Serve && is_big(&request) => {
                in_child(&line, &request)
            }
            Ok(Read::Request(request)) => answer(&request, faults),
            Err((id, problem)) => Reply::Value(json!({"id": id, "error": problem})),
        };
        match &answer {
            Reply::Value(value) => serde_json::to_writer(&mut *out, value)?,
            Reply::Line(line) => out.write_all(line)?,
        }
        out.write_all(b"\n")?;
        out.flush()?;
        if mode == Mode::One {
            return Ok(());
        }
    }
}

/// An answer, as a value or as the JSON that it makes, which for a long file is
/// quicker to write without the value.
enum Reply {
    Value(Value),
    /// One line of JSON, without its line ending.
    Line(Vec<u8>),
}

/// Big enough to hold code nested too deep for our stack, which ends the process.
fn is_big(request: &Request) -> bool {
    request.old.len().max(request.new.len()) > overflow::SAFE_BYTES
}

/// Has `sanu serve-one` answer, so that a crash loses only that process. When it
/// does crash, the texts are shown as written.
fn in_child(line: &[u8], request: &Request) -> Reply {
    let answer = ask_child(line).ok().and_then(|answer| {
        let answer = answer.trim_ascii_end();
        // We pass on the child's line as it is, so only look at what is in it. The
        // child writes what we would, with the keys in order.
        let fields: BTreeMap<String, &RawValue> = serde_json::from_slice(answer).ok()?;
        let starts = |name: &str, byte: u8| {
            let field = fields.get(name).map(|field| field.get().as_bytes());
            field.is_some_and(|field| field.first() == Some(&byte))
        };
        let id = fields
            .get("id")
            .map(|id| serde_json::from_str::<Value>(id.get()));
        let fits = matches!(id, Some(Ok(id)) if id == request.id)
            && (starts("widths", b'{') || starts("error", b'"'));
        fits.then(|| Reply::Line(answer.to_vec()))
    });
    answer.unwrap_or_else(|| as_written(request))
}

/// What the child wrote, if it ended well.
fn ask_child(line: &[u8]) -> io::Result<Vec<u8>> {
    let mut child = Command::new(std::env::current_exe()?)
        .arg("serve-one")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()?;
    let mut input = child.stdin.take().ok_or(io::ErrorKind::BrokenPipe)?;
    let line = line.to_vec();
    // From a thread of its own, so that neither of us waits for the other's pipe.
    let writer = std::thread::spawn(move || {
        input.write_all(&line)?;
        // The child reads up to the end of the line, or of its stdin.
        input.write_all(b"\n")
    });
    let output = child.wait_with_output()?;
    let written = writer
        .join()
        .unwrap_or(Err(io::ErrorKind::BrokenPipe.into()));
    match output.status.success() {
        true => written.map(|()| output.stdout),
        false => Err(io::Error::other("the child crashed")),
    }
}

struct Request {
    id: Value,
    change: Change,
    language: Option<Language>,
    old: String,
    new: String,
    widths: Vec<u16>,
    /// Spaces to an indent level in Python: 2 or 4.
    indent: u8,
}

enum Read {
    /// `{"op":"languages"}`, which asks for the table.
    Languages,
    Request(Box<Request>),
}

/// The request, or its id (when there is one) and what is wrong with it.
fn read(line: &[u8]) -> Result<Read, (Value, String)> {
    let request: Value = serde_json::from_slice(line)
        .map_err(|error| (Value::Null, format!("not a line of JSON: {error}")))?;
    let id = request.get("id").cloned().unwrap_or(Value::Null);
    let wrong = |problem: String| (id.clone(), problem);
    let Value::Object(fields) = &request else {
        return Err(wrong("the request is not a JSON object".to_string()));
    };
    if fields.get("op") == Some(&json!("languages")) {
        return Ok(Read::Languages);
    }
    let text = |name: &str| match fields.get(name) {
        Some(Value::String(text)) => Ok(Some(text.clone())),
        None | Some(Value::Null) => Ok(None),
        Some(_) => Err(wrong(format!("{name} must be a string"))),
    };
    let needed = |name: &str| text(name)?.ok_or_else(|| wrong(format!("{name} is missing")));
    let path = PathBuf::from(needed("path")?);
    let (old, new) = (needed("old")?, needed("new")?);
    let present = |name: &str| match fields.get(name) {
        Some(Value::Bool(present)) => Ok(*present),
        None | Some(Value::Null) => Ok(false),
        Some(_) => Err(wrong(format!("{name} must be true or false"))),
    };
    let (old_present, new_present) = (present("old_present")?, present("new_present")?);
    let old_path = text("old_path")?.map_or_else(|| path.clone(), PathBuf::from);
    let widths = match fields.get("widths") {
        Some(Value::Array(widths)) => widths.iter().map(|width| {
            let width = width.as_u64().and_then(|width| u16::try_from(width).ok());
            width
                .filter(|width| (1..=WIDEST).contains(width))
                .ok_or_else(|| wrong(format!("each width must be from 1 to {WIDEST}")))
        }),
        _ => return Err(wrong("widths must be a list of numbers".to_string())),
    };
    let widths = widths.collect::<Result<Vec<u16>, _>>()?;
    let indent = match fields.get("indent") {
        None | Some(Value::Null) => 4,
        Some(value) => match value.as_u64() {
            Some(2) => 2,
            Some(4) => 4,
            _ => return Err(wrong("indent must be 2 or 4".to_string())),
        },
    };
    // Like /dev/null for the command, an empty side is a file that is not there,
    // unless the request says it is there and empty.
    let change = Change {
        old_present: !(old.is_empty() && !new.is_empty() && !old_present),
        new_present: !(new.is_empty() && !old.is_empty() && !new_present),
        named: true,
        ..Change::between(old_path, path)
    };
    let language = match text("language")?.as_deref() {
        None => change.language_of(&old, &new),
        Some(other) => match Language::from_name(other) {
            Some(language) => Some(
                change
                    .language()
                    .filter(|path| path.name() == language.name())
                    .unwrap_or(language),
            ),
            None => return Err(wrong(format!("there is no language {other}"))),
        },
    };
    Ok(Read::Request(Box::new(Request {
        id,
        change,
        language,
        old,
        new,
        widths,
        indent,
    })))
}

fn answer(request: &Request, faults: bool) -> Reply {
    let new = &request.new;
    let fault = match faults {
        true => Fault::find(new),
        false => None,
    };
    if let Some(Fault::Sleep(time)) = fault {
        std::thread::sleep(time);
    }
    // A big request comes here in `sanu serve-one`, which can lose its stack. Code nested
    // too deep in a smaller one ends `sanu serve`.
    let made = catch_unwind(AssertUnwindSafe(|| {
        match fault {
            Some(Fault::Panic) => panic!("sanu-fault: panic"),
            Some(Fault::Overflow) => {
                overflow(0);
            }
            _ => {}
        }
        lay_out(request)
    }));
    match made {
        Ok(diffs) => answer_of(request, diffs, false),
        Err(_) => as_written(request),
    }
}

/// Every width as written, after the formatter or the matcher crashed.
fn as_written(request: &Request) -> Reply {
    let Request { old, new, .. } = request;
    let written = |width: &u16| (*width, sanu_json::as_written(old, new, *width));
    match catch_unwind(|| request.widths.iter().map(written).collect()) {
        Ok(diffs) => answer_of(request, diffs, true),
        Err(_) => {
            let problem = "the formatter or the matcher crashed, and so did as written";
            Reply::Value(json!({"id": request.id, "error": problem}))
        }
    }
}

/// `{"id": …, "widths": {…}}`, with the widths in the order of their names, as a
/// `Value` would have them. Of a width asked for twice, the last stays.
fn answer_of(request: &Request, diffs: Vec<(u16, Diff)>, crashed: bool) -> Reply {
    let same = Same::of(&request.old, &request.new);
    let mut widths = BTreeMap::new();
    for (width, diff) in diffs {
        let answer = Answer::Diff {
            diff,
            language: request.language,
            crashed,
            same,
        };
        widths.insert(width.to_string(), (width, answer));
    }
    let mut line = vec![];
    let written = write_answer(&mut line, &request.id, &request.change, &widths);
    // Writing to memory can only fail on a value that is not JSON, and ours are.
    match written {
        Ok(()) => Reply::Line(line),
        Err(error) => Reply::Value(json!({"id": request.id, "error": error.to_string()})),
    }
}

fn write_answer(
    out: &mut Vec<u8>,
    id: &Value,
    change: &Change,
    widths: &BTreeMap<String, (u16, Answer)>,
) -> io::Result<()> {
    out.extend_from_slice(b"{\"id\":");
    serde_json::to_writer(&mut *out, id)?;
    out.extend_from_slice(b",\"widths\":{");
    for (index, (name, (width, answer))) in widths.iter().enumerate() {
        if index > 0 {
            out.push(b',');
        }
        serde_json::to_writer(&mut *out, name)?;
        out.push(b':');
        sanu_json::write_file(change, answer, *width, out)?;
    }
    out.extend_from_slice(b"}}");
    Ok(())
}

/// Matches once, then lays out each width.
fn lay_out(request: &Request) -> Vec<(u16, Diff)> {
    let (old, new) = (&request.old, &request.new);
    let options = Options {
        present: request.change.present(),
        ..Options::default()
    };
    sanu::diff::lay_out_ahead(old, new, request.language, options, &request.widths);
    let pair = Pair::new(old, new, request.language, options);
    let widths = request.widths.iter();
    widths
        .map(|width| (*width, pair.at_indented(*width, request.indent)))
        .collect()
}

/// What a test can ask for with `SANU_FAULTS=1`, by a line of the new text.
#[derive(Clone, Copy)]
enum Fault {
    Panic,
    Overflow,
    Sleep(Duration),
}

impl Fault {
    fn find(text: &str) -> Option<Fault> {
        text.lines().find_map(|line| {
            let what = line.strip_prefix("# sanu-fault: ")?;
            match what {
                "panic" => Some(Fault::Panic),
                "overflow" => Some(Fault::Overflow),
                _ => {
                    let time = what.strip_prefix("sleep ")?.parse().ok()?;
                    Some(Fault::Sleep(Duration::from_millis(time)))
                }
            }
        })
    }
}

/// Goes deeper until the stack runs out, which ends the process.
fn overflow(depth: u64) -> u64 {
    let room = std::hint::black_box([depth; 64]);
    if room[0] == u64::MAX {
        return 0;
    }
    overflow(depth + 1).wrapping_add(room[1])
}
