//! A safety check for the formatter: does the output mean what the input did?
//!
//! [`same_meaning`] parses both texts and requires:
//!
//! 1. The same tokens in the same order, including source bytes the grammar's
//!    scanner consumes without emitting a child. Comments are checked below.
//!    A language lists its allowed edits in [`Rules::edits`].
//! 2. The same tree of named nodes (kinds and nesting), comments left out.
//! 3. The same comments in the same order. A comment's text may differ only in
//!    trailing spaces on its lines and in the indent of the lines after its
//!    first (a block comment that was re-indented).
//! 4. A comment may move, but only across punctuation. Counting the code tokens
//!    before a comment, the count may differ between the two texts only if every
//!    token between the two positions is punctuation (`,` `;` `{` `}` and the
//!    like). A comment never crosses an identifier, keyword or literal, since
//!    that would change what it seems to describe. Comments never swap places.
//!
//! Either text failing to parse is an error.
//!
//! A language may also let the formatter reorder some runs of siblings, as
//! CSharpier sorts using directives and modifiers ([`Rules::reorder`]). Both
//! texts then read each such run in a fixed order, sorted by text, with the
//! comments travelling with their member.

use std::borrow::Cow;
use std::ops::Range;

use tree_sitter::{Node, Parser};

use crate::Language;

/// What a language lets the formatter change without changing the meaning.
pub struct Rules {
    /// The node kinds that are comments.
    pub comment_kinds: &'static [&'static str],
    /// Nodes whose full text matters, including spaces between children.
    pub literal_kinds: &'static [&'static str],
    /// A string whose direct interpolation children hold code. All other bytes are literal.
    pub interpolation: (&'static str, &'static str),
    pub edits: &'static [Edit],
    /// Whether a child of the given kind, under a parent of the given kind,
    /// belongs to a run of siblings the formatter may sort.
    pub reorder: fn(Node<'_>, Node<'_>) -> bool,
}

/// A change the formatter may make.
#[derive(Clone, Copy)]
pub enum Edit {
    /// A token that may be added or dropped where `allowed` says. Given the
    /// token and the next token that is not a comment.
    Optional {
        name: &'static str,
        allowed: fn(&Token, Option<&Token>) -> bool,
    },
    /// Text that may be written another way. Given the token's kind and text,
    /// it returns the text to compare, or `None` when it does not apply.
    Text {
        name: &'static str,
        normalise: fn(&str, &str) -> Option<String>,
    },
}

/// One token, including text the scanner consumed between children.
#[derive(Clone, Debug)]
pub struct Token {
    pub text: String,
    pub kind: String,
    /// The kind of the node that holds it.
    pub parent: String,
    /// Its line, counted from 1.
    pub line: usize,
    range: Range<usize>,
}

/// The rules for a language.
pub fn rules(language: Language) -> &'static Rules {
    match language {
        #[cfg(feature = "csharp")]
        Language::CSharp => &CSHARP,
        Language::Rust => &RUST,
    }
}

/// Rust allows no edit here: Šanû's own Rust check
/// (`sanu::language::rust_keeps_meaning`) decides what a layout may change.
static RUST: Rules = Rules {
    comment_kinds: &["line_comment", "block_comment"],
    literal_kinds: &["string_literal", "raw_string_literal", "char_literal"],
    interpolation: ("", ""),
    edits: &[],
    reorder: |_, _| false,
};

#[cfg(feature = "csharp")]
static CSHARP: Rules = Rules {
    comment_kinds: &["comment"],
    literal_kinds: &[
        "interpolation_format_clause",
        "string_literal",
        "character_literal",
        "verbatim_string_literal",
        "raw_string_literal",
    ],
    interpolation: ("interpolated_string_expression", "interpolation"),
    edits: &[
        Edit::Optional {
            name: "trailing comma",
            allowed: csharp_trailing_comma,
        },
        Edit::Text {
            name: "line endings inside a multi-line string",
            normalise: csharp_string_line_endings,
        },
    ],
    reorder: csharp_reorder,
};

#[cfg(feature = "csharp")]
/// CSharpier sorts the using directives of a file or namespace, moving the
/// preprocessor blocks among them after the rest, and the modifiers of a
/// declaration.
fn csharp_reorder(parent: Node<'_>, child: Node<'_>) -> bool {
    let list = matches!(parent.kind(), "compilation_unit" | "declaration_list");
    match child.kind() {
        "using_directive" => list,
        "preproc_if" => list && using_branches(child),
        "modifier" if parent.kind() == "lambda_expression" => parent
            .child_by_field_name("parameters")
            .is_some_and(|parameters| child.end_byte() <= parameters.start_byte()),
        "modifier" => matches!(
            parent.kind(),
            "class_declaration"
                | "struct_declaration"
                | "interface_declaration"
                | "record_declaration"
                | "enum_declaration"
                | "method_declaration"
                | "constructor_declaration"
                | "destructor_declaration"
                | "operator_declaration"
                | "conversion_operator_declaration"
                | "local_function_statement"
                | "property_declaration"
                | "indexer_declaration"
                | "event_declaration"
                | "accessor_declaration"
                | "field_declaration"
                | "event_field_declaration"
                | "delegate_declaration"
        ),
        _ => false,
    }
}

#[cfg(feature = "csharp")]
/// Only a conditional containing imports can move after an unconditional import.
/// A block with a definition or declaration stays in source order.
fn using_branches(node: Node<'_>) -> bool {
    let condition = node.child_by_field_name("condition");
    let mut cursor = node.walk();
    node.named_children(&mut cursor).all(|child| {
        Some(child) == condition
            || match child.kind() {
                "using_directive" | "comment" => true,
                "preproc_if" | "preproc_elif" | "preproc_else" => using_branches(child),
                _ => false,
            }
    })
}

#[cfg(feature = "csharp")]
/// A comma before the `}` or `]` that closes a list, initialiser, enum or
/// attribute list. A `,` in `int[,]` is not one: its parent is not in the list.
fn csharp_trailing_comma(token: &Token, next: Option<&Token>) -> bool {
    token.kind == ","
        && next.is_some_and(|next| next.text == "}" || next.text == "]")
        && matches!(
            token.parent.as_str(),
            "initializer_expression"
                | "anonymous_object_creation_expression"
                | "enum_member_declaration_list"
                | "switch_expression"
                | "property_pattern_clause"
                | "list_pattern"
                | "with_expression"
                | "collection_expression"
                | "attribute_list"
        )
}

#[cfg(feature = "csharp")]
fn csharp_string_line_endings(kind: &str, text: &str) -> Option<String> {
    let multi_line_string = matches!(
        kind,
        "verbatim_string_literal"
            | "raw_string_literal"
            | "raw_string_content"
            | "string_content"
            | "string_literal_content"
    );
    (multi_line_string && text.contains("\r\n")).then(|| text.replace("\r\n", "\n"))
}

/// Checks that AFTER means what BEFORE meant. The error names the first
/// difference and its line in AFTER.
pub fn same_meaning(language: Language, before: &str, after: &str) -> Result<(), String> {
    checked(language, before, after).map(|_| ())
}

/// The byte ranges of one piece of text in two layouts.
pub type RangePair = (Range<usize>, Range<usize>);

/// The equal byte ranges verified by the same checks as [`same_meaning`].
/// They are ordered by AFTER, including the original places of sorted siblings.
pub fn mapped_ranges(
    language: Language,
    before: &str,
    after: &str,
) -> Result<Vec<RangePair>, String> {
    let (left, right) = checked(language, before, after)?;
    let mut pairs = Vec::with_capacity(left.edited.len() + left.comments.len());
    let mut add = |a: &Token, b: &Token| {
        let x = &before[a.range.clone()];
        let y = &after[b.range.clone()];
        if x == y {
            pairs.push((a.range.clone(), b.range.clone()));
        } else {
            // Reindented comment lines and CRLF in literals have equal content.
            // Map only the bytes shared by the two lines.
            let comment = rules(language).comment_kinds.contains(&a.kind.as_str());
            pairs.extend(
                line_ranges(a.range.start, x, comment)
                    .zip(line_ranges(b.range.start, y, comment))
                    .filter(|(a, b)| !a.is_empty() && before[a.clone()] == after[b.clone()]),
            );
        }
    };
    for (a, b) in left.edited.iter().zip(&right.edited) {
        add(a, b);
    }
    for ((a, _), (b, _)) in left.comments.iter().zip(&right.comments) {
        add(a, b);
    }
    // A comma present on both sides keeps its origin. A comma on one side
    // alone has no partner.
    let mut other = right.optional.iter().peekable();
    for (a, at) in &left.optional {
        while other.peek().is_some_and(|(_, pos)| pos < at) {
            other.next();
        }
        if let Some((b, _)) = other.next_if(|(_, pos)| pos == at) {
            add(a, b);
        }
    }
    pairs.sort_unstable_by_key(|(_, range)| range.start);
    Ok(pairs)
}

fn line_ranges(mut start: usize, text: &str, comment: bool) -> impl Iterator<Item = Range<usize>> {
    text.split_inclusive('\n').map(move |line| {
        let mut body = line.trim_end_matches(['\r', '\n']);
        let mut at = start;
        if comment {
            at += body.len() - body.trim_start().len();
            body = body.trim();
        }
        start += line.len();
        at..at + body.len()
    })
}

fn checked(language: Language, before: &str, after: &str) -> Result<(Parsed, Parsed), String> {
    let rules = rules(language);
    let before = Parsed::read(language, rules, "the original", before)?;
    let after = Parsed::read(language, rules, "the result", after)?;

    // 1. The code tokens.
    let left = &before.edited;
    let right = &after.edited;
    for (a, b) in left.iter().zip(right) {
        if a.text != b.text {
            return Err(format!(
                "line {}: expected `{}` but found `{}`",
                b.line,
                short(&a.text),
                short(&b.text)
            ));
        }
        if (a.kind == SCANNER || b.kind == SCANNER) && (a.kind != b.kind || a.parent != b.parent) {
            return Err(format!(
                "line {}: `{}` changed grammar context ({} in {}, now {} in {})",
                b.line,
                short(&b.text),
                a.kind,
                a.parent,
                b.kind,
                b.parent
            ));
        }
    }
    if left.len() != right.len() {
        return Err(if left.len() > right.len() {
            let lost = &left[right.len()];
            let line = right.last().map_or(1, |token| token.line);
            format!(
                "line {line}: the token `{}` (line {} before) was dropped",
                short(&lost.text),
                lost.line
            )
        } else {
            let extra = &right[left.len()];
            format!(
                "line {}: the extra token `{}`",
                extra.line,
                short(&extra.text)
            )
        });
    }

    // 2. The tree of named nodes.
    compare_trees(
        rules,
        (before.tree.root_node(), &before.source),
        (after.tree.root_node(), &after.source),
    )?;

    // 3. The comments, in order.
    if before.comments.len() != after.comments.len() {
        return Err(if before.comments.len() > after.comments.len() {
            let lost = &before.comments[after.comments.len()];
            format!(
                "line {}: the comment on line {} before was dropped",
                after.comments.last().map_or(1, |comment| comment.0.line),
                lost.0.line
            )
        } else {
            let extra = &after.comments[before.comments.len()];
            format!("line {}: an extra comment", extra.0.line)
        });
    }
    for (a, b) in before.comments.iter().zip(&after.comments) {
        if !same_comment(&a.0.text, &b.0.text) {
            return Err(format!(
                "line {}: the comment `{}` is not the one that was there (`{}`)",
                b.0.line,
                short(&b.0.text),
                short(&a.0.text)
            ));
        }
    }

    // 4. Each comment may cross only punctuation.
    for (a, b) in before.comments.iter().zip(&after.comments) {
        let (low, high) = (a.1.min(b.1), a.1.max(b.1));
        // Both sides hold the same code tokens now, so either list will do.
        let crossed = &before.edited[low..high];
        if let Some(token) = crossed.iter().find(|token| !is_punctuation(&token.text)) {
            return Err(format!(
                "line {}: a comment moved across `{}`",
                b.0.line,
                short(&token.text)
            ));
        }
    }
    Ok((before, after))
}

struct Parsed {
    tree: tree_sitter::Tree,
    source: String,
    /// The code tokens with allowed edits applied.
    edited: Vec<Token>,
    /// Each comment, with the number of edited code tokens before it.
    comments: Vec<(Token, usize)>,
    optional: Vec<(Token, usize)>,
}

impl Parsed {
    fn read(language: Language, rules: &Rules, name: &str, source: &str) -> Result<Parsed, String> {
        let spec = language.spec();
        let mut parser = Parser::new();
        parser
            .set_language(&(spec.grammar)())
            .map_err(|error| format!("cannot load the {} grammar: {error}", spec.name))?;
        let tree = parser
            .parse(source, None)
            .ok_or_else(|| format!("the parser gave up on {name}"))?;
        if let Err(refusal) = crate::tree::refuse_errors(tree.root_node()) {
            return Err(format!(
                "{name} does not parse, line {}: {}",
                refusal.line, refusal.reason
            ));
        }
        let mut leaves = Vec::new();
        let root = tree.root_node();
        // The parser skips a leading UTF-8 BOM and format_spec drops it.
        let prefix = &source[..root.start_byte()];
        let start = prefix.len() - prefix.strip_prefix('\u{feff}').unwrap_or(prefix).len();
        collect_gap(source, start..root.start_byte(), 1, "", &mut leaves);
        collect(rules, root, source, &mut leaves);
        collect_gap(
            source,
            root.end_byte()..source.len(),
            root.end_position().row + 1,
            "",
            &mut leaves,
        );
        let mut all_code = Vec::new();
        let mut comments = Vec::new();
        for token in leaves {
            if rules.comment_kinds.contains(&token.kind.as_str()) {
                comments.push((token, all_code.len()));
            } else {
                all_code.push(token);
            }
        }
        let (edited, positions, optional) = apply_edits(rules, &all_code);
        for comment in &mut comments {
            comment.1 = positions[comment.1];
        }
        Ok(Parsed {
            tree,
            source: source.to_string(),
            edited,
            comments,
            optional,
        })
    }
}

const SCANNER: &str = "scanner token";

/// The scanner can consume punctuation without giving it a syntax node.
fn collect_gap(source: &str, range: Range<usize>, line: usize, parent: &str, out: &mut Vec<Token>) {
    let mut start = range.start;
    for (row, text) in source[range].split('\n').enumerate() {
        let mut rest = text.trim_start();
        while !rest.is_empty() {
            let end = rest.find(char::is_whitespace).unwrap_or(rest.len());
            let word = &rest[..end];
            let at = start + text.len() - rest.len();
            out.push(Token {
                text: word.to_string(),
                kind: SCANNER.to_string(),
                parent: parent.to_string(),
                line: line + row,
                range: at..at + word.len(),
            });
            rest = rest[end..].trim_start();
        }
        start += text.len() + 1;
    }
}

/// Every token under NODE, including gaps before, between and after children.
fn collect(rules: &Rules, node: Node<'_>, source: &str, out: &mut Vec<Token>) {
    if node.kind() == rules.interpolation.0 {
        let mut cursor = node.walk();
        let mut at = node.start_byte();
        let mut line = node.start_position().row + 1;
        let literal = |range: Range<usize>, line: usize, out: &mut Vec<Token>| {
            if !range.is_empty() {
                out.push(Token {
                    text: source[range.clone()].to_owned(),
                    kind: "string_content".to_owned(),
                    parent: node.kind().to_owned(),
                    line,
                    range,
                });
            }
        };
        for hole in node
            .children(&mut cursor)
            .filter(|n| n.kind() == rules.interpolation.1)
        {
            literal(at..hole.start_byte(), line, out);
            collect(rules, hole, source, out);
            at = hole.end_byte();
            line = hole.end_position().row + 1;
        }
        literal(at..node.end_byte(), line, out);
        return;
    }
    if node.child_count() == 0 || rules.literal_kinds.contains(&node.kind()) {
        let text = &source[node.byte_range()];
        if !text.is_empty() {
            out.push(Token {
                text: text.to_string(),
                kind: node.kind().to_string(),
                parent: node.parent().map_or("", |parent| parent.kind()).to_string(),
                line: node.start_position().row + 1,
                range: node.byte_range(),
            });
        }
        return;
    }
    let mut cursor = node.walk();
    let mut end = node.start_byte();
    let mut line = node.start_position().row + 1;
    // Reordering only crosses whitespace. Keep each gap in its source slot
    // as the children of a sortable run are visited in their canonical order.
    for (original, child) in node
        .children(&mut cursor)
        .zip(ordered_children(rules, node, source))
    {
        collect_gap(source, end..original.start_byte(), line, node.kind(), out);
        collect(rules, child, source, out);
        end = original.end_byte();
        line = original.end_position().row + 1;
    }
    collect_gap(source, end..node.end_byte(), line, node.kind(), out);
}

/// The children of NODE, comments included, with each run of siblings the
/// language may reorder put in a fixed order with their attached comments.
fn ordered_children<'a>(rules: &Rules, node: Node<'a>, source: &str) -> Vec<Node<'a>> {
    let mut cursor = node.walk();
    let children: Vec<Node<'a>> = node.children(&mut cursor).collect();
    let movable = |child: Node<'a>| (rules.reorder)(node, child);
    let comment = |child: Node<'a>| {
        rules.comment_kinds.contains(&child.kind())
            && !source[child.byte_range()].contains("csharpier-ignore")
    };
    let mut out = Vec::with_capacity(children.len());
    let mut i = 0;
    while i < children.len() {
        if !movable(children[i]) {
            out.push(children[i]);
            i += 1;
            continue;
        }
        let mut groups = Vec::new();
        let mut start = i;
        loop {
            let member = children[i];
            i += 1;
            // A comment on the same line follows its member when that member
            // moves. A comment on its own line belongs to the next member.
            while i < children.len()
                && comment(children[i])
                && children[i].start_position().row == children[i - 1].end_position().row
            {
                i += 1;
            }
            let key = if member.kind() == "preproc_if" {
                // Leave conditional blocks in their order relative to each other.
                (true, String::new())
            } else {
                (
                    false,
                    source[member.byte_range()].split_whitespace().collect(),
                )
            };
            groups.push((key, start..i));
            start = i;
            let mut next = i;
            while next < children.len() && comment(children[next]) {
                next += 1;
            }
            if next >= children.len()
                || !movable(children[next])
                || !children[i - 1..=next].windows(2).all(|pair| {
                    source[pair[0].end_byte()..pair[1].start_byte()]
                        .trim()
                        .is_empty()
                })
            {
                break;
            }
            i = next;
        }
        groups.sort_by(|a, b| a.0.cmp(&b.0));
        for (_, range) in groups {
            out.extend_from_slice(&children[range]);
        }
    }
    out
}

/// Drops the tokens an optional edit allows to come or go, and writes each
/// token's text in the form the text edits compare.
fn apply_edits(rules: &Rules, tokens: &[Token]) -> (Vec<Token>, Vec<usize>, Vec<(Token, usize)>) {
    let mut out = Vec::with_capacity(tokens.len());
    let mut positions = Vec::with_capacity(tokens.len() + 1);
    let mut optional = Vec::new();
    for (index, token) in tokens.iter().enumerate() {
        let next = tokens.get(index + 1);
        let droppable = rules.edits.iter().any(|edit| match edit {
            Edit::Optional { allowed, .. } => allowed(token, next),
            Edit::Text { .. } => false,
        });
        positions.push(out.len());
        if droppable {
            optional.push((token.clone(), out.len()));
            continue;
        }
        let mut token = token.clone();
        for edit in rules.edits {
            if let Edit::Text { normalise, .. } = edit
                && let Some(text) = normalise(&token.kind, &token.text)
            {
                token.text = text;
            }
        }
        out.push(token);
    }
    positions.push(out.len());
    (out, positions, optional)
}

/// The named children of NODE that are not comments, in the order
/// [`ordered_children`] gives.
fn named_children<'a>(rules: &Rules, node: Node<'a>, source: &str) -> Vec<Node<'a>> {
    ordered_children(rules, node, source)
        .into_iter()
        .filter(|child| child.is_named() && !rules.comment_kinds.contains(&child.kind()))
        .collect()
}

fn compare_trees(
    rules: &Rules,
    (a, a_source): (Node<'_>, &str),
    (b, b_source): (Node<'_>, &str),
) -> Result<(), String> {
    let line = b.start_position().row + 1;
    if a.kind() != b.kind() {
        return Err(format!(
            "line {line}: expected a `{}` but found a `{}`",
            a.kind(),
            b.kind()
        ));
    }
    let left = named_children(rules, a, a_source);
    let right = named_children(rules, b, b_source);
    for (x, y) in left.iter().zip(&right) {
        compare_trees(rules, (*x, a_source), (*y, b_source))?;
    }
    if left.len() != right.len() {
        return Err(format!(
            "line {line}: a `{}` has {} parts, expected {}",
            b.kind(),
            right.len(),
            left.len()
        ));
    }
    Ok(())
}

/// Comments match when they agree but for trailing spaces on each line and the
/// indent of every line after the first.
fn same_comment(a: &str, b: &str) -> bool {
    let (mut left, mut right) = (a.lines(), b.lines());
    if left.next().map(str::trim_end) != right.next().map(str::trim_end) {
        return false;
    }
    loop {
        match (left.next(), right.next()) {
            (None, None) => return true,
            (Some(x), Some(y)) if x.trim() == y.trim() => {}
            _ => return false,
        }
    }
}

fn is_punctuation(text: &str) -> bool {
    !text.is_empty()
        && text
            .chars()
            .all(|c| !(c.is_alphanumeric() || matches!(c, '_' | '"' | '\'' | '@' | '$')))
}

fn short(text: &str) -> Cow<'_, str> {
    if text.chars().count() > 40 {
        Cow::Owned(text.chars().take(40).collect::<String>() + "...")
    } else {
        Cow::Borrowed(text)
    }
}
