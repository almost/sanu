//! Ruff keeps some of what it made for a narrow width: the brackets round a tuple, and
//! the lines of `"a" r"b"`, which it cannot join. So `return (a, b)` and `return a, b`
//! would give two layouts, and a file formatted narrow then wide would not come back
//! the same. It also keeps what the author chose in `f("""` and `f(`, `"""` on two lines.
//! We take all of these out before Ruff sees the text.

use ruff_python_ast::token::{Token, TokenKind, Tokens};
use ruff_python_ast::visitor::{Visitor, walk_expr, walk_stmt};
use ruff_python_ast::{Decorator, Expr, Operator, PySourceType, Stmt, StringLike};
use ruff_python_parser::parse_unchecked_source;
use ruff_text_size::{Ranged, TextRange, TextSize};
use std::borrow::Cow;
use std::ops::Range;

/// Takes off the brackets round a tuple where Python does not need them, and puts the
/// parts of a string on one line, and a string that is all a call has next to its
/// bracket. Ruff puts back what it needs for the width.
pub fn without_layout(text: &str) -> Cow<'_, str> {
    let parsed = parse_unchecked_source(text, PySourceType::Python);
    if !parsed.has_valid_syntax() {
        return Cow::Borrowed(text);
    }
    let mut found = Found {
        text,
        tokens: parsed.tokens(),
        kept: kept(text, parsed.tokens()),
        blanks: vec![],
    };
    for statement in parsed.suite() {
        found.visit_stmt(statement);
    }
    found.join_strings();
    if found.blanks.is_empty() {
        return Cow::Borrowed(text);
    }
    found.blanks.sort_unstable_by_key(|blank| blank.start);
    let mut result = String::with_capacity(text.len());
    let mut end = 0;
    for blank in found.blanks {
        // Two can share a line break, between two strings in a tuple.
        if blank.start < end {
            end = end.max(blank.end);
            continue;
        }
        result += &text[end..blank.start];
        // `return(a, b)` needs a space. A statement that starts with a bracket must
        // not get one, as it would be indentation.
        if !result.is_empty() && !result.ends_with(char::is_whitespace) {
            result.push(' ');
        }
        end = blank.end;
    }
    result += &text[end..];
    Cow::Owned(result)
}

/// The code that its author told the formatter to leave alone.
fn kept(text: &str, tokens: &Tokens) -> Vec<Range<usize>> {
    let mut kept = vec![];
    let mut off = None;
    for token in tokens.iter().filter(|t| t.kind() == TokenKind::Comment) {
        let place = token.range().to_std_range();
        let comment = &text[place.clone()];
        if comment.contains("fmt: skip") {
            let line = text[..place.start].rfind('\n').map_or(0, |at| at + 1);
            kept.push(line..place.end);
        } else if comment.contains("fmt: off") || comment.contains("yapf: disable") {
            off.get_or_insert(place.start);
        } else if (comment.contains("fmt: on") || comment.contains("yapf: enable"))
            && let Some(start) = off.take()
        {
            kept.push(start..place.end);
        }
    }
    kept.extend(off.map(|start| start..text.len()));
    kept
}

struct Found<'a> {
    text: &'a str,
    tokens: &'a Tokens,
    kept: Vec<Range<usize>>,
    blanks: Vec<Range<usize>>,
}

impl Visitor<'_> for Found<'_> {
    fn visit_stmt(&mut self, statement: &Stmt) {
        let value = match statement {
            Stmt::Return(line) => line.value.as_deref(),
            Stmt::AnnAssign(line) => line.value.as_deref(),
            Stmt::AugAssign(line) => Some(line.value.as_ref()),
            Stmt::Assign(line) => {
                for target in &line.targets {
                    self.take_off(target);
                }
                Some(line.value.as_ref())
            }
            Stmt::Delete(line) => match line.targets.as_slice() {
                [all] => Some(all),
                _ => None,
            },
            _ => None,
        };
        if let Some(value) = value {
            self.take_off(value);
        }
        // Here Ruff keeps the brackets round any value, not only round a tuple.
        match statement {
            Stmt::Raise(line) => {
                for value in line.exc.iter().chain(&line.cause) {
                    self.take_off_more(value);
                }
            }
            // It puts them round no other expression that stands alone.
            Stmt::Expr(line) if is_arithmetic(&line.value) => self.take_off_more(&line.value),
            Stmt::FunctionDef(line) => self.take_off_decorators(&line.decorator_list),
            Stmt::ClassDef(line) => self.take_off_decorators(&line.decorator_list),
            _ => {}
        }
        walk_stmt(self, statement);
    }

    fn visit_expr(&mut self, expression: &Expr) {
        if let Expr::Yield(yielded) = expression
            && let Some(value) = &yielded.value
        {
            self.take_off(value);
            self.take_off_more(value);
        }
        if let Expr::YieldFrom(yielded) = expression {
            self.take_off_more(&yielded.value);
        }
        if let Expr::Call(call) = expression
            && let [argument] = &*call.arguments.args
            && call.arguments.keywords.is_empty()
            && StringLike::try_from(argument).is_ok()
            && !self.is_kept(call.range())
        {
            self.put_beside_bracket(call.arguments.start(), argument.start());
        }
        walk_expr(self, expression);
    }
}

impl Found<'_> {
    fn take_off(&mut self, expression: &Expr) {
        if let Expr::Tuple(tuple) = expression
            && tuple.parenthesized
            // Ruff always writes `(a,)` with brackets.
            && tuple.elts.len() > 1
            // `x = (y := 1, 2)` needs them.
            && !tuple.elts.iter().any(Expr::is_named_expr)
            && !self.is_kept(tuple.range())
        {
            for range in self.with_more_brackets(tuple.range()) {
                self.blanks.extend(outside(self.text, self.tokens, range));
            }
        }
    }

    /// The brackets round a value that is not a tuple.
    fn take_off_more(&mut self, value: &Expr) {
        let needs_brackets = matches!(
            value,
            Expr::Tuple(_) | Expr::Yield(_) | Expr::YieldFrom(_) | Expr::Named(_)
        );
        if !needs_brackets && !self.is_kept(value.range()) {
            for range in &self.with_more_brackets(value.range())[1..] {
                self.blanks.extend(outside(self.text, self.tokens, *range));
            }
        }
    }

    fn take_off_decorators(&mut self, decorators: &[Decorator]) {
        for decorator in decorators {
            self.take_off_more(&decorator.expression);
        }
    }

    /// Takes out the line break between a bracket and the string after it.
    fn put_beside_bracket(&mut self, open: TextSize, string: TextSize) {
        let between = open.to_usize() + 1..string.to_usize();
        let space = &self.text[between.clone()];
        if space.contains('\n') && space.trim().is_empty() {
            self.blanks.push(between);
        }
    }

    /// Takes out the line breaks between `"a"` and `r"b"` in one string. Ruff cannot
    /// make them one, and then leaves them on lines of their own if they were.
    fn join_strings(&mut self) {
        use TokenKind as T;
        let mut last = None;
        let mut has_break = false;
        for token in self.tokens {
            let place = token.range().to_std_range();
            match token.kind() {
                T::NonLogicalNewline => has_break = true,
                T::String | T::FStringStart | T::TStringStart => {
                    let mut kept = self.kept.iter();
                    if let Some(end) = last.filter(|_| has_break)
                        && !kept.any(|kept| kept.start < place.start && end < kept.end)
                    {
                        self.blanks.push(end..place.start);
                    }
                }
                _ => {}
            }
            if token.kind() != T::NonLogicalNewline {
                let ends_string = matches!(token.kind(), T::String | T::FStringEnd | T::TStringEnd);
                last = ends_string.then_some(place.end);
                has_break = false;
            }
        }
    }

    /// The tuple, and then each pair of brackets round it, as in `return ((a, b))`.
    fn with_more_brackets(&self, tuple: TextRange) -> Vec<TextRange> {
        let is_code = |token: &&Token| !token.kind().is_trivia();
        let mut found = vec![tuple];
        let mut before = self.tokens.before(tuple.start()).iter().rev();
        let mut after = self.tokens.after(tuple.end()).iter();
        while let Some(open) = before.find(is_code)
            && let Some(close) = after.find(is_code)
            && (open.kind(), close.kind()) == (TokenKind::Lpar, TokenKind::Rpar)
        {
            found.push(TextRange::new(open.start(), close.end()));
        }
        found
    }

    fn is_kept(&self, tuple: TextRange) -> bool {
        let tuple = tuple.to_std_range();
        let mut kept = self.kept.iter();
        kept.any(|kept| kept.start < tuple.end && tuple.start < kept.end)
    }
}

/// The same as `is_arithmetic_like` in Ruff.
fn is_arithmetic(expression: &Expr) -> bool {
    use Operator::{Add, BitOr, BitXor, LShift, RShift, Sub};
    let Expr::BinOp(expression) = expression else {
        return false;
    };
    matches!(expression.op, BitOr | BitXor | LShift | RShift | Add | Sub)
}

/// The brackets of a tuple and the line breaks that only they allow. Nothing
/// when a comment needs one of those line breaks.
fn outside(text: &str, tokens: &Tokens, tuple: TextRange) -> Vec<Range<usize>> {
    let mut depth = 0;
    let mut found: Vec<Range<usize>> = vec![];
    for token in tokens.in_range(tuple) {
        let place = token.range().to_std_range();
        match token.kind() {
            TokenKind::Lpar | TokenKind::Lsqb | TokenKind::Lbrace => {
                if depth == 0 {
                    let rest = text[place.end..].trim_start_matches([' ', '\t', '\n', '\\']);
                    found.push(place.start..text.len() - rest.len());
                }
                depth += 1;
            }
            TokenKind::Rpar | TokenKind::Rsqb | TokenKind::Rbrace => {
                depth -= 1;
                if depth == 0 {
                    found.push(place);
                }
            }
            TokenKind::Comment if depth == 1 => return vec![],
            TokenKind::NonLogicalNewline
                if depth == 1 && found.last().is_some_and(|last| last.end <= place.start) =>
            {
                found.push(place);
            }
            _ => {}
        }
    }
    found
}
