use crate::language::{Language, Plugin, Problem, Refusal};
use crate::source::{Kind, Source, with_plain_newlines};
use crate::walk::{Piece, walk};
use crate::words;
use std::borrow::Cow;
use std::ops::Range;

/// A text laid out at a width, or as its author wrote it.
#[derive(Clone, Debug)]
pub struct Layout {
    pub source: Source,
    /// From the original (with `\n` line endings) to `source`.
    pub pieces: Vec<Piece>,
    /// Where each piece starts in the original, in the order of `pieces`.
    pub origins: Vec<Origin>,
    /// The reason when `source` is the original text.
    pub as_written: Option<Refusal>,
    /// The original lines of each token. A bracket or comma that the formatter
    /// added has those of the code beside it.
    pub token_lines: Vec<Lines>,
    /// The original lines of each line. None for a blank line between statements,
    /// as the formatter chooses those itself.
    pub lines: Vec<Option<Lines>>,
}

/// The first and last line something came from, counted from 1.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Lines {
    pub first: usize,
    pub last: usize,
}

/// A place in the original text: the line, counted from 1, and the column in UTF-16
/// units, counted from 0. The text is without its byte order mark and has `\n` line
/// endings.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Place {
    pub line: usize,
    pub column: usize,
}

/// Where a piece starts in the original.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Origin {
    pub place: Place,
    /// The two ends of the piece hold the same bytes, so a place inside one is as far
    /// into the other.
    pub same: bool,
}

impl Lines {
    fn and(self, other: Lines) -> Lines {
        Lines {
            first: self.first.min(other.first),
            last: self.last.max(other.last),
        }
    }
}

pub fn lay_out(text: &str, language: Language, width: u16) -> Layout {
    lay_out_indented(text, language, width, 4)
}

/// Like `lay_out`, with 2 or 4 spaces to an indent level in Python.
pub fn lay_out_indented(text: &str, language: Language, width: u16, indent: u8) -> Layout {
    // Layouts made ahead use the usual indent of 4.
    #[cfg(not(target_arch = "wasm32"))]
    if indent == 4
        && let Some(layout) = ahead::take(text, language, width)
    {
        return layout;
    }
    lay_out_now(text, language, width, indent)
}

fn lay_out_now(text: &str, language: Language, width: u16, indent: u8) -> Layout {
    let Some(plugin) = language.plugin() else {
        return leave_as_written(text, None, no_plugin());
    };
    let text = code_of(text, plugin);
    let original = plugin.read(&text);
    let formatted = plugin.format_indented(&original.text, width, indent);
    checked_or_original(plugin, original, formatted)
}

/// The stack each thread that lays out gets: the formatters go one call
/// deeper for each level of nesting, and 2 MB is enough for only some 2000
/// levels.
pub const STACK: usize = 256 << 20;

/// Layouts made at once on threads of their own, before they are asked for.
#[cfg(not(target_arch = "wasm32"))]
pub mod ahead {
    use super::{Layout, STACK, lay_out_now};
    use crate::language::Language;
    use std::panic::{AssertUnwindSafe, catch_unwind};
    use std::sync::{Arc, Mutex, PoisonError};
    use std::thread::JoinHandle;

    /// A layout being made, or made: `None` when it panicked.
    enum State {
        Making(JoinHandle<Option<Layout>>),
        Made(Option<Box<Layout>>),
    }

    /// One text at one width in one language, and its layout.
    struct Job {
        text: String,
        language: Language,
        width: u16,
        state: Mutex<State>,
    }

    /// What the last [`lay_out`] started.
    static STARTED: Mutex<Vec<Arc<Job>>> = Mutex::new(Vec::new());

    /// Starts laying out each text in TEXTS at each width in WIDTHS in
    /// LANGUAGE, all at once, a thread each, for [`super::lay_out`] to give
    /// (waiting for it when it is not done), in place of those an earlier
    /// call started. A layout that panics is left out, to panic again when
    /// asked for.
    pub fn lay_out(texts: &[&str], language: Language, widths: &[u16]) {
        let mut jobs: Vec<Arc<Job>> = Vec::new();
        for &text in texts {
            for &width in widths {
                if jobs.iter().any(|job| job.text == text && job.width == width) {
                    continue;
                }
                let owned = text.to_string();
                let make = move || catch_unwind(AssertUnwindSafe(|| lay_out_now(&owned, language, width, 4))).ok();
                let Ok(thread) = std::thread::Builder::new().stack_size(STACK).spawn(make) else {
                    continue;
                };
                jobs.push(Arc::new(Job {
                    text: text.to_string(),
                    language,
                    width,
                    state: Mutex::new(State::Making(thread)),
                }));
            }
        }
        *STARTED.lock().unwrap_or_else(PoisonError::into_inner) = jobs;
    }

    /// The layout [`lay_out`] made of TEXT at WIDTH in LANGUAGE, if it
    /// started one, once it is done.
    pub(super) fn take(text: &str, language: Language, width: u16) -> Option<Layout> {
        let job = {
            let started = STARTED.lock().unwrap_or_else(PoisonError::into_inner);
            let found = started.iter().find(|job| job.language == language && job.width == width && job.text == text);
            Arc::clone(found?)
        };
        let mut state = job.state.lock().unwrap_or_else(PoisonError::into_inner);
        if matches!(*state, State::Making(_))
            && let State::Making(thread) = std::mem::replace(&mut *state, State::Made(None))
        {
            *state = State::Made(thread.join().ok().flatten().map(Box::new));
        }
        match &*state {
            State::Made(layout) => layout.as_deref().cloned(),
            State::Making(_) => None,
        }
    }
}

fn checked_or_original(
    plugin: &dyn Plugin,
    original: Source,
    formatted: Result<String, Refusal>,
) -> Layout {
    match formatted.and_then(|formatted| checked(plugin, &original, &formatted)) {
        Ok(layout) => layout,
        Err(reason) => as_written(original, reason),
    }
}

/// Without the mark for the byte order that can start a file. It is no code, and
/// Ruff takes it off where Biome leaves it.
fn code_of<'a>(text: &'a str, plugin: &dyn Plugin) -> Cow<'a, str> {
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    if plugin.keep_crlf() {
        Cow::Borrowed(text)
    } else {
        with_plain_newlines(text)
    }
}

/// The same with a layout that someone else made. Refuses when that is not the same code.
pub fn lay_out_as(text: &str, laid_out: &str, plugin: &dyn Plugin) -> Result<Layout, Refusal> {
    checked(plugin, &plugin.read(&code_of(text, plugin)), laid_out)
}

fn checked(plugin: &dyn Plugin, original: &Source, laid_out: &str) -> Result<Layout, Refusal> {
    let source = plugin.read(laid_out);
    let pieces = walk(plugin, original, &source)?;
    let (token_lines, lines) = original_lines(original, &source, &pieces);
    let mut places = Places::new(original);
    let origins = pieces.iter().map(|piece| Origin {
        place: places.at(piece.from.start),
        same: original.text[piece.from.clone()] == source.text[piece.to.clone()],
    });
    Ok(Layout {
        origins: origins.collect(),
        source,
        pieces,
        as_written: None,
        token_lines,
        lines,
    })
}

/// The layout of a file that is not there: no tokens, and nothing to refuse.
pub fn not_there(plugin: &dyn Plugin) -> Layout {
    let source = plugin.read("");
    debug_assert!(source.tokens.is_empty(), "an empty text has no tokens");
    Layout {
        pieces: vec![],
        origins: vec![],
        as_written: None,
        token_lines: vec![],
        lines: vec![None; source.line_starts.len()],
        source,
    }
}

/// A text as its author wrote it. None is for a language that has no plug-in.
pub fn leave_as_written(text: &str, language: Option<Language>, reason: Refusal) -> Layout {
    let source = match language.and_then(Language::plugin) {
        Some(plugin) => plugin.read(&code_of(text, plugin)),
        None => words::read(&with_plain_newlines(text)),
    };
    as_written(source, reason)
}

pub fn no_plugin() -> Refusal {
    Refusal {
        problem: Problem::NoPlugin,
        detail: String::new(),
        from_line: None,
        to_line: None,
    }
}

fn as_written(source: Source, reason: Refusal) -> Layout {
    let tokens = source.tokens.iter().enumerate();
    let pieces = tokens
        .map(|(index, token)| Piece {
            from: token.range.clone(),
            to: token.range.clone(),
            from_token: index,
            to_token: index,
        })
        .collect::<Vec<Piece>>();
    let mut places = Places::new(&source);
    let origins = pieces.iter().map(|piece| Origin {
        place: places.at(piece.from.start),
        same: true,
    });
    let origins = origins.collect();
    let token_lines = source.tokens.iter();
    Layout {
        origins,
        token_lines: token_lines
            .map(|token| lines_of(&source, &token.range))
            .collect(),
        // Every line is its own, the blank ones too.
        lines: (1..=source.line_starts.len())
            .map(|line| {
                Some(Lines {
                    first: line,
                    last: line,
                })
            })
            .collect(),
        pieces,
        as_written: Some(reason),
        source,
    }
}

/// Turns bytes into places. Quick when asked for places in order, as on one long line
/// it counts on from the last place and not from the start of the line.
struct Places<'a> {
    source: &'a Source,
    byte: usize,
    place: Place,
    /// Where the line of `place` ends.
    line_end: usize,
    /// A file with no plug-in keeps its byte order mark, which takes no column.
    mark: usize,
}

impl Places<'_> {
    fn new(source: &Source) -> Places<'_> {
        Places {
            source,
            byte: 0,
            place: Place { line: 1, column: 0 },
            line_end: 0,
            mark: usize::from(source.text.starts_with('\u{feff}')),
        }
    }

    fn at(&mut self, byte: usize) -> Place {
        if !(self.byte <= byte && byte < self.line_end) {
            let line = self.source.line_at(byte);
            let next = self.source.line_starts.get(line).copied();
            self.byte = self.source.line_starts[line - 1];
            self.place = Place { line, column: 0 };
            self.line_end = next.unwrap_or(usize::MAX);
        }
        let units = self.source.text[self.byte..byte].encode_utf16().count();
        self.place.column += units;
        self.byte = byte;
        let column = match self.place.line {
            1 => self.place.column.saturating_sub(self.mark),
            _ => self.place.column,
        };
        Place {
            column,
            ..self.place
        }
    }
}

type OriginalLines = (Vec<Lines>, Vec<Option<Lines>>);

fn original_lines(original: &Source, source: &Source, pieces: &[Piece]) -> OriginalLines {
    let mut tokens: Vec<Option<Lines>> = vec![None; source.tokens.len()];
    let mut lines: Vec<Option<Lines>> = vec![None; source.line_starts.len()];
    let add = |to: &mut Option<Lines>, from: Lines| {
        *to = Some(to.map_or(from, |lines| lines.and(from)));
    };
    for piece in pieces {
        let from = lines_of(original, &piece.from);
        add(&mut tokens[piece.to_token], from);
        // A piece over several lines holds the same bytes on both sides, as
        // only quotes and the like can differ.
        let mut start = piece.to.start;
        while start < piece.to.end {
            let line = source.line_at(start);
            let next = source.line_starts.get(line).copied();
            let end = next.unwrap_or(piece.to.end).min(piece.to.end);
            let from = if end == piece.to.end && start == piece.to.start {
                from
            } else {
                let offset = |to: usize| piece.from.start + (to - piece.to.start);
                lines_of(original, &(offset(start)..offset(end)))
            };
            add(&mut lines[line - 1], from);
            start = end;
        }
    }
    let token_lines = with_neighbours(source, &tokens);
    for (token, lines_of_token) in source.tokens.iter().zip(&token_lines) {
        let line = &mut lines[source.line_at(token.range.start) - 1];
        line.get_or_insert(*lines_of_token);
    }
    (token_lines, lines)
}

fn lines_of(source: &Source, range: &Range<usize>) -> Lines {
    Lines {
        first: source.line_at(range.start),
        last: source.line_at(range.end.saturating_sub(1).max(range.start)),
    }
}

/// Gives a token without original lines those of the code beside it: what
/// follows an opening bracket, and what comes before anything else.
fn with_neighbours(source: &Source, tokens: &[Option<Lines>]) -> Vec<Lines> {
    let is_comment = |index: usize| source.tokens[index].kind == Kind::Comment;
    let mut after = vec![None; tokens.len()];
    let mut next = None;
    for index in (0..tokens.len()).rev() {
        after[index] = next;
        if tokens[index].is_some() && !is_comment(index) {
            next = tokens[index].map(|lines| Lines {
                last: lines.first,
                ..lines
            });
        }
    }
    let mut before = None;
    let mut found = Vec::with_capacity(tokens.len());
    for (index, lines) in tokens.iter().enumerate() {
        let opens = source.tokens[index].kind == Kind::Open;
        let (best, other) = if opens {
            (after[index], before)
        } else {
            (before, after[index])
        };
        let start = Lines { first: 1, last: 1 };
        found.push(lines.or(best).or(other).unwrap_or(start));
        if lines.is_some() && !is_comment(index) {
            before = lines.map(|lines| Lines {
                first: lines.last,
                ..lines
            });
        }
    }
    found
}

#[cfg(all(test, feature = "lang-csharp"))]
mod tests {
    use super::*;
    use crate::walk::walk_same_code;

    #[test]
    fn unsafe_csharp_layouts_show_the_original_and_a_reason() {
        let plugin = Language::CSharp.plugin().unwrap();
        for (before, after) in [
            ("enum E {}; struct S {};", "enum E {} struct S {};"),
            ("namespace N { class C {}; }", "namespace N { class C {} };"),
            (r#"var s = $"{n: N2}";"#, r#"var s = $"{n:N2}";"#),
            (r#"var s = $" {n}";"#, r#"var s = $"{n}";"#),
            (
                "class C { /* why */ int x; }",
                "class C { int /* why */ x; }",
            ),
            (
                "class C { int M() => F(x, y); }",
                "class C { int M() => F(y, x); }",
            ),
            ("class C { int[,] x; }", "class C { int[] x; }"),
            (
                "using Z;\n#if DEBUG\nusing A;\n#endif\n",
                "using A;\n#if DEBUG\nusing Z;\n#endif\n",
            ),
            (
                "using Z;\n#nullable enable\nusing A;\n",
                "using A;\n#nullable enable\nusing Z;\n",
            ),
            (
                "#if DEBUG\n#define OTHER\n#endif\nusing A;",
                "using A;\n#if DEBUG\n#define OTHER\n#endif\n",
            ),
            ("using Z; // for Z\nusing A;", "using A; // for Z\nusing Z;"),
            (
                "class C { static int A; public int B; }",
                "class C { public int A; static int B; }",
            ),
        ] {
            assert!(lay_out_as(before, after, plugin).is_err(), "{after}");
            // The same mapper runs when we carry marks between approved widths.
            assert!(
                walk_same_code(plugin, &plugin.read(before), &plugin.read(after)).is_err(),
                "{after}"
            );
            let layout = checked_or_original(plugin, plugin.read(before), Ok(after.to_owned()));
            assert_eq!(layout.source.text, before);
            assert!(!layout.as_written.expect("a reason").detail.is_empty());
        }
    }
}
