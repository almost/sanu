mod blocks;
mod declarations;
mod jsx;
mod meaning;
mod plain;
mod put_back;
mod relayout;
mod tokens;

use super::{Plugin, Problem, Refusal};
use crate::declarations::Declaration;
use crate::marks::Marks;
use crate::source::{Kind, Source};
use biome_formatter::{Expand, IndentStyle, IndentWidth, LineWidth};
use biome_js_formatter::{context::JsFormatOptions, format_node};
use biome_js_parser::{JsParserOptions, Parse};
use biome_js_syntax::AnyJsRoot;
use biome_languages::javascript::JsFileSource;
use biome_rowan::TextRange;
use std::ops::Range;

/// A change that Biome makes and that is not in the spec's table.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Extra {
    /// `A | B` becomes `| A | B` on several lines, and the other way on one.
    LeadingSign,
    /// `{ a: A, b: B }` becomes `{ a: A; b: B }` in a type.
    CommaInType,
    /// `new A` becomes `new A()`.
    NewBrackets,
    /// `a();;` becomes `a();`.
    EmptyStatement,
    /// The stars of a `/** */` comment line up below the first.
    CommentStars,
    /// `with { "type": "json" }` becomes `with { type: "json" }`.
    ImportQuotes,
}

/// The extra changes that we allow. Uncomment a line to switch one on.
/// One that is off is refused, and `put_back` undoes it in what Biome wrote.
const ALLOWED: &[Extra] = &[
    Extra::LeadingSign,
    // Extra::CommaInType,
    // Extra::NewBrackets,
    // Extra::EmptyStatement,
    // Extra::CommentStars,
    // Extra::ImportQuotes,
];

#[derive(Clone, Copy)]
enum Mode {
    TypeScript,
    Tsx,
    Jsx,
    Module,
    Script,
}

pub struct TypeScript {
    file_source: Mode,
    allowed: &'static [Extra],
}

impl TypeScript {
    pub fn new(tsx: bool, allowed: &'static [Extra]) -> Self {
        Self {
            file_source: if tsx { Mode::Tsx } else { Mode::TypeScript },
            allowed,
        }
    }
}

pub static TYPESCRIPT: TypeScript = TypeScript {
    file_source: Mode::TypeScript,
    allowed: ALLOWED,
};
pub static TSX: TypeScript = TypeScript {
    file_source: Mode::Tsx,
    allowed: ALLOWED,
};

pub static JAVASCRIPT: TypeScript = TypeScript {
    file_source: Mode::Jsx,
    allowed: &[],
};
pub static JAVASCRIPT_MODULE: TypeScript = TypeScript {
    file_source: Mode::Module,
    allowed: &[],
};
pub static JAVASCRIPT_SCRIPT: TypeScript = TypeScript {
    file_source: Mode::Script,
    allowed: &[],
};

impl TypeScript {
    fn file_type(&self) -> JsFileSource {
        match self.file_source {
            Mode::TypeScript => JsFileSource::ts(),
            Mode::Tsx => JsFileSource::tsx(),
            Mode::Jsx => JsFileSource::jsx(),
            Mode::Module => JsFileSource::js_module(),
            Mode::Script => JsFileSource::js_script(),
        }
    }

    fn parse(&self, text: &str) -> Parse<AnyJsRoot> {
        let options = JsParserOptions::default();
        let options = match self.file_source {
            Mode::TypeScript | Mode::Tsx => options.with_parse_class_parameter_decorators(),
            _ => options,
        };
        biome_js_parser::parse(text, self.file_type(), options)
    }
}

impl Plugin for TypeScript {
    fn blank_lines_count(&self) -> bool {
        false
    }

    fn as_written_folds(&self) -> bool {
        true
    }

    fn read(&self, text: &str) -> Source {
        let root = self.parse(text).syntax();
        let mut source = Source::new(text.to_string(), tokens::of(&root, self.allowed));
        blocks::of(&mut source, &root);
        source
    }

    /// Biome formats round a syntax error. `meaning` checks what it left alone.
    fn format(&self, text: &str, width: u16) -> Result<String, Refusal> {
        let width = LineWidth::try_from(width).map_err(failed)?;
        let options = JsFormatOptions::new(self.file_type())
            .with_indent_style(IndentStyle::Space)
            .with_indent_width(IndentWidth::try_from(2).map_err(failed)?)
            .with_expand(Expand::Never)
            .with_line_width(width);
        let original = self.parse(text);
        if !matches!(self.file_source, Mode::TypeScript | Mode::Tsx) && original.has_errors() {
            return Err(Refusal {
                problem: Problem::Syntax,
                detail: String::new(),
                from_line: None,
                to_line: None,
            });
        }
        let plain = plain::without_layout(text, &original);
        let formatted = format_node(options, &self.parse(&plain).syntax(), vec![]);
        let printed = formatted.map_err(failed)?.print().map_err(failed)?;
        let printed = printed.into_code();
        let printed_root = self.parse(&printed).syntax();
        Ok(put_back::put_back(
            text,
            &original.syntax(),
            printed,
            &printed_root,
            self.allowed,
        ))
    }

    fn declarations(&self, source: &Source) -> Vec<Declaration> {
        let parsed = self.parse(&source.text);
        declarations::find(source, &parsed.syntax(), parsed.has_errors())
    }

    fn same_meaning(&self, from: &Source, to: &Source) -> Result<(), Refusal> {
        let (from_tree, to_tree) = (self.parse(&from.text), self.parse(&to.text));
        let problem = match from_tree.has_errors() || to_tree.has_errors() {
            true => Problem::Syntax,
            false => Problem::Meaning,
        };
        let place = match meaning::difference(&from_tree.syntax(), &to_tree.syntax(), self.allowed)
        {
            Some(place) => place,
            // A semicolon can mend an error and leave the tree as it was.
            None if from_tree.diagnostics().len() != to_tree.diagnostics().len() => (None, None),
            None => return Ok(()),
        };
        Err(Refusal {
            problem,
            detail: String::new(),
            from_line: place.0.map(|offset| from.line_at(offset)),
            to_line: place.1.map(|offset| to.line_at(offset)),
        })
    }

    fn optional(&self, source: &Source, token: usize) -> bool {
        let text = source.token_text(token);
        match source.tokens[token].kind {
            Kind::Open | Kind::Close => matches!(text, "(" | ")"),
            Kind::Comma | Kind::JsxSpace => true,
            Kind::Punctuation => {
                let sign_may_go = self.allowed.contains(&Extra::LeadingSign);
                text == ";" || sign_may_go && leads_a_type(source, token)
            }
            _ => false,
        }
    }

    fn relayout(&self, old: &Source, new: &Source, marks: &Marks, width: u16) -> Option<String> {
        Some(relayout::relayout(self, old, new, marks, width))
    }

    fn stars_move(&self) -> bool {
        self.allowed.contains(&Extra::CommentStars)
    }
}

/// Where the first difference is, in bytes into each text. None on one side
/// means that it ran out.
type Place = (Option<usize>, Option<usize>);

/// Biome puts a `|` or `&` before the first part of a type that it breaks over
/// lines. An operator always follows a value, so this sign is not one.
fn leads_a_type(source: &Source, token: usize) -> bool {
    if !matches!(source.token_text(token), "|" | "&") {
        return false;
    }
    let is_code = |before: &usize| source.tokens[*before].kind != Kind::Comment;
    let Some(before) = (0..token).rev().find(is_code) else {
        return true;
    };
    let text = source.token_text(before);
    match source.tokens[before].kind {
        Kind::Open | Kind::Comma => true,
        Kind::Punctuation => !matches!(text, "!" | "++" | "--"),
        Kind::Keyword => matches!(text, "extends" | "as" | "satisfies" | "is" | "in"),
        _ => false,
    }
}

fn failed(error: impl std::fmt::Display) -> Refusal {
    Refusal {
        problem: Problem::Formatter,
        detail: error.to_string(),
        from_line: None,
        to_line: None,
    }
}

fn bytes(range: TextRange) -> Range<usize> {
    usize::from(range.start())..usize::from(range.end())
}
