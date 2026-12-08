//! C# uses the linked formatter and its checked token map. The shared reader
//! supplies the diff tokens, declarations and refusal reasons for directives.

use super::code::{
    Code, Rules, Spans,
    declarations::{self, Named},
    first_error, no_meaningful_space, not_pinned,
};
use super::{Problem, Refusal};
use crate::declarations::Kind as Declares;
use crate::source::{Kind, Source};
use crate::walk::Piece;
use difftastic_matching::tree_sitter::{Node, Tree};

pub static CSHARP: Code = Code {
    rules: Rules {
        name: "C#",
        grammar: || tree_sitter_c_sharp::LANGUAGE.into(),
        formatter: super::code::Formatter::Crate { format, map },
        lays_out: true,
        comments: &["comment"],
        protected: &[
            ("string_literal", Kind::String),
            ("verbatim_string_literal", Kind::String),
            ("raw_string_literal", Kind::String),
            ("interpolated_string_expression", Kind::String),
            ("character_literal", Kind::String),
            ("shebang_directive", Kind::String),
            ("preproc_region", Kind::String),
            ("preproc_endregion", Kind::String),
            ("preproc_line", Kind::String),
            ("preproc_pragma", Kind::String),
            ("preproc_nullable", Kind::String),
            ("preproc_error", Kind::String),
            ("preproc_warning", Kind::String),
            ("preproc_define", Kind::String),
            ("preproc_undef", Kind::String),
        ],
        spans: branch_lines,
        lists: &[
            "argument_list",
            "parameter_list",
            "bracketed_argument_list",
            "bracketed_parameter_list",
            "attribute_argument_list",
            "type_argument_list",
            "type_parameter_list",
            "initializer_expression",
            "enum_member_declaration_list",
            "tuple_expression",
            "tuple_type",
            "tuple_pattern",
            "positional_pattern_clause",
            "property_pattern_clause",
            "list_pattern",
            "anonymous_object_creation_expression",
            "switch_expression",
            "with_initializer",
            "base_list",
            "attribute_list",
        ],
        binary: &["binary_expression", "arrow_expression_clause"],
        assignments: &["variable_declarator", "assignment_expression"],
        chains: &["member_access_expression"],
        chain_signs: &["."],
        chain_objects: &["invocation_expression"],
        chain_suffixes: &[],
        angle_brackets: &["type_argument_list", "type_parameter_list"],
        newline_ends_statements: false,
        newline_free_inside: &[],
        meaningful_space: no_meaningful_space,
        pinned: not_pinned,
        unbroken: &[],
        protected_spaces: false,
        routines: &[
            "namespace_declaration",
            "class_declaration",
            "struct_declaration",
            "interface_declaration",
            "enum_declaration",
            "record_declaration",
            "method_declaration",
            "constructor_declaration",
            "destructor_declaration",
            "operator_declaration",
            "conversion_operator_declaration",
            "local_function_statement",
            "property_declaration",
            "indexer_declaration",
            "event_declaration",
            "delegate_declaration",
        ],
        statements: &[
            "using_directive",
            "extern_alias_directive",
            "file_scoped_namespace_declaration",
            "field_declaration",
            "event_field_declaration",
            "enum_member_declaration",
            "global_statement",
            "local_declaration_statement",
            "expression_statement",
            "return_statement",
            "throw_statement",
            "yield_statement",
            "break_statement",
            "continue_statement",
            "goto_statement",
            "if_statement",
            "for_statement",
            "foreach_statement",
            "while_statement",
            "do_statement",
            "try_statement",
            "using_statement",
            "lock_statement",
            "fixed_statement",
            "checked_statement",
            "unsafe_statement",
            "switch_statement",
            "labeled_statement",
        ],
        bodies: &["accessor_list", "arrow_expression_clause"],
        scopes: &[
            ("namespace_declaration", Declares::Module),
            ("class_declaration", Declares::Class),
            ("struct_declaration", Declares::Class),
            ("record_declaration", Declares::Class),
            ("enum_declaration", Declares::Class),
            ("interface_declaration", Declares::Trait),
        ],
        declared,
        same_tree: false,
        continuation: "    ",
        check: directives,
    },
};

fn format(text: &str, width: u16) -> Result<String, Refusal> {
    sanu_format::csharp(text, width).map_err(|error| Refusal {
        problem: Problem::Formatter,
        detail: error.reason,
        from_line: Some(error.line),
        to_line: None,
    })
}

fn map(from: &Source, to: &Source) -> Result<Vec<Piece>, Refusal> {
    // Tree-sitter accepts a directive that shares its line with code. Keep
    // the shared reader's additional check on both sides, including layouts
    // supplied by callers or made by copying breaks.
    for (source, original) in [(from, true), (to, false)] {
        if source.text.contains('#') {
            let tree = super::code::parse(&CSHARP.rules, &source.text);
            directives(&source.text, &tree).map_err(|reason| {
                if original {
                    reason
                } else {
                    Refusal {
                        to_line: reason.from_line,
                        from_line: None,
                        ..reason
                    }
                }
            })?;
        }
    }
    let ranges =
        sanu_format::check::mapped_ranges(sanu_format::Language::CSharp, &from.text, &to.text)
            .map_err(|detail| Refusal {
                problem: Problem::Meaning,
                detail,
                from_line: None,
                to_line: None,
            })?;
    let mut pieces: Vec<Piece> = Vec::with_capacity(ranges.len());
    for (a, b) in ranges {
        // A display token can hold several grammar leaves, as a string or a
        // directive does. Ignore layout whitespace trimmed by the reader.
        let mut offset = 0;
        let mut i = from.tokens.partition_point(|t| t.range.end <= a.start);
        let mut j = to.tokens.partition_point(|t| t.range.end <= b.start);
        while offset < a.len() {
            let (Some(x), Some(y)) = (from.tokens.get(i), to.tokens.get(j)) else {
                break;
            };
            let start = offset
                .max(x.range.start.saturating_sub(a.start))
                .max(y.range.start.saturating_sub(b.start));
            let end = a
                .len()
                .min(x.range.end - a.start)
                .min(y.range.end - b.start);
            if start < end {
                let from_range = a.start + start..a.start + end;
                let to_range = b.start + start..b.start + end;
                // A directive or string can have unchanged spaces between its
                // grammar leaves. Those spaces have origins in the display token.
                if let Some(previous) = pieces.last_mut()
                    && previous.from_token == i
                    && previous.to_token == j
                    && previous.from.end <= from_range.start
                    && previous.to.end <= to_range.start
                    && let gap = &from.text[previous.from.end..from_range.start]
                    && gap.chars().all(char::is_whitespace)
                    && gap == &to.text[previous.to.end..to_range.start]
                {
                    previous.from.end = from_range.end;
                    previous.to.end = to_range.end;
                } else {
                    pieces.push(Piece {
                        from: from_range,
                        to: to_range,
                        from_token: i,
                        to_token: j,
                    });
                }
            }
            offset = end;
            i += usize::from(a.start + end == x.range.end);
            j += usize::from(b.start + end == y.range.end);
        }
    }
    Ok(pieces)
}

/// The line that opens each `#if` or `#elif` branch, from the `#` to the end of its
/// condition, as one token. The code in the branch is read as code.
fn branch_lines(_: &str, tree: &Tree) -> Spans {
    let mut found = vec![];
    let mut cursor = tree.walk();
    'tree: loop {
        let node = cursor.node();
        if matches!(node.kind(), "preproc_if" | "preproc_elif")
            && let Some(condition) = node.child_by_field_name("condition")
        {
            found.push((node.start_byte()..condition.end_byte(), Kind::String));
        }
        if !STRINGS.contains(&node.kind()) && cursor.goto_first_child() {
            continue;
        }
        while !cursor.goto_next_sibling() {
            if !cursor.goto_parent() {
                break 'tree;
            }
        }
    }
    Spans {
        whole: found,
        fixed: vec![],
    }
}

/// Refuses a directive that shares its line with code, which C# does not allow
/// and the grammar does not check, and code it cannot read inside an `#if`.
fn directives(text: &str, tree: &Tree) -> Result<(), Refusal> {
    if !text.contains('#') {
        return Ok(());
    }
    // Where the grammar went wrong, its nodes say little about directives.
    if tree.root_node().has_error() {
        return conditional(text, tree);
    }
    let refuse = |at: usize, detail: String| Refusal {
        problem: Problem::Unchecked,
        detail,
        from_line: Some(line_of(text, at)),
        to_line: None,
    };
    let mut cursor = tree.walk();
    'tree: loop {
        let node = cursor.node();
        if let Some(name) = directive(node) {
            let start = node.start_byte();
            let line_start = text[..start].rfind('\n').map_or(0, |at| at + 1);
            if !text[line_start..start].trim().is_empty() {
                return Err(refuse(start, format!("C# {name} after code on its line")));
            }
            let end = head_end(node);
            let line_end = text[start..].find('\n').map_or(text.len(), |at| start + at);
            if end > line_end {
                return Err(refuse(
                    start,
                    format!("C# {name} that goes on to the next line"),
                ));
            }
            let rest = text[end..line_end].trim();
            if !rest.is_empty() && !rest.starts_with("//") {
                return Err(refuse(
                    start,
                    format!("C# {name} with code after it on its line"),
                ));
            }
        }
        if !STRINGS.contains(&node.kind()) && cursor.goto_first_child() {
            continue;
        }
        while !cursor.goto_next_sibling() {
            if !cursor.goto_parent() {
                break 'tree;
            }
        }
    }
    Ok(())
}

/// Refuses a syntax error inside an `#if` with a reason that says so, as one branch
/// may make sense only with another. Any other error is the grammar's to report.
fn conditional(text: &str, tree: &Tree) -> Result<(), Refusal> {
    let error = first_error(tree);
    let Some(open) = conditional_around(text, error.start_byte()) else {
        return Ok(());
    };
    Err(Refusal {
        problem: Problem::Syntax,
        detail: format!(
            "C# cannot read the code inside the #if on line {}, \
             where a branch may make sense only with another",
            line_of(text, open)
        ),
        from_line: Some(error.start_position().row + 1),
        to_line: None,
    })
}

/// Kept whole by the reader, so a `#` inside one is no directive.
const STRINGS: [&str; 6] = [
    "string_literal",
    "verbatim_string_literal",
    "raw_string_literal",
    "interpolated_string_expression",
    "character_literal",
    "comment",
];

/// The `#if` or other directive a node starts, if it starts one.
fn directive(node: Node<'_>) -> Option<&'static str> {
    let kind = node.kind();
    let name = match kind {
        "preproc_if" => "#if",
        "preproc_elif" => "#elif",
        "#else" => "#else",
        "#endif" => "#endif",
        "preproc_region" => "#region",
        "preproc_endregion" => "#endregion",
        "preproc_line" => "#line",
        "preproc_pragma" => "#pragma",
        "preproc_nullable" => "#nullable",
        "preproc_error" => "#error",
        "preproc_warning" => "#warning",
        "preproc_define" => "#define",
        "preproc_undef" => "#undef",
        _ => return None,
    };
    Some(name)
}

/// Where the directive itself ends: after the condition of an `#if` or `#elif`,
/// and before the newline of a whole directive line.
fn head_end(node: Node<'_>) -> usize {
    match node.kind() {
        "preproc_if" | "preproc_elif" => node
            .child_by_field_name("condition")
            .map_or(node.start_byte(), |condition| condition.end_byte()),
        "#else" | "#endif" => node.end_byte(),
        _ => {
            let mut end = node.start_byte();
            let mut cursor = node.walk();
            for child in node.children(&mut cursor) {
                if child.kind() != "comment" {
                    end = end.max(child.end_byte());
                }
            }
            end
        }
    }
}

/// Where the innermost `#if` that holds this byte starts, read from the text, as
/// the tree may be broken there.
fn conditional_around(text: &str, at: usize) -> Option<usize> {
    let mut open: Vec<usize> = vec![];
    let mut start = 0;
    for line in text.split_inclusive('\n') {
        if start > at {
            break;
        }
        let word = line.trim_start().strip_prefix('#').map(|rest| {
            let rest = rest.trim_start();
            let end = rest
                .find(|c: char| !c.is_ascii_alphabetic())
                .unwrap_or(rest.len());
            &rest[..end]
        });
        match word {
            Some("if") => open.push(start),
            Some("endif") if start + line.len() <= at => {
                open.pop();
            }
            _ => {}
        }
        start += line.len();
    }
    open.last().copied()
}

fn line_of(text: &str, at: usize) -> usize {
    text[..at].matches('\n').count() + 1
}

/// An operator is named by its sign, and an indexer is `this`.
fn declared(node: Node<'_>, text: &str, kind: Declares) -> Option<Named> {
    let name = match node.kind() {
        "operator_declaration" => {
            let sign = node.child_by_field_name("operator")?;
            format!("operator {}", &text[sign.byte_range()])
        }
        "conversion_operator_declaration" => {
            let into = node.child_by_field_name("type")?;
            format!("operator {}", &text[into.byte_range()])
        }
        "indexer_declaration" => "this".to_string(),
        _ => return declarations::by_name(node, text, kind),
    };
    Some(Named {
        kind,
        name,
        key: None,
    })
}
