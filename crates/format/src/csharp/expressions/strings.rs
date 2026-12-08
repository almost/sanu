//! CSharpier's InterpolatedStringExpression and Interpolation printers.

use super::{code_parts, part};
use crate::comments::Comments;
use crate::doc::{self, Doc, concat};
use crate::tree;
use ruff_formatter::prelude::{FormatElements, MemoizeFormat};
use ruff_formatter::{Buffer, write};
use tree_sitter::Node;

pub(super) fn print<'a>(node: Node<'a>, comments: &Comments<'a>) -> Doc<'a> {
    match node.kind() {
        "interpolated_string_expression" => {
            let holes = tree::all_of_kind(node, "interpolation");
            // CSharpier keeps a multiline interpolation intact, including
            // the indentation of its expression and surrounding text.
            if holes.is_empty()
                || holes
                    .iter()
                    .any(|hole| hole.start_position().row != hole.end_position().row)
            {
                return doc::leaf(node);
            }
            // Text between holes can contain escaped braces, quotes and
            // significant whitespace. Copy each span including its delimiters.
            let mut start = node.start_byte();
            let mut docs = Vec::new();
            let raw_indent = raw_hole_indent(node);
            for hole in holes {
                docs.push(doc::source_range(start..hole.start_byte()));
                docs.push(hole_layout(hole, comments, raw_indent));
                start = hole.end_byte();
            }
            docs.push(doc::source_range(start..node.end_byte()));
            concat(docs)
        }
        "interpolation" => concat(code_parts(node, comments).into_iter().map(part).collect()),
        "interpolation_alignment_clause" => concat(vec![
            ",".into(),
            " ".into(),
            code_parts(node, comments)
                .get(1)
                .copied()
                .map_or(Doc::Null, part),
        ]),
        // A format specifier is text, including any spaces after the colon.
        _ => doc::leaf(node),
    }
}

/// Multiline raw strings accept breaks inside their expressions. CSharpier
/// adds one indent to a local initializer and uses the argument indent in
/// a call. Keep all literal spans, including the closing margin, verbatim.
pub(super) fn raw_hole_indent(string: Node<'_>) -> Option<bool> {
    if !crate::csharp::declarations::is_multi_line_raw_string(string) {
        return None;
    }
    match string.parent()?.kind() {
        "variable_declarator" | "assignment_expression" => Some(true),
        "argument" => Some(false),
        _ => None,
    }
}

fn hole_layout<'a>(hole: Node<'a>, comments: &Comments<'a>, raw_indent: Option<bool>) -> Doc<'a> {
    // A comment in a hole can belong to either delimiter. Keep it in place.
    let all = comments.all();
    if all.get(all.partition_point(|c| c.start() < hole.start_byte()))
        .is_some_and(|c| c.start() < hole.end_byte())
    {
        return doc::leaf(hole);
    }
    if let Some(indent) = raw_indent {
        return doc::indent_if(indent, doc::child(hole));
    }
    doc::format(move |f| {
        let flat = doc::force_flat(doc::child(hole)).memoized();
        if flat.inspect(f)?.will_break() {
            // An initializer or lambda can still require a hard break.
            write!(f, [crate::source::token(hole)])
        } else {
            write!(f, [flat])
        }
    })
}
