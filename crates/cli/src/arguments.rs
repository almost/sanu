use crate::files::{Change, read_mode};
use sanu::diff::WIDEST;
use sanu::language::{self, LANGUAGES};
use std::ffi::OsString;
use std::path::PathBuf;

/// The `--help` text, with the languages from the table.
pub fn help() -> String {
    let formats: Vec<String> = LANGUAGES
        .iter()
        .map(|entry| {
            let extensions: Vec<String> =
                entry.extensions.iter().map(|it| format!(".{it}")).collect();
            format!("{} ({})", entry.name, extensions.join(", "))
        })
        .collect();
    let names = language::names();
    let (last, rest) = names.split_last().expect("there is a language");
    let formats = match formats.split_last() {
        Some((last, rest)) if !rest.is_empty() => format!("{} and {last}", rest.join(", ")),
        _ => formats.join(""),
    };
    let names = match rest.is_empty() {
        true => last.to_string(),
        false => format!("{} or {last}", rest.join(", ")),
    };
    HELP.replace("{formats}", &formats)
        .replace("{names}", &names)
}

const HELP: &str = "\
Shows what changed between two versions of a file. It lays out both sides the same
way and marks the tokens that changed, so a change of layout alone does not show.
It formats {formats}. It shows
any other file, or one with a syntax error, as its author wrote it.

Use:
  sanu [OPTIONS] OLD NEW
  sanu serve
  sanu languages --json
  GIT_EXTERNAL_DIFF=sanu git diff
  GIT_EXTERNAL_DIFF='sanu --width 80' git diff

/dev/null stands for a file that is not there. The language comes from the name of
NEW, or from OLD when NEW has no extension.

Options:
  --width N        Lay the code out at N columns a side, from 1 to 320. Line numbers
                   and signs come on top. You get two sides when both fit in the
                   terminal at that width, and one column if not.
                   Without this option, the code has the width of the terminal, up to
                   128 columns a side. You get two sides when each has 56 columns or
                   more, which takes a terminal about 127 wide. A new or deleted file
                   is always one column.
  --color WHEN     always, never or auto. Auto, which you get without this option,
                   uses colour in a terminal and in git's pager, unless NO_COLOR is
                   set.
  --json           Write one line of JSON for each pair of files, with every row. The
                   width is 80 unless you give --width. Lines count from 1. The start
                   and end of a token are UTF-16 units into the text of its cell, as
                   in JavaScript. The README describes the fields.
  --version        Show the version and the commit it was built from.
  -h, --help       Show this.

In the output, - is a line that went or changed, and + is a line that is new or
changed. Without colour, ^ under a line points at what changed in it. Code that moved
in the file has < where it was and > where it is now. It shows only the start of what
moved away and did not change. The numbers
are those of the lines in the files. One long line of a file can be several lines
here, all with the same number, and several short ones can be one line, with the
number of the first. The width comes from COLUMNS, or else from the terminal, or
else is 80.

sanu serve is for a program that keeps sanu running. Give it one line of JSON for
each pair of texts on stdin, and it writes one line of JSON for each on stdout, in
the same order. A request has an id of any kind, which comes back as it is, the path,
the old and new texts, and widths, a list of widths. Leave the old text empty for a
new file and the new one for a deleted file. It may also have the language ({names}) and an old_path for a rename. When a side is an empty file that is there, give old_present or new_present as true. The answer has the id, and widths,
which holds what --json writes for each width. A request it cannot read gets the id
and an error instead. It stops at the end of stdin. The README has more.

sanu languages --json lists the languages it knows as one line of JSON, in order: for
each, its name, its extensions with the dot, and viewers, on or off. sanu serve
answers {\"op\":\"languages\"} with the same list.

The exit code is 0 when it worked, with or without changes, and 2 when it did not.
";

pub enum Wanted {
    Help,
    Version,
    /// Answers requests on stdin until it ends.
    Serve,
    /// Answers one request on stdin, for `Serve`.
    ServeOne,
    /// Prints the table of languages as JSON.
    Languages,
    Diff(Arguments),
}

pub struct Arguments {
    pub request: Request,
    /// In code columns for each side.
    pub width: Option<u16>,
    pub colour: Colour,
    pub json: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Colour {
    Always,
    Never,
    Auto,
}

pub enum Request {
    Files {
        old: PathBuf,
        new: PathBuf,
    },
    Git(Change),
    /// git gives only the path of a file with a conflict.
    Unmerged(PathBuf),
}

pub fn read(arguments: impl Iterator<Item = OsString>, from_git: bool) -> Result<Wanted, String> {
    let mut arguments = arguments.peekable();
    let mut files: Vec<OsString> = vec![];
    let (mut width, mut colour, mut json) = (None, Colour::Auto, false);
    while let Some(argument) = arguments.next() {
        let text = argument.to_str().unwrap_or_default();
        if !text.starts_with('-') || text == "-" {
            files.push(argument);
            // What git gives us starts here, and one of its paths can look like an option.
            if from_git {
                files.extend(arguments.by_ref());
            }
            continue;
        }
        let (name, value) = match text.split_once('=') {
            Some((name, value)) => (name, Some(value.to_string())),
            None => (text, None),
        };
        match (name, &value) {
            ("-h" | "--help", None) => return Ok(Wanted::Help),
            ("--version", None) => return Ok(Wanted::Version),
            ("--json", None) => json = true,
            ("--", None) => files.extend(arguments.by_ref()),
            ("--width" | "--color", _) => {
                let next = || arguments.next()?.into_string().ok();
                let value = value.or_else(next);
                let value = value.ok_or_else(|| format!("{name} needs a value"))?;
                match name {
                    "--width" => width = Some(read_width(&value)?),
                    _ => colour = read_colour(&value)?,
                }
            }
            _ if from_git => {
                files.push(argument);
                files.extend(arguments.by_ref());
            }
            _ => return Err(format!("there is no option {text}")),
        }
    }
    let serve = match files.as_slice() {
        [one] if one == "serve" => Some(Wanted::Serve),
        // What `sanu serve` runs for a big request. Not for people, so not in HELP.
        [one] if one == "serve-one" => Some(Wanted::ServeOne),
        _ => None,
    };
    if let Some(serve) = serve.filter(|_| !from_git) {
        return match (width, colour, json) {
            (None, Colour::Auto, false) => Ok(serve),
            _ => Err("serve takes no options".to_string()),
        };
    }
    if matches!(files.as_slice(), [one] if one == "languages") && !from_git {
        return match (width, colour, json) {
            (None, Colour::Auto, true) => Ok(Wanted::Languages),
            _ => Err("languages takes only --json".to_string()),
        };
    }
    Ok(Wanted::Diff(Arguments {
        request: request(files, from_git)?,
        width,
        colour,
        json,
    }))
}

fn read_width(value: &str) -> Result<u16, String> {
    let width = value.parse().ok();
    let width = width.filter(|width| (1..=WIDEST).contains(width));
    width.ok_or_else(|| format!("--width needs a number from 1 to {WIDEST}, not {value}"))
}

fn read_colour(value: &str) -> Result<Colour, String> {
    match value {
        "always" => Ok(Colour::Always),
        "never" => Ok(Colour::Never),
        "auto" => Ok(Colour::Auto),
        _ => Err(format!("--color needs always, never or auto, not {value}")),
    }
}

fn request(files: Vec<OsString>, from_git: bool) -> Result<Request, String> {
    let count = files.len();
    let mut files = files.into_iter();
    let mut next = || files.next().unwrap_or_default();
    match count {
        2 => Ok(Request::Files {
            old: next().into(),
            new: next().into(),
        }),
        1 if from_git => Ok(Request::Unmerged(next().into())),
        // A path, then the file, hash and mode of each side. For a rename, the new path
        // and a note about how alike the two are.
        7 | 9 => {
            let old_path = PathBuf::from(next());
            let (old_file, _, old_mode) = (next(), next(), next());
            let (new_file, _, new_mode) = (next(), next(), next());
            let new_path = match count {
                9 => next().into(),
                _ => old_path.clone(),
            };
            let about = sanu_json::Change {
                old_mode: read_mode(&old_mode),
                new_mode: read_mode(&new_mode),
                named: true,
                ..sanu_json::Change::between(old_path, new_path)
            };
            Ok(Request::Git(Change::new(
                about,
                old_file.into(),
                new_file.into(),
            )))
        }
        _ => Err(format!("give it two files, OLD and NEW, not {count}")),
    }
}
