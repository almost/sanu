//! Operators, after rustfmt's `pairs.rs` and the operator parts of
//! `expr.rs`.
//!
//! - A run of one binary operator (`a || b || c`) stays on one line when it
//!   fits, else breaks before every operator of the run, the operands after
//!   the first indented one level. An operand with another operator lays
//!   itself out the same way.
//! - An assignment puts its value after the `=`, or on the next line,
//!   indented, as `let` does (rustfmt's `rewrite_assign_rhs`).
//! - `as` goes on the next line, indented, when the type does not fit after
//!   the value; so does the length of `[x; n]` after its `;`.
//! - Ranges, unary and reference expressions, indexing and parentheses stay
//!   on one line, their parts breaking inside.

use crate::rust::RustKind;
use ruff_formatter::Buffer;
use tree_sitter::Node;

use super::super::parts::spaced;
use super::super::statements::rhs_on_next_line;
use super::{memo, width};
use crate::doc::{self, Doc, child, concat, group, indent, line};
use crate::{Formatter, tree};

/// `a op b op c`: see the module comment.
pub fn binary<'a>(node: Node<'a>, f: &mut Formatter<'_, '_, 'a>) -> Option<Doc<'a>> {
    let operator = tree::field(node, "operator")?;
    // Tree-sitter reads `a..*b` as `(a..) * b`; Rust reads a range to `*b`,
    // which keeps its operator against its operand.
    if let Some(left) = tree::field(node, "left")
        && left.rust_kind() == "range_expression"
        && crate::rust::parts::children(left).last().is_some_and(|last| !last.is_named())
    {
        let right = tree::field(node, "right")?;
        return Some(concat(vec![child(left), crate::rust::parts::part(operator), child(right)]));
    }
    let text = f.context().text(operator);
    let comments = f.context().comments().clone();
    let mut operands = Vec::new();
    let mut operators = Vec::new();
    flatten(node, text, f, &comments, &mut operands, &mut operators)?;
    // A pair whose right side is a block keeps the block's `{` on the
    // operator's line (rustfmt's `rewrite_pair`, as the block's first line
    // ends with `{`).
    if let [left, right] = operands.as_slice()
        && matches!(right.rust_kind(), "block" | "unsafe_block" | "async_block" | "const_block")
    {
        return Some(group(vec![
            child(*left),
            " ".into(),
            crate::rust::parts::part(operators[0]),
            " ".into(),
            child(*right),
        ]));
    }
    // An operand that breaks may leave only a closing bracket on its last
    // line; the next operator and operand then join that line, at the
    // run's own indent (rustfmt's orphan rule).
    if !operands[..operands.len() - 1].iter().any(|operand| closes_when_broken(*operand, f)) {
        let (first, rest) = operands.split_first()?;
        let mut tail = Vec::with_capacity(rest.len() * 4);
        for (operand, operator) in rest.iter().zip(&operators) {
            let operand = match marked(*operand) {
                Some(id) => doc::group_with_id(id, child(*operand)),
                None => child(*operand),
            };
            tail.extend([line(), crate::rust::parts::part(*operator), " ".into(), operand]);
        }
        return Some(group(vec![child(*first), indent(tail)]));
    }
    let operators = operators.iter().map(|operator| crate::rust::parts::part(*operator)).collect();
    Some(group(vec![orphan_run(operands, operators, line(), f)]))
}

/// OPERANDS joined by OPERATORS, each operator starting a line after
/// SEPARATOR, those after the first operand indented; but an operand that
/// breaks and ends with a closing bracket at the run's indent takes the
/// next operator and operand onto its last line (rustfmt's orphan rule).
pub(crate) fn orphan_run<'a>(
    operands: Vec<Node<'a>>,
    operators: Vec<Doc<'a>>,
    separator: Doc<'a>,
    f: &Formatter<'_, '_, 'a>,
) -> Doc<'a> {
    let closes: Vec<bool> = operands.iter().map(|operand| closes_when_broken(*operand, f)).collect();
    doc::format(move |f| {
        // Each operand once, inside a group of its own when it may close.
        let mut ids = Vec::with_capacity(operands.len());
        let mut docs = Vec::with_capacity(operands.len());
        for (operand, closes) in operands.iter().zip(&closes) {
            let id = marked(*operand).or_else(|| closes.then(|| f.group_id("operand")));
            let doc = match id {
                Some(id) => doc::group_with_id(id, child(*operand)),
                None => child(*operand),
            };
            ids.push(id);
            docs.push(memo(doc, f)?.0);
        }
        let below = |from: usize| {
            let mut lines = Vec::with_capacity((docs.len() - from) * 4);
            for index in from..docs.len() {
                lines.extend([separator.clone(), operators[index - 1].clone(), " ".into(), docs[index].clone()]);
            }
            indent(lines)
        };
        // The operands from FROM on, after one that ends at the run's own
        // indent: each joins the line before while the one before it broke
        // and was itself at that indent.
        let mut tail = Doc::Null;
        for index in (1..docs.len()).rev() {
            tail = match ids[index - 1] {
                Some(id) => doc::if_break(
                    concat(vec![" ".into(), operators[index - 1].clone(), " ".into(), docs[index].clone(), tail]),
                    below(index),
                    Some(id),
                ),
                None => below(index),
            };
        }
        ruff_formatter::write!(f, [docs[0].clone(), tail])
    })
}

thread_local! {
    /// The group ids that operands print inside, by the operand, for the
    /// run under way (see [`mark`]).
    static MARKED: std::cell::RefCell<std::collections::HashMap<usize, ruff_formatter::GroupId>> =
        std::cell::RefCell::new(std::collections::HashMap::new());
}

/// Puts OPERAND, the last of a run of binary operators, inside a group
/// with ID, so that what follows the run can ask whether it broke.
pub(crate) fn mark(operand: Node<'_>, id: ruff_formatter::GroupId) {
    MARKED.with(|marked| marked.borrow_mut().insert(operand.id(), id));
}

/// Forgets the marks, as a run starts.
pub(crate) fn forget_marks() {
    MARKED.with(|marked| marked.borrow_mut().clear());
}

fn marked(operand: Node<'_>) -> Option<ruff_formatter::GroupId> {
    MARKED.with(|marked| marked.borrow().get(&operand.id()).copied())
}

/// The last operand of NODE, a binary expression, through the binary
/// expressions on its right, and how many runs of one operator hold it:
/// each indents its lines one level more when it breaks.
pub(crate) fn last_operand(node: Node<'_>) -> (Node<'_>, usize) {
    let mut current = node;
    let mut runs = 1;
    while let Some(right) = tree::field(current, "right").filter(|right| right.rust_kind() == "binary_expression") {
        let operator = |node: Node<'_>| tree::field(node, "operator").map(|op| op.rust_kind());
        if operator(right) != operator(current) {
            runs += 1;
        }
        current = right;
    }
    (tree::field(current, "right").unwrap_or(current), runs)
}

/// Whether OPERAND, when it breaks, ends with a closing bracket alone on
/// its last line: a call, a macro call, a struct literal, an array, a
/// tuple, a block, or a chain whose last call's arguments break.
pub(crate) fn closes_when_broken<'a>(operand: Node<'a>, f: &Formatter<'_, '_, 'a>) -> bool {
    match operand.rust_kind() {
        "call_expression" | "try_expression" => !super::last_line_open(operand, f),
        "macro_invocation" | "struct_expression" | "array_expression" | "tuple_expression"
        | "block" | "unsafe_block" | "match_expression" => true,
        "unary_expression" | "reference_expression" | "parenthesized_expression" => crate::rust::parts::named(operand)
            .last()
            .is_some_and(|inner| closes_when_broken(*inner, f)),
        _ => false,
    }
}

/// The operands and operators of NODE, a binary expression, with those of
/// the binary expressions under it that use the same OPERATOR.
fn flatten<'a>(
    node: Node<'a>,
    operator: &str,
    f: &Formatter<'_, '_, 'a>,
    comments: &crate::comments::Comments<'a>,
    operands: &mut Vec<Node<'a>>,
    operators: &mut Vec<Node<'a>>,
) -> Option<()> {
    let left = tree::field(node, "left")?;
    let right = tree::field(node, "right")?;
    let own = tree::field(node, "operator")?;
    if crate::rust::parts::children(node).len() != 3 {
        return None;
    }
    let same = |part: Node<'a>| {
        part.rust_kind() == "binary_expression"
            && comments.leading(part).next().is_none()
            && comments.trailing(part).next().is_none()
            && tree::field(part, "operator").is_some_and(|op| f.context().text(op) == operator)
    };
    if same(left) {
        flatten(left, operator, f, comments, operands, operators)?;
    } else {
        operands.push(left);
    }
    operators.push(own);
    if same(right) {
        flatten(right, operator, f, comments, operands, operators)?;
    } else {
        operands.push(right);
    }
    Some(())
}

/// `a = b` and `a += b`.
pub fn assignment<'a>(node: Node<'a>, f: &mut Formatter<'_, '_, 'a>) -> Option<Doc<'a>> {
    let left = tree::field(node, "left")?;
    let right = tree::field(node, "right")?;
    let operator = match tree::field(node, "operator") {
        Some(operator) => operator,
        None => crate::rust::parts::children(node).into_iter().find(|part| part.rust_kind() == "=")?,
    };
    if crate::rust::parts::children(node).len() != 3 {
        return None;
    }
    // Tree-sitter reads `..=x` as `.. = x`: the tokens stay together.
    if left.end_byte() == operator.start_byte() && f.context().text(left).ends_with("..") {
        return Some(concat(vec![child(left), crate::rust::parts::part(operator), child(right)]));
    }
    let next_line = crate::rust::narrow::forced(node) || assignment_on_next_line(node, f);
    Some(concat(vec![
        child(left),
        " ".into(),
        super::super::parts::after_sign(doc::child(operator), right, next_line),
    ]))
}

/// Whether the value of NODE, an assignment, goes on the line after its
/// operator.
pub fn assignment_on_next_line<'a>(node: Node<'a>, f: &Formatter<'_, '_, 'a>) -> bool {
    let (Some(left), Some(right)) = (tree::field(node, "left"), tree::field(node, "right")) else {
        return false;
    };
    let operator = tree::field(node, "operator")
        .map_or(1, |operator| f.context().text(operator).len());
    // The width before ` = `, counting a longer operator's extra characters.
    let prefix = width(&[left], f).map(|width| width + operator - 1);
    rhs_on_next_line(node, prefix, right, f)
}

/// `value as Type`, `as Type` going on the next line when it does not fit.
pub fn cast(node: Node<'_>) -> Option<Doc<'_>> {
    let value = tree::field(node, "value")?;
    let type_ = tree::field(node, "type")?;
    if crate::rust::parts::children(node).len() != 3 {
        return None;
    }
    Some(concat(vec![
        child(value),
        group(indent(vec![line(), "as ".into(), child(type_)])),
    ]))
}

/// `a..b`, `..b`, `a..=b`, `..`.
pub fn range<'a>(node: Node<'a>, f: &mut Formatter<'_, '_, 'a>) -> Option<Doc<'a>> {
    // `a..b` that does not fit breaks before its `..`, the end indented
    // (rustfmt's `rewrite_pair`); a start no wider than an indent keeps
    // the end on its line.
    let comments = f.context().comments().clone();
    if let [left, operator, right] = crate::rust::parts::children(node).as_slice()
        && left.is_named()
        && right.is_named()
        && !operator.is_named()
        && !super::super::parts::has_comment(node, &comments)
        && width(&[*left], f).is_some_and(|width| width > f.options().indent_width.value() as usize)
        && !matches!(
            right.rust_kind(),
            "block" | "unsafe_block" | "async_block" | "const_block" | "closure_expression"
        )
    {
        // `2. ..x`: a float that ends in its point keeps the space.
        let separator = if f.context().text(*left).ends_with('.') { line() } else { doc::soft_line() };
        return Some(group(vec![
            child(*left),
            indent(vec![separator, crate::rust::parts::part(*operator), child(*right)]),
        ]));
    }
    spaced(node, f)
}

/// `-x`, `!x`, `*x`, `&x`, `&mut x`, `&raw const x`.
pub fn prefix<'a>(node: Node<'a>, f: &mut Formatter<'_, '_, 'a>) -> Option<Doc<'a>> {
    spaced(node, f)
}

/// `a[i]`.
pub fn index(node: Node<'_>) -> Option<Doc<'_>> {
    match crate::rust::parts::children(node).as_slice() {
        [value, open, index, close] if open.rust_kind() == "[" && close.rust_kind() == "]" => Some(concat(
            vec![child(*value), "[".into(), child(*index), "]".into()],
        )),
        _ => None,
    }
}

/// `(x)`, the parentheses kept as written.
pub fn parenthesized(node: Node<'_>) -> Option<Doc<'_>> {
    match crate::rust::parts::children(node).as_slice() {
        [open, inner, close] if open.rust_kind() == "(" && close.rust_kind() == ")" => {
            Some(concat(vec!["(".into(), child(*inner), ")".into()]))
        }
        _ => None,
    }
}
