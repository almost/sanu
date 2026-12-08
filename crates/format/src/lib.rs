//! Šanû's own formatter. Tree-sitter reads the source, a language module turns
//! its nodes into a `ruff_formatter` document, and the printer lays that out at
//! the reader's width.
//!
//! The parts:
//!
//! - [`Language`] and [`format`]: the entry point, one call per file.
//! - [`Spec`]: what a language module gives the framework (its grammar, its
//!   indent and its rules).
//! - [`Context`] and [`Formatter`]: what a rule sees while it writes.
//! - [`node`]: formats a child through the language's rules, with its comments.
//! - [`source`]: text taken from the source, as written or re-indented.
//! - [`tree`]: walking a node's children by field and kind.
//! - [`shared`]: layouts that many languages use, such as a list of statements.
//! - [`csharp`]: the rules for C#.
//! - [`rust`]: the rules for Rust.

pub mod check;
pub mod comments;
mod context;
#[cfg(feature = "csharp")]
pub mod csharp;
pub mod doc;
mod refusal;
pub mod rust;
pub mod shared;
pub mod source;
pub mod tree;

pub use context::{Context, Formatter, Rule, Spec, node};
pub use refusal::Refusal;

use ruff_formatter::{FormatError, IndentWidth, LineWidth, SimpleFormatOptions};

/// A language this crate can lay out.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Language {
    #[cfg(feature = "csharp")]
    CSharp,
    Rust,
}

impl Language {
    /// The module that lays the language out.
    pub fn spec(self) -> &'static Spec {
        match self {
            #[cfg(feature = "csharp")]
            Language::CSharp => &csharp::SPEC,
            Language::Rust => &rust::SPEC,
        }
    }
}

/// Lays out SOURCE at WIDTH columns. The result uses `\n` and ends with one
/// newline, or is empty when the source holds nothing but white space. It
/// refuses source that the grammar cannot read.
pub fn format(language: Language, source: &str, width: u16) -> Result<String, Refusal> {
    match language {
        #[cfg(feature = "csharp")]
        Language::CSharp => csharp(source, width),
        Language::Rust => rust(source, width),
    }
}

#[cfg(feature = "csharp")]
/// Lays out C# at WIDTH columns. The type matches the hook a language's rules
/// plug into Šanû through.
pub fn csharp(source: &str, width: u16) -> Result<String, Refusal> {
    let normal = format_spec(&csharp::SPEC, source, width)?;
    if (40..100).contains(&width) && !(csharp::SPEC.leave_alone)(source) {
        csharp::width::fit(source, normal, width)
    } else {
        Ok(normal)
    }
}

/// Lays out Rust at WIDTH columns, as [`csharp`] does C#.
pub fn rust(source: &str, width: u16) -> Result<String, Refusal> {
    rust::format(source, width)
}

/// [`format`], for a language module given by its spec.
pub fn format_spec(spec: &'static Spec, source: &str, width: u16) -> Result<String, Refusal> {
    format_with_indent(spec, source, width, spec.indent_width)
}

fn format_with_indent(
    spec: &'static Spec,
    source: &str,
    width: u16,
    indent_width: u8,
) -> Result<String, Refusal> {
    format_prepared(spec, source, width, indent_width, &|_, tree| tree)
}

/// [`format_spec`] with an indent of INDENT_WIDTH, the rules reading the tree
/// that PREPARE makes of the parsed one (which holds no error). The tree
/// PREPARE gives must cover the same text at the same offsets.
pub(crate) fn format_prepared(
    spec: &'static Spec,
    source: &str,
    width: u16,
    indent_width: u8,
    prepare: &dyn Fn(&str, tree_sitter::Tree) -> tree_sitter::Tree,
) -> Result<String, Refusal> {
    format_mapped(spec, source, width, indent_width, prepare).map(|(text, _)| text)
}

/// What [`format_mapped`] keeps besides the text: the tree the rules read,
/// and where the printer put each source token it was told about (see
/// [`source::map_tokens`]), as its start in the source, its start in the
/// output and its length, in output order.
pub(crate) struct Mapped {
    pub tree: tree_sitter::Tree,
    pub tokens: Vec<(usize, usize, usize)>,
}

/// [`format_prepared`], with the tree and the token map when the rules ran.
pub(crate) fn format_mapped(
    spec: &'static Spec,
    source: &str,
    width: u16,
    indent_width: u8,
    prepare: &dyn Fn(&str, tree_sitter::Tree) -> tree_sitter::Tree,
) -> Result<(String, Option<Mapped>), Refusal> {
    if (spec.leave_alone)(source) {
        return Ok((source.to_string(), None));
    }
    // The pinned CSharpier drops a byte order mark when it writes to
    // standard output, as our C# comparison runs it (its own test files keep one).
    let source = source.strip_prefix('\u{feff}').unwrap_or(source);
    // Settle line endings once, so that rules and the printer see only `\n`.
    let source = normalise_line_endings(source);
    if source.trim().is_empty() {
        return Ok((String::new(), None));
    }
    let tree = tree::parse(spec, &source)?;
    tree::refuse_errors(tree.root_node())?;
    let tree = prepare(&source, tree);
    let root = tree.root_node();

    let options = SimpleFormatOptions {
        indent_style: spec.indent_style,
        indent_width: IndentWidth::try_from(indent_width).unwrap_or_default(),
        line_width: LineWidth::try_from(width.max(1)).unwrap_or_default(),
    };
    let comments = comments::Comments::from_tree(spec, &source, root);
    let context = Context::new(spec, &source, options, comments);
    let formatted = ruff_formatter::format!(context, [node(root)]).map_err(failed)?;
    // Every comment must reach the output exactly once. Losing or repeating
    // one is a bug in the rules: tests and debug builds stop on it, and
    // release builds show the file as written rather than drop a comment.
    if let Err(refusal) = formatted.context().comments().check() {
        if cfg!(debug_assertions) {
            panic!("{} rules: {refusal}", spec.name);
        }
        return Err(refusal);
    }
    let printed = formatted
        .print()
        .map_err(|error| Refusal::new(format!("the printer failed: {error}"), 1))?;
    let ends = source::take_mapped_ends();
    let tokens = printed
        .sourcemap()
        .iter()
        .filter_map(|marker| {
            let at = usize::from(marker.source);
            // Offset 0 marks nothing (see [`source::map_tokens`]).
            let start = at.checked_sub(1)?;
            let end = ends.get(&start)?;
            Some((start, usize::from(marker.dest), end - start))
        })
        .collect();
    Ok((finish(printed.as_code()), Some(Mapped { tree, tokens })))
}

fn failed(error: FormatError) -> Refusal {
    Refusal::new(format!("the formatter failed: {error}"), 1)
}

pub(crate) fn normalise_line_endings(source: &str) -> std::borrow::Cow<'_, str> {
    if source.contains('\r') {
        std::borrow::Cow::Owned(source.replace("\r\n", "\n").replace('\r', "\n"))
    } else {
        std::borrow::Cow::Borrowed(source)
    }
}

/// The printed text with exactly one newline at the end. It leaves white space
/// inside lines alone, since a multi-line string may hold some on purpose.
fn finish(printed: &str) -> String {
    let mut out = String::with_capacity(printed.len() + 1);
    out.push_str(printed.trim_end());
    out.push('\n');
    out
}
