//! The `sanu` command.

mod arguments;
mod cell;
mod files;
mod hunks;
mod overflow;
mod screen;
mod serve;
mod terminal;

use arguments::{Arguments, Request, Wanted, help};
use files::{Change, Content};
use sanu_json::{Answer, Formats};
use std::io::{self, BufWriter, ErrorKind, Write};
use std::process::ExitCode;

/// See [`sanu::layout::STACK`].
const STACK: usize = sanu::layout::STACK;

const BAD_USE: u8 = 2;

fn main() -> ExitCode {
    // Without this, a crash in a formatter that we recover from would still print.
    std::panic::set_hook(Box::new(|_| {}));
    let work = std::thread::Builder::new().stack_size(STACK).spawn(run);
    let done = match work {
        Ok(thread) => thread.join().unwrap_or(Err(Failure::Crash)),
        Err(error) => Err(Failure::Output(error)),
    };
    let problem = match done {
        Ok(()) => return ExitCode::SUCCESS,
        // The reader has seen enough, as in `sanu a b | head`.
        Err(Failure::Output(error)) if error.kind() == ErrorKind::BrokenPipe => {
            return ExitCode::SUCCESS;
        }
        Err(Failure::Output(error)) => error.to_string(),
        Err(Failure::Use(problem)) => format!("{problem}\nTry sanu --help."),
        Err(Failure::File(problem)) => problem,
        Err(Failure::Crash) => "something went wrong inside sanu".to_string(),
    };
    let _ = writeln!(io::stderr(), "sanu: {problem}");
    ExitCode::from(BAD_USE)
}

enum Failure {
    Use(String),
    File(String),
    Output(io::Error),
    Crash,
}

impl From<io::Error> for Failure {
    fn from(error: io::Error) -> Failure {
        Failure::Output(error)
    }
}

fn run() -> Result<(), Failure> {
    let wanted = arguments::read(std::env::args_os().skip(1), from_git()).map_err(Failure::Use)?;
    let mut out = BufWriter::new(io::stdout().lock());
    let arguments = match wanted {
        Wanted::Diff(arguments) => arguments,
        Wanted::Help => {
            out.write_all(help().as_bytes())?;
            return Ok(out.flush()?);
        }
        Wanted::Serve => {
            return Ok(serve::run(
                serve::Mode::Serve,
                io::stdin().lock(),
                &mut out,
            )?);
        }
        Wanted::ServeOne => return Ok(serve::run(serve::Mode::One, io::stdin().lock(), &mut out)?),
        Wanted::Languages => {
            serde_json::to_writer(&mut out, &sanu_json::languages()).map_err(io::Error::from)?;
            writeln!(out)?;
            return Ok(out.flush()?);
        }
        Wanted::Version => {
            let version = env!("CARGO_PKG_VERSION");
            writeln!(out, "sanu {version} ({})", env!("SANU_COMMIT"))?;
            return Ok(out.flush()?);
        }
    };
    let content = match (arguments.request.read(), &arguments.request) {
        (Ok(content), _) => content,
        // git stops at the first file where we fail, and leaves out the rest.
        (Err(problem), Request::Git(_) | Request::Unmerged(_)) => Content::NotShown(problem),
        (Err(problem), Request::Files { .. }) => return Err(Failure::File(problem)),
    };
    let formats = match overflow::is_possible(&arguments.request.change(), &content) {
        true => match overflow::run_in_child()? {
            Some(0) => return Ok(()),
            Some(_) => return Err(Failure::Crash),
            None => Formats::No,
        },
        false => Formats::Yes,
    };
    show(&arguments, &content, formats, &mut out)?;
    Ok(out.flush()?)
}

fn show(
    arguments: &Arguments,
    content: &Content,
    formats: Formats,
    out: &mut impl Write,
) -> io::Result<()> {
    let change = arguments.request.change();
    let language = match content {
        Content::Texts { old, new } => change.language_of(old, new),
        Content::NotShown(_) => change.language(),
    };
    if arguments.json {
        let width = arguments.width.unwrap_or(sanu_json::WIDTH);
        let answer = Answer::new(content, language, change.present(), formats, |_| width);
        return sanu_json::write(&change, &answer, width, out);
    }
    let style = terminal::Style {
        colour: terminal::wants_colour(arguments.colour),
    };
    if matches!(arguments.request, Request::Git(_) | Request::Unmerged(_)) {
        screen::header(&change, style, out)?;
    }
    let columns = terminal::columns();
    let mut frame = None;
    let answer = Answer::new(content, language, change.present(), formats, |texts| {
        let chosen = screen::Frame::choose(texts, columns, arguments.width);
        frame = Some(chosen);
        chosen.code
    });
    screen::write(&change, &answer, frame, style, out)
}

/// git sets this for the program it runs, whatever the file.
fn from_git() -> bool {
    std::env::var_os("GIT_DIFF_PATH_COUNTER").is_some()
}

impl Request {
    fn change(&self) -> Change {
        match self {
            Request::Files { old, new } => Change::between(old, new),
            Request::Git(change) => change.clone(),
            Request::Unmerged(path) => Change::at(path),
        }
    }

    fn read(&self) -> Result<Content, String> {
        match self {
            Request::Files { old, new } => files::read(old, new),
            Request::Git(change) => files::read(&change.old_file, &change.new_file),
            Request::Unmerged(_) => Ok(Content::NotShown("Not merged yet".to_string())),
        }
    }
}
