//! Method calls, field access, `?` and `.await`, after rustfmt's
//! `chains.rs`.
//!
//! A chain is a root (`foo`, `foo()`, `Foo { .. }`) and links (`.bar()`,
//! `.baz`, `.await`), each `?` staying with what it follows. rustfmt keeps
//! a root of four characters or fewer together with the links after it
//! while the chain starts its line (`self.items`), then:
//!
//! - puts the chain on one line when it fits there and, with more than one
//!   link, takes no more than `chain_width` (60);
//! - else keeps all but the last link on one line and lets the last one's
//!   arguments break, when that first line keeps within the width and the
//!   last link would take five lines or more, or not fit on a line of its
//!   own;
//! - else puts each link on a line of its own, indented.

use crate::rust::RustKind;
use ruff_formatter::Buffer;
use tree_sitter::Node;

use super::super::parts::{has_comment, heuristic};
use super::super::statements::line_level;
use super::{calls, choose, memo, one_line, plain, starts_line, width};
use crate::doc::{self, Doc, child, concat, hard_line, indent, soft_line};
use crate::{Formatter, tree};

/// Whether NODE is a method call: a call whose callee is a field, perhaps
/// with a turbofish.
pub fn is_method_call(node: Node<'_>) -> bool {
    node.rust_kind() == "call_expression"
        && tree::field(node, "function").is_some_and(|function| match function.rust_kind() {
            "field_expression" => true,
            "generic_function" => tree::field(function, "function")
                .is_some_and(|inner| inner.rust_kind() == "field_expression"),
            _ => false,
        })
}

/// One link of a chain.
struct Link<'a> {
    doc: Doc<'a>,
    /// A method call with its arguments broken.
    broken: Option<Doc<'a>>,
    width: Option<usize>,
    /// A method call's arguments.
    arguments: Option<Node<'a>>,
    /// Whether comments print before or after it.
    commented: bool,
}

impl<'a> Link<'a> {
    fn new(doc: Doc<'a>, width: Option<usize>, arguments: Option<Node<'a>>, tries: usize) -> Self {
        Link {
            doc: with_tries(doc, tries),
            broken: None,
            width: width.map(|width| width + tries),
            arguments,
            commented: false,
        }
    }
}

fn with_tries(doc: Doc<'_>, tries: usize) -> Doc<'_> {
    if tries == 0 {
        doc
    } else {
        concat(vec![doc, doc::text("?".repeat(tries))])
    }
}

/// A chain taken apart: its root (with the short links it takes onto its
/// line), the rest of its links, and how many links it has in all.
struct Chain<'a> {
    head: Vec<Doc<'a>>,
    /// Whether a comment sits in the chain, which puts its links one to a
    /// line.
    commented: bool,
    root: Node<'a>,
    root_width: Option<usize>,
    links: Vec<Link<'a>>,
    count: usize,
    /// Whether the head ends in a closing bracket at its own indent when it
    /// breaks: a block-like root, or a method call it took onto its line.
    head_ends_in_block: bool,
}

fn unchain<'a>(node: Node<'a>, f: &Formatter<'_, '_, 'a>) -> Option<Chain<'a>> {
    let comments = f.context().comments().clone();
    let mut links: Vec<Link<'a>> = Vec::new();
    let mut current = node;
    let mut tries = 0;
    // The links' own nodes, which print through no rule: their leading
    // comments go before the chain, and their trailing ones after the link
    // that ends where they end.
    let mut before = Vec::new();
    let mut after: Vec<Node<'a>> = Vec::new();
    let mut commented = false;
    // Each link created takes the comments after the nodes since the last.
    let attach = |link: &mut Link<'a>, after: &mut Vec<Node<'a>>| {
        if !after.is_empty() {
            link.commented |= after.iter().any(|node| comments.trailing(*node).next().is_some());
            let mut docs = vec![link.doc.clone()];
            docs.extend(after.drain(..).rev().map(super::super::parts::comments_after));
            link.doc = concat(docs);
        }
    };
    loop {
        commented |= has_comment(current, &comments);
        let unchained = matches!(current.rust_kind(), "try_expression" | "await_expression" | "field_expression")
            || is_method_call(current);
        if unchained && current != node {
            commented |= super::super::parts::has_own_comments(current, &comments);
            before.push(current);
            after.push(current);
            // Its comments on lines of their own go before the link after it.
            if let Some(next) = links.last_mut() {
                next.doc = concat(vec![super::super::parts::own_line_after(current), next.doc.clone()]);
                next.commented |= super::super::parts::has_own_line_after(current, &comments);
            }
        }
        match current.rust_kind() {
            "try_expression" => {
                current = crate::rust::parts::named(current).into_iter().next()?;
                tries += 1;
            }
            "await_expression" => {
                let inner = crate::rust::parts::named(current).into_iter().next()?;
                let mut link = Link::new(".await".into(), Some(6), None, tries);
                attach(&mut link, &mut after);
                links.push(link);
                tries = 0;
                current = inner;
            }
            "field_expression" => {
                let name = tree::field(current, "field")?;
                let value = tree::field(current, "value")?;
                let width = width(&[name], f).map(|width| width + 1);
                let mut link = Link::new(concat(vec![".".into(), child(name)]), width, None, tries);
                attach(&mut link, &mut after);
                links.push(link);
                tries = 0;
                current = value;
            }
            "call_expression" if is_method_call(current) => {
                let function = tree::field(current, "function")?;
                let arguments = tree::field(current, "arguments")?;
                let (field, generics) = match function.rust_kind() {
                    "generic_function" => (
                        tree::field(function, "function")?,
                        tree::field(function, "type_arguments"),
                    ),
                    _ => (function, None),
                };
                // The callee's own comments go between its name and the
                // arguments.
                let callee: Vec<Node<'a>> = if function == field { vec![field] } else { vec![field, function] };
                commented |= callee.iter().any(|part| {
                    has_comment(*part, &comments) || super::super::parts::has_own_comments(*part, &comments)
                });
                let name = tree::field(field, "field")?;
                let mut parts = vec![".".into(), child(name)];
                parts.extend(callee.iter().map(|part| super::super::parts::comments_after(*part)));
                before.extend(callee.iter().copied());
                let mut measured = vec![name];
                if let Some(generics) = generics {
                    parts.extend(["::".into(), child(generics)]);
                    measured.push(generics);
                }
                let broken = calls::broken_arguments(arguments, f).map(|broken| {
                    let mut parts = parts.clone();
                    parts.push(broken);
                    with_tries(concat(parts), tries)
                });
                parts.push(child(arguments));
                measured.push(arguments);
                let generics_colons = if generics.is_some() { 2 } else { 0 };
                // Comments deep inside the arguments, which break the
                // body that holds them, leave the first line as wide as
                // the code.
                let width = width(&measured, f)
                    .or_else(|| {
                        broken.as_ref().and_then(|_| {
                            super::super::parts::code_width(&measured, f.context().source(), &comments)
                        })
                    })
                    .map(|width| width + 1 + generics_colons);
                let mut link = Link::new(concat(parts), width, Some(arguments), tries);
                link.broken = broken;
                attach(&mut link, &mut after);
                links.push(link);
                tries = 0;
                current = tree::field(field, "value")?;
            }
            _ => break,
        }
    }
    let root = current;
    let mut head: Vec<Doc<'a>> = before.iter().rev().map(|node| super::super::parts::comments_before(*node)).collect();
    // The root's comments on lines of their own go before the first link.
    let root_doc = match links.last_mut() {
        Some(first) if super::super::parts::has_own_line_after(root, &comments) => {
            first.doc = concat(vec![super::super::parts::own_line_after(root), first.doc.clone()]);
            super::super::parts::node_without_own_line(root)
        }
        _ => child(root),
    };
    head.push(with_tries(root_doc, tries));
    head.extend(after.drain(..).rev().map(super::super::parts::comments_after));
    // `0. .x` and `1.. .x`: a root that ends in a point keeps the space, as
    // `0..x` and `1...x` read otherwise.
    if tries == 0 && f.context().text(root).ends_with('.') {
        head.push(" ".into());
    }
    links.reverse();
    let count = links.len();
    let mut root_width = width(&[root], f).map(|width| width + tries);

    // A short root takes the links after it onto its line.
    let mut links = std::collections::VecDeque::from(links);
    let mut head_ends_in_block = ends_in_block(root);
    let root_commented = super::super::parts::has_own_comments(root, &comments)
        || before.iter().any(|node| comments.leading(*node).next().is_some());
    if starts_line(node, f) && !root_commented {
        while let (Some(width), Some(next)) = (root_width, links.front())
            && width <= 4
            && !next.commented
        {
            let next_width = next.width;
            let next = links.pop_front()?;
            head_ends_in_block = next.arguments.is_some();
            head.push(next.doc);
            root_width = next_width.map(|next| width + next);
        }
    }
    Some(Chain {
        head,
        commented,
        root,
        root_width,
        links: links.into(),
        count,
        head_ends_in_block,
    })
}

/// Whether the last line of NODE, a chain that breaks, holds more than
/// closing brackets: its links go one to a line rather than the last one
/// overflowing.
pub fn last_line_open<'a>(node: Node<'a>, f: &Formatter<'_, '_, 'a>) -> bool {
    let Some(chain) = unchain(node, f) else {
        return false;
    };
    if chain.links.is_empty() {
        return false;
    }
    let limit = heuristic(f, 60);
    !overflow_last(node, chain.root, chain.root_width, &chain.links, chain.count, limit, f)
}

/// A chain, or a lone `x?`.
pub fn chain<'a>(node: Node<'a>, f: &mut Formatter<'_, '_, 'a>) -> Option<Doc<'a>> {
    let Chain {
        head,
        commented,
        root,
        root_width,
        links,
        count,
        head_ends_in_block,
    } = unchain(node, f)?;
    if links.is_empty() {
        return Some(concat(head));
    }
    let head = concat(head);
    if commented || crate::rust::narrow::forced(node) {
        return Some(vertical_chain(head, links));
    }
    crate::rust::narrow::offer(node);

    // rustfmt counts the `?`s after the last link twice against
    // `chain_width`.
    let mut tries = 0;
    let mut outer = node;
    while outer.rust_kind() == "try_expression" {
        tries += 1;
        match crate::rust::parts::named(outer).first() {
            Some(inner) => outer = *inner,
            None => break,
        }
    }
    let total = width(&[node], f).map(|total| total + tries);
    let limit = heuristic(f, 60);
    let one_line_ok = count == 1 || total.is_some_and(|total| total <= limit);
    // The only argument of a call that cannot overflow it goes on a line of
    // its own, one level in, where the last link may then not fit.
    let overflow = overflow_last(node, root, root_width, &links, count, limit, f)
        || lone_argument(node)
            && overflow_first_line(node, root, root_width, &links, count, limit, 1, f).is_some();

    if !overflow {
        if head_ends_in_block {
            // A head that breaks leaves its links at its own indent, after
            // its closing bracket (rustfmt's `root_ends_with_block`).
            return Some(doc::format(move |f| {
                let id = f.group_id("chain root");
                let separator = if one_line_ok { soft_line() } else { hard_line() };
                let mut lines = Vec::with_capacity(links.len() * 2);
                for link in &links {
                    lines.extend([separator.clone(), memo(link.doc.clone(), f)?.0]);
                }
                let lines = concat(lines);
                let docs = vec![
                    doc::group_with_id(id, head.clone()),
                    doc::if_break(lines.clone(), indent(lines), Some(id)),
                ];
                let chain = if one_line_ok {
                    doc::group(docs)
                } else {
                    concat(docs)
                };
                ruff_formatter::write!(f, [chain])
            }));
        }
        if !one_line_ok {
            return Some(vertical_chain(head, links));
        }
        let mut rest = Vec::with_capacity(links.len() * 2);
        for link in links {
            rest.extend([soft_line(), link.doc]);
        }
        return Some(doc::group(vec![head, indent(rest)]));
    }

    // Where the heuristic keeps the chain off one line, the last link's
    // arguments are built broken, as the printer measures the overflowing
    // layout only up to its first line break.
    let last_broken = match links.last() {
        Some(last)
            if !one_line_ok
                && !last
                    .arguments
                    .is_some_and(|arguments| calls::last_always_breaks(arguments, f)) =>
        {
            match &last.broken {
                Some(broken) => Some(broken.clone()),
                None => return Some(vertical_chain(head, links)),
            }
        }
        _ => None,
    };
    Some(doc::format(move |f| {
        // Held flat, freshly built where that formats no comment twice: the
        // printer drops a line inside an interned document that it
        // flattens.
        let fresh = plain(node, f).then(|| {
            let mut flat = vec![head.clone()];
            flat.extend(links[..links.len() - 1].iter().map(|link| link.doc.clone()));
            concat(flat)
        });
        let (head, mut breaks) = memo(head.clone(), f)?;
        let mut docs = Vec::with_capacity(links.len());
        for link in &links {
            let (link, link_breaks) = memo(link.doc.clone(), f)?;
            breaks |= link_breaks;
            docs.push(link);
        }
        let vertical = {
            let mut rest = Vec::with_capacity(docs.len() * 2);
            for link in &docs {
                rest.extend([hard_line(), link.clone()]);
            }
            concat(vec![head.clone(), indent(rest)])
        };
        let (last, middle) = docs.split_last().expect("a chain with links");
        let last = match &last_broken {
            Some(broken) => memo(broken.clone(), f)?.0,
            None => last.clone(),
        };
        let flat = fresh.unwrap_or_else(|| {
            let mut flat = vec![head.clone()];
            flat.extend(middle.iter().cloned());
            concat(flat)
        });
        let overflowed = concat(vec![doc::force_flat(flat), last]);
        let options = if one_line_ok {
            let mut all = vec![head.clone()];
            all.extend(docs.iter().cloned());
            vec![concat(all), overflowed, vertical]
        } else {
            vec![overflowed, vertical]
        };
        ruff_formatter::write!(f, [choose(options)])?;
        // Every layout breaks, so the groups round the chain break too.
        if breaks {
            ruff_formatter::write!(f, [doc::break_parent()])?;
        }
        Ok(())
    }))
}

/// Whether NODE is the only argument of a call or a macro call.
fn lone_argument(node: Node<'_>) -> bool {
    node.parent().is_some_and(|parent| {
        parent.rust_kind() == "arguments" && parent.named_child_count() == 1
    })
}

/// Whether ROOT, when it breaks, ends with a closing bracket at its own
/// indent, as a call, a struct literal, an array or a block does (rustfmt's
/// `is_block_expr`).
fn ends_in_block(root: Node<'_>) -> bool {
    match root.rust_kind() {
        "call_expression" => !is_method_call(root),
        "struct_expression" | "array_expression" | "macro_invocation" | "match_expression"
        | "if_expression" | "block" | "unsafe_block" | "async_block" | "const_block"
        | "loop_expression" | "while_expression" | "for_expression" | "closure_expression" => true,
        "parenthesized_expression" | "unary_expression" | "reference_expression" => {
            crate::rust::parts::named(root).last().is_some_and(|inner| ends_in_block(*inner))
        }
        _ => false,
    }
}

/// HEAD and LINKS, one link to a line.
fn vertical_chain<'a>(head: Doc<'a>, links: Vec<Link<'a>>) -> Doc<'a> {
    let mut rest = Vec::with_capacity(links.len() * 2);
    for link in links {
        rest.extend([hard_line(), link.doc]);
    }
    concat(vec![head, indent(rest)])
}

/// Whether the chain may keep all but its last link on one line, the last
/// one's arguments breaking (rustfmt's `format_last_child`).
fn overflow_last<'a>(
    node: Node<'a>,
    root: Node<'a>,
    root_width: Option<usize>,
    links: &[Link<'a>],
    count: usize,
    limit: usize,
    f: &Formatter<'_, '_, 'a>,
) -> bool {
    overflow_first_line(node, root, root_width, links, count, limit, 0, f).is_some()
}

/// How wide the first line of NODE, a chain, is when its last link
/// overflows, where it may.
pub fn overflow_head_width<'a>(node: Node<'a>, f: &Formatter<'_, '_, 'a>) -> Option<usize> {
    let chain = unchain(node, f)?;
    if chain.commented || chain.links.is_empty() {
        return None;
    }
    let limit = heuristic(f, 60);
    overflow_first_line(node, chain.root, chain.root_width, &chain.links, chain.count, limit, 0, f)
}

/// The width of the chain's first line when it may keep all but its last
/// link on one line, the last one's arguments breaking. EXTRA levels of
/// indent come on top of the chain's line level.
#[allow(clippy::too_many_arguments)]
fn overflow_first_line<'a>(
    node: Node<'a>,
    root: Node<'a>,
    root_width: Option<usize>,
    links: &[Link<'a>],
    count: usize,
    limit: usize,
    extra: usize,
    f: &Formatter<'_, '_, 'a>,
) -> Option<usize> {
    let (last, middle) = links.split_last()?;
    let arguments = last.arguments?;
    // Everything before the last link on one line.
    one_line(root, f)?;
    let mut before = root_width?;
    for link in middle {
        let width = link.width?;
        if link.arguments.is_some_and(|arguments| !calls::may_take_one_line(arguments, f)) {
            return None;
        }
        before += width;
    }
    let last_width = last.width?;
    // Comments inside the arguments leave the callee as wide as the code.
    let arguments_width = width(&[arguments], f).or_else(|| {
        super::super::parts::code_width(&[arguments], f.context().source(), f.context().comments())
    });
    let callee = last_width.checked_sub(arguments_width.unwrap_or(0))?;
    let (line_width, unit) = {
        let options = f.options();
        (
            options.line_width.value() as usize,
            options.indent_width.value() as usize,
        )
    };
    // A `let` value starts after the `=`, or one level in on the next line.
    let (offset, next_line) = super::super::statements::let_value_offset(node, f);
    let indent = (line_level(node, f) + extra + usize::from(next_line)) * unit;
    // The last link's arguments stay on one line where the line has room
    // for them.
    let flat_fits =
        calls::may_take_one_line(arguments, f) && indent + offset + before + last_width <= line_width;
    let first_line = if flat_fits {
        last_width - callee
    } else {
        calls::first_line_width(arguments, f)?
    };
    // The first line keeps within `chain_width` when the chain has more
    // than one link, and within the line in any case.
    if count > 1 && before + callee + first_line > limit {
        return None;
    }
    if indent + offset + before + callee + first_line > line_width {
        return None;
    }
    // rustfmt keeps the overflowing layout when it takes five lines or
    // more, or when the last link would not fit on a line of its own.
    let fits_own_line = calls::may_take_one_line(arguments, f)
        && indent + unit + last_width < line_width;
    (!fits_own_line || calls::overflow_lines(arguments, f) >= 5).then_some(before + callee + first_line)
}
