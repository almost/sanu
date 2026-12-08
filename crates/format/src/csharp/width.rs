//! Width checks and the narrow layout used for C# diffs.

use std::{collections::HashSet, ops::Range};

use ruff_formatter::{IndentWidth, format_element::TextWidth};

use super::SPEC;
use crate::{Language, Refusal, check, comments::Comments, tree};

const NORMAL_INDENT: u8 = 4;
const NARROW_INDENT: u8 = 2;
const MAX_LAYOUT_PASSES: usize = 8;

#[derive(Clone)]
struct Span {
    bytes: Range<usize>,
    kind: &'static str,
}

struct Layout<'a> {
    source: &'a str,
    spans: Vec<Span>,
    off: Vec<Range<usize>>,
    generated: bool,
    valid: bool,
}

/// A physical line that is wider than the reader's width. Byte offsets point
/// to the responsible span or, if a break is still needed, to the whole line.
pub struct Overrun {
    pub line: usize,
    pub bytes: Range<usize>,
    pub reason: &'static str,
}

const NEEDS_BREAK: &str = "breakable or unknown";

/// Checks width using the same syntax spans as the narrow layout.
pub fn audit(source: &str, width: u16) -> Result<Vec<Overrun>, Refusal> {
    let layout = Layout::new(source)?;
    Ok(layout.overruns(width).collect())
}

pub(crate) fn fit(source: &str, normal: String, width: u16) -> Result<String, Refusal> {
    let Some(first) = adjust(source, &normal, width)? else {
        return Ok(normal);
    };
    // Source trivia can change the normal layout. Find a fixed point or
    // choose the same representative every time we enter a layout cycle.
    let mut layouts = vec![(first, false)];
    for _ in 0..MAX_LAYOUT_PASSES {
        let (current, adjusted) = layouts.last_mut().unwrap();
        let normal = crate::format_spec(&SPEC, current, width)?;
        let candidate = adjust(current, &normal, width)?;
        *adjusted = candidate.is_some();
        let next = candidate.unwrap_or(normal);
        if next == *current {
            return Ok(next);
        }
        if let Some(start) = layouts.iter().position(|(text, _)| *text == next) {
            let mut best = None;
            for (text, adjusted) in layouts.drain(start..) {
                // Formatting this output must enter refinement again.
                if adjusted {
                    let (lines, columns, _) = Layout::new(&text)?.score(width);
                    let choice = ((lines, columns, text.len()), text);
                    if best.as_ref().is_none_or(|current| choice < *current) {
                        best = Some(choice);
                    }
                }
            }
            if let Some((_, text)) = best {
                return Ok(text);
            }
            break;
        }
        layouts.push((next, false));
    }
    Err(Refusal::new("the narrow layout did not settle", 1))
}

fn adjust(source: &str, normal: &str, width: u16) -> Result<Option<String>, Refusal> {
    if normal.lines().all(|line| columns(line) <= u32::from(width)) {
        return Ok(None);
    }
    let usual = Layout::new(normal)?;
    let (count, overflow, deep) = usual.score(width);
    if count == 0 || !usual.valid {
        return Ok(None);
    }
    if deep {
        let narrow = crate::format_with_indent(&SPEC, source, width, NARROW_INDENT)?;
        let layout = Layout::new(&narrow)?;
        let (narrow_count, narrow_overflow, _) = layout.score(width);
        if layout.valid
            && (narrow_count, narrow_overflow) < (count, overflow)
            && check::same_meaning(Language::CSharp, normal, &narrow).is_ok()
        {
            return Ok(Some(layout.reflow(width, NARROW_INDENT).unwrap_or(narrow)));
        }
    }
    Ok(usual.reflow(width, NORMAL_INDENT))
}

impl<'a> Layout<'a> {
    fn new(source: &'a str) -> Result<Self, Refusal> {
        let tree = tree::parse(&SPEC, source)?;
        let root = tree.root_node();
        let comments = Comments::from_tree(&SPEC, source, root);
        let mut off = Vec::new();
        let mut open = None;
        for comment in comments.all() {
            if comments.ends_off(comment, source) {
                if let Some(start) = open.take() {
                    off.push(start..comment.end());
                }
            } else if comments.starts_off(comment, source) {
                open.get_or_insert(comment.start());
            } else if comments.is_off(comment.owner, source) {
                off.push(
                    comments.start_with_leading(comment.owner, 0)
                        ..comments.end_with_trailing(comment.owner),
                );
            }
        }
        if let Some(start) = open {
            off.push(start..source.len());
        }
        off.sort_unstable_by_key(|span| span.start);
        // The C# printer copies a node as written when a comment attaches
        // across one of its tokens. A new line inside such a copy can receive
        // a fresh continuation indent every time it is formatted.
        let mut comment_crossings = HashSet::new();
        let mut checked = HashSet::new();
        for comment in comments.all() {
            let Some(parent) = comment.node.parent() else {
                continue;
            };
            if checked.insert(parent.id()) && comments.crosses_token(parent) {
                comment_crossings.insert(parent.id());
            }
            if comment.block
                && let Some(chain) = std::iter::successors(Some(parent), |node| node.parent())
                    .take_while(|node| {
                        matches!(
                            node.kind(),
                            "member_access_expression"
                                | "conditional_access_expression"
                                | "invocation_expression"
                                | "postfix_unary_expression"
                        )
                    })
                    .last()
            {
                comment_crossings.insert(chain.id());
            }
        }
        let mut spans = Vec::new();
        let mut cursor = root.walk();
        'walk: loop {
            let node = cursor.node();
            let kind = node.kind();
            if (SPEC.keep_inside)(kind)
                || node.child_count() == 0
                || comment_crossings.contains(&node.id())
            {
                if node.start_byte() < node.end_byte() {
                    let kind = if comment_crossings.contains(&node.id()) {
                        "comment-sensitive"
                    } else {
                        kind
                    };
                    spans.push(Span {
                        bytes: node.byte_range(),
                        kind,
                    });
                }
            } else if cursor.goto_first_child() {
                continue;
            }
            loop {
                if cursor.goto_next_sibling() {
                    break;
                }
                if !cursor.goto_parent() {
                    break 'walk;
                }
            }
        }
        Ok(Self {
            source,
            spans,
            off,
            generated: (SPEC.leave_alone)(source),
            valid: !root.has_error(),
        })
    }

    fn overruns(&self, width: u16) -> impl Iterator<Item = Overrun> + '_ {
        let mut start = 0;
        self.source
            .split_inclusive('\n')
            .enumerate()
            .filter_map(move |(number, line)| {
                let text = line.trim_end_matches(['\r', '\n']);
                let bytes = start..start + text.len();
                start += line.len();
                if columns(text) <= u32::from(width) {
                    return None;
                }
                let (bytes, reason) = self.reason(bytes, width);
                Some(Overrun {
                    line: number + 1,
                    bytes,
                    reason,
                })
            })
    }

    fn score(&self, width: u16) -> (usize, u64, bool) {
        let mut count = 0;
        let mut excess = 0;
        let mut deep = false;
        for row in self.overruns(width).filter(|row| row.reason == NEEDS_BREAK) {
            let text = &self.source[row.bytes];
            count += 1;
            excess += u64::from(columns(text) - u32::from(width));
            deep |= columns(text) - columns(text.trim_start()) >= u32::from(width) / 2;
        }
        (count, excess, deep)
    }

    fn reflow(&self, width: u16, step: u8) -> Option<String> {
        let mut output = String::with_capacity(self.source.len());
        let mut unchanged_from = 0;
        for row in self.overruns(width).filter(|row| row.reason == NEEDS_BREAK) {
            let Some(wrapped) = self.wrap_line(&row.bytes, u32::from(width), u32::from(step))
            else {
                continue;
            };
            output.push_str(&self.source[unchanged_from..row.bytes.start]);
            output.push_str(&wrapped);
            unchanged_from = row.bytes.end;
        }
        if unchanged_from == 0 {
            return None;
        }
        output.push_str(&self.source[unchanged_from..]);
        check::same_meaning(Language::CSharp, self.source, &output).ok()?;
        Some(output)
    }

    fn wrap_line(&self, line: &Range<usize>, width: u32, step: u32) -> Option<String> {
        let text = &self.source[line.clone()];
        let content = text.trim_start_matches([' ', '\t']);
        let start = line.end - content.len();
        let indent = columns(&self.source[line.start..start]);
        let spans = self.spans_in(line);
        if spans.iter().any(|span| span.bytes.start < line.start) {
            return None;
        }
        let seams: Vec<_> = spans
            .windows(2)
            .filter_map(|pair| {
                let (left, right) = (&pair[0], &pair[1]);
                let gap = &self.source[left.bytes.end..right.bytes.start];
                if !gap.bytes().all(|byte| matches!(byte, b' ' | b'\t')) {
                    return None;
                }
                // Whitespace between tokens can become a line break. Adjacent
                // punctuation needs care, especially the `?` in `?.` and `?[`.
                if !gap.is_empty()
                    || matches!(left.kind, "(" | "[" | "{" | "<" | "," | ";")
                    || (left.kind != "?"
                        && matches!(
                            right.kind,
                            "." | "->" | "(" | ")" | "[" | "]" | "<" | ">" | "," | ";"
                        ))
                    || (matches!(left.kind, "." | "->")
                        && columns(&self.source[right.bytes.clone()]) == width)
                {
                    Some((left.bytes.end, right.bytes.start))
                } else {
                    None
                }
            })
            .collect();

        let mut wrapped = String::new();
        let mut cursor = start;
        let mut column = indent;
        let mut seams = seams.as_slice();
        loop {
            let first_end = seams.first().map_or(line.end, |(end, _)| *end);
            let first_width = columns(&self.source[cursor..first_end]);
            if first_width > width {
                return None;
            }
            column = column.min(width - first_width);
            wrapped.push_str(&" ".repeat(column as usize));
            let rest = &self.source[cursor..line.end];
            if column + columns(rest) <= width {
                wrapped.push_str(rest);
                break;
            }
            let take = seams
                .iter()
                .take_while(|(end, _)| column + columns(&self.source[cursor..*end]) <= width)
                .count();
            let (before, after) = seams[take - 1];
            wrapped.push_str(&self.source[cursor..before]);
            wrapped.push('\n');
            cursor = after;
            column = indent.saturating_add(step);
            seams = &seams[take..];
        }
        (wrapped != text).then_some(wrapped)
    }

    fn reason(&self, line: Range<usize>, width: u16) -> (Range<usize>, &'static str) {
        let text = &self.source[line.clone()];
        if self.generated {
            return (line, "generated file");
        }
        if let Some(region) = self.off.iter().find(|region| overlaps(region, &line)) {
            return (region.clone(), "formatter is off");
        }
        if text.trim_start().starts_with('#') {
            return (line, "preprocessor directive");
        }
        let width = u32::from(width);
        for span in self.spans_in(&line) {
            if span.kind == "comment-sensitive" {
                continue;
            }
            let part = span.bytes.start.max(line.start)..span.bytes.end.min(line.end);
            if span.kind == "comment"
                && span.bytes.end > line.end
                && self.source[line.start..part.start].trim().is_empty()
            {
                // Moving the opener without its continuation would change
                // how the printer re-indents the inside of the comment.
                return (part, "multiline comment");
            }
            if columns(&self.source[part.clone()]) > width {
                let reason = if span.kind == "comment" {
                    "comment wider than width"
                } else if (SPEC.keep_inside)(span.kind) {
                    "literal wider than width"
                } else {
                    "token wider than width"
                };
                return (part, reason);
            }
        }
        (line, NEEDS_BREAK)
    }

    fn spans_in(&self, line: &Range<usize>) -> &[Span] {
        let first = self
            .spans
            .partition_point(|span| span.bytes.end <= line.start);
        let end = first + self.spans[first..].partition_point(|span| span.bytes.start < line.end);
        &self.spans[first..end]
    }
}

fn overlaps(a: &Range<usize>, b: &Range<usize>) -> bool {
    a.start < b.end && b.start < a.end
}

fn columns(text: &str) -> u32 {
    let indent = IndentWidth::try_from(NORMAL_INDENT).unwrap();
    TextWidth::from_text(text, indent)
        .width()
        .map_or(0, |width| width.value())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn narrow_indent_fits_deeply_nested_blocks() {
        let source = format!(
            "class C{{void M(){{{}Finish();{}}}}}",
            "if (ready) {".repeat(12),
            "}".repeat(12),
        );
        let wide = crate::csharp(&source, 100).unwrap();
        let narrow = crate::csharp(&source, 40).unwrap();
        assert!(wide.contains(&format!("\n{}Finish();", " ".repeat(56))));
        assert!(narrow.contains(&format!("\n{}Finish();", " ".repeat(28))));
        assert!(audit(&narrow, 40).unwrap().is_empty());
        assert_eq!(crate::csharp(&narrow, 40).unwrap(), narrow);
        check::same_meaning(Language::CSharp, &source, &narrow).unwrap();
    }

    #[test]
    fn audit_accounts_for_indivisible_tokens_and_off_regions() {
        let source = "class C\n{\n    // csharpier-ignore-start\n    int one = 1, two = 2, three = 3, four = 4;\n    // csharpier-ignore-end\n    int IdentifierLongerThanFortyColumnsCanNeverFit;\n}\n";
        let output = crate::csharp(source, 40).unwrap();
        assert!(output.contains("    int one = 1, two = 2, three = 3, four = 4;"));
        let rows = audit(&output, 40).unwrap();
        let reasons: Vec<_> = rows.iter().map(|row| row.reason).collect();
        assert_eq!(reasons, ["formatter is off", "token wider than width"]);
        assert_eq!(
            &output[rows[1].bytes.clone()],
            "IdentifierLongerThanFortyColumnsCanNeverFit"
        );
    }
}
