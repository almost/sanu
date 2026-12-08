use crate::arguments::Colour;
use std::borrow::Cow;
use std::io::IsTerminal;

#[derive(Clone, Copy)]
pub struct Style {
    pub colour: bool,
}

/// What a piece of output is, as codes for the terminal.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Paint {
    Plain,
    Dim,
    Bold,
    /// A whole line that changed, or its sign.
    Removed,
    Added,
    /// What changed in a line that is partly the same. The line under it helps with
    /// signs as small as a dot, and people who cannot tell red from green.
    RemovedPart,
    AddedPart,
    /// What is the same at the other end of a move.
    Moved,
    /// Spaces show no other colour than one behind them.
    RemovedSpace,
    AddedSpace,
    /// The sign of a line whose code went deeper or shallower in its blocks.
    Depth,
    /// A quiet band behind the indentation of such a line.
    DepthBand,
}

impl Style {
    pub fn paint<'a>(self, paint: Paint, text: &'a str) -> Cow<'a, str> {
        let code = match paint {
            Paint::Plain => "",
            Paint::Dim => "2",
            Paint::Bold => "1",
            Paint::Removed => "31",
            Paint::Added => "32",
            Paint::RemovedPart => "1;4;31",
            Paint::AddedPart => "1;4;32",
            Paint::Moved => "36",
            Paint::RemovedSpace => "41",
            Paint::AddedSpace => "42",
            Paint::Depth => "34",
            Paint::DepthBand => "100",
        };
        match self.colour && !code.is_empty() && !text.is_empty() {
            true => Cow::Owned(format!("\x1b[{code}m{text}\x1b[0m")),
            false => Cow::Borrowed(text),
        }
    }
}

pub fn wants_colour(colour: Colour) -> bool {
    let is_set = |name| std::env::var_os(name).is_some_and(|value| !value.is_empty());
    match colour {
        Colour::Always => true,
        Colour::Never => false,
        Colour::Auto if is_set("NO_COLOR") => false,
        Colour::Auto if std::env::var_os("TERM").is_some_and(|term| term == "dumb") => false,
        // Its output goes to git, which sends it on to the pager.
        Colour::Auto => std::io::stdout().is_terminal() || is_set("GIT_PAGER_IN_USE"),
    }
}

/// How wide the output can be. git sets COLUMNS when it starts its pager.
pub fn columns() -> usize {
    let columns = std::env::var("COLUMNS").ok();
    let columns = columns.and_then(|columns| columns.trim().parse().ok());
    let columns = columns.filter(|columns| *columns > 0);
    let of_terminal = || Some(usize::from(terminal_size::terminal_size()?.0.0));
    columns.or_else(of_terminal).unwrap_or(80)
}

/// Text as it is safe to print. A file can hold codes that would change colours, or
/// hide or reorder what we show.
pub fn visible(text: &str) -> Cow<'_, str> {
    let is_bad =
        |c: char| c.is_control() || matches!(c, '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}');
    if !text.contains(is_bad) {
        return Cow::Borrowed(text);
    }
    let picture = |c: char| match c {
        // These have pictures of their own in Unicode.
        '\0'..='\u{1f}' => char::from_u32(0x2400 + c as u32).unwrap_or('\u{fffd}'),
        '\u{7f}' => '\u{2421}',
        c if is_bad(c) => '\u{fffd}',
        c => c,
    };
    Cow::Owned(text.chars().map(picture).collect())
}
