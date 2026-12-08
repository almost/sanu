//! The overlong record: which lines of laid-out Rust run over the width, and why.

use crate::rust::RustKind;
use ruff_formatter::{IndentWidth, format_element::TextWidth};
use tree_sitter::Node;

use crate::{Refusal, tree};

/// Why a line is over the width.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Cause {
    /// A string, raw string or byte string literal that cannot fit on a line of its own.
    String,
    /// An identifier, path segment or lifetime (or another single token) that
    /// cannot fit on a line of its own.
    Identifier,
    /// A line that is one comment, which cannot move.
    Comment,
    /// Anything else: the layout could have broken the line.
    Breakable,
}

impl Cause {
    pub fn as_str(self) -> &'static str {
        match self {
            Cause::String => "string",
            Cause::Identifier => "identifier",
            Cause::Comment => "comment",
            Cause::Breakable => "breakable",
        }
    }

    /// Whether the line has to stay over the width.
    pub fn forced(self) -> bool {
        self != Cause::Breakable
    }
}

/// A line over the width.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Overlong {
    /// Counted from 1.
    pub line: usize,
    /// Display columns.
    pub width: u32,
    pub cause: Cause,
}

pub(super) struct Token {
    pub start: usize,
    pub end: usize,
    pub kind: &'static str,
    /// Whether it is the `[` of an index (`v[i]`), or of an attribute's
    /// `#[` or `#![`, either of which keeps what follows it on its line.
    pub index: bool,
    /// Whether it is the `[` of an attribute's `#[` or `#![`, whose path
    /// stays with it.
    pub attribute_open: bool,
    /// Whether it is the operator of a binary expression or a `let` chain,
    /// or the `|` of an or-pattern, before which a line breaks rather than
    /// after.
    pub operator: bool,
}

/// Whether a line may not break between LEFT, at the start of its line when
/// FIRST, and RIGHT: a chain's root of four columns or fewer (`self`,
/// `text`) and the `.` after it, as rustfmt keeps them together.
pub(super) fn short_root(first: bool, left: &str, right: &str) -> bool {
    first && right == "." && columns(left) <= 4
}

/// Whether TEXT, a `[`, opens an index: it touches BEFORE, the text of the
/// token before it, a name or a closing bracket (`v[i]`, `f()[i]`, and in a
/// macro's tokens too).
pub(super) fn opens_index(text: &str, before: Option<&str>, touches: bool) -> bool {
    text == "["
        && touches
        && before.is_some_and(|before| {
            before.ends_with(|c: char| c.is_alphanumeric() || c == '_') || matches!(before, ")" | "]")
        })
}

pub(super) fn columns(text: &str) -> u32 {
    let indent = IndentWidth::try_from(4).unwrap();
    TextWidth::from_text(text, indent).width().map_or(0, |width| width.value())
}

pub(super) fn is_comment(kind: &str) -> bool {
    kind.contains("comment")
}

fn is_string(kind: &str) -> bool {
    matches!(kind, "string_literal" | "raw_string_literal")
}

/// Tokens the layout cannot split: leaves, and literals and comments whole.
pub(super) fn tokens(node: Node<'_>, out: &mut Vec<Token>) {
    tokens_in(&mut node.walk(), false, out);
}

/// [`tokens`] of the node at CURSOR, whose parent is an attribute when
/// ATTRIBUTE. The cursor ends where it starts.
fn tokens_in(cursor: &mut tree_sitter::TreeCursor<'_>, attribute: bool, out: &mut Vec<Token>) {
    let node = cursor.node();
    let kind = node.rust_kind();
    let whole = is_comment(kind) || is_string(kind) || matches!(kind, "char_literal" | "lifetime");
    if whole || node.child_count() == 0 {
        if node.end_byte() > node.start_byte() {
            out.push(Token {
                start: node.start_byte(),
                end: node.end_byte(),
                kind: node.rust_kind(),
                index: false,
                operator: false,
                attribute_open: kind == "[" && attribute,
            });
        }
        return;
    }
    let binary = matches!(kind, "binary_expression" | "let_chain" | "or_pattern");
    let own = matches!(kind, "attribute_item" | "inner_attribute_item");
    if !cursor.goto_first_child() {
        return;
    }
    loop {
        let at = out.len();
        let child = cursor.node();
        tokens_in(cursor, own, out);
        if binary && !child.is_named() && out.len() == at + 1 {
            out[at].operator = true;
        }
        if !cursor.goto_next_sibling() {
            break;
        }
    }
    cursor.goto_parent();
}

/// For each line, the indent in columns a correct layout owes it: STEP
/// more than the indent of the line that opened the innermost bracket still
/// open at its start, and for a continuation line (the line before does not
/// end a statement, item or list entry) STEP more than that or than the
/// line before. A line is judged against
/// the line that holds its bracket as that line is, so a line too deep only
/// because the lines round it are deep counts once, on its own line.
fn owed_columns(output: &str, all: &[Token], step: u32) -> Vec<u32> {
    let mut owed = Vec::new();
    // For each bracket open, the indent its contents owe.
    let mut open: Vec<u32> = Vec::new();
    let inside = |open: &[u32]| open.last().copied().unwrap_or(0);
    let mut next = 0;
    let mut offset = 0;
    // Whether the last code token before this line ends a statement, item, entry or opener.
    let mut settled = true;
    // The indent of the last line that holds code.
    let mut before = 0;
    for line in output.split_inclusive('\n') {
        let (start, end) = (offset, offset + line.len());
        offset = end;
        let actual = columns(&line[..line.len() - line.trim_start().len()]);
        let mut first = true;
        let mut steps = None;
        let mut last_code = None;
        while next < all.len() && all[next].start < end {
            let token = &all[next];
            next += 1;
            let text = &output[token.start..token.end];
            if is_comment(token.kind) {
                continue;
            }
            if first && matches!(text, ")" | "]" | "}") {
                open.pop();
            }
            if first {
                // A continuation may go one step deeper than the line it
                // continues, which may itself continue another.
                let continued = if settled { 0 } else { (before + step).max(inside(&open) + step) };
                steps = Some(inside(&open).max(continued));
            }
            first = false;
            match text {
                "(" | "[" | "{" => {
                    // A line that a token from an earlier line runs onto
                    // (a string over lines) has no indent of its own.
                    let here = if token.start >= start && steps.is_some() { actual } else { inside(&open) };
                    open.push(here + step);
                }
                ")" | "]" | "}" if token.start >= start && steps.is_some() && last_code.is_some() => {
                    open.pop();
                }
                _ => {}
            }
            last_code = Some(text);
        }
        if let Some(last) = last_code {
            settled = matches!(last, "{" | "}" | ";" | "," | "(" | "[");
            before = actual;
        }
        // A comment-only or blank line owes what the brackets open owe.
        owed.push(steps.unwrap_or_else(|| inside(&open)));
    }
    owed
}

/// Punctuation that stays on the line of the token before it.
fn trailing(text: &str) -> bool {
    matches!(text, "," | ";" | ")" | "]" | "}" | ">" | "?")
}

/// Whether TEXT, a token of the kind KIND, is a keyword: it stays on one
/// line with the token after it (`fn name`, `let mut x`, `if let`).
fn is_keyword(kind: &str, text: &str) -> bool {
    !kind.contains("identifier")
        && kind != "primitive_type"
        && text.bytes().all(|byte| byte.is_ascii_lowercase())
        && !matches!(text, "where" | "in")
}

/// Whether no line break may go between LEFT and RIGHT, two tokens of
/// laid-out Rust with GAP (spaces only) between them, LEFT of the kind
/// LEFT_KIND: they read as one unit. A path (`a::b::C`), a name
/// and its brackets (`f(`, `v[`, `Vec<`, `f()`), a prefix (`&x`, `!x`,
/// `-x`), a `?`, a keyword or lifetime with what follows it (`&'a T`), and
/// a `{` with what comes before it, and a binary operator (LEFT_OPERATOR)
/// with the operand after it hold together. Between
/// tokens that touch, a line may break only after an opening bracket that
/// is not empty or an index's (LEFT_INDEX), before a closing one that is
/// not empty, or before a `.`. Nor does one break before `=` or `=>`.
pub(super) fn glued(left_kind: &str, left: &str, right: &str, gap: &str, left_index: bool, left_operator: bool) -> bool {
    let opens = |text: &str| matches!(text, "(" | "[" | "{" | "<");
    let closes = |text: &str| matches!(text, ")" | "]" | "}" | ">");
    if gap.is_empty() {
        let after_open = opens(left) && !closes(right) && !left_index;
        let before_close = closes(right) && !opens(left);
        return !(after_open || before_close || right == ".");
    }
    let assigns = right.ends_with('=') && !matches!(right, "==" | "!=" | "<=" | ">=");
    is_keyword(left_kind, left) || left_kind == "lifetime" || left_operator || matches!(right, "=>" | "{") || assigns
}

/// Every line of OUTPUT, Rust laid out at WIDTH, that runs over WIDTH
/// display columns, with its width and cause. Refuses output the parser
/// cannot read at all.
pub fn overlong(output: &str, width: u16) -> Result<Vec<Overlong>, Refusal> {
    let tree = tree::parse(&super::SPEC, output)?;
    let mut all = Vec::new();
    tokens(tree.root_node(), &mut all);
    for at in 1..all.len() {
        let (before, token) = (&all[at - 1], &all[at]);
        let index = opens_index(&output[token.start..token.end], Some(&output[before.start..before.end]), before.end == token.start);
        all[at].index = index || all[at].attribute_open;
    }
    let limit = u32::from(width);
    let step = if width < 100 { 2 } else { 4 };
    let owed = owed_columns(output, &all, step);
    let mut result = Vec::new();
    let mut offset = 0;
    for (number, line) in output.split_inclusive('\n').enumerate() {
        let start = offset;
        offset += line.len();
        let text = line.trim_end_matches(['\r', '\n']);
        let total = columns(text);
        if total <= limit {
            continue;
        }
        let end = start + text.len();
        let cause = cause(output, tree.root_node(), &all, start, end, limit, owed[number], step);
        result.push(Overlong { line: number + 1, width: total, cause });
    }
    Ok(result)
}

/// Whether NODE sits in what `rustfmt::skip` leaves as written: an item
/// marked `#[rustfmt::skip]`, or a file or item list that holds
/// `#![rustfmt::skip]`.
fn skipped(node: Node<'_>, output: &str) -> bool {
    let mut current = Some(node);
    while let Some(node) = current {
        let items = super::parts::named(node);
        if super::attributes::skipped(node, output) || super::items::skips_body(&items, output) {
            return true;
        }
        current = node.parent();
    }
    false
}

#[allow(clippy::too_many_arguments)]
fn cause(output: &str, root: Node<'_>, all: &[Token], start: usize, end: usize, limit: u32, owed: u32, step: u32) -> Cause {
    let text = &output[start..end];
    let indent_bytes = text.len() - text.trim_start().len();
    // Judge against the indent a correct layout gives the line, never a deeper one.
    let indent = columns(&text[..indent_bytes]).min(owed);
    // The tokens that touch this line.
    let first = all.partition_point(|t| t.end <= start);
    let on_line: Vec<&Token> = all[first..].iter().take_while(|t| t.start < end).collect();
    // The first token whose clipped end is past the limit.
    let Some(cross) = on_line.iter().position(|t| columns(&output[start..t.end.min(end)]) > limit)
    else {
        return Cause::Breakable;
    };
    // A line that is one comment: it starts at the indent, or continues a block comment.
    let crossing = on_line[cross];
    if is_comment(crossing.kind) && on_line[..cross].is_empty() && crossing.start.max(start) <= start + indent_bytes {
        // Inside a doc comment, the indent is part of the text Šanû's
        // check reads, so it cannot shrink.
        let body = &output[crossing.start..crossing.end];
        let doc = body.starts_with("/*!") || (body.starts_with("/**") && !body.starts_with("/**/"));
        let indent = if doc && crossing.start < start { columns(&text[..indent_bytes]) } else { indent };
        let alone = indent + columns(text.trim());
        return if alone > limit { Cause::Comment } else { Cause::Breakable };
    }
    // Two comments or more that trail code and end the line: all but the
    // last are block comments, which never move, so the run stays.
    let run = &on_line[cross..];
    if run.len() > 1 && run.iter().all(|token| is_comment(token.kind)) {
        return Cause::Comment;
    }
    // A comment that trails code and ends the line: the layout could move
    // it above the line only where Šanû's check lets it.
    if is_comment(crossing.kind) && on_line[cross + 1..].is_empty() {
        let mut node = root.descendant_for_byte_range(crossing.start, crossing.end);
        while let Some(inner) = node.filter(|inner| !is_comment(inner.rust_kind())) {
            node = inner.parent();
        }
        let movable = node.is_some_and(|node| !skipped(node, output)) && node.and_then(super::comments::landing).is_some();
        return if movable { Cause::Breakable } else { Cause::Comment };
    }
    // The tokens glued to the one that crosses (see [`glued`]), and
    // trailing punctuation, go with it.
    let joined = |left: &Token, right: &Token| {
        let gap = &output[left.end..right.start];
        if !gap.bytes().all(|byte| byte == b' ') {
            return false;
        }
        let (left_text, right_text) = (&output[left.start..left.end], &output[right.start..right.end]);
        (gap.is_empty() && trailing(right_text)) || glued(left.kind, left_text, right_text, gap, left.index, left.operator)
    };
    let mut from = cross;
    let content = start + indent_bytes;
    let rooted = |left: &Token, right: &Token| {
        short_root(left.start == content, &output[left.start..left.end], &output[right.start..right.end])
    };
    while from > 0
        && !is_comment(on_line[from - 1].kind)
        && (joined(on_line[from - 1], on_line[from]) || rooted(on_line[from - 1], on_line[from]))
    {
        from -= 1;
    }
    let mut to = cross;
    while to + 1 < on_line.len()
        && !is_comment(on_line[to + 1].kind)
        && (joined(on_line[to], on_line[to + 1]) || rooted(on_line[to], on_line[to + 1]))
    {
        to += 1;
    }
    let unit = on_line[from];
    let unit_start = unit.start.max(start);
    let unit_end = on_line[to].end.min(end);
    let continues = unit.start < start;
    // A unit after the line's first goes on a line of its own one step
    // deeper.
    let deeper = if unit_start > start + indent_bytes { step } else { 0 };
    let alone = indent + deeper + columns(&output[unit_start..unit_end]);
    let forced = continues || alone > limit;
    if !forced || is_comment(unit.kind) {
        return Cause::Breakable;
    }
    if on_line[from..=to].iter().any(|token| is_string(token.kind)) { Cause::String } else { Cause::Identifier }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn one(source: &str, width: u16) -> Overlong {
        let found = overlong(source, width).unwrap();
        assert_eq!(found.len(), 1, "{found:?}");
        found.into_iter().next().unwrap()
    }

    #[test]
    fn doc_comment_alone_is_forced() {
        let found = one("/// aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa\nstruct A;\n", 20);
        assert_eq!(found.cause, Cause::Comment);
    }

    #[test]
    fn nothing_over() {
        assert!(overlong("fn f() {}\n", 20).unwrap().is_empty());
    }

    #[test]
    fn long_string_is_forced() {
        let found = one("fn f() {\n    let s = \"aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa\";\n}\n", 20);
        assert_eq!((found.line, found.cause), (2, Cause::String));
        assert_eq!(found.width, 4 + 8 + 34 + 1);
    }

    #[test]
    fn raw_and_byte_strings_are_strings() {
        let found = one("fn f() {\n    g(r#\"aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa\"#);\n}\n", 20);
        assert_eq!(found.cause, Cause::String);
        let found = one("fn f() {\n    g(b\"aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa\");\n}\n", 20);
        assert_eq!(found.cause, Cause::String);
    }

    #[test]
    fn string_that_fits_alone_is_breakable() {
        let found = one("fn f() {\n    foo(\"aaa\", \"bbbbbbbbbb\", 1);\n}\n", 20);
        assert_eq!(found.cause, Cause::Breakable);
    }

    #[test]
    fn long_identifier_is_forced() {
        let found = one("fn f() {\n    aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa();\n}\n", 20);
        assert_eq!(found.cause, Cause::Identifier);
        let found = one("use a::bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb;\n", 20);
        assert_eq!(found.cause, Cause::Identifier);
    }

    #[test]
    fn long_lifetime_is_forced() {
        let found = one("fn f<'aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa>() {}\n", 20);
        assert_eq!(found.cause, Cause::Identifier);
    }

    #[test]
    fn trailing_comma_goes_with_its_identifier() {
        let found = one("fn f() {\n    g(aaaaaaaaaaaaaaa,\n    );\n}\n", 20);
        assert_eq!(found.cause, Cause::Breakable);
        let found = one("fn f() {\n    g(\n    aaaaaaaaaaaaaaaaaaaa,\n    );\n}\n", 20);
        assert_eq!(found.cause, Cause::Identifier);
    }

    #[test]
    fn deeply_over_indented_short_identifier_is_breakable() {
        let source = format!("fn f() {{\n{}abcdefghij();\n}}\n", " ".repeat(30));
        let found = one(&source, 20);
        assert_eq!(found.cause, Cause::Breakable);
    }

    #[test]
    fn correctly_nested_long_identifier_is_forced() {
        let found = one("fn f() {\n    if a {\n        aaaaaaaaaaaaaaaaaaaaaaaaa();\n    }\n}\n", 20);
        assert_eq!(found.cause, Cause::Identifier);
    }

    #[test]
    fn over_indented_comment_that_would_fit_is_breakable() {
        let source = format!("fn f() {{\n{}// short note\n}}\n", " ".repeat(30));
        assert_eq!(one(&source, 20).cause, Cause::Breakable);
    }

    #[test]
    fn comment_alone_is_forced() {
        let found = one("fn f() {\n    // aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa\n}\n", 20);
        assert_eq!(found.cause, Cause::Comment);
        let found = overlong("/* aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa\n   bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb */\nfn f() {}\n", 20).unwrap();
        assert_eq!(found.len(), 2);
        assert!(found.iter().all(|row| row.cause == Cause::Comment));
    }

    #[test]
    fn indented_line_inside_a_doc_comment_is_forced() {
        // Šanû's check reads a doc comment's lines with their indent.
        let found = one("/*!\n```\nuse {\n    aaaaaaaaaaaaaaaaaa,\n};\n```\n*/\nfn f() {}\n", 20);
        assert_eq!((found.line, found.cause), (4, Cause::Comment));
        let found = one("/*\n    aaaaaaaaaaaaaaaaaa\n*/\nfn f() {}\n", 20);
        assert_eq!(found.cause, Cause::Breakable);
    }

    #[test]
    fn trailing_comment_is_breakable() {
        let found = one("fn f() {\n    g(); // aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa\n}\n", 20);
        assert_eq!(found.cause, Cause::Breakable);
    }

    #[test]
    fn trailing_comment_that_cannot_move_is_forced() {
        // The last line of a statement over several lines.
        let found = one("fn f() {\n    g(\n        a,\n    ); // aaaaaaaaaaaaaaaaaaaaaaaa\n}\n", 20);
        assert_eq!(found.cause, Cause::Comment);
        // A block comment never moves.
        let found = one("fn f() {\n    g(); /* aaaaaaaaaaaaaaaaaaaaaaaaa */\n}\n", 20);
        assert_eq!(found.cause, Cause::Comment);
        // A doc comment never moves.
        let found = one("struct S {\n    a: u8, /// aaaaaaaaaaaaaaaaaaaaaa\n    b: u8,\n}\n", 20);
        assert_eq!(found.cause, Cause::Comment);
    }

    #[test]
    fn comments_that_trail_code_together_are_forced() {
        let found = one("fn f() {\n    a /* aaaaaaaaaaaaaa */ /* b */\n        .b();\n}\n", 20);
        assert_eq!((found.line, found.cause), (2, Cause::Comment));
        let found = one("fn f() {\n    a /* aaaaaaaaaaaaaa */ // b\n        .b();\n}\n", 20);
        assert_eq!((found.line, found.cause), (2, Cause::Comment));
    }

    #[test]
    fn trailing_comment_in_a_skipped_item_is_forced() {
        let found = one("#[rustfmt::skip]\nfn f() {\n    g(); // aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa\n}\n", 20);
        assert_eq!(found.cause, Cause::Comment);
        let found = one("#![rustfmt::skip]\nfn f() {\n    g(); // aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa\n}\n", 20);
        assert_eq!(found.cause, Cause::Comment);
    }

    #[test]
    fn attribute_path_that_cannot_fit_is_forced() {
        let found = one("#![rustfmt::skip::macros(aaa)]\n", 24);
        assert_eq!(found.cause, Cause::Identifier);
    }

    #[test]
    fn code_that_could_break_is_breakable() {
        let found = one("fn f() {\n    g(a, b, c, d, e, f, g, h, i, j);\n}\n", 20);
        assert_eq!(found.cause, Cause::Breakable);
    }

    #[test]
    fn wide_characters_count_as_columns() {
        let found = one("fn f() {\n    g(\"日本語日本語日本語日本語\");\n}\n", 20);
        assert_eq!(found.cause, Cause::String);
        assert_eq!(found.width, 4 + 2 + 26 + 2);
    }

    #[test]
    fn multi_line_string_continuation_is_forced() {
        let found = one("fn f() {\n    g(\"a\nbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb\");\n}\n", 20);
        assert_eq!((found.line, found.cause), (3, Cause::String));
    }

    #[test]
    fn unreadable_output_is_refused_or_still_audited() {
        // The parser recovers from most errors, so this is audited, not refused.
        assert!(overlong("fn (((\n", 20).is_ok());
    }
}
