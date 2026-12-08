use super::{Problem, Refusal};
use crate::source::{Kind, Source};
use crate::walk::Piece;
use ra_ap_syntax::algo::least_common_ancestor;
use ra_ap_syntax::{
    AstNode, Edition, NodeOrToken, SourceFile, SyntaxKind as K, SyntaxNode, SyntaxToken, WalkEvent,
    ast,
};
use std::collections::{HashMap, HashSet};
use std::ops::Range;

const EDITION: Edition = Edition::Edition2024;

pub(super) fn parse(text: &str) -> Result<SyntaxNode, Refusal> {
    let parsed = SourceFile::parse(text, EDITION);
    if let Some(error) = parsed.errors().first() {
        let start = usize::from(error.range().start());
        return Err(Refusal {
            problem: Problem::Syntax,
            detail: error.to_string(),
            from_line: Some(text[..start].bytes().filter(|byte| *byte == b'\n').count() + 1),
            to_line: None,
        });
    }
    Ok(parsed.syntax_node())
}

fn kind(token: &SyntaxToken) -> Kind {
    match token.kind() {
        K::COMMENT | K::SHEBANG => Kind::Comment,
        K::IDENT | K::LIFETIME_IDENT => Kind::Name,
        K::INT_NUMBER | K::FLOAT_NUMBER => Kind::Number,
        K::STRING | K::BYTE_STRING | K::C_STRING | K::CHAR | K::BYTE => Kind::String,
        K::L_PAREN | K::L_CURLY | K::L_BRACK => Kind::Open,
        K::R_PAREN | K::R_CURLY | K::R_BRACK => Kind::Close,
        K::COMMA => Kind::Comma,
        k if k.is_keyword(EDITION) => Kind::Keyword,
        _ => Kind::Punctuation,
    }
}

pub(super) fn read(text: &str) -> Source {
    let root = SourceFile::parse(text, EDITION).syntax_node();
    let tokens = root.descendants_with_tokens().filter_map(|elem| {
        let token = elem.into_token()?;
        (token.kind() != K::WHITESPACE && !token.text().is_empty())
            .then(|| (token.text_range().into(), kind(&token)))
    });
    let mut source = Source::new(text.to_owned(), tokens.collect());
    super::blocks::of(&mut source, &root);
    source
}

/// Compare the full parser trees, omitting only these specific wrappers and signs.
/// Keep their positions too, so a sign present on both sides gets an origin.
#[derive(Default)]
struct Optional {
    nodes: HashSet<SyntaxNode>,
    signs: HashSet<usize>,
}

impl Optional {
    fn sign(&mut self, token: Option<SyntaxToken>) {
        if let Some(token) = token {
            self.signs.insert(usize::from(token.text_range().start()));
        }
    }

    fn in_tree(root: &SyntaxNode) -> Self {
        let mut allow = Self::default();
        // A local definition or import can give the bare name vec another meaning.
        let shadows_vec = root.descendants().any(|node| {
            matches!(node.kind(), K::MACRO_RULES | K::MACRO_DEF | K::USE)
                && node
                    .descendants_with_tokens()
                    .filter_map(|elem| elem.into_token())
                    .any(|token| {
                        matches!(token.text(), "vec" | "r#vec")
                            || (node.kind() == K::USE && token.text() == "*")
                    })
        });
        for node in root.descendants() {
            match node.kind() {
                K::PAREN_EXPR | K::PAREN_TYPE | K::PAREN_PAT
                    if node.children().count() == 1
                        && node
                            .first_child()
                            .is_some_and(|inner| inner.kind() == node.kind()) =>
                {
                    allow.nodes.insert(node.clone());
                    allow.sign(node.first_token().filter(|t| t.kind() == K::L_PAREN));
                    allow.sign(node.last_token().filter(|t| t.kind() == K::R_PAREN));
                }
                K::EXPR_STMT if final_jump(&node) => {
                    allow.nodes.insert(node.clone());
                    allow.sign(ast::ExprStmt::cast(node).and_then(|s| s.semicolon_token()));
                }
                K::MATCH_ARM => {
                    let arm = ast::MatchArm::cast(node.clone()).unwrap();
                    if let Some((body, list)) = simple_arm_block(&arm) {
                        allow
                            .nodes
                            .extend([body.syntax().clone(), list.syntax().clone()]);
                        allow.sign(list.l_curly_token());
                        allow.sign(list.r_curly_token());
                    }
                    // A comma ends this arm, including when another arm follows.
                    allow.sign(arm.comma_token());
                }
                K::CLOSURE_EXPR => {
                    let closure = ast::ClosureExpr::cast(node.clone()).unwrap();
                    // A return type needs the braces.
                    if closure.ret_type().is_none()
                        && let Some((body, list)) = closure.body().and_then(simple_block)
                        && list.tail_expr().is_some()
                    {
                        allow
                            .nodes
                            .extend([body.syntax().clone(), list.syntax().clone()]);
                        allow.sign(list.l_curly_token());
                        allow.sign(list.r_curly_token());
                    }
                }
                K::TOKEN_TREE => {
                    if vec_list(&node, shadows_vec) {
                        allow.sign(trailing_comma(&node));
                    }
                }
                _ => {
                    // Tuple arity and grouping have different parser node kinds.
                    // On a one-element tuple its comma is mandatory.
                    if let Some(comma) = trailing_comma(&node)
                        && !node
                            .ancestors()
                            .any(|ancestor| ancestor.kind() == K::TOKEN_TREE)
                    {
                        allow.sign(Some(comma));
                    }
                }
            }
        }
        allow
    }
}

fn simple_arm_block(arm: &ast::MatchArm) -> Option<(ast::BlockExpr, ast::StmtList)> {
    simple_block(arm.expr()?)
}

/// A block with no label, modifier or attribute that holds one expression,
/// or one final return, break or continue.
fn simple_block(expr: ast::Expr) -> Option<(ast::BlockExpr, ast::StmtList)> {
    let ast::Expr::BlockExpr(body) = expr else {
        return None;
    };
    let list = body.stmt_list()?;
    let only_expression = list.tail_expr().is_some()
        || list
            .syntax()
            .first_child()
            .is_some_and(|stmt| stmt.kind() == K::EXPR_STMT && final_jump(&stmt));
    let plain_block = body
        .syntax()
        .children_with_tokens()
        .all(|e| e.kind() == K::STMT_LIST || e.kind() == K::WHITESPACE);
    (plain_block && list.syntax().children().count() == 1 && only_expression)
        .then_some((body, list))
}

pub(super) struct ArmLayout {
    pub arrow: Range<usize>,
    pub header: Range<usize>,
    // Opening brace, closing brace, final jump semicolon, arm comma.
    pub signs: [Option<Range<usize>>; 4],
}

pub(super) fn arm_layouts(source: &Source) -> Vec<ArmLayout> {
    let Ok(root) = parse(&source.text) else {
        return vec![];
    };
    root.descendants()
        .filter_map(ast::MatchArm::cast)
        .filter_map(|arm| {
            let arrow: Range<usize> = arm.fat_arrow_token()?.text_range().into();
            let header = usize::from(arm.syntax().text_range().start())..arrow.start;
            let (open, close, semi) = if matches!(arm.expr()?, ast::Expr::BlockExpr(_)) {
                let (_, list) = simple_arm_block(&arm)?;
                let semi = list
                    .syntax()
                    .first_child()
                    .filter(final_jump)
                    .and_then(ast::ExprStmt::cast)
                    .and_then(|stmt| stmt.semicolon_token());
                (list.l_curly_token(), list.r_curly_token(), semi)
            } else {
                (None, None, None)
            };
            let signs = [open, close, semi, arm.comma_token()]
                .map(|token| token.map(|token| Range::from(token.text_range())));
            if signs
                .iter()
                .flatten()
                .any(|range| beside_comment(source, source.token_at(range.start)))
            {
                return None;
            }
            Some(ArmLayout {
                arrow,
                header,
                signs,
            })
        })
        .collect()
}

/// A direct comma before the list's closing delimiter.
fn trailing_comma(node: &SyntaxNode) -> Option<SyntaxToken> {
    let last = node.last_child_or_token()?;
    let mut children = std::iter::successors(Some(last), |e| e.prev_sibling_or_token())
        .filter(|e| e.kind() != K::WHITESPACE);
    let close = children.next()?.into_token()?;
    if !matches!(close.text(), ")" | "]" | "}" | ">") {
        return None;
    }
    let comma = children.next()?.into_token()?;
    (comma.kind() == K::COMMA).then_some(comma)
}

fn final_jump(stmt: &SyntaxNode) -> bool {
    stmt.parent().is_some_and(|n| n.kind() == K::STMT_LIST)
        && stmt.next_sibling().is_none()
        && stmt.children().count() == 1
        && stmt
            .first_child()
            .is_some_and(|n| matches!(n.kind(), K::RETURN_EXPR | K::BREAK_EXPR | K::CONTINUE_EXPR))
}

fn vec_list(tree: &SyntaxNode, shadowed: bool) -> bool {
    let Some(call) = tree.parent().and_then(ast::MacroCall::cast) else {
        return false;
    };
    let Some(path) = call.path() else {
        return false;
    };
    let path = path.syntax().text().to_string();
    if path != "vec" || shadowed {
        return false;
    }
    if !tree.first_token().is_some_and(|t| t.kind() == K::L_BRACK) {
        return false;
    }
    // Parse its input as an array. Only the comma-separated expression form
    // accepts a trailing comma in the standard macro.
    let expr = ast::Expr::parse(&tree.text().to_string(), EDITION);
    expr.errors().is_empty()
        && ast::ArrayExpr::cast(expr.syntax_node())
            .is_some_and(|a| a.semicolon_token().is_none() && a.exprs().next().is_some())
}

#[derive(Debug, PartialEq)]
enum Event {
    Enter(K),
    Leave(K),
    Token { kind: K, joint: bool },
}

struct Entry {
    event: Event,
    token: Option<usize>,
    optional: bool,
}

/// One side of the comparison: its entries, and the parser token behind each token.
struct Side<'a> {
    source: &'a Source,
    root: SyntaxNode,
    entries: Vec<Entry>,
    tokens: Vec<SyntaxToken>,
}

fn entries(root: SyntaxNode, source: &Source) -> Side<'_> {
    let allow = Optional::in_tree(&root);
    let mut result = Vec::new();
    let mut tokens = Vec::new();
    let mut index = 0;
    let mut macro_depth = 0usize;
    for step in root.preorder_with_tokens() {
        match step {
            WalkEvent::Enter(NodeOrToken::Node(n)) => {
                macro_depth += usize::from(n.kind() == K::TOKEN_TREE);
                if !allow.nodes.contains(&n) {
                    result.push(Entry {
                        event: Event::Enter(n.kind()),
                        token: None,
                        optional: false,
                    });
                }
            }
            WalkEvent::Leave(NodeOrToken::Node(n)) => {
                macro_depth -= usize::from(n.kind() == K::TOKEN_TREE);
                if !allow.nodes.contains(&n) {
                    result.push(Entry {
                        event: Event::Leave(n.kind()),
                        token: None,
                        optional: false,
                    });
                }
            }
            WalkEvent::Enter(NodeOrToken::Token(t))
                if t.kind() != K::WHITESPACE && !t.text().is_empty() =>
            {
                let token = &source.tokens[index];
                let punct = |k| matches!(k, Kind::Punctuation | Kind::Comma);
                let joint = macro_depth > 0
                    && (punct(token.kind) || t.kind() == K::LIFETIME_IDENT)
                    && index > 0
                    && punct(source.tokens[index - 1].kind)
                    && token.range.start == source.tokens[index - 1].range.end;
                result.push(Entry {
                    event: Event::Token {
                        kind: t.kind(),
                        joint,
                    },
                    token: Some(index),
                    optional: allow.signs.contains(&token.range.start)
                        && !comment_inside(source, index),
                });
                tokens.push(t);
                index += 1;
            }
            _ => {}
        }
    }
    Side {
        source,
        root,
        entries: result,
        tokens,
    }
}

// A comment stays on the same side of every sign: a sign may come or go only
// when no comment sits on its inner side, after an opener or before anything
// else. Signs present on both sides then keep comments where they were.
fn comment_inside(source: &Source, index: usize) -> bool {
    let inner = if source.tokens[index].kind == Kind::Open {
        Some(index + 1)
    } else {
        index.checked_sub(1)
    };
    inner
        .and_then(|i| source.tokens.get(i))
        .is_some_and(|t| t.kind == Kind::Comment)
}

fn beside_comment(source: &Source, index: usize) -> bool {
    index
        .checked_sub(1)
        .into_iter()
        .chain([index + 1])
        .any(|i| {
            source
                .tokens
                .get(i)
                .is_some_and(|t| t.kind == Kind::Comment)
        })
}

/// A `//` comment that is not a doc comment.
fn plain_line_comment(token: &SyntaxToken) -> bool {
    // Doc comments have token kinds of their own.
    token.kind() == K::COMMENT && token.text().starts_with("//")
}

impl Side<'_> {
    fn line(&self, index: usize) -> usize {
        self.source.line_at(self.source.tokens[index].range.start)
    }

    /// The first token at or after entry `entry`.
    fn token_from(&self, entry: usize) -> Option<usize> {
        self.entries.get(entry..)?.iter().find_map(|e| e.token)
    }

    /// Whether token `index` is a plain `//` comment with no token before it on its line.
    fn own_line_comment(&self, index: usize) -> bool {
        plain_line_comment(&self.tokens[index])
            && index
                .checked_sub(1)
                .is_none_or(|before| self.line(before) < self.line(index))
    }

    /// The node that holds the gap between two tokens, or the file at either end.
    fn gap(&self, before: Option<usize>, after: Option<usize>) -> Option<SyntaxNode> {
        match (before, after) {
            (Some(before), Some(after)) => least_common_ancestor(
                &self.tokens[before].parent()?,
                &self.tokens[after].parent()?,
            ),
            _ => Some(self.root.clone()),
        }
    }

    /// The one edit the check allows beyond `Optional`: a plain `//` comment
    /// that trails code here may sit on the other side on its own line, just
    /// before token `land`. Gives that comment when `land` is on the comment's
    /// line, at least one code token lies between them, the comment's text is
    /// `text`, and the gap before `land` and the gap the comment trails have
    /// the same parent node, so that the tokens it passes are whole children of
    /// that node. Comments are left out when finding the gaps' neighbours.
    fn trailing_comment_before(&self, land: usize, text: &str) -> Option<usize> {
        let line = self.line(land);
        let comment = (land..self.tokens.len())
            .take_while(|&index| self.line(index) == line)
            .last()?;
        if comment == land
            || !plain_line_comment(&self.tokens[comment])
            || self.source.token_text(comment) != text
        {
            return None;
        }
        let code = |index: &usize| self.source.tokens[*index].kind != Kind::Comment;
        let first = (land..comment).find(code)?;
        let last = (land..comment).rfind(code)?;
        let before = (0..land).rfind(code);
        let after = (comment + 1..self.tokens.len()).find(code);
        (self.gap(before, Some(first)) == self.gap(Some(last), after)).then_some(comment)
    }
}

/// A trailing comment moved before the tokens of its line on one side.
enum Moved {
    /// `to` moved it: pair it now and skip it later in `from`.
    InTo { from: usize, to: usize },
    /// `from` moved it: skip it now and pair it later in `to`.
    InFrom { from: usize, to: usize },
}

fn moved(a: &Side, b: &Side, i: usize, j: usize) -> Option<Moved> {
    let comment = |side: &Side, entry: usize| {
        side.entries
            .get(entry)?
            .token
            .filter(|&index| side.own_line_comment(index))
    };
    if let Some(to) = comment(b, j)
        && let Some(land) = a.token_from(i)
        && let Some(from) = a.trailing_comment_before(land, b.source.token_text(to))
    {
        return Some(Moved::InTo { from, to });
    }
    let from = comment(a, i)?;
    let land = b.token_from(j)?;
    let to = b.trailing_comment_before(land, a.source.token_text(from))?;
    Some(Moved::InFrom { from, to })
}

/// Pair each line of a block comment by its exact contents after indentation.
/// The first line starts at the slash. Preserve spaces at the ends of lines.
fn comment_parts(a: &str, b: &str) -> Option<Vec<(Range<usize>, Range<usize>)>> {
    if !a.starts_with("/*") || !b.starts_with("/*") {
        return None;
    }
    fn parts(s: &str) -> Vec<Range<usize>> {
        let mut start = 0;
        s.split_inclusive('\n')
            .enumerate()
            .map(|(i, line)| {
                let end = start + line.len();
                let indent = if i == 0 {
                    0
                } else {
                    line.len() - line.trim_start_matches([' ', '\t']).len()
                };
                let range = start + indent..end;
                start = end;
                range
            })
            .collect()
    }
    let (x, y) = (parts(a), parts(b));
    (x.len() == y.len()).then_some(())?;
    x.into_iter()
        .zip(y)
        .map(|(x, y)| (a[x.clone()] == b[y.clone()]).then_some((x, y)))
        .collect()
}

pub(super) fn map(from: &Source, to: &Source) -> Result<Vec<Piece>, Refusal> {
    let from_side = entries(parse(&from.text)?, from);
    let to_side = entries(
        parse(&to.text).map_err(|e| Refusal {
            to_line: e.from_line,
            from_line: None,
            ..e
        })?,
        to,
    );
    let (a, b) = (&from_side.entries, &to_side.entries);
    let piece = |m: usize, n: usize| Piece {
        from_token: m,
        to_token: n,
        from: from.tokens[m].range.clone(),
        to: to.tokens[n].range.clone(),
    };
    let mut result = vec![];
    // Moved comments already paired in `from`, and those still to pair in `to`.
    let mut paired = HashSet::new();
    let mut to_pair = HashMap::new();
    let (mut i, mut j) = (0, 0);
    while i < a.len() || j < b.len() {
        let (x, y) = (a.get(i), b.get(j));
        if let Some(m) = x.and_then(|e| e.token)
            && paired.remove(&m)
        {
            i += 1;
            continue;
        }
        if let Some(n) = y.and_then(|e| e.token)
            && let Some(m) = to_pair.remove(&n)
        {
            result.push(piece(m, n));
            j += 1;
            continue;
        }
        let ox = x.is_some_and(|e| e.optional);
        let oy = y.is_some_and(|e| e.optional);
        if ox || oy {
            if ox && oy && x.unwrap().event == y.unwrap().event {
                result.push(piece(x.unwrap().token.unwrap(), y.unwrap().token.unwrap()));
            }
            i += usize::from(ox);
            j += usize::from(oy);
            continue;
        }
        let (m, n) = (x.and_then(|e| e.token), y.and_then(|e| e.token));
        let refusal = || {
            let kind = m
                .map(|m| from.tokens[m].kind)
                .or_else(|| n.map(|n| to.tokens[n].kind));
            let problem = match kind {
                Some(Kind::Comment) => Problem::Comment,
                Some(Kind::String) => Problem::String,
                Some(_) => Problem::Code,
                None => Problem::Meaning,
            };
            Refusal {
                problem,
                detail: "Rust syntax or tokens differ".into(),
                from_line: m.map(|m| from.line_at(from.tokens[m].range.start)),
                to_line: n.map(|n| to.line_at(to.tokens[n].range.start)),
            }
        };
        let same = x.map(|e| &e.event) == y.map(|e| &e.event)
            && m.zip(n)
                .is_none_or(|(m, n)| from.token_text(m) == to.token_text(n));
        if !same && let Some(step) = moved(&from_side, &to_side, i, j) {
            match step {
                Moved::InTo { from, to } => {
                    result.push(piece(from, to));
                    paired.insert(from);
                    j += 1;
                }
                Moved::InFrom { from, to } => {
                    to_pair.insert(to, from);
                    i += 1;
                }
            }
            continue;
        }
        if x.map(|e| &e.event) != y.map(|e| &e.event) {
            return Err(refusal());
        }
        if let (Some(m), Some(n)) = (m, n) {
            let (left, right) = (from.token_text(m), to.token_text(n));
            let (p, q) = (&from.tokens[m], &to.tokens[n]);
            if left == right {
                result.push(piece(m, n));
            } else if p.kind == Kind::Comment
                && let Some(parts) = comment_parts(left, right)
            {
                for (x, y) in parts {
                    result.push(Piece {
                        from_token: m,
                        to_token: n,
                        from: p.range.start + x.start..p.range.start + x.end,
                        to: q.range.start + y.start..q.range.start + y.end,
                    });
                }
            } else {
                return Err(refusal());
            }
        }
        i += 1;
        j += 1;
    }
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pieces(from: &str, to: &str) -> Result<Vec<Piece>, Refusal> {
        map(&read(from), &read(to))
    }

    /// Accepted both ways round, since either side may be the one laid out.
    fn accepts(trailing: &str, moved: &str) {
        assert!(pieces(trailing, moved).is_ok(), "refused:\n{moved}");
        assert!(pieces(moved, trailing).is_ok(), "refused back:\n{moved}");
    }

    fn refuses(trailing: &str, moved: &str) {
        assert!(pieces(trailing, moved).is_err(), "accepted:\n{moved}");
        assert!(pieces(moved, trailing).is_err(), "accepted back:\n{moved}");
    }

    const LETS: &str = "fn f() {\n    let x = 1; // one\n    let y = 2;\n}\n";

    #[test]
    fn a_trailing_rust_comment_may_move_above_its_let() {
        accepts(
            LETS,
            "fn f() {\n    // one\n    let x = 1;\n    let y = 2;\n}\n",
        );
    }

    #[test]
    fn a_trailing_rust_comment_may_move_above_its_item() {
        let source = "// lead\nstruct A; // a\n/// Doc.\nfn f() {}\nconst B: u8 = 1; // b\n";
        accepts(
            source,
            "// lead\n// a\nstruct A;\n/// Doc.\nfn f() {}\n// b\nconst B: u8 = 1;\n",
        );
    }

    #[test]
    fn a_trailing_rust_comment_may_move_above_its_match_arm() {
        accepts(
            "fn f(x: u8) -> u8 {\n    match x {\n        0 => 1, // zero\n        _ => 2, // rest\n    }\n}\n",
            "fn f(x: u8) -> u8 {\n    match x {\n        // zero\n        0 => 1,\n        // rest\n        _ => 2,\n    }\n}\n",
        );
    }

    #[test]
    fn a_trailing_rust_comment_may_move_above_its_list_entry() {
        accepts(
            "fn f() {\n    g(\n        a, // first\n        b,\n    );\n}\n",
            "fn f() {\n    g(\n        // first\n        a,\n        b,\n    );\n}\n",
        );
        accepts(
            "struct S {\n    a: u8, // a\n    b: u8,\n}\nenum E {\n    A, // a\n    B,\n}\n",
            "struct S {\n    // a\n    a: u8,\n    b: u8,\n}\nenum E {\n    // a\n    A,\n    B,\n}\n",
        );
        accepts(
            "use a::{b, // b\n    c};\nconst X: [u8; 2] = [1, // one\n    2];\n",
            "use a::{\n    // b\n    b,\n    c,\n};\nconst X: [u8; 2] = [\n    // one\n    1, 2,\n];\n",
        );
    }

    #[test]
    fn a_trailing_rust_comment_may_move_above_a_struct_literal_field() {
        accepts(
            "fn f() {\n    let s = S {\n        x: 1, // one\n        y: 2,\n    };\n}\n",
            "fn f() {\n    let s = S {\n        // one\n        x: 1,\n        y: 2,\n    };\n}\n",
        );
    }

    #[test]
    fn a_trailing_rust_comment_may_stop_inside_its_line() {
        let source = "fn f() {\n    g(\n        a, b, // b\n        c,\n    );\n}\n";
        accepts(
            source,
            "fn f() {\n    g(\n        a,\n        // b\n        b,\n        c,\n    );\n}\n",
        );
        accepts(
            source,
            "fn f() {\n    g(\n        // b\n        a,\n        b,\n        c,\n    );\n}\n",
        );
    }

    #[test]
    fn a_rust_statement_on_one_line_may_break_under_its_moved_comment() {
        accepts(
            "fn f() {\n    let x = g(a, b); // c\n}\n",
            "fn f() {\n    // c\n    let x = g(\n        a,\n        b,\n    );\n}\n",
        );
    }

    #[test]
    fn a_moved_rust_comment_may_not_enter_another_node() {
        let source = "fn f() {\n    let x = g(a, b); // c\n    x = a + b; // d\n}\n";
        refuses(
            source,
            "fn f() {\n    let x = g(\n        // c\n        a,\n        b,\n    );\n    x = a + b; // d\n}\n",
        );
        refuses(
            source,
            "fn f() {\n    let x = g(a, b); // c\n    x = a\n        // d\n        + b;\n}\n",
        );
    }

    #[test]
    fn a_moved_rust_comment_may_not_pass_an_earlier_line() {
        refuses(
            "fn f() {\n    let x = 1;\n    let y = 2; // two\n}\n",
            "fn f() {\n    // two\n    let x = 1;\n    let y = 2;\n}\n",
        );
        // The last line of a statement on several lines.
        let source = "fn f() {\n    let x = g(\n        a,\n    ); // c\n}\n";
        refuses(
            source,
            "fn f() {\n    // c\n    let x = g(\n        a,\n    );\n}\n",
        );
        // Before the closing bracket would put it inside the arguments.
        refuses(
            source,
            "fn f() {\n    let x = g(\n        a,\n        // c\n    );\n}\n",
        );
    }

    #[test]
    fn a_moved_rust_comment_may_not_go_below_its_line() {
        refuses(LETS, "fn f() {\n    let x = 1;\n    let y = 2; // one\n}\n");
        refuses(
            LETS,
            "fn f() {\n    let x = 1;\n    let y = 2;\n    // one\n}\n",
        );
    }

    #[test]
    fn a_moved_rust_comment_keeps_its_text() {
        refuses(
            LETS,
            "fn f() {\n    // One\n    let x = 1;\n    let y = 2;\n}\n",
        );
        refuses(
            LETS,
            "fn f() {\n    // one \n    let x = 1;\n    let y = 2;\n}\n",
        );
    }

    #[test]
    fn a_moved_rust_comment_goes_on_a_line_of_its_own() {
        refuses(
            "fn f() {\n    g(a, b, // c\n        d);\n}\n",
            "fn f() {\n    g(a, // c\n        b, d);\n}\n",
        );
    }

    #[test]
    fn a_rust_block_comment_may_not_move() {
        refuses(
            "fn f() {\n    let x = 1; /* one */\n    let y = 2;\n}\n",
            "fn f() {\n    /* one */\n    let x = 1;\n    let y = 2;\n}\n",
        );
    }

    #[test]
    fn a_rust_doc_comment_may_not_move() {
        refuses(
            "struct S {\n    a: u8, /// b\n    b: u8,\n}\n",
            "struct S {\n    /// b\n    a: u8,\n    b: u8,\n}\n",
        );
    }

    #[test]
    fn a_moved_rust_comment_keeps_its_positions() {
        let moved = "fn f() {\n    // one\n    let x = 1;\n    let y = 2;\n}\n";
        for (from, to) in [(LETS, moved), (moved, LETS)] {
            let (a, b) = (read(from), read(to));
            let pieces = map(&a, &b).unwrap();
            assert_eq!(pieces.len(), a.tokens.len());
            assert_eq!(pieces.len(), b.tokens.len());
            for (n, piece) in pieces.iter().enumerate() {
                assert_eq!(piece.to_token, n, "in the order of `to`");
                assert_eq!(piece.from, a.tokens[piece.from_token].range);
                assert_eq!(piece.to, b.tokens[n].range);
                assert_eq!(a.token_text(piece.from_token), b.token_text(n));
            }
            let comment = |s: &Source| s.tokens.iter().position(|t| t.kind == Kind::Comment);
            let piece = &pieces[comment(&b).unwrap()];
            assert_eq!(piece.from_token, comment(&a).unwrap());
        }
    }
}
