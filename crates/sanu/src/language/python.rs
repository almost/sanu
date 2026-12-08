mod blocks;
mod declarations;
mod depth;
mod plain;
mod relayout;

use super::{Plugin, Problem, Refusal};
use crate::declarations::Declaration;
use crate::marks::Marks;
use crate::relayout::relayout;
use crate::source::{Kind, Source};
use blocks::bodies;
use ruff_formatter::{IndentWidth, LineWidth};
use ruff_python_ast::comparable::ComparableStmt;
use ruff_python_ast::token::TokenKind;
use ruff_python_ast::visitor::transformer::{Transformer, walk_stmt};
use ruff_python_ast::{Expr, PySourceType, Stmt, StmtExpr};
use ruff_python_formatter::{
    FormatModuleError, MagicTrailingComma, PyFormatOptions, format_module_source,
};
use ruff_python_parser::parse_unchecked_source;
use ruff_text_size::Ranged;

pub struct Python;

impl Plugin for Python {
    fn blank_lines_count(&self) -> bool {
        false
    }

    fn as_written_folds(&self) -> bool {
        true
    }

    fn read(&self, text: &str) -> Source {
        let parsed = parse_unchecked_source(text, PySourceType::Python);
        let tokens = parsed
            .tokens()
            .iter()
            .filter_map(|token| {
                let kind = kind(token.kind())?;
                let start = token.start().to_usize();
                let mut end = token.end().to_usize();
                if kind == Kind::Comment {
                    end = start + text[start..end].trim_end().len();
                }
                (start < end).then_some((start..end, kind))
            })
            .collect();
        let mut source = Source::new(text.to_string(), tokens);
        blocks::add(&mut source, parsed.suite());
        source.syntax_error = !parsed.errors().is_empty();
        source
    }

    fn format(&self, text: &str, width: u16) -> Result<String, Refusal> {
        self.format_indented(text, width, 4)
    }

    fn format_indented(&self, text: &str, width: u16, indent: u8) -> Result<String, Refusal> {
        let refuse = |problem, detail: String, from_line| Refusal {
            problem,
            detail,
            from_line,
            to_line: None,
        };
        let width = LineWidth::try_from(width)
            .map_err(|error| refuse(Problem::Formatter, error.to_string(), None))?;
        let indent_width = IndentWidth::try_from(indent)
            .map_err(|error| refuse(Problem::Formatter, error.to_string(), None))?;
        let options = PyFormatOptions::from_source_type(PySourceType::Python)
            .with_magic_trailing_comma(MagicTrailingComma::Ignore)
            .with_line_width(width)
            .with_indent_width(indent_width);
        match format_module_source(&plain::without_layout(text), options) {
            Ok(printed) => Ok(printed.into_code()),
            Err(FormatModuleError::ParseError(error)) => {
                let before = &text[..error.location.start().to_usize()];
                let line = before.matches('\n').count() + 1;
                let detail = error.error.to_string();
                Err(refuse(Problem::Syntax, detail, Some(line)))
            }
            Err(error) => Err(refuse(Problem::Formatter, error.to_string(), None)),
        }
    }

    fn same_meaning(&self, from: &Source, to: &Source) -> Result<(), Refusal> {
        let [from_tree, to_tree] = [from, to].map(|source| {
            let parsed = parse_unchecked_source(&source.text, PySourceType::Python);
            let error = parsed.errors().first().map(|error| {
                let start = error.location.start().to_usize();
                (source.line_at(start), error.error.to_string())
            });
            let mut module = parsed.into_syntax();
            leave_out_docstring(&mut module.body);
            for statement in &mut module.body {
                Neutral.visit_stmt(statement);
            }
            (error, module.body)
        });
        let refuse = |problem, detail: String, from_line, to_line| {
            Err(Refusal {
                problem,
                detail,
                from_line,
                to_line,
            })
        };
        if let Some((line, detail)) = from_tree.0 {
            return refuse(Problem::Syntax, detail, Some(line), None);
        }
        if let Some((line, detail)) = to_tree.0 {
            return refuse(Problem::Syntax, detail, None, Some(line));
        }
        match difference(&from_tree.1, &to_tree.1) {
            None => Ok(()),
            Some((a, b)) => {
                let (a, b) = (a.map(|at| from.line_at(at)), b.map(|at| to.line_at(at)));
                refuse(Problem::Meaning, String::new(), a, b)
            }
        }
    }

    fn declarations(&self, source: &Source) -> Vec<Declaration> {
        declarations::find(source)
    }

    fn nests_by_indent(&self) -> bool {
        true
    }

    fn suite_depths(&self, source: &Source) -> Option<Vec<Option<u32>>> {
        (!source.syntax_error).then(|| depth::of_tokens(source))
    }

    fn optional(&self, source: &Source, token: usize) -> bool {
        matches!(source.token_text(token), "(" | ")" | ";")
            || source.tokens[token].kind == Kind::Comma
    }

    fn joins_strings(&self) -> bool {
        true
    }

    fn python_literals(&self) -> bool {
        true
    }

    fn relayout(&self, old: &Source, new: &Source, marks: &Marks, width: u16) -> Option<String> {
        Some(relayout(self, old, new, marks, width))
    }

    fn comment_sign(&self, comment: &str) -> usize {
        comment.len() - comment[1..].trim_start().len()
    }
}

fn kind(kind: TokenKind) -> Option<Kind> {
    Some(match kind {
        TokenKind::Newline
        | TokenKind::NonLogicalNewline
        | TokenKind::Indent
        | TokenKind::Dedent
        | TokenKind::EndOfFile => return None,
        TokenKind::Identifier => Kind::Name,
        TokenKind::Int | TokenKind::Float | TokenKind::Complex => Kind::Number,
        TokenKind::String => Kind::String,
        TokenKind::FStringStart | TokenKind::TStringStart => Kind::StringStart,
        TokenKind::FStringMiddle | TokenKind::TStringMiddle => Kind::StringText,
        TokenKind::FStringEnd | TokenKind::TStringEnd => Kind::StringEnd,
        TokenKind::Comment => Kind::Comment,
        TokenKind::Lpar | TokenKind::Lsqb | TokenKind::Lbrace => Kind::Open,
        TokenKind::Rpar | TokenKind::Rsqb | TokenKind::Rbrace => Kind::Close,
        TokenKind::Comma => Kind::Comma,
        other if other.is_keyword() => Kind::Keyword,
        _ => Kind::Punctuation,
    })
}

/// Where the first difference is, in bytes into each text. None on one side
/// means that its statements ran out.
type Place = (Option<usize>, Option<usize>);

/// Goes into the bodies of a statement that differs, to name the inner one.
fn difference(from: &[Stmt], to: &[Stmt]) -> Option<Place> {
    let start = |statement: &Stmt| statement.start().to_usize();
    for (a, b) in from.iter().zip(to) {
        if ComparableStmt::from(a) == ComparableStmt::from(b) {
            continue;
        }
        let (inside_a, inside_b) = (bodies(a), bodies(b));
        let inner = inside_a
            .iter()
            .zip(&inside_b)
            .find_map(|(a, b)| difference(a.statements, b.statements));
        return inner.or(Some((Some(start(a)), Some(start(b)))));
    }
    let shared = from.len().min(to.len());
    if from.len() == to.len() {
        return None;
    }
    Some((from.get(shared).map(start), to.get(shared).map(start)))
}

/// Takes out of a tree what the formatter may change but the tree records.
struct Neutral;

impl Transformer for Neutral {
    fn visit_stmt(&self, statement: &mut Stmt) {
        match statement {
            Stmt::FunctionDef(function) => leave_out_docstring(&mut function.body),
            Stmt::ClassDef(class) => leave_out_docstring(&mut class.body),
            // `del (a, b)` and `del a, b` do the same.
            Stmt::Delete(delete) => {
                if let [Expr::Tuple(tuple)] = delete.targets.as_slice() {
                    let names = tuple.elts.clone();
                    delete.targets = names;
                }
            }
            _ => {}
        }
        walk_stmt(self, statement);
    }
}

/// The walk compares docstrings, as their indentation may change.
fn leave_out_docstring(body: &mut [Stmt]) {
    if docstring(body).is_none() {
        return;
    }
    if let Some(Stmt::Expr(StmtExpr { value, .. })) = body.first_mut()
        && let Expr::StringLiteral(string) = value.as_mut()
    {
        for part in &mut string.value {
            part.value = "".into();
        }
    }
}

/// Where the docstring of this body starts. Ruff treats one made of several
/// strings like any other joined string, so it does not count here.
fn docstring(body: &[Stmt]) -> Option<usize> {
    let Stmt::Expr(statement) = body.first()? else {
        return None;
    };
    let Expr::StringLiteral(string) = statement.value.as_ref() else {
        return None;
    };
    (!string.value.is_implicit_concatenated()).then(|| string.start().to_usize())
}
