//! Argument lists, tuples and arrays, after rustfmt's `overflow.rs`.
//!
//! rustfmt lays them out in the first of these that it may:
//!
//! - On one line, when the items fit there and, with more than one item,
//!   take no more than a width heuristic (`fn_call_width`, 60, for calls and
//!   tuples; `array_width`, 60, for arrays). A lone call or macro call as the
//!   only argument counts against `fn_call_width` too.
//! - With the last item overflowing: the items on the line of the `(`, the
//!   last one breaking inside its own brackets (`f(a, |x| {` … `})`). A
//!   closure or block may overflow from any list; a call, struct literal,
//!   array, tuple, `match`, `if`, loop or macro call only as the only item,
//!   and anything as the only argument of a callee shorter than four
//!   characters (`Ok(`, `Some` is not). The first line must keep within the
//!   heuristic.
//! - One item to a line, indented, with a trailing comma; or, when every
//!   item is short and simple (a literal, a name, a field), as many to a
//!   line as fit.
//!
//! A macro call laid out as a call or an array (see [`super::super::macros`])
//! breaks the same way, but keeps the trailing comma it has, whatever the
//! layout, unless it is a `vec!` call that Šanû's check lets take one. rustfmt's `format!`-like macros (its `SPECIAL_CASE_MACROS`) put
//! the arguments before the format string on one line, the string on the
//! next, and the rest on one more, where they would otherwise go one to a
//! line.

use crate::rust::RustKind;
use ruff_formatter::{Buffer, write};
use tree_sitter::Node;

use super::super::parts::{array_width, heuristic, items_between};
use super::super::macros;
use super::{choose, chains, closures, head_width, memo, one_line, plain, structs, width, written_over_lines};
use crate::doc::{self, Doc, child, concat, indent, line, soft_line};
use crate::shared::{fill, separated};
use crate::{Formatter, tree};

/// A plain call, `f(a)`; a method call is a chain's (see [`chains`]).
pub fn call<'a>(node: Node<'a>, f: &mut Formatter<'_, '_, 'a>) -> Option<Doc<'a>> {
    if chains::is_method_call(node) {
        return chains::chain(node, f);
    }
    let function = tree::field(node, "function")?;
    let arguments = tree::field(node, "arguments")?;
    Some(concat(vec![child(function), child(arguments)]))
}

/// A call's `(a, b)`.
pub fn arguments<'a>(node: Node<'a>, f: &mut Formatter<'_, '_, 'a>) -> Option<Doc<'a>> {
    let list = List::new(node, "(", ")", Kind::Arguments, f)?;
    list.doc(false, f)
}

/// `(a, b)`, and `(a,)` with the comma that makes it a tuple.
pub fn tuple<'a>(node: Node<'a>, f: &mut Formatter<'_, '_, 'a>) -> Option<Doc<'a>> {
    let list = List::new(node, "(", ")", Kind::Tuple, f)?;
    list.doc(false, f)
}

/// `[a, b]`, and `[x; n]`, which breaks after its `;` when it must.
pub fn array<'a>(node: Node<'a>, f: &mut Formatter<'_, '_, 'a>) -> Option<Doc<'a>> {
    let children = crate::rust::parts::children(node);
    if children.iter().any(|part| part.rust_kind() == ";") {
        return match children.as_slice() {
            [open, value, semicolon, length, close]
                if open.rust_kind() == "[" && semicolon.rust_kind() == ";" && close.rust_kind() == "]" =>
            {
                Some(concat(vec![
                    "[".into(),
                    child(*value),
                    ";".into(),
                    doc::group(indent(vec![line(), child(*length)])),
                    "]".into(),
                ]))
            }
            _ => None,
        };
    }
    let list = List::new(node, "[", "]", Kind::Array, f)?;
    list.doc(false, f)
}

/// NODE's layout with its outer brackets broken, for an overflowing last
/// argument that rustfmt breaks because the line before it leaves too
/// little of the width heuristic: a call's arguments, a struct literal's
/// fields, an array's or a tuple's items. `None` for anything else.
pub(super) fn broken<'a>(node: Node<'a>, f: &Formatter<'_, '_, 'a>) -> Option<Doc<'a>> {
    if !plain(node, f) {
        return None;
    }
    match node.rust_kind() {
        "call_expression" if !chains::is_method_call(node) => {
            let function = tree::field(node, "function")?;
            let arguments = tree::field(node, "arguments")?;
            if !plain(arguments, f) {
                return None;
            }
            let list = List::new(arguments, "(", ")", Kind::Arguments, f)?;
            let bang = if macros::is_arguments(arguments) { "!".into() } else { Doc::Null };
            Some(concat(vec![child(function), bang, list.doc(true, f)?]))
        }
        "struct_expression" => {
            let name = tree::field(node, "name")?;
            let body = tree::field(node, "body")?;
            if !plain(body, f) {
                return None;
            }
            Some(concat(vec![child(name), " ".into(), structs::fields(body, f, true)?]))
        }
        "tuple_expression" => List::new(node, "(", ")", Kind::Tuple, f)?.doc(true, f),
        "array_expression" if !crate::rust::parts::children(node).iter().any(|part| part.rust_kind() == ";") => {
            let list = List::new(node, "[", "]", Kind::Array, f)?.doc(true, f)?;
            Some(match macros::array_name(node) {
                Some(name) => concat(vec![doc::source_range(name), "!".into(), list]),
                None => list,
            })
        }
        "closure_expression" => closures::broken(node, f),
        // `&x`, `&mut x`, `!x`, `x?`: the operator with X broken.
        "reference_expression" | "unary_expression" | "try_expression" => {
            let parts = crate::rust::parts::children(node);
            let inner = *parts.iter().find(|part| part.is_named() && part.rust_kind() != "mutable_specifier")?;
            let mut docs = Vec::with_capacity(parts.len() + 1);
            for part in parts {
                if part == inner {
                    docs.push(broken(inner, f)?);
                } else {
                    docs.push(child(part));
                    if part.rust_kind() == "mutable_specifier" {
                        docs.push(" ".into());
                    }
                }
            }
            Some(concat(docs))
        }
        _ => None,
    }
}

/// A call's ARGUMENTS broken, for the last link of a chain that overflows
/// where the heuristic keeps it off one line.
pub(super) fn broken_arguments<'a>(arguments: Node<'a>, f: &Formatter<'_, '_, 'a>) -> Option<Doc<'a>> {
    // Comments deeper inside print with the nodes that hold them.
    let comments = f.context().comments();
    if super::super::parts::has_comment(arguments, comments)
        || super::super::parts::has_own_comments(arguments, comments)
    {
        return None;
    }
    List::new(arguments, "(", ")", Kind::Arguments, f)?.doc(true, f)
}

/// Whether the last of a call's ARGUMENTS takes more than one line whatever
/// the width.
pub(super) fn last_always_breaks<'a>(arguments: Node<'a>, f: &Formatter<'_, '_, 'a>) -> bool {
    List::new(arguments, "(", ")", Kind::Arguments, f)
        .is_some_and(|list| list.widths.last().is_some_and(|width| width.is_none()))
}

/// Whether ARGUMENTS, a call's, hold one item that goes on the line of a
/// callee shorter than four characters, whatever it is (rustfmt's
/// `combine_arg_with_callee`).
pub(super) fn combines_with_callee<'a>(arguments: Node<'a>, f: &Formatter<'_, '_, 'a>) -> bool {
    arguments.rust_kind() == "arguments"
        && items_between(arguments, "(", ")").0.len() == 1
        && callee_width(arguments, f).is_some_and(|width| width < 4)
}

/// Whether a call's ARGUMENTS may take one line, by the width heuristic.
pub(crate) fn may_take_one_line<'a>(arguments: Node<'a>, f: &Formatter<'_, '_, 'a>) -> bool {
    List::new(arguments, "(", ")", Kind::Arguments, f).is_some_and(|list| list.may_take_one_line())
}

/// How wide the first line of a call's ARGUMENTS is when they break: the
/// `(`, and the items before an overflowing last one with its first line.
pub(super) fn first_line_width<'a>(arguments: Node<'a>, f: &Formatter<'_, '_, 'a>) -> Option<usize> {
    let list = List::new(arguments, "(", ")", Kind::Arguments, f)?;
    if list.overflow(f).is_none() {
        return Some(1);
    }
    let (&last, _) = list.items.split_last()?;
    let before: usize = list.widths[..list.items.len() - 1]
        .iter()
        .map(|width| width.map(|width| width + 2))
        .sum::<Option<usize>>()?;
    Some(1 + before + head_width(last, f)?)
}

/// About how many lines a call's ARGUMENTS take when they break.
pub(super) fn overflow_lines<'a>(arguments: Node<'a>, f: &Formatter<'_, '_, 'a>) -> usize {
    match List::new(arguments, "(", ")", Kind::Arguments, f) {
        Some(list) => list_lines(&list, f),
        None => 5,
    }
}

/// About how many lines LIST takes when it breaks.
fn list_lines<'a>(list: &List<'a>, f: &Formatter<'_, '_, 'a>) -> usize {
    if list.overflow(f).is_some() {
        let Some(&last) = list.items.last() else {
            return 5;
        };
        // A tuple, an array or a plain call that overflows breaks as its
        // own list does.
        let inner = match last.rust_kind() {
            "tuple_expression" => List::new(last, "(", ")", Kind::Tuple, f),
            "array_expression" if macros::array_name(last).is_none() => {
                List::new(last, "[", "]", Kind::Array, f)
            }
            "call_expression" if !chains::is_method_call(last) && !macros::is_macro(last) => {
                tree::field(last, "arguments")
                    .and_then(|arguments| List::new(arguments, "(", ")", Kind::Arguments, f))
            }
            _ => None,
        };
        return if written_over_lines(last, f) {
            f.context().text(last).lines().count()
        } else if last.rust_kind() == "closure_expression" && one_line(last, f).is_some() {
            1
        } else if let Some(inner) = inner.filter(|inner| !inner.items.is_empty()) {
            list_lines(&inner, f)
        } else {
            5
        };
    }
    if list.fills(f) {
        3
    } else {
        list.items.len() + 2
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    Arguments,
    Tuple,
    Array,
}

/// A bracketed list and what rustfmt weighs to lay it out.
struct List<'a> {
    node: Node<'a>,
    open: &'static str,
    close: &'static str,
    kind: Kind,
    items: Vec<Node<'a>>,
    /// Each item's width on one line, `None` where it never takes one.
    widths: Vec<Option<usize>>,
    /// The width heuristic.
    limit: usize,
    /// The callee is shorter than four characters, so its only argument may
    /// overflow whatever it is (rustfmt's `combine_arg_with_callee`).
    short_callee: bool,
    /// For a macro call's list, or one with a comment after its last item,
    /// whether it ends in a comma, which stays (see
    /// [`super::super::parts::kept_comma`]).
    macro_comma: Option<bool>,
    /// For a `format!`-like macro call, how many arguments come before the
    /// format string.
    special: Option<usize>,
}

impl<'a> List<'a> {
    fn new(
        node: Node<'a>,
        open: &'static str,
        close: &'static str,
        kind: Kind,
        f: &Formatter<'_, '_, 'a>,
    ) -> Option<Self> {
        let (parts, trailing) = items_between(node, open, close);
        let mut items = Vec::with_capacity(parts.len());
        for part in parts {
            // An item with attributes, which the list rules leave as written.
            match part.as_slice() {
                [only] if only.rust_kind() != "attributes" => items.push(*only),
                _ => return None,
            }
        }
        let widths = items.iter().map(|item| one_line(*item, f)).collect();
        let limit = match kind {
            Kind::Array => array_width(f),
            Kind::Arguments | Kind::Tuple => heuristic(f, 60),
        };
        let short_callee = match kind {
            Kind::Arguments => callee_width(node, f).is_some_and(|width| width < 4),
            Kind::Tuple | Kind::Array => true,
        };
        // Inside a macro call laid out, or its own list, a trailing comma
        // stays as written: Šanû's check reads the tokens there. A tuple of
        // one has its comma anyway. A `vec!` call's comes and goes as
        // rustfmt's does, as the check allows (see
        // [`macros::vec_comma_free`]).
        let in_macro = (macros::is_arguments(node) || macros::array_name(node).is_some() || macros::inside(node))
            && !macros::vec_comma_free(node, f.context().source());
        let one_tuple = kind == Kind::Tuple && items.len() == 1;
        let macro_comma = if one_tuple {
            None
        } else if in_macro {
            Some(trailing)
        } else {
            super::super::parts::kept_comma(node)
        };
        let special = macros::is_arguments(node)
            .then(|| node.parent())
            .flatten()
            .and_then(|call| macros::name(call, f.context().source()))
            .and_then(|name| special_case(&name))
            .filter(|before| items.len() > *before && items.iter().all(|item| is_simple(*item)));
        Some(List {
            node,
            open,
            close,
            kind,
            items,
            widths,
            limit,
            short_callee,
            macro_comma,
            special,
        })
    }

    /// Whether the list may take one line, by the width heuristic.
    fn may_take_one_line(&self) -> bool {
        let Some(widths) = self.widths.iter().copied().collect::<Option<Vec<usize>>>() else {
            return false;
        };
        match widths.as_slice() {
            [] => true,
            // A lone nested call keeps within `fn_call_width`.
            [only] if is_nested_call(self.items[0]) => *only <= self.limit,
            [_] => true,
            _ => widths.iter().sum::<usize>() + 2 * (widths.len() - 1) <= self.limit,
        }
    }

    /// Whether the last item may overflow, and whether it must then break.
    fn overflow(&self, f: &Formatter<'_, '_, 'a>) -> Option<bool> {
        let (&last, _) = self.items.split_last()?;
        let count = self.items.len();
        if !(can_overflow(last, count, f) || count == 1 && self.short_callee) {
            return None;
        }
        // A macro call on one line prints as written, so cannot break.
        if last.rust_kind() == "macro_invocation" && !written_over_lines(last, f) {
            return None;
        }
        // Of more than one closure, none overflows (rustfmt's
        // `args_have_many_closure`).
        if last.rust_kind() == "closure_expression"
            && self.items.iter().filter(|item| item.rust_kind() == "closure_expression").count() > 1
        {
            return None;
        }
        let before: Option<Vec<usize>> = self.widths[..count - 1].iter().copied().collect();
        let before = before?;
        let before_width = before.iter().sum::<usize>() + 2 * before.len();
        // The head of an `if`, `match` or loop as the only item keeps
        // within the heuristic too, but after a short callee.
        let control_flow = matches!(
            last.rust_kind(),
            "if_expression" | "match_expression" | "while_expression" | "for_expression"
        );
        let limited = count > 1 || is_nested_call(last) || control_flow && !self.short_callee;
        if !limited {
            return Some(false);
        }
        if before_width + head_width(last, f)? > self.limit {
            return None;
        }
        // The last item fits in what the heuristic leaves: the list takes
        // one line where the line has room, and the item breaks on its own
        // where it does not.
        let must_break = match self.widths[count - 1] {
            Some(own) => before_width + own > self.limit,
            None => false,
        };
        Some(must_break)
    }

    /// Whether the items are short and simple enough to fill their lines
    /// when the list breaks (rustfmt's mixed layout).
    fn fills(&self, f: &Formatter<'_, '_, 'a>) -> bool {
        self.special.is_none()
            && self.items.len() > 1
            && self.items.iter().zip(&self.widths).all(|(item, width)| {
                is_simple(*item) && width.is_some_and(|width| width <= 10) && !written_over_lines(*item, f)
            })
    }

    /// The list's document. FORCE_BREAK keeps it off one line.
    ///
    /// The printer measures every layout offered but the last up to its
    /// first line break, so the layout with the last item overflowing is
    /// offered only where the last item's own brackets break when they must:
    /// where the heuristic keeps the list off one line, the last item is
    /// built broken (see [`broken`]).
    fn doc(self, force_break: bool, f: &Formatter<'_, '_, 'a>) -> Option<Doc<'a>> {
        if self.items.is_empty() {
            return Some(super::super::parts::empty_list(self.node, self.open, self.close));
        }
        let one_tuple = self.kind == Kind::Tuple && self.items.len() == 1;
        let macro_comma = self.macro_comma;
        // What follows the last item: a macro call's own comma, or none.
        let written_comma = move || -> Doc<'a> {
            if macro_comma == Some(true) { ",".into() } else { Doc::Null }
        };
        let special = self.special;
        let one_line = !force_break && self.may_take_one_line();
        let fills = self.fills(f);
        let (open, close) = (self.open, self.close);
        let list_node = self.node;
        let items = self.items.clone();
        let count = items.len();
        let last_item = items[count - 1];
        // Whether the last item must break when it overflows, and whether
        // it can be built so.
        let overflow = self.overflow(f).and_then(|must_break| {
            let must_break = must_break || !one_line;
            let can_break = self.widths[count - 1].is_none() || broken(last_item, f).is_some();
            (!must_break || can_break).then_some(must_break)
        });
        let before_breaks = items[..count - 1]
            .iter()
            .any(|item| one_line_breaks(*item, f));

        // The list on one line or broken, its group EXPANDed or not; the
        // group's id tells a filled list's last item whether to add a comma.
        let vertical = move |docs: &[Doc<'a>], id: ruff_formatter::GroupId, expand: bool| {
            let body = if fills {
                let last = docs.len() - 1;
                let items = docs
                    .iter()
                    .enumerate()
                    .map(|(index, item)| {
                        let comma = if index == last {
                            match macro_comma {
                                Some(_) => written_comma(),
                                None => doc::if_break(",", Doc::Null, Some(id)),
                            }
                        } else {
                            ",".into()
                        };
                        concat(vec![item.clone(), comma])
                    })
                    .collect();
                fill(line(), items)
            } else if one_tuple {
                concat(vec![docs[0].clone(), ",".into()])
            } else if let Some(before) = special {
                special_lines(docs, before, written_comma())
            } else if macro_comma.is_some() {
                concat(vec![separated(docs.to_vec(), line(), false), written_comma()])
            } else {
                separated(docs.to_vec(), line(), true)
            };
            let contents = vec![
                open.into(),
                super::super::parts::after_opening(list_node),
                indent(vec![soft_line(), body]),
                soft_line(),
                close.into(),
            ];
            if expand {
                doc::Doc::Group(std::rc::Rc::new(doc::GroupDoc {
                    contents: concat(contents),
                    expand: true,
                    id: Some(id),
                }))
            } else {
                doc::group_with_id(id, contents)
            }
        };
        // A comment that ends its line keeps the list one item to a line,
        // as does one in a closure's head.
        let comments = f.context().comments();
        let commented = super::super::parts::comment_breaks(list_node, comments)
            || items.iter().any(|item| super::super::parts::closure_head_commented(*item, comments));
        let Some(must_break) = overflow.filter(|_| !before_breaks && !commented) else {
            let docs: Vec<Doc<'a>> = items.iter().map(|item| child(*item)).collect();
            return Some(vertical(&docs, f.group_id("list"), !one_line || commented));
        };

        Some(doc::format(move |f| {
            let mut docs = Vec::with_capacity(count);
            let mut breaks = false;
            for &item in &items {
                let (item, item_breaks) = memo(child(item), f)?;
                breaks |= item_breaks;
                docs.push(item);
            }
            // The last item overflowing: the others held on one line.
            let (last, before) = docs.split_last().expect("a list with items");
            let mut overflowed = vec![open.into()];
            if !before.is_empty() {
                // Held flat, freshly built where that formats no comment
                // twice: the printer drops a line inside an interned
                // document that it flattens.
                let before = items[..count - 1]
                    .iter()
                    .zip(before)
                    .map(|(item, memo)| if plain(*item, f) { child(*item) } else { memo.clone() })
                    .collect::<Vec<_>>();
                overflowed.push(doc::force_flat(doc::join(", ".into(), before)));
                overflowed.push(", ".into());
            }
            let last_doc = match must_break.then(|| broken(last_item, f)).flatten() {
                // Nested layouts must reach the printer formatted once.
                Some(broken) => memo(broken, f)?.0,
                None => last.clone(),
            };
            overflowed.push(last_doc);
            if one_tuple {
                overflowed.push(",".into());
            }
            overflowed.push(written_comma());
            overflowed.push(close.into());
            let overflowed = concat(overflowed);
            let vertical = vertical(&docs, f.group_id("list"), true);
            let options = if one_line {
                let flat = concat(vec![
                    open.into(),
                    doc::join(", ".into(), docs.clone()),
                    if one_tuple { ",".into() } else { written_comma() },
                    close.into(),
                ]);
                vec![flat, overflowed, vertical]
            } else {
                vec![overflowed, vertical]
            };
            write!(f, [choose(options)])?;
            // Every layout breaks, so the groups round the list break too:
            // the printer stops a line break inside a conditional group from
            // breaking them.
            if breaks || !one_line {
                write!(f, [doc::break_parent()])?;
            }
            Ok(())
        }))
    }
}

/// rustfmt's `SPECIAL_CASE_MACROS`: for a `format!`-like macro NAME, how
/// many arguments come before its format string.
fn special_case(name: &str) -> Option<usize> {
    let before = match name {
        "eprint!" | "eprintln!" | "format!" | "format_args!" | "print!" | "println!"
        | "panic!" | "unreachable!" | "debug!" | "error!" | "info!" | "warn!" => 0,
        "assert!" | "debug_assert!" | "write!" | "writeln!" => 1,
        "assert_eq!" | "assert_ne!" | "debug_assert_eq!" | "debug_assert_ne!" => 2,
        _ => return None,
    };
    Some(before)
}

/// A `format!`-like macro call's arguments broken: those before the format
/// string on one line, the string on the next, the rest on one more, each
/// run breaking one to a line where it does not fit; then COMMA.
fn special_lines<'a>(docs: &[Doc<'a>], before: usize, comma: Doc<'a>) -> Doc<'a> {
    let run = |docs: &[Doc<'a>]| {
        doc::group(separated(docs.to_vec(), line(), false))
    };
    let mut lines = Vec::new();
    if before > 0 {
        lines.extend([run(&docs[..before]), ",".into(), line()]);
    }
    lines.push(docs[before].clone());
    if docs.len() > before + 1 {
        lines.extend([",".into(), line(), run(&docs[before + 1..])]);
    }
    lines.push(comma);
    concat(lines)
}

/// Whether ITEM takes more than one line whatever the width.
fn one_line_breaks<'a>(item: Node<'a>, f: &Formatter<'_, '_, 'a>) -> bool {
    one_line(item, f).is_none()
}

/// The width of the callee before an argument list: the function's path, or
/// a method's `.name::<T>`.
fn callee_width<'a>(arguments: Node<'a>, f: &Formatter<'_, '_, 'a>) -> Option<usize> {
    let call = f.context().comments().parent(arguments)?;
    let function = tree::field(call, "function")?;
    let (field, generics) = match function.rust_kind() {
        "field_expression" => (Some(function), None),
        "generic_function" => {
            let inner = tree::field(function, "function")?;
            if inner.rust_kind() == "field_expression" {
                (Some(inner), tree::field(function, "type_arguments"))
            } else {
                (None, None)
            }
        }
        _ => (None, None),
    };
    match field {
        Some(field) => {
            let name = tree::field(field, "field")?;
            let generics = match generics {
                Some(generics) => width(&[generics], f)? + 2,
                None => 0,
            };
            Some(1 + width(&[name], f)? + generics)
        }
        None => width(&[function], f).map(|width| width + usize::from(macros::is_arguments(arguments))),
    }
}

/// Whether ITEM is a call, perhaps behind `&`, `?` or a unary operator,
/// which rustfmt holds to `fn_call_width` as the last argument of another
/// (its `is_nested_call`), a macro call laid out among them. rustfmt counts
/// a call before `as` too, but then takes the layout without the limit when
/// the cast fits on a line.
pub fn is_nested_call(item: Node<'_>) -> bool {
    match item.rust_kind() {
        "call_expression" => !chains::is_method_call(item),
        "array_expression" => macros::array_name(item).is_some(),
        "reference_expression" | "try_expression" | "unary_expression" => {
            crate::rust::parts::named(item)
                .into_iter()
                .find(|part| part.rust_kind() != "mutable_specifier")
                .is_some_and(is_nested_call)
        }
        _ => false,
    }
}

/// rustfmt's `can_be_overflowed_expr`: whether ITEM, the last of COUNT, may
/// overflow its list.
fn can_overflow<'a>(item: Node<'a>, count: usize, f: &Formatter<'_, '_, 'a>) -> bool {
    match item.rust_kind() {
        "closure_expression" | "block" | "unsafe_block" | "async_block" | "gen_block" => true,
        "match_expression" | "if_expression" | "for_expression" | "loop_expression"
        | "while_expression" | "array_expression" | "struct_expression" | "macro_invocation"
        | "tuple_expression" => count == 1,
        // A method call's links before its last must then stay on one line
        // (rustfmt's `force_one_line_chain`).
        "call_expression" => {
            count == 1 && (!chains::is_method_call(item) || !chains::last_line_open(item, f))
        }
        "reference_expression" | "try_expression" | "unary_expression" | "type_cast_expression" => {
            crate::rust::parts::named(item)
                .into_iter()
                .find(|part| part.rust_kind() != "mutable_specifier")
                .is_some_and(|inner| can_overflow(inner, count, f))
        }
        _ => false,
    }
}

/// rustfmt's `is_simple_expr`: a literal, a name, or one of those behind a
/// `&`, `!`, `-`, `?`, `as`, an index or a field.
fn is_simple(item: Node<'_>) -> bool {
    match item.rust_kind() {
        "integer_literal" | "float_literal" | "string_literal" | "raw_string_literal"
        | "char_literal" | "boolean_literal" | "negative_literal" | "identifier" | "self" => true,
        "reference_expression" | "unary_expression" | "try_expression" => crate::rust::parts::named(item)
            .into_iter()
            .find(|part| part.rust_kind() != "mutable_specifier")
            .is_some_and(is_simple),
        "type_cast_expression" | "field_expression" => {
            crate::rust::parts::named(item).first().is_some_and(|inner| is_simple(*inner))
        }
        "index_expression" => crate::rust::parts::named(item).iter().all(|part| is_simple(*part)),
        _ => false,
    }
}
