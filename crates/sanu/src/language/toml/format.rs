use super::{final_comma, inline_comment};
use crate::source::{Kind, Source};
use std::collections::HashMap;

pub(super) fn write(source: &Source, width: u16, breaks: &HashMap<usize, bool>) -> String {
    let mut writer = Writer {
        source,
        width: width.into(),
        breaks,
        out: String::new(),
    };
    let mut index = 0;
    while index < source.tokens.len() {
        writer.out.push_str(gap(source, index));
        index = writer.value(index, source.indent_at(source.tokens[index].range.start));
    }
    let end = source.tokens.last().map_or(0, |t| t.range.end);
    writer.out.push_str(&source.text[end..]);
    writer.out
}

// Outside arrays keep the author's whitespace, except around equals and after commas.
fn gap(s: &Source, i: usize) -> &str {
    let start = i.checked_sub(1).map_or(0, |p| s.tokens[p].range.end);
    let original = &s.text[start..s.tokens[i].range.start];
    if i == 0 || original.contains('\n') || s.tokens[i].kind == Kind::Comment {
        return original;
    }
    if s.token_text(i) == "=" || matches!(s.token_text(i - 1), "=" | ",") {
        return " ";
    }
    original
}

struct Writer<'a> {
    source: &'a Source,
    width: usize,
    breaks: &'a HashMap<usize, bool>,
    out: String,
}

impl Writer<'_> {
    fn value(&mut self, i: usize, indent: usize) -> usize {
        let s = self.source;
        let token = &s.tokens[i];
        if token.kind == Kind::Open
            && s.token_text(i) == "["
            && let Some(end) = token.mate
        {
            self.array(i, end, indent);
            return end + 1;
        }
        if token.kind == Kind::Open
            && s.token_text(i) == "{"
            && let Some(end) = token.mate
        {
            self.out.push('{');
            let mut j = i + 1;
            while j < end {
                self.out.push_str(gap(s, j));
                j = self.value(j, indent);
            }
            self.out.push_str(gap(s, end));
            self.out.push('}');
            return end + 1;
        }
        self.out.push_str(s.token_text(i));
        i + 1
    }

    // Measure a joined array including the spaces inside its nested values.
    fn fits(&self, start: usize, end: usize) -> bool {
        let s = self.source;
        let mut columns = self.out.rsplit('\n').next().unwrap_or("").chars().count();
        let mut prev = start;
        for i in start..=end {
            if final_comma(s, i) {
                continue;
            }
            let text = s.token_text(i);
            if s.tokens[i].kind == Kind::Comment || text.contains('\n') {
                return false;
            }
            if i != start {
                columns += if s.token_text(prev) == "[" || text == "]" || text == "," {
                    0
                } else if s.token_text(prev) == "," {
                    1
                } else {
                    gap(s, i).chars().count()
                };
            }
            columns += text.chars().count();
            if columns > self.width {
                return false;
            }
            prev = i;
        }
        true
    }

    fn newline(&mut self, indent: usize) {
        self.out.push('\n');
        self.out.extend(std::iter::repeat_n(' ', indent));
    }

    fn array(&mut self, start: usize, end: usize, indent: usize) {
        let s = self.source;
        let forced = s
            .direct(start + 1..end)
            .any(|i| s.tokens[i].kind == Kind::Comment);
        let expanded = end > start + 1
            && (forced
                || self
                    .breaks
                    .get(&start)
                    .copied()
                    .unwrap_or_else(|| !self.fits(start, end)));
        self.out.push('[');
        let mut i = start + 1;
        let mut has_element = false;
        while i < end {
            match s.tokens[i].kind {
                Kind::Comment => {
                    if inline_comment(s, i) {
                        self.out.push_str(gap(s, i));
                    } else {
                        self.newline(indent + 4);
                    }
                    self.out.push_str(s.token_text(i));
                    i += 1;
                }
                Kind::Comma => {
                    if expanded || !final_comma(s, i) {
                        if s.tokens[i - 1].kind == Kind::Comment {
                            self.newline(indent + 4);
                        }
                        self.out.push(',');
                    }
                    i += 1;
                }
                _ => {
                    if expanded {
                        self.newline(indent + 4);
                    } else if has_element {
                        self.out.push(' ');
                    }
                    i = self.value(i, indent + 4);
                    // Put the optional comma beside the final value even when
                    // a comment follows it, so the comment stays on its line.
                    if expanded && s.tokens[i..end].iter().all(|t| t.kind == Kind::Comment) {
                        self.out.push(',');
                    }
                    has_element = true;
                }
            }
        }
        if expanded {
            self.newline(indent);
        }
        self.out.push(']');
    }
}
