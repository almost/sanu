//! The part of difftastic that decides which tokens match between two versions
//! of a file, as a library.
//!
//! This file is not from upstream. It takes the place of upstream's `main.rs`
//! and `options.rs`, and gives the matching a public API with types of its own.

// We do not use all of the code in the files we take.
#![allow(dead_code)]
// The rest are from the top of upstream's main.rs, which gives the reasons.
#![allow(renamed_and_removed_lints)]
#![allow(clippy::type_complexity)]
#![allow(clippy::comparison_to_empty)]
#![allow(clippy::too_many_arguments)]
#![allow(clippy::if_same_then_else)]
#![allow(clippy::mutable_key_type)]
#![allow(unknown_lints)]
#![allow(clippy::manual_unwrap_or_default)]
#![allow(clippy::implicit_saturating_sub)]
#![allow(clippy::needless_as_bytes)]

mod constants;
mod diff;
mod hash;
mod line_parser;
mod lines;
mod parse;
mod words;

/// What the files we take need from upstream's `options.rs`.
mod options {
    pub(crate) const DEFAULT_BYTE_LIMIT: usize = 1_000_000;
    pub(crate) const DEFAULT_GRAPH_LIMIT: usize = 3_000_000;
    pub(crate) const DEFAULT_PARSE_ERROR_LIMIT: usize = 0;

    pub(crate) struct DiffOptions {
        pub(crate) graph_limit: usize,
        pub(crate) byte_limit: usize,
        pub(crate) parse_error_limit: usize,
        pub(crate) ignore_comments: bool,
    }
}

#[macro_use]
extern crate log;

// The readers of some languages work on the same trees, so they use these
// versions and not ones of their own.
pub use tree_sitter;
pub use tree_sitter_toml_ng;

use std::borrow::Cow;
use std::path::Path;

use line_numbers::SingleLineSpan;
use typed_arena::Arena;

use crate::constants::Side;
use crate::diff::changes::{ChangeKind, ChangeMap};
use crate::diff::shortest_path::{mark_syntax, PAIRS_PER_STEP};
use crate::diff::sliders::fix_all_sliders;
use crate::diff::unchanged::mark_unchanged;
use crate::options::DiffOptions;
use crate::parse::guess_language::{self, guess, language_name};
use crate::parse::syntax::{self, AtomKind, MatchKind, MatchedPos, StringKind, Syntax, TokenKind};
use crate::parse::tree_sitter_parser as tsp;

/// When to give up on the syntax and compare lines. The default is upstream's.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Options {
    /// The most bytes either text may have.
    pub byte_limit: usize,
    /// The most parse errors the two texts may have between them.
    pub parse_error_limit: usize,
    /// The most steps to take in the search for the best match. Time and memory
    /// grow with it. Each part of the file that changed has its own count.
    pub graph_limit: usize,
    /// The most steps to take for the whole file. Comparing two long strings,
    /// comments or lists takes many. Upstream has no such limit.
    pub total_limit: usize,
    /// How deep the syntax tree of either text may be. Upstream has no such limit.
    pub depth_limit: usize,
    /// Leave comments out of the match and mark them [`Status::Ignored`].
    /// A line diff takes no notice of this.
    pub ignore_comments: bool,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            byte_limit: options::DEFAULT_BYTE_LIMIT,
            parse_error_limit: options::DEFAULT_PARSE_ERROR_LIMIT,
            graph_limit: options::DEFAULT_GRAPH_LIMIT,
            total_limit: usize::MAX,
            depth_limit: usize::MAX,
            ignore_comments: false,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Comparison {
    pub method: Method,
    /// Whether both texts have the same syntax, so that they differ in their
    /// layout at most. Trailing commas that mean nothing and the indentation of
    /// comments count as layout. Always false for a line diff.
    pub same_syntax: bool,
    /// The tokens of the old text, in order, then any ignored comments. A
    /// trailing comma that means nothing and has no match is not here.
    pub old: Vec<Token>,
    /// The tokens of the new text, in the same order as `old`.
    pub new: Vec<Token>,
}

/// How we compared the two texts.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Method {
    /// The texts are equal, but for a newline at the end. There are no tokens.
    Equal,
    /// We matched the syntax trees.
    Structural(Language),
    /// We matched whole lines, then the words of the lines that changed.
    Lines(Fallback),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Language {
    Python,
    JavaScript,
    Jsx,
    TypeScript,
    Tsx,
    Json,
    Toml,
    Rust,
    Css,
    #[cfg(feature = "lang-go")]
    Go,
    #[cfg(feature = "lang-php")]
    Php,
    #[cfg(feature = "lang-ruby")]
    Ruby,
    #[cfg(feature = "lang-c")]
    C,
    #[cfg(feature = "lang-cpp")]
    Cpp,
    #[cfg(feature = "lang-java")]
    Java,
    #[cfg(feature = "lang-csharp")]
    CSharp,
    #[cfg(feature = "lang-swift")]
    Swift,
    #[cfg(feature = "lang-kotlin")]
    Kotlin,
}

/// Why we compared lines.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Fallback {
    /// Neither the path nor the contents name a language.
    PlainText,
    /// Upstream can parse this language, but our copy leaves its parser out.
    UnsupportedLanguage(&'static str),
    /// The larger text has this many bytes, which is over the limit.
    TooLarge { bytes: usize },
    /// The two texts have this many parse errors between them, which is over the limit.
    ParseErrors {
        language: Language,
        count: usize,
        first: Option<ParseError>,
    },
    /// The search for the best match took too many steps in one part of the file.
    GraphLimit,
    /// The search took too many steps for the whole file.
    TotalLimit,
    /// The syntax tree of one text is too deep.
    TooDeep,
}

/// The first parse error in the new text or, if that has none, in the old one.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ParseError {
    pub in_old: bool,
    /// Counts from 0.
    pub line: u32,
    /// In bytes, from 0.
    pub column: usize,
}

/// Part of one line.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Span {
    /// Counts from 0.
    pub line: u32,
    /// In bytes from the start of the line.
    pub start: u32,
    /// The byte after the last one.
    pub end: u32,
}

/// A token, or the part of it on one line if it covers more than one. In a line
/// diff, a whole line that matches or one word of a line that does not.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Token {
    pub span: Span,
    pub kind: Kind,
    pub status: Status,
}

/// What a token is, as in `Highlight` in upstream's JSON. All are `Normal` in a line diff.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Kind {
    Delimiter,
    Normal,
    String,
    Type,
    Comment,
    Keyword,
    TreeSitterError,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Status {
    /// The token matches one on the other side.
    Unchanged {
        /// The whole token, with a span for each line.
        whole: Vec<Span>,
        /// The whole token on the other side.
        other: Vec<Span>,
    },
    /// The token is only on this side.
    New,
    /// A word that is only on this side, inside a comment, string or line that changed.
    NewWord,
    /// A word that is on both sides, inside a comment, string or line that changed.
    UnchangedPart { other: Vec<Span> },
    /// The match left this token out. See [`Options::ignore_comments`].
    Ignored,
}

/// Work out which tokens match between two versions of a file.
///
/// `path` need not exist: we only guess the language from it and the contents.
/// For a file that someone created or deleted, the missing text is empty.
///
/// Upstream's functions call themselves for each level of nesting in the
/// syntax, so a few thousand levels can overflow the stack of a thread, which
/// ends the whole process.
pub fn compare(path: &Path, old: &str, new: &str, options: &Options) -> Comparison {
    // Upstream's `diff_file` does this before it calls `diff_file_content`.
    let old = &*with_last_newline(old);
    let new = &*with_last_newline(new);

    // From here on this follows `diff_file_content` in upstream's main.rs. It
    // differs in these ways only:
    //
    // - An empty new text means a deleted file, which upstream knows by its path.
    // - We check for equal texts before we load the parser.
    // - A language whose parser we leave out gets a line diff.
    // - We have two more limits, for the whole file and for the depth of the tree.
    // - We have no `check_only`, and do not read DFT_DBG_KEEP_UNCHANGED.
    if old == new {
        return Comparison {
            method: Method::Equal,
            same_syntax: true,
            old: vec![],
            new: vec![],
        };
    }

    let guess_src = if new.is_empty() { old } else { new };
    let Some(guessed) = guess(path, guess_src, &[]) else {
        return line_diff(old, new, Fallback::PlainText);
    };
    let Some(language) = supported(guessed) else {
        let name = language_name(guessed);
        return line_diff(old, new, Fallback::UnsupportedLanguage(name));
    };
    let config = tsp::from_language(guessed);
    let arena = Arena::new();
    let matched = match match_syntax(guessed, language, old, new, &arena, options) {
        Ok(matched) => matched,
        Err(reason) => return line_diff(old, new, reason),
    };

    let mut old_positions = syntax::change_positions(&matched.old_nodes, &matched.change_map);
    let mut new_positions = syntax::change_positions(&matched.new_nodes, &matched.change_map);
    drop_dummy(&mut old_positions);
    drop_dummy(&mut new_positions);

    if options.ignore_comments {
        old_positions.extend(tsp::comment_positions(&matched.old_tree, old, config));
        new_positions.extend(tsp::comment_positions(&matched.new_tree, new, config));
    }

    Comparison {
        method: Method::Structural(language),
        // As upstream's `check_only` has it.
        same_syntax: matched.old_nodes == matched.new_nodes,
        old: tokens(old_positions),
        new: tokens(new_positions),
    }
}

/// Work out which tokens match, as `compare` does, but give each token whole and
/// do not compare the words of strings and comments.
///
/// The memory of `compare` grows with the square of the lines of a string. This
/// does not. It leaves out what `compare` leaves out, and any ignored comments.
///
/// After upstream moves a change from one bracket to another, an old and a new
/// token can name different partners. Trust a partner only if it is not `New`.
pub fn match_whole_tokens(
    language: Language,
    old: &str,
    new: &str,
    options: &Options,
) -> Result<(Vec<WholeToken>, Vec<WholeToken>), Fallback> {
    let old = &*with_last_newline(old);
    let new = &*with_last_newline(new);
    let guessed = match language {
        Language::Python => guess_language::Language::Python,
        Language::JavaScript => guess_language::Language::JavaScript,
        Language::Jsx => guess_language::Language::JavascriptJsx,
        Language::TypeScript => guess_language::Language::TypeScript,
        Language::Tsx => guess_language::Language::TypeScriptTsx,
        Language::Json => guess_language::Language::Json,
        Language::Toml => guess_language::Language::Toml,
        Language::Rust => guess_language::Language::Rust,
        Language::Css => guess_language::Language::Css,
        #[cfg(feature = "lang-go")]
        Language::Go => guess_language::Language::Go,
        #[cfg(feature = "lang-php")]
        Language::Php => guess_language::Language::Php,
        #[cfg(feature = "lang-ruby")]
        Language::Ruby => guess_language::Language::Ruby,
        #[cfg(feature = "lang-c")]
        Language::C => guess_language::Language::C,
        #[cfg(feature = "lang-cpp")]
        Language::Cpp => guess_language::Language::CPlusPlus,
        #[cfg(feature = "lang-java")]
        Language::Java => guess_language::Language::Java,
        #[cfg(feature = "lang-csharp")]
        Language::CSharp => guess_language::Language::CSharp,
        #[cfg(feature = "lang-swift")]
        Language::Swift => guess_language::Language::Swift,
        #[cfg(feature = "lang-kotlin")]
        Language::Kotlin => guess_language::Language::Kotlin,
    };
    let arena = Arena::new();
    let matched = match_syntax(guessed, language, old, new, &arena, options)?;
    let mut old_tokens = vec![];
    let mut new_tokens = vec![];
    whole_tokens(&matched.old_nodes, &matched.change_map, &mut old_tokens);
    whole_tokens(&matched.new_nodes, &matched.change_map, &mut new_tokens);
    Ok((old_tokens, new_tokens))
}

/// A token as upstream reads it, such as a name, a bracket or a whole string.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WholeToken {
    pub place: Place,
    pub status: WholeStatus,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WholeStatus {
    /// The token matches this one on the other side.
    Unchanged(Place),
    /// A string or comment that takes the place of this one on the other side.
    Replaced(Place),
    /// The token is only on this side.
    New,
}

/// From a byte of one line to a byte of the same or a later line. Both count from 0.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Place {
    pub first_line: u32,
    pub start: u32,
    pub last_line: u32,
    /// The byte after the last one.
    pub end: u32,
}

/// As upstream's `change_positions`.
fn whole_tokens<'a>(
    nodes: &[&'a Syntax<'a>],
    change_map: &ChangeMap<'a>,
    tokens: &mut Vec<WholeToken>,
) {
    for node in nodes {
        let change = change_map.get(node).expect("every node has a change");
        let status = |is_close: bool| {
            let place = |other| place(position(other, is_close));
            Some(match change {
                ChangeKind::Unchanged(other) => WholeStatus::Unchanged(place(other)?),
                ChangeKind::ReplacedComment(_, other) | ChangeKind::ReplacedString(_, other) => {
                    WholeStatus::Replaced(place(other)?)
                }
                ChangeKind::Novel => WholeStatus::New,
                ChangeKind::IgnoredPunctuation => return None,
            })
        };
        let add = |is_close: bool, tokens: &mut Vec<WholeToken>| {
            let place = place(position(node, is_close));
            if let (Some(place), Some(status)) = (place, status(is_close)) {
                tokens.push(WholeToken { place, status });
            }
        };
        add(false, tokens);
        if let Syntax::List { children, .. } = node {
            whole_tokens(children, change_map, tokens);
            add(true, tokens);
        }
    }
}

fn position<'a>(node: &'a Syntax<'a>, is_close: bool) -> &'a [SingleLineSpan] {
    match node {
        Syntax::List { close_position, .. } if is_close => close_position,
        Syntax::List { open_position, .. } => open_position,
        Syntax::Atom { position, .. } => position,
    }
}

/// None for the brackets of a list that has none.
fn place(spans: &[SingleLineSpan]) -> Option<Place> {
    let (first, last) = (spans.first()?, spans.last()?);
    let place = Place {
        first_line: first.line.0,
        start: first.start_col,
        last_line: last.line.0,
        end: last.end_col,
    };
    let is_empty = place.first_line == place.last_line && place.start == place.end;
    (!is_empty).then_some(place)
}

struct Matched<'a> {
    old_tree: tree_sitter::Tree,
    new_tree: tree_sitter::Tree,
    old_nodes: Vec<&'a Syntax<'a>>,
    new_nodes: Vec<&'a Syntax<'a>>,
    change_map: ChangeMap<'a>,
}

/// The part of `diff_file_content` that `compare` and `match_whole_tokens` share.
fn match_syntax<'a>(
    guessed: guess_language::Language,
    language: Language,
    old: &str,
    new: &str,
    arena: &'a Arena<Syntax<'a>>,
    options: &Options,
) -> Result<Matched<'a>, Fallback> {
    let config = tsp::from_language(guessed);
    let diff_options = DiffOptions {
        graph_limit: options.graph_limit,
        byte_limit: options.byte_limit,
        parse_error_limit: options.parse_error_limit,
        ignore_comments: options.ignore_comments,
    };

    let (old_tree, new_tree) = match tsp::to_tree_with_limit(&diff_options, config, old, new) {
        Ok(trees) => trees,
        Err(tsp::ExceededByteLimit(bytes)) => {
            return Err(Fallback::TooLarge { bytes });
        }
    };

    if [&old_tree, &new_tree]
        .iter()
        .any(|tree| is_deeper(tree, options.depth_limit))
    {
        return Err(Fallback::TooDeep);
    }

    let (old_nodes, new_nodes) = match tsp::to_syntax_with_limit(
        old,
        new,
        &old_tree,
        &new_tree,
        arena,
        config,
        &diff_options,
    ) {
        Ok(nodes) => nodes,
        Err(tsp::ExceededParseErrorLimit {
            error_count,
            first_error_pos,
        }) => {
            let reason = Fallback::ParseErrors {
                language,
                count: error_count,
                first: first_error_pos.map(|(line, column, side)| ParseError {
                    in_old: side == Side::Left,
                    line: line.0,
                    column,
                }),
            };
            return Err(reason);
        }
    };

    let mut change_map = ChangeMap::default();
    let list_steps = list_steps(&old_nodes, &new_nodes).max(list_steps(&new_nodes, &old_nodes));
    if list_steps >= options.total_limit {
        return Err(Fallback::TotalLimit);
    }
    let mut steps_left = options.total_limit - list_steps;
    for (old_section, new_section) in mark_unchanged(&old_nodes, &new_nodes, &mut change_map) {
        syntax::init_next_prev(&old_section);
        syntax::init_next_prev(&new_section);

        let marked = mark_syntax(
            old_section.first().copied(),
            new_section.first().copied(),
            &mut change_map,
            diff_options.graph_limit,
            &mut steps_left,
        );
        if marked.is_err() {
            let reason = match steps_left {
                0 => Fallback::TotalLimit,
                _ => Fallback::GraphLimit,
            };
            return Err(reason);
        }
    }

    fix_all_sliders(guessed, &old_nodes, &mut change_map);
    fix_all_sliders(guessed, &new_nodes, &mut change_map);

    Ok(Matched {
        old_tree,
        new_tree,
        old_nodes,
        new_nodes,
        change_map,
    })
}

/// How many steps it can take to find what two long lists share, which
/// `mark_unchanged` does before the search. The time grows with the square of
/// their length, as each part they share takes another look at all that follows.
fn list_steps(nodes: &[&Syntax], other_nodes: &[&Syntax]) -> usize {
    const LONG: usize = 1000;
    fn long_lists(nodes: &[&Syntax], found: &mut Vec<(usize, syntax::ContentId)>) {
        for node in nodes {
            if let Syntax::List { children, .. } = node {
                if children.len() >= LONG {
                    found.push((children.len(), node.content_id()));
                }
                long_lists(children, found);
            }
        }
    }
    let (mut lists, mut other_lists) = (vec![], vec![]);
    long_lists(nodes, &mut lists);
    long_lists(other_nodes, &mut other_lists);
    // A list that is the same on both sides takes no time.
    lists.retain(|list| !other_lists.contains(list));
    let lengths = lists.iter().map(|(length, _)| *length).chain([nodes.len()]);
    lengths.map(|length| length * length / PAIRS_PER_STEP).sum()
}

/// This does not call itself, so no tree is too deep for it.
fn is_deeper(tree: &tree_sitter::Tree, limit: usize) -> bool {
    if limit == usize::MAX {
        return false;
    }
    let mut cursor = tree.walk();
    let mut depth = 1;
    while depth <= limit {
        if cursor.goto_first_child() {
            depth += 1;
            continue;
        }
        while !cursor.goto_next_sibling() {
            if !cursor.goto_parent() {
                return false;
            }
            depth -= 1;
        }
    }
    true
}

/// The languages whose parsers we keep in `tree_sitter_parser.rs`.
fn supported(language: guess_language::Language) -> Option<Language> {
    match language {
        guess_language::Language::Python => Some(Language::Python),
        guess_language::Language::JavaScript => Some(Language::JavaScript),
        guess_language::Language::JavascriptJsx => Some(Language::Jsx),
        guess_language::Language::TypeScript => Some(Language::TypeScript),
        guess_language::Language::TypeScriptTsx => Some(Language::Tsx),
        guess_language::Language::Json => Some(Language::Json),
        guess_language::Language::Toml => Some(Language::Toml),
        guess_language::Language::Rust => Some(Language::Rust),
        guess_language::Language::Css => Some(Language::Css),
        #[cfg(feature = "lang-go")]
        guess_language::Language::Go => Some(Language::Go),
        #[cfg(feature = "lang-php")]
        guess_language::Language::Php => Some(Language::Php),
        #[cfg(feature = "lang-ruby")]
        guess_language::Language::Ruby => Some(Language::Ruby),
        #[cfg(feature = "lang-c")]
        guess_language::Language::C => Some(Language::C),
        #[cfg(feature = "lang-cpp")]
        guess_language::Language::CPlusPlus => Some(Language::Cpp),
        #[cfg(feature = "lang-java")]
        guess_language::Language::Java => Some(Language::Java),
        #[cfg(feature = "lang-csharp")]
        guess_language::Language::CSharp => Some(Language::CSharp),
        #[cfg(feature = "lang-swift")]
        guess_language::Language::Swift => Some(Language::Swift),
        #[cfg(feature = "lang-kotlin")]
        guess_language::Language::Kotlin => Some(Language::Kotlin),
        _ => None,
    }
}

fn with_last_newline(text: &str) -> Cow<'_, str> {
    if text.is_empty() || text.ends_with('\n') {
        Cow::Borrowed(text)
    } else {
        Cow::Owned(format!("{text}\n"))
    }
}

fn line_diff(old: &str, new: &str, reason: Fallback) -> Comparison {
    let (mut old_positions, mut new_positions) = line_parser::change_positions(old, new);
    // If both texts start with an empty line, what looks like the dummy is that line.
    if !(old.starts_with('\n') && new.starts_with('\n')) {
        drop_dummy(&mut old_positions);
        drop_dummy(&mut new_positions);
    }

    Comparison {
        method: Method::Lines(reason),
        same_syntax: false,
        old: tokens(old_positions),
        new: tokens(new_positions),
    }
}

/// Where nothing matches, upstream puts an empty match at the top of both sides,
/// for its display to line up on. Remove it, as it is not a token.
fn drop_dummy(positions: &mut Vec<MatchedPos>) {
    let top = SingleLineSpan {
        line: 0.into(),
        start_col: 0,
        end_col: 0,
    };
    if let Some(MatchKind::UnchangedToken {
        self_pos,
        opposite_pos,
        ..
    }) = positions.first().map(|position| &position.kind)
    {
        if *self_pos == [top] && *opposite_pos == [top] {
            positions.remove(0);
        }
    }
}

fn tokens(positions: Vec<MatchedPos>) -> Vec<Token> {
    positions
        .into_iter()
        .map(|MatchedPos { kind, pos }| {
            let (highlight, status) = match kind {
                MatchKind::UnchangedToken {
                    highlight,
                    self_pos,
                    opposite_pos,
                } => {
                    let whole = spans(self_pos);
                    let other = spans(opposite_pos);
                    (highlight, Status::Unchanged { whole, other })
                }
                MatchKind::Novel { highlight } => (highlight, Status::New),
                MatchKind::NovelWord { highlight } => (highlight, Status::NewWord),
                // Here self_pos is always the same as pos.
                MatchKind::UnchangedPartOfNovelItem {
                    highlight,
                    opposite_pos,
                    ..
                } => {
                    let other = spans(opposite_pos);
                    (highlight, Status::UnchangedPart { other })
                }
                MatchKind::Ignored { highlight } => (highlight, Status::Ignored),
            };
            Token {
                span: span(pos),
                kind: token_kind(highlight),
                status,
            }
        })
        .collect()
}

fn spans(positions: Vec<SingleLineSpan>) -> Vec<Span> {
    positions.into_iter().map(span).collect()
}

fn span(position: SingleLineSpan) -> Span {
    Span {
        line: position.line.0,
        start: position.start_col,
        end: position.end_col,
    }
}

/// The same as `Highlight::from_match` in upstream's `display/json.rs`.
fn token_kind(highlight: TokenKind) -> Kind {
    match highlight {
        TokenKind::Delimiter => Kind::Delimiter,
        TokenKind::Atom(atom) => match atom {
            AtomKind::String(StringKind::StringLiteral) => Kind::String,
            AtomKind::String(StringKind::Text) => Kind::Normal,
            AtomKind::Keyword => Kind::Keyword,
            AtomKind::Comment => Kind::Comment,
            AtomKind::Type => Kind::Type,
            AtomKind::Normal => Kind::Normal,
            AtomKind::CanIgnore => Kind::Normal,
            AtomKind::TreeSitterError => Kind::TreeSitterError,
        },
    }
}
