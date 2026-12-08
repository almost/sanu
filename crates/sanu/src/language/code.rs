//! The layout that Šanû does itself for languages with a Tree-sitter grammar.
//!
//! Each language gives a `Rules` value and the engine does the rest: it reads a
//! side into tokens from the syntax tree, keeps every line the author wrote that
//! fits, and wraps a long line only at boundaries the rules mark as safe. Every
//! token keeps its spelling, so two layouts are the same code when they hold the
//! same tokens, the same protected text and meaningful spaces, and the same
//! comments in the same places.

pub mod declarations;
mod meaning;
pub mod preprocessor;
mod print;
mod read;

use super::{Plugin, Problem, Refusal};
use crate::declarations::{self as declared, Declaration};
use crate::matcher::Matches;
use crate::source::{Kind, Source};
use difftastic_matching::tree_sitter::{self, Tree};
use std::ops::Range;

#[cfg(feature = "lang-csharp")]
pub(crate) use read::first_error;
pub(crate) use read::parse;

/// What a language tells the engine.
pub struct Rules {
    /// As people write it, for reasons: "Java".
    pub name: &'static str,
    pub grammar: fn() -> tree_sitter::Language,
    pub formatter: Formatter,
    /// Whether the engine lays the language out. When false, every side shows as
    /// written with token marks, for a language whose rules are not written yet.
    pub lays_out: bool,
    /// Node kinds that are comments.
    pub comments: &'static [&'static str],
    /// Node kinds kept byte for byte as one token of this kind: strings, text
    /// blocks, heredocs, directives.
    pub protected: &'static [(&'static str, Kind)],
    /// What the language finds from the whole tree beyond the kinds of its nodes,
    /// such as the line that opens a C `#if` or PHP's template text. `no_spans`
    /// for none.
    pub spans: fn(&str, &Tree) -> Spans,
    /// Node kinds of bracketed lists that may break after the opening bracket
    /// and after each of their own commas: arguments, parameters, initialisers.
    pub lists: &'static [&'static str],
    /// Node kinds of binary expressions that may break after their operator, which
    /// stays at the end of the line. Empty for a language where that is not safe.
    pub binary: &'static [&'static str],
    /// Node kinds of declarations and assignments that may break after their `=`
    /// (or their `operator` field, as in `+=`), so that a long value starts on a
    /// line of its own. Not when the value is itself one of `lists`, which breaks
    /// after its own bracket instead. Empty for none.
    pub assignments: &'static [&'static str],
    /// Node kinds of member access that may break before their sign, one of
    /// `chain_signs`, when their `object` field is one of these kinds too (or one
    /// of `chain_objects`, if given), so that a call chain wraps one call to a line.
    pub chains: &'static [&'static str],
    pub chain_signs: &'static [&'static str],
    /// When not empty, the kinds the object of a chain must be instead of `chains`,
    /// such as a call where a call and a member access are separate nodes. Then a
    /// chain node without an `object` field takes its first named child as the
    /// object, as C#'s `expression` is.
    pub chain_objects: &'static [&'static str],
    /// Child kinds of a chain node that start with its sign, such as Kotlin's
    /// `.b` navigation suffix. When any are given, a chain node without an `object`
    /// field takes its first named child as the object.
    pub chain_suffixes: &'static [&'static str],
    /// Node kinds whose `<` and `>` are brackets, such as type arguments.
    pub angle_brackets: &'static [&'static str],
    /// Whether a line break can end a statement. Then a break may come or go only
    /// at a boundary in `lists`.
    pub newline_ends_statements: bool,
    /// Opening brackets inside which, with no other bracket between, a line break
    /// means nothing, as inside Kotlin's `(` and `[`. Then a break may come or go
    /// there too.
    pub newline_free_inside: &'static [&'static str],
    /// Whether the space before this token means something, as in `foo -1` in
    /// Ruby. Both layouts must give the same answer for each token, and when it is
    /// yes, have a space there or both none. A change shows as an edit.
    pub meaningful_space: fn(&Source, usize) -> bool,
    /// Tokens, comments among them, that two layouts must keep on the same line,
    /// such as Ruby's magic comments, which count only on the first lines.
    pub pinned: fn(&Source, usize) -> bool,
    /// Node kinds whose line never breaks, and where no line break may come or go,
    /// such as the start of a Ruby heredoc, whose body follows that line.
    pub unbroken: &'static [&'static str],
    /// Whether protected spans keep the spaces at their ends, all but a line break
    /// they start with, as a heredoc body keeps the indentation of its first line.
    pub protected_spaces: bool,
    /// Node kinds that stand alone for the moves pass: functions, methods, types.
    /// The part before the child called `body` is the header.
    pub routines: &'static [&'static str],
    /// Node kinds of the statements and declarations inside them, which are blocks
    /// for the moves pass too, so that it can weigh how much code moved.
    pub statements: &'static [&'static str],
    /// For a routine or statement without a `body` field, the kinds of the
    /// direct child where its body starts, such as a `{` or a `class_body`.
    pub bodies: &'static [&'static str],
    /// Node kinds that hold declarations, with what each is, such as a class, an
    /// interface as a trait, or a namespace as a module. A routine that is not one
    /// of these is a function, or a method when a class, impl, trait or object
    /// holds it directly. Each needs a name and a body to count.
    pub scopes: &'static [(&'static str, declared::Kind)],
    /// The name and key of a scope or routine, given the kind it would be, which
    /// it may change. `declarations::by_name` reads the `name` field.
    pub declared: fn(tree_sitter::Node<'_>, &str, declared::Kind) -> Option<declarations::Named>,
    /// Whether two layouts must also give the same syntax tree, apart from
    /// comments, so that the grammar proves each line break that came or went.
    pub same_tree: bool,
    /// What the indentation of a wrapped line adds to that of its first line.
    pub continuation: &'static str,
    /// A check of the whole text beyond the grammar, such as Java's Unicode escapes.
    pub check: fn(&str, &Tree) -> Result<(), Refusal>,
}

/// What `Rules::spans` finds in one text, as byte ranges.
#[derive(Default)]
pub struct Spans {
    /// Each read as one token of this kind, byte for byte with any spaces at its
    /// ends, in place of the nodes inside it: part of a node, a node chosen by
    /// more than its kind, or a run of nodes. None inside another, each holding
    /// at least one node whole.
    pub whole: Vec<(Range<usize>, Kind)>,
    /// A line never breaks inside one of these.
    pub fixed: Vec<Range<usize>>,
}

/// For `Rules::meaningful_space` when no space means anything.
pub fn no_meaningful_space(_: &Source, _: usize) -> bool {
    false
}

/// For `Rules::spans` when the node kinds in `protected` say it all.
pub fn no_spans(_: &str, _: &Tree) -> Spans {
    Spans::default()
}

/// For `Rules::pinned` when no token must keep its line.
pub fn not_pinned(_: &Source, _: usize) -> bool {
    false
}

/// For `Rules::check` when the grammar says it all.
pub fn no_check(_: &str, _: &Tree) -> Result<(), Refusal> {
    Ok(())
}

/// How a language read by the shared engine lays out and verifies a file.
pub enum Formatter {
    Own,
    Crate {
        format: CrateFormatter,
        map: LayoutMap,
    },
}

pub type CrateFormatter = fn(&str, u16) -> Result<String, Refusal>;
pub type LayoutMap = fn(&Source, &Source) -> Result<Vec<crate::walk::Piece>, Refusal>;

/// A language laid out by the engine.
pub struct Code {
    pub rules: Rules,
}

impl Code {
    fn not_laid_out(&self) -> Refusal {
        Refusal {
            problem: Problem::NoPlugin,
            detail: format!("Šanû does not lay out {} yet", self.rules.name),
            from_line: None,
            to_line: None,
        }
    }
}

impl Plugin for Code {
    fn read(&self, text: &str) -> Source {
        read::read(&self.rules, text, &parse(&self.rules, text)).source
    }

    fn format(&self, text: &str, width: u16) -> Result<String, Refusal> {
        if !self.rules.lays_out {
            return Err(self.not_laid_out());
        }
        let tree = parse(&self.rules, text);
        read::check(&self.rules, text, &tree)?;
        if let Formatter::Crate { format, .. } = self.rules.formatter {
            return format(text, width);
        }
        let read = read::read(&self.rules, text, &tree);
        Ok(print::print(&read, width, self.rules.continuation))
    }

    fn same_meaning(&self, from: &Source, to: &Source) -> Result<(), Refusal> {
        match self.rules.formatter {
            Formatter::Own => meaning::same(&self.rules, from, to),
            Formatter::Crate { map, .. } => map(from, to).map(|_| ()),
        }
    }

    fn map_layout(
        &self,
        from: &Source,
        to: &Source,
    ) -> Option<Result<Vec<crate::walk::Piece>, Refusal>> {
        match self.rules.formatter {
            Formatter::Own => None,
            Formatter::Crate { map, .. } => Some(map(from, to)),
        }
    }

    fn declarations(&self, source: &Source) -> Vec<Declaration> {
        declarations::find(&self.rules, source)
    }

    fn equivalent_layouts(&self, old: &Source, new: &Source) -> bool {
        // Keep a difference the formatter chose to show, such as a comment that
        // moved to its own line. A linked formatter also checks its literal text.
        self.rules.lays_out
            && meaning::same(&self.rules, old, new).is_ok()
            && match self.rules.formatter {
                Formatter::Own => true,
                Formatter::Crate { map, .. } => map(old, new).is_ok(),
            }
    }

    fn require_checked_breaks(&self) -> bool {
        true
    }

    // A line break that came or went where it may end a statement is an edit, and
    // so is a change to a meaningful space or to the line of a pinned token.
    fn finish_matches(&self, matched: &mut Matches, old: &Source, new: &Source) {
        if self.rules.lays_out && self.rules.newline_ends_statements {
            meaning::mark_moved_breaks(&self.rules, matched, old, new);
        }
        if self.rules.lays_out {
            meaning::mark_spaces_and_pins(&self.rules, matched, old, new);
        }
    }

    // The author's brackets and commas are code: an added comma stays marked.
    fn settle_punctuation(&self) -> bool {
        false
    }
}
