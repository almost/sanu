use crate::declarations;
use crate::depth;
use crate::language::{Language, Plugin, Problem, Refusal};
use crate::layout::{Layout, lay_out_as, lay_out_indented, leave_as_written, no_plugin, not_there};
use crate::loose;
use crate::marks::{Carry, Mark, Marked, Marks, add};
use crate::matcher::{
    Limits, Match, Matched, MatchedBy, Matches, match_sources, match_syntax_error, match_words,
};
use crate::moves::{self, Move, Pinned};
use crate::nesting;
use crate::rows::{Row, line_up, rows_lined_up};
use crate::source::Source;
use crate::walk::walk_same_code;
use std::sync::{Arc, OnceLock};

/// The widest that both formatters allow. We match here, so that nearly all code
/// is on one line and the layout says little.
pub const WIDEST: u16 = 320;

#[derive(Clone, Copy, Debug, Default)]
pub struct Options {
    pub limits: Limits,
    /// Match again at each width, and do not carry the marks over from the widest.
    pub match_each_width: bool,
    /// Show code that moved as removed and added.
    pub ignore_moves: bool,
    /// Leave functions to the matcher, rather than pair each with the one of the same
    /// name. For a test that compares with the answer without that step.
    pub ignore_declarations: bool,
    /// Leave each side its own line breaks.
    pub keep_line_breaks: bool,
    pub present: Present,
}

/// Whether each file is there. None goes by the text, as for a caller that has only
/// the text: an empty one is a missing file. A missing file has no tokens, while an
/// empty file that is there is laid out like any other text, which for some
/// languages is a syntax error. The text of a missing side is ignored.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Present {
    pub old: Option<bool>,
    pub new: Option<bool>,
}

impl Present {
    /// Whether each side is missing.
    fn missing(self, old: &str, new: &str) -> Missing {
        let missing = |present: Option<bool>, text: &str| !present.unwrap_or(!text.is_empty());
        Missing {
            old: missing(self.old, old),
            new: missing(self.new, new),
        }
    }
}

#[derive(Clone, Copy, Debug)]
struct Missing {
    old: bool,
    new: bool,
}

/// Starts laying out OLD and NEW at the widest width and at each of WIDTHS,
/// a thread each, for [`Pair::new`] and [`Pair::at`] to take: the narrow
/// layouts go on while [`Pair::new`] matches at the widest. Only for Rust,
/// whose formatter is slow enough to gain, and not in WebAssembly, which
/// has no threads.
pub fn lay_out_ahead(old: &str, new: &str, language: Option<Language>, options: Options, widths: &[u16]) {
    #[cfg(not(target_arch = "wasm32"))]
    if language == Some(Language::Rust) {
        let missing = options.present.missing(old, new);
        let texts: Vec<&str> = [(old, missing.old), (new, missing.new)]
            .into_iter()
            .filter(|(_, missing)| !missing)
            .map(|(text, _)| text)
            .collect();
        let mut all = vec![WIDEST];
        all.extend(widths.iter().map(|width| (*width).clamp(1, WIDEST)));
        crate::layout::ahead::lay_out(&texts, Language::Rust, &all);
    }
    #[cfg(target_arch = "wasm32")]
    let _ = (old, new, language, options, widths);
}

/// Two texts laid out at one width.
#[derive(Clone, Debug)]
pub struct Diff {
    /// The two texts are the same code and only their layout differs, so `rows`
    /// has no marks.
    pub formatting_only: bool,
    /// Why a side is as its author wrote it. None when both are formatted.
    pub as_written: Option<AsWritten>,
    /// None when only the layout differs, as that needs no matcher, and for a given match.
    pub matched_by: Option<MatchedBy>,
    /// We knew that the texts differ and had no mark for it, so we marked the first
    /// place that does.
    pub used_safety_net: bool,
    pub old_breaks: OldBreaks,
    pub rows: Vec<Row>,
    /// Function and method ranges in the original texts.
    pub declarations: Arc<[Vec<DeclarationLines>; 2]>,
}

/// One function or method, with inclusive original line numbers.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DeclarationLines {
    pub name: String,
    pub first_line: usize,
    pub last_line: usize,
}

fn declaration_lines(plugin: Option<&dyn Plugin>, layout: &Layout) -> Vec<DeclarationLines> {
    let Some(plugin) = plugin else { return vec![] };
    let mut result: Vec<_> = plugin
        .declarations(&layout.source)
        .into_iter()
        .filter(|declaration| !declaration.kind.is_scope())
        .filter_map(|declaration| {
            let lines = layout.token_lines.get(declaration.whole)?;
            Some(DeclarationLines {
                name: declaration.name,
                first_line: lines.iter().map(|line| line.first).min()?,
                last_line: lines.iter().map(|line| line.last).max()?,
            })
        })
        .collect();
    // The plug-in lists parents first. Keep that order when they share a line range.
    result.sort_by_key(|decl| (decl.first_line, std::cmp::Reverse(decl.last_line)));
    result
}

/// Where the line breaks of the old side come from.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum OldBreaks {
    /// The formatter or the author, as nothing had to change.
    Own,
    /// The new side, where the two match.
    Copied,
    /// The formatter, as the copy was not the same code.
    Refused(Refusal),
}

/// The first reason that stopped us.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AsWritten {
    pub side: TextSide,
    /// The width that the formatter had.
    pub width: u16,
    pub reason: Refusal,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TextSide {
    Old,
    New,
}

/// Lays out two texts and marks what changed. For more than one width, make a `Pair`.
/// None is for a language that we cannot format. A new or deleted file has an empty side,
/// as `Present` has it by default.
pub fn diff(old: &str, new: &str, language: Option<Language>, width: u16) -> Diff {
    Pair::new(old, new, language, Options::default()).at(width)
}

/// What another program says of two texts at the widest.
#[derive(Clone, Debug)]
pub struct Given {
    pub matches: Matches,
    /// No two overlap. They are in the order of the old text.
    pub moves: Vec<Move>,
    /// Code to show as moved though it did not go past anything, as when it now has an
    /// `if` round it. It shares its rows as if it had stayed. No two overlap, nor do they
    /// overlap a move.
    pub moved_in_place: Vec<Move>,
}

/// Makes the match of two texts at the widest.
pub type Give<'a> = dyn Fn(&Source, &Source) -> Given + 'a;

/// Two texts, matched once for all widths.
pub struct Pair {
    old: String,
    new: String,
    language: Option<Language>,
    options: Options,
    missing: Missing,
    formatting_only: bool,
    /// At the widest, or as written when `as_written` says so.
    wide: Matching,
    changed_paragraphs: [Vec<crate::layout::Lines>; 2],
    declarations: Arc<[Vec<DeclarationLines>; 2]>,
    as_written: Option<AsWritten>,
    /// Always `Plugin::relayout`, but for the test of what happens when it is wrong.
    relayout: Relayout,
    /// Made when one of the sides fails at a narrower width.
    written: OnceLock<Matching>,
}

type Relayout = fn(&dyn Plugin, &Source, &Source, &Marks, u16) -> Option<String>;

/// One layout of both texts, with what changed between them.
struct Matching {
    old: Layout,
    new: Layout,
    matched_by: Option<MatchedBy>,
    /// Before `loose::settle`, which depends on the layout.
    marks: Marks,
    old_breaks: OldBreaks,
}

impl Pair {
    pub fn new(old: &str, new: &str, language: Option<Language>, options: Options) -> Pair {
        Pair::build(old, new, language, options, None)
    }

    /// Takes the match from `give` and does not look for moves of its own. It still runs our
    /// own matcher for `match_each_width`, and when a narrower width cannot be formatted.
    pub fn with_match(
        old: &str,
        new: &str,
        language: Option<Language>,
        options: Options,
        give: &Give,
    ) -> Pair {
        Pair::build(old, new, language, options, Some(give))
    }

    fn build(
        old: &str,
        new: &str,
        language: Option<Language>,
        options: Options,
        give: Option<&Give>,
    ) -> Pair {
        let missing = options.present.missing(old, new);
        let old = if missing.old { "" } else { old };
        let new = if missing.new { "" } else { new };
        let ((old_layout, new_layout), as_written) =
            match lay_out_both(old, new, language, missing, WIDEST, 4) {
                Ok((old, new)) => {
                    let why = first_refusal(&old, &new, WIDEST);
                    ((old, new), why)
                }
                Err(why) => (both_as_written(old, new, language, &why), Some(why)),
            };
        let plugin = language.and_then(Language::plugin);
        let (old_text, new_text) = (&old_layout.source, &new_layout.source);
        let formatting_only = is_formatting_only(plugin, old_text, new_text, as_written.is_some());
        let wide = match give {
            Some(give) if !formatting_only => {
                let given = give(&old_layout.source, &new_layout.source);
                Matching::given(old_layout, new_layout, language, given)
            }
            _ => {
                let syntax = as_written.as_ref().is_some_and(is_syntax_error);
                Matching::new(
                    old_layout,
                    new_layout,
                    language,
                    options,
                    formatting_only,
                    syntax,
                )
            }
        };
        #[cfg(feature = "lang-markdown")]
        let changed_paragraphs = if language == Some(Language::Markdown) && !formatting_only {
            [
                crate::language::changed_paragraphs(&wide.old, &wide.marks.old),
                crate::language::changed_paragraphs(&wide.new, &wide.marks.new),
            ]
        } else {
            Default::default()
        };
        #[cfg(not(feature = "lang-markdown"))]
        let changed_paragraphs = Default::default();
        let declarations = Arc::new([
            declaration_lines(plugin, &wide.old),
            declaration_lines(plugin, &wide.new),
        ]);
        Pair {
            changed_paragraphs,
            declarations,
            old: old.to_string(),
            new: new.to_string(),
            language,
            options,
            missing,
            formatting_only,
            wide,
            as_written,
            relayout: |plugin, old, new, marks, width| plugin.relayout(old, new, marks, width),
            written: OnceLock::new(),
        }
    }

    pub fn formatting_only(&self) -> bool {
        self.formatting_only
    }

    /// The diff at `width`, with Python laid out at 4 spaces to a level.
    pub fn at(&self, width: u16) -> Diff {
        self.at_indented(width, 4)
    }

    /// The diff at `width`, with Python laid out at `indent` spaces to a level (2 or 4).
    /// Other languages ignore `indent`.
    pub fn at_indented(&self, width: u16, indent: u8) -> Diff {
        let width = width.clamp(1, WIDEST);
        let indent = if self.language == Some(Language::Python) {
            indent
        } else {
            4
        };
        let independent = self
            .language
            .and_then(Language::plugin)
            .is_some_and(Plugin::independent_layouts);
        if (width == WIDEST && indent == 4) || (self.as_written.is_some() && !independent) {
            let only = self.formatting_only;
            return self.finish(&self.wide, self.as_written.clone(), only);
        }
        let narrow = self
            .laid_out(width, indent)
            .and_then(|matching| self.with_new_breaks(matching, width));
        match narrow {
            Ok(narrow) => {
                let why = first_refusal(&narrow.old, &narrow.new, width);
                let only = self.formatting_only
                    && (why.is_none()
                        || folds_as_written(self.language.and_then(Language::plugin)));
                self.finish(&narrow, why, only)
            }
            Err(reason) => {
                // Shown as written, so it folds only when the plug-in says so.
                let plugin = self.language.and_then(Language::plugin);
                let only = self.formatting_only && folds_as_written(plugin);
                let written = self.written.get_or_init(|| {
                    let (old, new) = both_as_written(&self.old, &self.new, self.language, &reason);
                    Matching::new(
                        old,
                        new,
                        self.language,
                        self.options,
                        only,
                        is_syntax_error(&reason),
                    )
                });
                self.finish(written, Some(reason), only)
            }
        }
    }

    fn laid_out(&self, width: u16, indent: u8) -> Result<Matching, AsWritten> {
        let (old, new) = lay_out_both(
            &self.old,
            &self.new,
            self.language,
            self.missing,
            width,
            indent,
        )?;
        if self.options.match_each_width {
            let only = self.formatting_only;
            return Ok(Matching::new(
                old,
                new,
                self.language,
                self.options,
                only,
                false,
            ));
        }
        let old_carry = self.carry(TextSide::Old, width, &self.wide.old, &old)?;
        let new_carry = self.carry(TextSide::New, width, &self.wide.new, &new)?;
        let marks = self.wide.marks.carry(&old_carry, &new_carry);
        Ok(Matching {
            old,
            new,
            matched_by: self.wide.matched_by,
            marks,
            old_breaks: OldBreaks::Own,
        })
    }

    /// Copies matching breaks and checks that the old side still reads the same.
    fn with_new_breaks(&self, mut matching: Matching, width: u16) -> Result<Matching, AsWritten> {
        let Some(plugin) = self.language.and_then(Language::plugin) else {
            return Ok(matching);
        };
        if self.formatting_only
            || self.options.keep_line_breaks
            || matching.old.as_written.is_some()
            || matching.new.as_written.is_some()
        {
            return Ok(matching);
        }
        let (old, new) = (&matching.old.source, &matching.new.source);
        let text = (self.relayout)(plugin, old, new, &matching.marks, width);
        let Some(text) = text.filter(|text| *text != old.text) else {
            return Ok(matching);
        };
        let checked = lay_out_as(&self.old, &text, plugin).and_then(|layout| {
            let pieces = walk_same_code(plugin, old, &layout.source)?;
            let carry = Carry::new(old, &layout.source, pieces);
            let marks = matching.marks.carry(&carry, &Carry::nowhere(new));
            Ok((layout, marks))
        });
        match checked {
            Ok((layout, marks)) => {
                matching.old = layout;
                matching.marks = marks;
                matching.old_breaks = OldBreaks::Copied;
            }
            Err(reason) if plugin.require_checked_breaks() => {
                return Err(AsWritten {
                    side: TextSide::Old,
                    width,
                    reason,
                });
            }
            Err(reason) => matching.old_breaks = OldBreaks::Refused(reason),
        }
        Ok(matching)
    }

    fn carry(
        &self,
        side: TextSide,
        width: u16,
        wide: &Layout,
        narrow: &Layout,
    ) -> Result<Carry, AsWritten> {
        let fail = |reason| AsWritten {
            side,
            width,
            reason,
        };
        let plugin = self.language.and_then(Language::plugin);
        let plugin = plugin.ok_or_else(|| fail(no_plugin()))?;
        let pieces = walk_same_code(plugin, &wide.source, &narrow.source).map_err(fail)?;
        Ok(Carry::new(&wide.source, &narrow.source, pieces))
    }

    fn finish(
        &self,
        matching: &Matching,
        as_written: Option<AsWritten>,
        formatting_only: bool,
    ) -> Diff {
        let (old, new) = (&matching.old.source, &matching.new.source);
        let mut marks = matching.marks.clone();
        let plugin = self.language.and_then(Language::plugin);
        // A syntax error that the grammar reads differently leaves the plain token
        // marks as they are: there is no formatter layout for them to settle.
        let plain_for_error = as_written.as_ref().is_some_and(is_syntax_error)
            && plugin.is_some_and(|plugin| !plugin.grammar_reads_syntax_errors());
        if !plain_for_error && plugin.is_none_or(Plugin::settle_punctuation) {
            loose::settle(old, new, &mut marks);
        }
        if formatting_only {
            marks.old.clear();
            marks.new.clear();
        } else if as_written.is_none()
            && let Some(plugin) = plugin
        {
            plugin.settle_layout_marks(old, new, &mut marks);
        }
        marks.show_moves(old, new);
        let lining = line_up(&matching.old, &matching.new, &marks);
        let depth = match plugin {
            Some(plugin) if shows_depth(matching, as_written.as_ref(), formatting_only) => {
                depth::changes(plugin, old, new, &marks, &lining)
            }
            _ => vec![],
        };
        depth::clear_matched(old, new, &mut marks, &lining, &depth);
        // A depth mark shows a change too.
        let nothing_marked = marks.old.is_empty() && marks.new.is_empty() && depth.is_empty();
        let used_safety_net = nothing_marked && !formatting_only;
        if used_safety_net {
            mark_first_difference(old, new, &mut marks);
        }
        let mut rows = rows_lined_up(&matching.old, &matching.new, &marks, &lining, &depth);
        if self
            .changed_paragraphs
            .iter()
            .any(|ranges| !ranges.is_empty())
        {
            for row in &mut rows {
                for (cell, ranges) in [&mut row.old, &mut row.new]
                    .into_iter()
                    .zip(&self.changed_paragraphs)
                {
                    if let Some(cell) = cell
                        && let Some(lines) = cell.lines
                    {
                        let i = ranges.partition_point(|p| p.last < lines.first);
                        cell.paragraph_changed =
                            ranges.get(i).is_some_and(|p| p.first <= lines.last);
                    }
                }
            }
        }
        Diff {
            formatting_only,
            as_written,
            matched_by: matching.matched_by,
            used_safety_net,
            old_breaks: matching.old_breaks.clone(),
            declarations: Arc::clone(&self.declarations),
            rows,
        }
    }
}

impl Matching {
    fn new(
        old: Layout,
        new: Layout,
        language: Option<Language>,
        options: Options,
        formatting_only: bool,
        syntax_error: bool,
    ) -> Matching {
        let same_tokens = formatting_only && same_tokens(&old.source, &new.source);
        let (mut matched, matched_by) = if same_tokens {
            let all: Vec<Match> = (0..old.source.tokens.len()).map(Match::Same).collect();
            let matches = Matches {
                old: all.clone(),
                new: all,
            };
            (matches, None)
        } else {
            let reads_errors = language
                .and_then(Language::plugin)
                .is_none_or(|plugin| plugin.grammar_reads_syntax_errors());
            let Matched { matches, by } = match language {
                Some(_) if syntax_error && !reads_errors => {
                    match_syntax_error(&old.source, &new.source)
                }
                Some(language) => match_sources(language, options.limits, &old.source, &new.source),
                None => match_words(&old.source, &new.source),
            };
            (matches, (!formatting_only).then_some(by))
        };
        let plugin = language.and_then(Language::plugin);
        let pinned = match plugin {
            Some(plugin) if !formatting_only && !options.ignore_declarations => {
                declarations::keep_paired(plugin, &old.source, &new.source, &mut matched)
            }
            _ => Pinned::default(),
        };
        let moves = match plugin {
            Some(plugin) if !formatting_only && !options.ignore_moves => {
                moves::find_around(plugin, &old.source, &new.source, &mut matched, &pinned)
            }
            _ => vec![],
        };
        if let Some(plugin) = plugin {
            plugin.finish_matches(&mut matched, &old.source, &new.source);
        }
        Matching::marked(old, new, plugin, matched_by, &matched, &moves)
    }

    fn given(old: Layout, new: Layout, language: Option<Language>, given: Given) -> Matching {
        let plugin = language.and_then(Language::plugin);
        let in_place = given.moved_in_place.iter();
        let in_place = in_place.map(|it| it.bytes(&old.source, &new.source));
        let in_place = in_place.collect();
        let mut made = Matching::marked(old, new, plugin, None, &given.matches, &given.moves);
        made.marks.moved_in_place = in_place;
        made
    }

    fn marked(
        old: Layout,
        new: Layout,
        plugin: Option<&dyn Plugin>,
        matched_by: Option<MatchedBy>,
        matched: &Matches,
        moves: &[Move],
    ) -> Matching {
        let mut marks = Marks::new(&old, &new, matched, moves);
        if let Some(plugin) = plugin {
            let moved = nesting::moved(plugin, &old.source, &new.source, matched, moves);
            let (a, b) = moved.into_iter().unzip();
            mark_tokens(&old.source, a, Mark::Removed, &mut marks.old);
            mark_tokens(&new.source, b, Mark::Added, &mut marks.new);
        }
        if plugin.is_none_or(Plugin::settle_punctuation) {
            loose::forget_layout_brackets(&old.source, &new.source, &mut marks);
        }
        Matching {
            old,
            new,
            matched_by,
            marks,
            old_breaks: OldBreaks::Own,
        }
    }
}

/// A missing side has no tokens, and so nothing to refuse.
fn lay_out_both(
    old: &str,
    new: &str,
    language: Option<Language>,
    missing: Missing,
    width: u16,
    indent: u8,
) -> Result<(Layout, Layout), AsWritten> {
    let one = |side, text, missing_side| {
        let fail = |reason| AsWritten {
            side,
            width,
            reason,
        };
        let language = language.ok_or_else(|| fail(no_plugin()))?;
        let layout = match (missing_side, language.plugin()) {
            (true, Some(plugin)) => not_there(plugin),
            _ => lay_out_indented(text, language, width, indent),
        };
        if !language.plugin().is_some_and(Plugin::independent_layouts)
            && let Some(reason) = layout.as_written
        {
            return Err(fail(reason));
        }
        Ok(layout)
    };
    let old = one(TextSide::Old, old, missing.old)?;
    Ok((old, one(TextSide::New, new, missing.new)?))
}

/// Whether we can trust the match to say how deep each line went: both sides read
/// without a syntax error, and the match was by tokens and not by words.
fn shows_depth(matching: &Matching, as_written: Option<&AsWritten>, formatting_only: bool) -> bool {
    let syntax = |layout: &Layout| {
        let reason = layout.as_written.as_ref();
        reason.is_some_and(|reason| reason.problem == Problem::Syntax)
    };
    !formatting_only
        && !as_written.is_some_and(is_syntax_error)
        && !syntax(&matching.old)
        && !syntax(&matching.new)
        && matching.matched_by != Some(MatchedBy::Words)
}

fn is_syntax_error(why: &AsWritten) -> bool {
    why.reason.problem == Problem::Syntax
}

fn first_refusal(old: &Layout, new: &Layout, width: u16) -> Option<AsWritten> {
    [(TextSide::Old, old), (TextSide::New, new)]
        .into_iter()
        .find_map(|(side, layout)| {
            Some(AsWritten {
                side,
                width,
                reason: layout.as_written.clone()?,
            })
        })
}

fn both_as_written(
    old: &str,
    new: &str,
    language: Option<Language>,
    why: &AsWritten,
) -> (Layout, Layout) {
    let one = |text| leave_as_written(text, language, why.reason.clone());
    (one(old), one(new))
}

fn mark_tokens(source: &Source, tokens: Vec<usize>, mark: Mark, marks: &mut Vec<Marked>) {
    let tokens = tokens.into_iter().map(|token| Marked {
        range: source.tokens[token].range.clone(),
        mark,
    });
    add(marks, tokens.collect());
}

/// Whether the two texts differ only in their layout. A file with no plug-in folds
/// when only blank lines differ, even as written. With a plug-in, a side as written
/// folds only if `as_written_folds`, and blank lines are ignored only if
/// `blank_lines_count` is false. A plug-in may also recognise equivalent layouts,
/// and its verified token map can show that two finished layouts differ only in
/// their spelling.
fn is_formatting_only(
    plugin: Option<&dyn Plugin>,
    old: &Source,
    new: &Source,
    as_written: bool,
) -> bool {
    let Some(plugin) = plugin else {
        return same_but_blank_lines(old, new);
    };
    if as_written && !plugin.as_written_folds() {
        return false;
    }
    if plugin.blank_lines_count() {
        old.text == new.text || plugin.equivalent_layouts(old, new)
    } else {
        same_but_blank_lines(old, new) || !as_written && plugin.equivalent_layouts(old, new)
    }
}

fn folds_as_written(plugin: Option<&dyn Plugin>) -> bool {
    plugin.is_none_or(|plugin| plugin.as_written_folds())
}

/// A blank line inside a string is part of the code, and so is every blank line of
/// a file that has no plug-in.
fn same_but_blank_lines(old: &Source, new: &Source) -> bool {
    old.text == new.text || written_lines(old).eq(written_lines(new))
}

fn written_lines(source: &Source) -> impl Iterator<Item = &str> {
    let mut token = 0;
    let lines = source.line_starts.iter().enumerate();
    lines.filter_map(move |(index, start)| {
        let next = source.line_starts.get(index + 1).copied();
        let line = &source.text[*start..next.unwrap_or(source.text.len())];
        let end = start + line.len();
        while source.tokens.get(token)?.range.end <= *start {
            token += 1;
        }
        let is_blank = line.trim().is_empty() && source.tokens[token].range.start >= end;
        (!is_blank).then_some(line)
    })
}

fn same_tokens(old: &Source, new: &Source) -> bool {
    old.tokens.len() == new.tokens.len()
        && (0..old.tokens.len()).all(|token| old.token_text(token) == new.token_text(token))
}

/// Marks the first token that differs, or that has other spaces before it.
fn mark_first_difference(old: &Source, new: &Source, marks: &mut Marks) {
    let gap = |source: &Source, token: usize| {
        let start = token.checked_sub(1);
        let start = start.map_or(0, |before| source.tokens[before].range.end);
        let end = source.tokens.get(token);
        let gap = &source.text[start..end.map_or(source.text.len(), |next| next.range.start)];
        match (gap.find('\n'), gap.rfind('\n')) {
            // Blank lines do not count.
            (Some(first), Some(last)) => (gap[..first].to_string(), gap[last..].to_string()),
            _ => (gap.to_string(), String::new()),
        }
    };
    let shared = old.tokens.len().min(new.tokens.len());
    let differs = |token: &usize| {
        old.token_text(*token) != new.token_text(*token) || gap(old, *token) != gap(new, *token)
    };
    let place = (0..shared).find(differs).unwrap_or(shared);
    for (source, mark, marks) in [
        (old, Mark::Removed, &mut marks.old),
        (new, Mark::Added, &mut marks.new),
    ] {
        if let Some(last) = source.tokens.len().checked_sub(1) {
            mark_tokens(source, vec![place.min(last)], mark, marks);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::language::Problem;
    use crate::layout::lay_out_as;
    use crate::rows::Cell;

    /// Python's reading, formatting and meaning, with every other hook as the trait has it.
    struct Plain;

    impl Plugin for Plain {
        fn read(&self, text: &str) -> Source {
            python().read(text)
        }

        fn format(&self, text: &str, width: u16) -> Result<String, Refusal> {
            python().format(text, width)
        }

        fn same_meaning(&self, from: &Source, to: &Source) -> Result<(), Refusal> {
            python().same_meaning(from, to)
        }
    }

    fn python() -> &'static dyn Plugin {
        Language::Python.plugin().unwrap()
    }

    fn sources(plugin: &dyn Plugin, old: &str, new: &str) -> (Source, Source) {
        let layout = |text| lay_out_as(text, text, plugin).unwrap().source;
        (layout(old), layout(new))
    }

    const BLANK: (&str, &str) = ("x = 1\n\ny = 2\n", "x = 1\ny = 2\n");

    #[test]
    fn a_replacement_follows_all_fragments_of_the_removed_line() {
        let old = concat!(
            "def update(order, coupon_code):\n",
            "    existing_applications = CouponCodeApplication.objects.filter(order=order).select_related(\"coupon_code__batch__coupon\")\n",
            "\n",
            "    new_coupon = coupon_code.batch.coupon\n",
            "    return new_coupon\n",
        );
        let new = concat!(
            "def update(order, coupon_code):\n",
            "    couponcode_check_combinable(coupon_code=coupon_code, order=order)\n",
            "    new_coupon = coupon_code.batch.coupon\n",
            "    return new_coupon\n",
        );
        let pair = Pair::new(old, new, Some(Language::Python), Options::default());
        for width in [40, 50, 62, 80, 100] {
            let diff = pair.at(width);
            let fragments = |side: fn(&Row) -> Option<&Cell>| -> Vec<usize> {
                diff.rows
                    .iter()
                    .enumerate()
                    .filter_map(|(i, row)| (side(row)?.lines?.first == 2).then_some(i))
                    .collect()
            };
            let removed = fragments(|row| row.old.as_ref());
            let added = fragments(|row| row.new.as_ref());
            assert!(removed.len() > 1, "width {width}");
            assert!(
                removed.last().unwrap() < added.first().unwrap(),
                "width {width}"
            );
            assert!(
                removed.windows(2).all(|rows| rows[1] == rows[0] + 1),
                "width {width}"
            );
        }
    }

    #[test]
    fn a_plugin_with_the_defaults_counts_a_blank_line() {
        let (old, new) = sources(&Plain, BLANK.0, BLANK.1);
        assert!(!is_formatting_only(Some(&Plain), &old, &new, false));
        assert!(is_formatting_only(Some(&Plain), &old, &old, false));
        let (old, new) = sources(python(), BLANK.0, BLANK.1);
        assert!(is_formatting_only(Some(python()), &old, &new, false));
    }

    #[test]
    fn a_plugin_with_the_defaults_does_not_fold_a_side_as_written() {
        let (old, _) = sources(&Plain, BLANK.0, BLANK.1);
        assert!(!is_formatting_only(Some(&Plain), &old, &old, true));
        assert!(!folds_as_written(Some(&Plain)));
        assert!(is_formatting_only(Some(python()), &old, &old, true));
        assert!(folds_as_written(Some(python())));
        assert!(folds_as_written(None));
    }

    #[test]
    fn a_plugin_with_the_defaults_has_nothing_optional() {
        let (source, _) = sources(&Plain, "f(a, b)\n", "f(a, b)\n");
        assert!((0..source.tokens.len()).all(|token| !Plain.optional(&source, token)));
        let (source, _) = sources(python(), "f(a, b)\n", "f(a, b)\n");
        assert!((0..source.tokens.len()).any(|token| python().optional(&source, token)));
    }

    #[test]
    fn a_copy_that_is_other_code_leaves_the_old_side_as_formatted() {
        let old = "result = compute(first, second)\n";
        let new = "result = compute(first, another_long_name)\n";
        let mut pair = Pair::new(old, new, Some(Language::Python), Options::default());
        assert_eq!(pair.at(40).old_breaks, OldBreaks::Copied);

        // Other words, and the same words with another meaning.
        pair.relayout = |_, old, _, _, _| Some(old.text.replace(", ", ""));
        assert_refused(&pair, Problem::Code);
        pair.relayout = |_, old, _, _, _| Some(old.text.replace(", second", ", (second,)"));
        assert_refused(&pair, Problem::Meaning);
    }

    #[track_caller]
    fn assert_refused(pair: &Pair, problem: Problem) {
        let diff = pair.at(40);
        let OldBreaks::Refused(why) = &diff.old_breaks else {
            panic!("{:?}", diff.old_breaks);
        };
        assert_eq!((why.problem, why.from_line), (problem, Some(1)));
        let old = diff.rows.iter().filter_map(|row| row.old.as_ref());
        let old: Vec<&str> = old.map(|cell| cell.text.as_str()).collect();
        assert_eq!(old, ["result = compute(first, second)"]);
        assert_eq!(diff.as_written, None);
    }
}
