//! C# statements and blocks.
//!
//! Each rule follows the CSharpier printer named in its comment, under
//! `Src/CSharpier.Core/CSharp/SyntaxPrinter/` at 1.4.2. [`doc`] is the entry
//! point, and [`as_written_fallback`] the path for every node no rule claims.
//!
//! CSharpier's `ExtraNewLines` (a blank line before a statement where the
//! author left one) is the framework's in a list of statements: the block
//! and switch section rules ask [`crate::shared::lines`] for it, leaving out
//! the statements whose printer does not call it. Where a statement follows
//! another part of its parent instead, the rule writes it with
//! [`extra_new_lines`].

use ruff_formatter::prelude::*;
use ruff_formatter::{FormatResult, write};
use tree_sitter::Node;

use super::declarations::{is_parenthesized_lambda, modifiers};
use super::parts::{blank_before, items, leading, token_of, token_with, trailing};
use crate::comments::{Comments, dangling_comments, trailing_comments};
use crate::doc::{
    self, Doc, child, concat, group, group_with_id, hard_line, if_break, indent, indent_if, join, leaf, line,
    soft_line,
};
use crate::shared::{braced, braced_lines, lines, list_items, separated};
use crate::source::{as_written, as_written_range};
use crate::{Formatter, node, tree};

pub fn doc<'a>(node: Node<'a>, f: &mut Formatter<'_, '_, 'a>) -> Option<Doc<'a>> {
    let doc = match node.kind() {
        "global_statement" => child(*parts(node, f).first()?),
        "block" => block(node, f),
        "if_statement" => if_statement(node, f),
        "for_statement" => for_statement(node, f),
        "foreach_statement" => foreach_statement(node, f),
        "while_statement" => while_statement(node, f),
        "do_statement" => do_statement(node),
        "switch_statement" => switch_statement(node, f),
        "switch_body" => switch_body(node, f),
        "switch_section" => switch_section(node, f),
        "when_clause" => when_clause(node, f),
        "try_statement" => try_statement(node, f),
        "catch_clause" => catch_clause(node),
        "catch_declaration" => catch_declaration(node),
        "catch_filter_clause" => catch_filter(node, f),
        "finally_clause" | "unsafe_statement" | "checked_statement" => keyword_block(node, f),
        "using_statement" => using_statement(node, f),
        "lock_statement" => lock_statement(node, f),
        "fixed_statement" => fixed_statement(node, f),
        "return_statement" => return_statement(node, f),
        "throw_statement" | "yield_statement" | "goto_statement" | "break_statement"
        | "continue_statement" => jump_statement(node, f),
        "labeled_statement" => labeled_statement(node, f),
        "local_declaration_statement" => local_declaration(node),
        "expression_statement" => expression_statement(node, f),
        "empty_statement" => token_with(node, ";", Doc::Null),
        "tuple_pattern" => tuple_pattern(node, f),
        _ => return None,
    };
    Some(doc)
}

fn comments<'a>(f: &Formatter<'_, '_, 'a>) -> Comments<'a> {
    f.context().comments().clone()
}

/// The named children of NODE that are not comments, in order.
fn parts<'a>(node: Node<'a>, f: &Formatter<'_, '_, 'a>) -> Vec<Node<'a>> {
    items(node, &comments(f))
}

/// CSharpier's `ExtraNewLines`, for a statement that follows another part
/// of its parent rather than a statement in a list: a hard line, so a blank
/// line, where the author left one before it.
fn extra_new_lines<'a>(statement: Node<'a>, f: &Formatter<'_, '_, 'a>) -> Doc<'a> {
    if calls_extra_new_lines(statement)
        && blank_before(statement, &comments(f), f.context().source())
    {
        hard_line()
    } else {
        Doc::Null
    }
}

/// Whether CSharpier's printer for STATEMENT starts with `ExtraNewLines`.
/// The printers for `checked` and empty statements do not, so a blank line
/// before them goes.
fn calls_extra_new_lines(statement: Node<'_>) -> bool {
    !matches!(statement.kind(), "checked_statement" | "empty_statement")
}

/// The blank lines of a list of statements: where the author left one,
/// unless the statement after it drops it.
fn statement_blank_line(_before: Node<'_>, statement: Node<'_>, left: bool) -> bool {
    left && calls_extra_new_lines(statement)
}

/// `OptionalBraces`: a block as itself, any other statement on the next
/// line and indented.
fn optional_braces(statement: Option<Node<'_>>) -> Doc<'_> {
    match statement {
        Some(block) if block.kind() == "block" => child(block),
        Some(statement) => indent(vec![hard_line(), child(statement)]),
        None => Doc::Null,
    }
}

/// `( condition )` as `while`, `switch` and `do` print it: the condition
/// moves to its own line, indented, when it does not fit.
fn parenthesized<'a>(node: Node<'a>, inside: Doc<'a>) -> Doc<'a> {
    concat(vec![
        token_with(node, "(", Doc::Null),
        group(vec![indent(vec![soft_line(), inside]), soft_line()]),
        token_with(node, ")", Doc::Null),
    ])
}

// ------------------------------------------------------------ blocks

/// `Block`. A method's empty body is ` { }`. Otherwise the braces go on
/// lines of their own, after a line break that the group keeps flat only
/// for an empty block (`if (x) { }`), or for an accessor's one statement
/// (`get { return value; }`). A block in a block, a top-level block and a
/// parenthesized lambda's body start where they are.
fn block<'a>(node: Node<'a>, f: &mut Formatter<'_, '_, 'a>) -> Doc<'a> {
    let comments = comments(f);
    let statements = items(node, &comments);
    let parent = node.parent();
    let parent_kind = parent.map_or("", |parent| parent.kind());
    let has_comments = comments.has_dangling(node);
    if statements.is_empty() && !has_comments && parent_kind == "method_declaration" {
        return concat(vec![" ".into(), "{".into(), " ".into(), "}".into()]);
    }
    let starts_where_it_is = matches!(parent_kind, "block" | "global_statement")
        || parent.is_some_and(is_parenthesized_lambda);
    let before = if starts_where_it_is {
        Doc::Null
    } else if matches!(parent_kind, "if_statement" | "foreach_statement")
        && node.prev_sibling().and_then(|n| comments.find(n))
            .is_some_and(|c| matches!(c.owner.kind(), ")" | "else"))
    {
        hard_line()
    } else {
        line()
    };
    if statements.is_empty() && !has_comments {
        return group(vec![before, "{".into(), " ".into(), "}".into()]);
    }
    if parent_kind == "accessor_declaration" && statements.len() == 1 && !has_comments {
        return group(vec![
            before,
            "{".into(),
            indent(vec![line(), child(statements[0])]),
            line(),
            "}".into(),
        ]);
    }
    group(vec![
        before,
        doc::format(move |f| {
            write!(
                f,
                [braced(
                    node,
                    lines(&statements).blank_lines(&statement_blank_line)
                )]
            )
        }),
    ])
}

/// `FinallyClause`, `UnsafeStatement` and `CheckedStatement`: a keyword and
/// its block.
fn keyword_block<'a>(node: Node<'a>, f: &Formatter<'_, '_, 'a>) -> Doc<'a> {
    let keyword = tree::children(node).into_iter().find(|child| !child.is_named());
    concat(vec![
        keyword.map_or(Doc::Null, leaf),
        concat(parts(node, f).into_iter().map(child).collect()),
    ])
}

// ------------------------------------------------------------ if and loops

fn closing_paren_with_comment(node: Node<'_>) -> Doc<'_> {
    token_of(node, ")").map_or(Doc::Null, |close| concat(vec![leaf(close), trailing(close)]))
}

/// `IfStatement` and `ElseClause`. An `else if` keeps the `if` on the line
/// of the `else`.
fn if_statement<'a>(node: Node<'a>, f: &Formatter<'_, '_, 'a>) -> Doc<'a> {
    let mut docs = vec![
        token_with(node, "if", " ".into()),
        group(vec![
            token_with(node, "(", Doc::Null),
            indent(vec![
                if_break(soft_line(), Doc::Null, None),
                doc::child_or_null(tree::field(node, "condition")),
            ]),
            if_break(soft_line(), Doc::Null, None),
        ]),
        closing_paren_with_comment(node),
        optional_braces(tree::field(node, "consequence")),
    ];
    if let Some(alternative) = tree::field(node, "alternative")
        && let Some(keyword) = token_of(node, "else")
    {
        docs.push(hard_line());
        docs.push(leading(keyword));
        docs.push(leaf(keyword));
        docs.push(trailing(keyword));
        if alternative.kind() == "if_statement" {
            docs.push(if f.context().comments().trailing(keyword).next().is_some() {
                hard_line()
            } else {
                " ".into()
            });
            docs.push(child(alternative));
        } else {
            docs.push(optional_braces(Some(alternative)));
        }
    }
    concat(docs)
}

/// The body of a loop: a loop of the same kind starts on the next line, not
/// indented (`for (..)` then `for (..)`), and anything else as
/// [`optional_braces`].
fn loop_body<'a>(node: Node<'a>, f: &Formatter<'_, '_, 'a>) -> Doc<'a> {
    match tree::field(node, "body") {
        Some(body) if body.kind() == node.kind() => {
            group(vec![hard_line(), extra_new_lines(body, f), child(body)])
        }
        body => optional_braces(body),
    }
}

/// `ForStatement`.
fn for_statement<'a>(node: Node<'a>, f: &Formatter<'_, '_, 'a>) -> Doc<'a> {
    let comments = comments(f);
    let named = |field: &str| -> Vec<Node<'a>> {
        tree::fields(node, field)
            .into_iter()
            .filter(|part| part.is_named() && !comments.is_comment(*part))
            .collect()
    };
    let initializers = separated(named("initializer").into_iter().map(child).collect(), " ".into(), false);
    let updates = separated(named("update").into_iter().map(child).collect(), line(), false);
    let semicolons: Vec<Node<'a>> = tree::children(node)
        .into_iter()
        .filter(|child| !child.is_named() && child.kind() == ";")
        .collect();
    let semicolon = |index: usize| semicolons.get(index).map_or(Doc::Null, |token| leaf(*token));
    let condition = match tree::field(node, "condition") {
        Some(condition) => concat(vec![line(), child(condition)]),
        None => line(),
    };
    concat(vec![
        group(vec![
            token_with(node, "for", " ".into()),
            token_with(node, "(", Doc::Null),
            group(vec![
                indent(vec![
                    soft_line(),
                    group(vec![initializers, semicolon(0)]),
                    condition,
                    semicolon(1),
                    line(),
                    group(indent(updates)),
                ]),
                soft_line(),
            ]),
            token_with(node, ")", Doc::Null),
        ]),
        loop_body(node, f),
    ])
}

/// `CommonForEachStatement`, with a type and a name or a deconstruction:
/// `foreach (var (a, b) in pairs)`.
fn foreach_statement<'a>(node: Node<'a>, f: &Formatter<'_, '_, 'a>) -> Doc<'a> {
    let variable = match tree::field(node, "type") {
        Some(type_) => concat(vec![
            child(type_),
            " ".into(),
            doc::child_or_null(tree::field(node, "left")),
        ]),
        None => doc::child_or_null(tree::field(node, "left")),
    };
    concat(vec![
        group(vec![
            token_with(node, "await", " ".into()),
            token_with(node, "foreach", " ".into()),
            token_with(node, "(", Doc::Null),
            group(vec![
                indent(vec![
                    soft_line(),
                    variable,
                    " ".into(),
                    token_with(node, "in", " ".into()),
                    doc::child_or_null(tree::field(node, "right")),
                ]),
                soft_line(),
            ]),
            closing_paren_with_comment(node),
        ]),
        loop_body(node, f),
    ])
}

/// `ParenthesizedVariableDesignation`: the `(a, b)` of a deconstruction.
fn tuple_pattern<'a>(node: Node<'a>, f: &Formatter<'_, '_, 'a>) -> Doc<'a> {
    let (variables, _) = list_items(node, &comments(f));
    let variables = variables
        .into_iter()
        .map(|parts| concat(parts.into_iter().map(super::parts::part).collect()))
        .collect();
    group(vec![
        token_with(node, "(", Doc::Null),
        indent(vec![soft_line(), separated(variables, line(), false)]),
        soft_line(),
        token_with(node, ")", Doc::Null),
    ])
}

/// `WhileStatement`.
fn while_statement<'a>(node: Node<'a>, f: &Formatter<'_, '_, 'a>) -> Doc<'a> {
    concat(vec![
        group(vec![
            token_with(node, "while", " ".into()),
            parenthesized(node, doc::child_or_null(tree::field(node, "condition"))),
        ]),
        loop_body(node, f),
    ])
}

/// `DoStatement`: `do { .. } while (x);`, or a statement that is not a
/// block after `do ` with the `while` on the next line.
fn do_statement(node: Node<'_>) -> Doc<'_> {
    let body = tree::field(node, "body");
    let is_block = body.is_some_and(|body| body.kind() == "block");
    concat(vec![
        token_with(node, "do", if is_block { Doc::Null } else { " ".into() }),
        doc::child_or_null(body),
        if is_block { " ".into() } else { hard_line() },
        token_with(node, "while", " ".into()),
        parenthesized(node, doc::child_or_null(tree::field(node, "condition"))),
        token_with(node, ";", Doc::Null),
    ])
}

// ------------------------------------------------------------ switch

/// `SwitchStatement`. Tree-sitter keeps the sections in a `switch_body`,
/// whose rule writes the braces.
fn switch_statement<'a>(node: Node<'a>, f: &mut Formatter<'_, '_, 'a>) -> Doc<'a> {
    let body = tree::field(node, "body");
    let empty = body.is_none_or(|body| tree::named(body).is_empty());
    let value = doc::child_or_null(tree::field(node, "value"));
    if token_of(node, "(").is_some() || empty {
        return group(vec![
            token_with(node, "switch", " ".into()),
            parenthesized(node, value),
            if empty { " ".into() } else { line() },
            doc::child_or_null(body),
        ]);
    }
    // A tuple, `switch (a, b)`, brings its own parentheses, and Roslyn sees
    // none of the statement's. CSharpier then prints a line break where the
    // `(` would go when the tuple does not fit, and its line before the `{`
    // leaves a blank line after the tuple.
    let id = f.group_id("switch tuple");
    group(vec![
        token_with(node, "switch", Doc::Null),
        group_with_id(
            id,
            vec![if_break(Doc::Null, Doc::Token(" "), None), indent(vec![soft_line(), value]), soft_line()],
        ),
        if_break(vec![hard_line(), hard_line()], line(), Some(id)),
        doc::child_or_null(body),
    ])
}

/// The braces and sections of a `switch` statement: `{ }` when empty, else
/// one section after another, indented.
fn switch_body<'a>(node: Node<'a>, f: &Formatter<'_, '_, 'a>) -> Doc<'a> {
    let comments = comments(f);
    let sections = items(node, &comments);
    if sections.is_empty() && !comments.has_dangling(node) {
        return concat(vec!["{".into(), " ".into(), "}".into()]);
    }
    doc::format(move |f| write!(f, [braced_lines(node, &sections)]))
}

/// `SwitchSection`: its labels one to a line, then its statements, indented,
/// or its one block on the line after the labels. Tree-sitter gives a label
/// with no statements a section of its own; it prints the same.
fn switch_section<'a>(node: Node<'a>, f: &Formatter<'_, '_, 'a>) -> Doc<'a> {
    let comments = comments(f);
    let children: Vec<Node<'a>> = tree::children(node)
        .into_iter()
        .filter(|child| !comments.is_comment(*child))
        .collect();
    let mut labels = Vec::new();
    let mut statements = Vec::new();
    let mut index = 0;
    while index < children.len() {
        let keyword = children[index];
        if !keyword.is_named() && matches!(keyword.kind(), "case" | "default") {
            let end = children[index..]
                .iter()
                .position(|child| !child.is_named() && child.kind() == ":")
                .map_or(children.len() - 1, |at| index + at);
            labels.push(switch_label(&children[index..=end]));
            index = end + 1;
        } else {
            if keyword.is_named() {
                statements.push(keyword);
            }
            index += 1;
        }
    }
    let labels = join(hard_line(), labels);
    match statements.as_slice() {
        [] => labels,
        [block] if block.kind() == "block" => concat(vec![labels, child(*block)]),
        [first, ..] => {
            let first = *first;
            // The section's statements keep a blank line after the label,
            // as CSharpier does not drop it here.
            let blank = extra_new_lines(first, f);
            concat(vec![
                labels,
                indent(vec![
                    if first.kind() == "block" { Doc::Null } else { hard_line() },
                    blank,
                    doc::format(move |f| {
                        write!(f, [lines(&statements).blank_lines(&statement_blank_line)])
                    }),
                ]),
            ])
        }
    }
}

/// `CaseSwitchLabel`, `CasePatternSwitchLabel` or `DefaultSwitchLabel`,
/// from the label's parts: `case`, the value or pattern, a `when` clause
/// and `:`, or `default` and `:`.
fn switch_label<'a>(label: &[Node<'a>]) -> Doc<'a> {
    let keyword = leaf(label[0]);
    let colon = label
        .iter()
        .rev()
        .find(|child| !child.is_named() && child.kind() == ":")
        .map_or(Doc::Null, |colon| leaf(*colon));
    if label[0].kind() == "default" {
        return concat(vec![keyword, colon]);
    }
    let value = label[1..].iter().find(|part| part.is_named() && part.kind() != "when_clause");
    let when = label.iter().find(|part| part.kind() == "when_clause");
    match when {
        None => concat(vec![
            keyword,
            " ".into(),
            group(value.map_or(Doc::Null, |value| child(*value))),
            colon,
        ]),
        Some(when) => group(vec![
            keyword,
            " ".into(),
            value.map_or(Doc::Null, |value| child(*value)),
            child(*when),
            colon,
        ]),
    }
}

/// `WhenClause`: ` when condition`, which moves to the next line, indented,
/// when the label does not fit. After the discard pattern of a switch
/// expression arm it stays on the line.
fn when_clause<'a>(node: Node<'a>, f: &Formatter<'_, '_, 'a>) -> Doc<'a> {
    let after_discard = node.parent().is_some_and(|arm| {
        arm.kind() == "switch_expression_arm"
            && items(arm, &comments(f))
                .first()
                .is_some_and(|pattern| pattern.kind() == "discard")
    });
    group(indent(vec![
        if after_discard { " ".into() } else { line() },
        token_with(node, "when", " ".into()),
        concat(parts(node, f).into_iter().map(child).collect()),
    ]))
}

// ------------------------------------------------------------ try

/// `TryStatement`: the block, then each `catch` and the `finally` on lines
/// of their own.
fn try_statement<'a>(node: Node<'a>, f: &Formatter<'_, '_, 'a>) -> Doc<'a> {
    let clauses: Vec<Node<'a>> = parts(node, f)
        .into_iter()
        .filter(|part| matches!(part.kind(), "catch_clause" | "finally_clause"))
        .collect();
    let mut docs = vec![
        token_with(node, "try", Doc::Null),
        doc::child_or_null(tree::field(node, "body")),
    ];
    for clause in clauses {
        docs.push(hard_line());
        docs.push(child(clause));
    }
    concat(docs)
}

/// `CatchClause`: `catch (Exception e) when (filter)`, the filter moving to
/// the next line when it does not fit.
fn catch_clause(node: Node<'_>) -> Doc<'_> {
    let declaration = tree::of_kind(node, "catch_declaration");
    let filter = tree::of_kind(node, "catch_filter_clause");
    concat(vec![
        token_with(node, "catch", Doc::Null),
        group(vec![
            declaration.map_or(Doc::Null, |declaration| concat(vec![" ".into(), child(declaration)])),
            filter.map_or(Doc::Null, |filter| indent(vec![line(), child(filter)])),
        ]),
        doc::child_or_null(tree::field(node, "body")),
    ])
}

/// The `(Exception e)` of a catch clause.
fn catch_declaration(node: Node<'_>) -> Doc<'_> {
    let name = tree::field(node, "name");
    concat(vec![
        token_with(node, "(", Doc::Null),
        doc::child_or_null(tree::field(node, "type")),
        name.map_or(Doc::Null, |name| concat(vec![" ".into(), child(name)])),
        token_with(node, ")", Doc::Null),
    ])
}

/// The `when (filter)` of a catch clause.
fn catch_filter<'a>(node: Node<'a>, f: &Formatter<'_, '_, 'a>) -> Doc<'a> {
    concat(vec![
        token_with(node, "when", " ".into()),
        token_with(node, "(", Doc::Null),
        group(vec![
            indent(concat(parts(node, f).into_iter().map(child).collect())),
            soft_line(),
        ]),
        token_with(node, ")", Doc::Null),
    ])
}

// ------------------------------------------------------------ using, lock, fixed

/// The parts of NODE before its body, and its body: the statement that
/// ends it.
fn head_and_body<'a>(node: Node<'a>, f: &Formatter<'_, '_, 'a>) -> (Vec<Node<'a>>, Option<Node<'a>>) {
    let mut parts = parts(node, f);
    let body = tree::field(node, "body").or_else(|| parts.last().copied());
    parts.retain(|part| Some(*part) != body);
    (parts, body)
}

/// `UsingStatement`. A `using` statement as the body starts on the next
/// line, not indented, so a stack of them lines up.
fn using_statement<'a>(node: Node<'a>, f: &Formatter<'_, '_, 'a>) -> Doc<'a> {
    let (head, body) = head_and_body(node, f);
    let body_doc = match body {
        Some(body) if body.kind() == "using_statement" => {
            concat(vec![hard_line(), extra_new_lines(body, f), child(body)])
        }
        Some(body) if body.kind() == "block" => child(body),
        Some(body) => indent(vec![hard_line(), extra_new_lines(body, f), child(body)]),
        None => Doc::Null,
    };
    concat(vec![
        group(vec![
            token_with(node, "await", " ".into()),
            token_with(node, "using", " ".into()),
            parenthesized(node, concat(head.into_iter().map(child).collect())),
            if_break(Doc::Null, soft_line(), None),
        ]),
        body_doc,
    ])
}

/// `LockStatement`.
fn lock_statement<'a>(node: Node<'a>, f: &Formatter<'_, '_, 'a>) -> Doc<'a> {
    let (head, body) = head_and_body(node, f);
    let body_doc = match body {
        Some(body) if body.kind() == "block" => child(body),
        Some(body) => indent(vec![hard_line(), extra_new_lines(body, f), child(body)]),
        None => Doc::Null,
    };
    concat(vec![
        token_with(node, "lock", " ".into()),
        token_with(node, "(", Doc::Null),
        concat(head.into_iter().map(child).collect()),
        token_with(node, ")", Doc::Null),
        body_doc,
    ])
}

/// `FixedStatement`. A `fixed` statement as the body starts on the next
/// line, not indented.
fn fixed_statement<'a>(node: Node<'a>, f: &Formatter<'_, '_, 'a>) -> Doc<'a> {
    let (head, body) = head_and_body(node, f);
    let body_doc = match body {
        Some(body) if body.kind() == "block" => child(body),
        Some(body) => indent_if(
            body.kind() != "fixed_statement",
            concat(vec![hard_line(), extra_new_lines(body, f), child(body)]),
        ),
        None => Doc::Null,
    };
    concat(vec![
        group(vec![
            token_with(node, "fixed", " ".into()),
            parenthesized(node, concat(head.into_iter().map(child).collect())),
            if_break(Doc::Null, soft_line(), None),
        ]),
        body_doc,
    ])
}

// ------------------------------------------------------------ simple statements

/// `ReturnStatement`. A binary or query value is indented when it breaks,
/// except `a ?? b` with a left side that is not binary.
fn return_statement<'a>(node: Node<'a>, f: &Formatter<'_, '_, 'a>) -> Doc<'a> {
    let comments = comments(f);
    let value = super::parts::after_token(node, "return", &comments).filter(|n| n.kind() != ";");
    let value_doc = value.map_or(Doc::Null, |value| {
        let leading = comments.leading(value).next().is_some_and(|c| c.lines_before > 0);
        if leading {
            return indent(vec![hard_line(), child(value)]);
        }
        let conditional_space = super::expressions::break_after_return(value, &comments);
        let binary = super::expressions::is_binary(value) || value.kind() == "query_expression";
        concat(vec![
            if conditional_space || value.kind() == "collection_expression" { Doc::Null } else { " ".into() },
            indent_if(binary && !super::expressions::simple_coalesce(value), super::parts::part(value))
        ])
    });
    group(vec![
        token_with(node, "return", Doc::Null),
        value_doc,
        token_with(node, ";", Doc::Null),
    ])
}

/// `ThrowStatement`, `YieldStatement`, `GotoStatement`, `BreakStatement` and
/// `ContinueStatement`: keywords with a space between, then the value after
/// a space, then `;`.
fn jump_statement<'a>(node: Node<'a>, f: &Formatter<'_, '_, 'a>) -> Doc<'a> {
    let comments = comments(f);
    let mut docs = Vec::new();
    for part in tree::children(node) {
        if comments.is_comment(part) {
            continue;
        }
        if part.kind() == ";" && !part.is_named() {
            docs.push(leaf(part));
            continue;
        }
        if !docs.is_empty() {
            docs.push(" ".into());
        }
        docs.push(if part.is_named() { child(part) } else { leaf(part) });
    }
    concat(docs)
}

/// `LabeledStatement`: `label:`, then the statement on the next line, not
/// indented, or a block.
fn labeled_statement<'a>(node: Node<'a>, f: &Formatter<'_, '_, 'a>) -> Doc<'a> {
    let parts = parts(node, f);
    let label = parts.first().copied();
    let statement = parts.get(1).copied();
    concat(vec![
        label.map_or(Doc::Null, child),
        token_with(node, ":", Doc::Null),
        match statement {
            Some(block) if block.kind() == "block" => child(block),
            Some(statement) => concat(vec![hard_line(), extra_new_lines(statement, f), child(statement)]),
            None => Doc::Null,
        },
    ])
}

/// `LocalDeclarationStatement`: `await using`, `using`, the modifiers as
/// written, the declaration and `;`.
fn local_declaration(node: Node<'_>) -> Doc<'_> {
    concat(vec![
        token_with(node, "await", " ".into()),
        token_with(node, "using", " ".into()),
        modifiers(node),
        doc::child_or_null(tree::of_kind(node, "variable_declaration")),
        token_with(node, ";", Doc::Null),
    ])
}

/// `ExpressionStatement`.
fn expression_statement<'a>(node: Node<'a>, f: &Formatter<'_, '_, 'a>) -> Doc<'a> {
    // A line comment between the expression and its semicolon keeps its
    // indent within the chain.
    if token_of(node, ";")
        .and_then(|semicolon| semicolon.prev_sibling())
        .is_some_and(|c| c.kind() == "comment" && c.start_position().row > node.start_position().row)
    {
        return doc::format(move |f| write!(f, [as_written(node)]));
    }
    group(vec![
        concat(parts(node, f).into_iter().map(child).collect()),
        token_with(node, ";", Doc::Null),
    ])
}

// ------------------------------------------------------------ the stub path

/// The stub path for a node no rule claims: a braced body goes through
/// its rule, and other syntax keeps its source layout.
pub fn as_written_fallback<'a>(node_: Node<'a>, f: &mut Formatter<'_, '_, 'a>) -> FormatResult<()> {
    match braced_body(node_) {
        Some(body) => with_body(node_, body, f),
        None => write!(f, [as_written(node_)]),
    }
}

/// The node's body, when it is a block or member list that ends the node,
/// give or take a `;`.
fn braced_body(node_: Node<'_>) -> Option<Node<'_>> {
    let body = tree::field(node_, "body")?;
    let braced = matches!(body.kind(), "block" | "declaration_list");
    let last = body
        .next_sibling()
        .is_none_or(|next| next.kind() == ";" && next.next_sibling().is_none());
    (braced && last).then_some(body)
}

/// A node's head as written, then its body, then a `;` after it if there is
/// one. Comments between the head and the body trail the head's last part or
/// lead the body.
fn with_body<'a>(
    node_: Node<'a>,
    body: Node<'a>,
    f: &mut Formatter<'_, '_, 'a>,
) -> FormatResult<()> {
    let comments = f.context().comments().clone();
    let head: Vec<Node<'a>> = tree::children(node_)
        .into_iter()
        .take_while(|&child| child != body)
        .filter(|&child| !comments.is_comment(child))
        .collect();
    let head_end = head
        .last()
        .map_or(node_.start_byte(), |last| last.end_byte());
    write!(f, [as_written_range(node_, node_.start_byte()..head_end)])?;
    match head.iter().rev().find(|child| child.is_named()) {
        Some(&last) => write!(f, [trailing_comments(last).after(head_end)])?,
        None => write!(f, [dangling_comments(node_)])?,
    }
    write!(f, [hard_line_break(), node(body)])?;
    if let Some(semicolon) = body.next_sibling() {
        write!(f, [crate::source::token(semicolon)])?;
    }
    Ok(())
}
