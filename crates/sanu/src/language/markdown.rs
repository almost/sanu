//! Parser-checked, restricted Markdown paragraph layout.
use crate::marks::Marks;
use crate::source::Source;
use pulldown_cmark::{Event, LinkType, Options, Parser, Tag, TagEnd};
use std::ops::Range;
use unicode_width::UnicodeWidthStr;

pub(super) struct Markdown;

impl super::Plugin for Markdown {
    fn read(&self, text: &str) -> Source {
        tokens(text)
    }

    fn format(&self, text: &str, width: u16) -> Result<String, super::Refusal> {
        layout(text, usize::from(width)).map_err(|why| why.reason(text, None))
    }

    fn same_meaning(&self, from: &Source, to: &Source) -> Result<(), super::Refusal> {
        check(&from.text, &to.text).map_err(|why| why.reason(&from.text, Some(&to.text)))
    }

    // Identical wide layouts still fold if a narrower wrap fails.
    fn as_written_folds(&self) -> bool {
        true
    }

    fn independent_layouts(&self) -> bool {
        true
    }

    fn relayout(&self, old: &Source, new: &Source, marks: &Marks, width: u16) -> Option<String> {
        let links = marks
            .links
            .iter()
            .map(|link| (link.old.clone(), link.new.clone()));
        let candidate = borrow_breaks(&old.text, &new.text, links).ok()?;
        // A longer changed word may no longer fit beside the borrowed words.
        let original_overflows: std::collections::HashSet<_> = old
            .text
            .lines()
            .filter(|line| line.width() > usize::from(width))
            .collect();
        let fits = candidate
            .lines()
            .all(|line| line.width() <= usize::from(width) || original_overflows.contains(line));
        fits.then_some(candidate)
    }
}

impl Refusal {
    fn reason(self, original: &str, candidate: Option<&str>) -> super::Refusal {
        let line = |text: &str, offset: usize| {
            1 + text.as_bytes()[..offset]
                .iter()
                .filter(|&&byte| byte == b'\n')
                .count()
        };
        super::Refusal {
            problem: super::Problem::Meaning,
            detail: self.detail,
            from_line: Some(line(original, self.old_offset)),
            to_line: candidate.map(|text| line(text, self.new_offset)),
        }
    }
}

fn options() -> Options {
    Options::ENABLE_TABLES
        | Options::ENABLE_YAML_STYLE_METADATA_BLOCKS
        | Options::ENABLE_PLUSES_DELIMITED_METADATA_BLOCKS
        | Options::ENABLE_TASKLISTS
        | Options::ENABLE_STRIKETHROUGH
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Gap {
    pub(super) range: Range<usize>,
    pub(super) paragraph: usize,
}
#[derive(Clone, Debug, Default)]
pub(super) struct Document {
    pub(super) paragraphs: Vec<Range<usize>>,
    pub(super) prefixes: Vec<String>,
    pub(super) gaps: Vec<Gap>,
    pub(super) code_blocks: Vec<Range<usize>>,
    markup: Vec<Range<usize>>,
    inline_html_starts: Vec<usize>,
    pub(super) link_destinations: Vec<Range<usize>>,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Refusal {
    pub(super) detail: String,
    pub(super) old_offset: usize,
    pub(super) new_offset: usize,
}

fn inline(tag: &Tag<'_>) -> bool {
    matches!(
        tag,
        Tag::Link { .. } | Tag::Image { .. } | Tag::Emphasis | Tag::Strong | Tag::Strikethrough
    )
}

impl Document {
    fn start_paragraph(&mut self, text: &str, range: Range<usize>) -> usize {
        let line = text[..range.start].rsplit('\n').next().unwrap();
        let prefix = line
            .chars()
            .take_while(|c| " >\t-+*0123456789.)".contains(*c))
            .map(|c| if c == '>' || c == '\t' { c } else { ' ' })
            .collect();
        let index = self.paragraphs.len();
        self.paragraphs.push(range);
        self.prefixes.push(prefix);
        index
    }
}

fn destination(text: &str, from: usize, end: usize) -> Option<Range<usize>> {
    let suffix = text.get(from..end)?;
    let mut tail = suffix.trim_start_matches([' ', '\t', '\n', '\r']);
    if suffix[..suffix.len() - tail.len()].contains('\n') {
        tail = tail.trim_start_matches(['>', ' ', '\t']);
    }
    let angle = tail.starts_with('<');
    let start = end - tail.len() + usize::from(angle);
    let mut escaped = false;
    let mut nested = 0usize;
    for (i, c) in text[start..end].char_indices() {
        if escaped {
            escaped = false;
            continue;
        }
        if c == '\\' {
            escaped = true;
            continue;
        }
        if angle {
            if c == '>' {
                return Some(start..start + i);
            }
        } else {
            if c.is_ascii_whitespace() || (c == ')' && nested == 0) {
                return Some(start..start + i);
            }
            if c == '(' {
                nested += 1;
            }
            if c == ')' {
                nested -= 1;
            }
        }
    }
    (!angle).then_some(start..end)
}

fn reference_label_end(definition: &str) -> Option<usize> {
    let mut escaped = false;
    for (i, c) in definition.char_indices() {
        if escaped {
            escaped = false;
        } else if c == '\\' {
            escaped = true;
        } else if definition[i..].starts_with("]:") {
            return Some(i);
        }
    }
    None
}

/// Tight list items omit paragraph events. Their direct inline children form a paragraph.
pub(super) fn read(text: &str) -> Document {
    let mut doc = Document::default();
    let mut blocks = Vec::new();
    let mut paragraph = None;
    let mut soft: Option<usize> = None;
    let mut links = Vec::new();
    let mut auto = 0;
    let parser = Parser::new_ext(text, options());
    for (_, definition) in parser.reference_definitions().iter() {
        let span = &definition.span;
        if let Some(end) = reference_label_end(&text[span.clone()]) {
            let close = span.start + end;
            doc.markup
                .extend([span.start..span.start + 1, close..close + 1]);
            if let Some(dest) = destination(text, close + 2, span.end) {
                doc.link_destinations.push(dest);
            }
        }
    }
    for (event, range) in parser.into_offset_iter() {
        let source = &text[range.clone()];
        match &event {
            Event::Start(Tag::Emphasis | Tag::Strong | Tag::Strikethrough) | Event::Code(_) => {
                let len = match &event {
                    Event::Start(Tag::Emphasis) => 1,
                    Event::Start(Tag::Strong) => 2,
                    Event::Start(Tag::Strikethrough) => {
                        source.bytes().take_while(|&b| b == b'~').count().min(2)
                    }
                    _ => source.bytes().take_while(|&b| b == b'`').count(),
                };
                doc.markup
                    .extend([range.start..range.start + len, range.end - len..range.end]);
            }
            Event::Start(Tag::Item) => {
                let digits = source.bytes().take_while(u8::is_ascii_digit).count();
                if matches!(
                    source.as_bytes().get(digits),
                    Some(b'-' | b'+' | b'*' | b'.' | b')')
                ) {
                    doc.markup.push(range.start..range.start + digits + 1);
                }
            }
            Event::Start(Tag::Heading { .. }) => {
                let hashes = source.bytes().take_while(|&b| b == b'#').count();
                if hashes > 0 {
                    doc.markup.push(range.start..range.start + hashes);
                }
            }
            Event::Start(Tag::BlockQuote(_)) if source.starts_with('>') => {
                doc.markup.push(range.start..range.start + 1);
            }
            _ => {}
        }
        if let Event::Start(tag) = &event
            && !inline(tag)
        {
            blocks.push(tag.to_end());
            paragraph = if matches!(tag, Tag::Paragraph) {
                Some(doc.start_paragraph(text, range.clone()))
            } else {
                None
            };
            if matches!(tag, Tag::CodeBlock(_)) {
                doc.code_blocks.push(range);
            }
            soft = None;
            continue;
        }
        if let Event::End(tag) = &event
            && blocks.last() == Some(tag)
        {
            blocks.pop();
            paragraph = None;
            soft = None;
            continue;
        }

        if paragraph.is_none() && blocks.last() == Some(&TagEnd::Item) {
            paragraph = Some(doc.start_paragraph(text, range.clone()));
        }
        if let Some(n) = paragraph {
            doc.paragraphs[n].end = doc.paragraphs[n].end.max(range.end);
        }
        if let Some(i) = soft.take() {
            let end = doc.gaps[i].range.end;
            if range.start >= end {
                let prefix = &text[end..range.start];
                doc.gaps[i].range.end += prefix
                    .bytes()
                    .take_while(|b| matches!(b, b' ' | b'\t' | b'>'))
                    .count();
            }
        }
        match event {
            Event::End(TagEnd::Link | TagEnd::Image) => {
                let (kind, after_label) = links.pop().unwrap();
                if kind == LinkType::Inline {
                    if let Some(at) = text.get(after_label..range.end).and_then(|s| s.find("](")) {
                        let separator = after_label + at;
                        doc.markup
                            .extend([separator..separator + 2, range.end - 1..range.end]);
                        if let Some(dest) = destination(text, separator + 2, range.end) {
                            if text.as_bytes()[dest.start - 1] == b'<' {
                                doc.markup
                                    .extend([dest.start - 1..dest.start, dest.end..dest.end + 1]);
                            }
                            doc.link_destinations.push(dest);
                        }
                    }
                } else if matches!(kind, LinkType::Autolink | LinkType::Email) {
                    auto -= 1;
                    doc.link_destinations.push(range.start + 1..range.end - 1);
                }
            }
            Event::Start(Tag::Link { link_type, .. } | Tag::Image { link_type, .. }) => {
                let opener = if source.starts_with("![") { 2 } else { 1 };
                doc.markup.push(range.start..range.start + opener);
                if link_type != LinkType::Inline {
                    doc.markup.push(range.end - 1..range.end);
                }
                links.push((link_type, range.start + opener));
                if matches!(link_type, LinkType::Autolink | LinkType::Email) {
                    auto += 1;
                }
                continue;
            }
            Event::InlineHtml(_) => doc.inline_html_starts.push(range.start),
            Event::Text(_) if paragraph.is_some() && auto == 0 => {
                let mut i = range.start;
                while i < range.end {
                    let start = i;
                    while i < range.end && matches!(text.as_bytes()[i], b' ' | b'\t') {
                        i += 1;
                    }
                    if i > start {
                        doc.gaps.push(Gap {
                            range: start..i,
                            paragraph: paragraph.unwrap(),
                        });
                    } else {
                        i += 1;
                    }
                }
            }
            Event::SoftBreak if paragraph.is_some() && auto == 0 => {
                let mut start = range.start;
                while start > 0 && matches!(text.as_bytes()[start - 1], b' ' | b'\t' | b'\r') {
                    start -= 1;
                }
                doc.gaps
                    .pop_if(|g| g.range.start == start && g.range.end <= range.start);
                soft = Some(doc.gaps.len());
                doc.gaps.push(Gap {
                    range: start..range.end,
                    paragraph: paragraph.unwrap(),
                });
            }
            _ => {}
        }
        if let Some((_, after_label)) = links.last_mut() {
            *after_label = (*after_label).max(range.end);
        }
    }
    doc.link_destinations.sort_by_key(|r| r.start);
    doc
}

fn normalized(text: &str) -> Vec<(Event<'_>, usize)> {
    let mut events = Vec::new();
    let mut buffer = String::new();
    let mut start = 0;
    for (event, range) in Parser::new_ext(text, options()).into_offset_iter() {
        if buffer.is_empty() {
            start = range.start;
        }
        match event {
            Event::Text(t) => buffer.push_str(&t),
            Event::SoftBreak => buffer.push(' '),
            other => {
                if !buffer.is_empty() {
                    let mut last_space = false;
                    let words: String = buffer
                        .chars()
                        .filter_map(|c| {
                            let space = matches!(c, ' ' | '\t');
                            let keep = !space || !last_space;
                            last_space = space;
                            keep.then_some(if space { ' ' } else { c })
                        })
                        .collect();
                    events.push((Event::Text(words.into()), start));
                    buffer.clear();
                }
                events.push((other, range.start))
            }
        }
    }
    events
}

/// Reject a layout that changes parsed Markdown or changes bytes outside paragraph gaps.
pub(super) fn check(original: &str, candidate: &str) -> Result<(), Refusal> {
    // Compare the bytes between gaps as well as the parsed events. The parser
    // discards some source spelling, including the form of a hard break.
    let old = read(original);
    let new = read(candidate);
    let (mut old_at, mut new_at) = (0, 0);
    for i in 0..=old.gaps.len().max(new.gaps.len()) {
        let old_gap = old.gaps.get(i).map(|g| g.range.clone());
        let new_gap = new.gaps.get(i).map(|g| g.range.clone());
        let old_end = old_gap.as_ref().map_or(original.len(), |r| r.start);
        let new_end = new_gap.as_ref().map_or(candidate.len(), |r| r.start);
        let old_chunk = &original.as_bytes()[old_at..old_end];
        let new_chunk = &candidate.as_bytes()[new_at..new_end];
        if old_chunk != new_chunk || old_gap.is_some() != new_gap.is_some() {
            let common = old_chunk
                .iter()
                .zip(new_chunk)
                .take_while(|(a, b)| a == b)
                .count();
            return Err(Refusal {
                detail: "Source changed outside paragraph gaps".into(),
                old_offset: old_at + common,
                new_offset: new_at + common,
            });
        }
        let (Some(a), Some(b)) = (old_gap, new_gap) else {
            break;
        };
        let (from, to) = (&original[a.clone()], &candidate[b.clone()]);
        if from != to && !from.contains('\n') && !to.contains('\n') {
            return Err(Refusal {
                detail: "Whitespace changed within a line".into(),
                old_offset: a.start,
                new_offset: b.start,
            });
        }
        (old_at, new_at) = (a.end, b.end);
    }
    let a = normalized(original);
    let b = normalized(candidate);
    for i in 0..a.len().max(b.len()) {
        if a.get(i).map(|x| &x.0) != b.get(i).map(|x| &x.0) {
            return Err(Refusal {
                detail: "Markdown events changed".into(),
                old_offset: a.get(i).map_or(original.len(), |x| x.1),
                new_offset: b.get(i).map_or(candidate.len(), |x| x.1),
            });
        }
    }
    Ok(())
}

impl Document {
    fn unsafe_start(&self, offset: usize, word: &str) -> bool {
        if word.starts_with('<') && self.inline_html_starts.binary_search(&offset).is_ok() {
            return true;
        }
        if word.starts_with(['#', '>', '|']) || word.starts_with("```") || word.starts_with("~~~") {
            return true;
        }
        let marker = word.trim_end();
        if matches!(marker, "-" | "+" | "*")
            || (!marker.is_empty()
                && (marker.bytes().all(|b| b == b'=') || marker.bytes().all(|b| b == b'-')))
        {
            return true;
        }
        marker
            .strip_suffix(['.', ')'])
            .is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()))
    }

    /// Break before a word and any block markers that must stay on its line.
    pub(super) fn breakpoints(&self, text: &str, width: usize) -> Vec<bool> {
        let mut breaks = vec![false; self.gaps.len()];
        let mut pos = 0;
        let mut col = 0;
        let mut i = 0;
        while i < self.gaps.len() {
            let gap = &self.gaps[i];
            let chunk = &text[pos..gap.range.start];
            col = match chunk.rsplit_once('\n') {
                Some((_, last)) => UnicodeWidthStr::width(last),
                None => col + UnicodeWidthStr::width(chunk),
            };
            let mut end = i;
            let mut run = 0;
            let mut first_safe = true;
            loop {
                let g = &self.gaps[end];
                let next = self
                    .gaps
                    .get(end + 1)
                    .filter(|n| n.paragraph == gap.paragraph);
                let word_end = next.map_or(self.paragraphs[g.paragraph].end, |n| n.range.start);
                let chunk = &text[g.range.end..word_end];
                let word = chunk.split(['\n', '\r']).next().unwrap();
                if end == i {
                    first_safe = !self.unsafe_start(g.range.end, word);
                }
                let sep = &text[g.range.clone()];
                run += if sep.contains('\n') {
                    1
                } else {
                    UnicodeWidthStr::width(sep)
                };
                run += UnicodeWidthStr::width(word);
                if chunk.len() != word.len() || next.is_none() {
                    break;
                }
                let n = next.unwrap();
                let after = &text[n.range.end..self.paragraphs[g.paragraph].end];
                let first = after.split_ascii_whitespace().next().unwrap_or("");
                if !self.unsafe_start(n.range.end, first) {
                    break;
                }
                end += 1;
            }
            if first_safe && col + run > width {
                breaks[i] = true;
                let sep = &text[gap.range.clone()];
                let sep_width = if sep.contains('\n') {
                    1
                } else {
                    UnicodeWidthStr::width(sep)
                };
                col =
                    UnicodeWidthStr::width(self.prefixes[gap.paragraph].as_str()) + run - sep_width;
            } else {
                col += run;
            }
            let g = &self.gaps[end];
            pos = self
                .gaps
                .get(end + 1)
                .filter(|n| n.paragraph == g.paragraph)
                .map_or(self.paragraphs[g.paragraph].end, |n| n.range.start);
            if let Some(newline) = text[g.range.end..pos].find(['\r', '\n']) {
                pos = g.range.end + newline;
            }
            i = end + 1;
        }
        breaks
    }

    fn apply(&self, text: &str, wrap_at: impl Fn(usize) -> Option<bool>) -> String {
        let mut result = String::new();
        let mut pos = 0;
        let newline = if text
            .split_once('\n')
            .is_some_and(|(s, _)| s.ends_with('\r'))
        {
            "\r\n"
        } else {
            "\n"
        };
        for (index, gap) in self.gaps.iter().enumerate() {
            result.push_str(&text[pos..gap.range.start]);
            let sep = &text[gap.range.clone()];
            match wrap_at(index) {
                Some(true) => {
                    result.push_str(newline);
                    result.push_str(&self.prefixes[gap.paragraph]);
                }
                Some(false) if sep.contains('\n') => result.push(' '),
                _ => result.push_str(sep),
            }
            pos = gap.range.end;
        }
        result.push_str(&text[pos..]);
        result
    }
}

pub(super) fn layout(text: &str, width: usize) -> Result<String, Refusal> {
    let doc = read(text);
    let breaks = doc.breakpoints(text, width);
    let result = doc.apply(text, |index| Some(breaks[index]));
    check(text, &result)?;
    Ok(result)
}

/// Tokenise Markdown while leaving reflowable paragraph gaps unmatched.
pub(super) fn tokens(text: &str) -> crate::source::Source {
    use crate::source::{Kind, Source};
    let doc = read(text);
    let mut result = Vec::new();
    // Each parser range interrupts the ordinary word and punctuation runs.
    enum Span {
        Gap,
        Code,
        Markup,
    }
    let mut spans = Vec::new();
    spans.extend(doc.gaps.into_iter().map(|g| (g.range, Span::Gap)));
    spans.extend(doc.code_blocks.into_iter().map(|r| (r, Span::Code)));
    spans.extend(doc.markup.into_iter().map(|r| (r, Span::Markup)));
    for dest in doc.link_destinations {
        for (i, _) in text[dest.clone()].match_indices(['/', '?', '#', '&', '=']) {
            let pos = dest.start + i;
            spans.push((pos..pos + 1, Span::Markup));
        }
    }
    spans.sort_by_key(|(r, _)| r.start);
    let mut pos = 0;
    for (range, span) in spans
        .into_iter()
        .chain(std::iter::once((text.len()..text.len(), Span::Gap)))
    {
        if range.start < pos {
            continue;
        }
        let mut chars = text[pos..range.start].char_indices().peekable();
        while let Some((start, c)) = chars.next() {
            let kind = |ch: char| {
                if ch.is_alphanumeric() {
                    Kind::Text
                } else if ch.is_whitespace() {
                    Kind::Space
                } else {
                    Kind::Punctuation
                }
            };
            while c != '\n'
                && chars
                    .next_if(|&(_, ch)| ch != '\n' && kind(ch) == kind(c))
                    .is_some()
            {}
            let end = chars.peek().map_or(range.start, |(i, _)| pos + i);
            result.push((pos + start..end, kind(c)));
        }
        pos = range.end;
        match span {
            Span::Gap => {}
            Span::Code => {
                for token in crate::words::read(&text[range.clone()]).tokens {
                    result.push((
                        range.start + token.range.start..range.start + token.range.end,
                        token.kind,
                    ));
                }
            }
            Span::Markup => result.push((range, Kind::Punctuation)),
        }
    }
    Source::new(text.to_string(), result)
}

/// Original lines of paragraphs whose word edits warrant shading every wrapped row.
pub(crate) fn changed_paragraphs(
    layout: &crate::layout::Layout,
    marks: &[crate::marks::Marked],
) -> Vec<crate::layout::Lines> {
    use crate::layout::Lines;
    use crate::marks::Mark;
    use crate::source::Kind;
    let source = &layout.source;
    let mut result = Vec::new();
    if marks.is_empty() {
        return result;
    }
    for paragraph in read(&source.text).paragraphs {
        let start = source
            .tokens
            .partition_point(|t| t.range.start < paragraph.start);
        let mut words = 0;
        let mut changed = 0;
        let mut end = start;
        for token in &source.tokens[start..] {
            if token.range.end > paragraph.end {
                break;
            }
            end += 1;
            if token.kind != Kind::Text {
                continue;
            }
            words += 1;
            let i = marks.partition_point(|m| m.range.end <= token.range.start);
            if marks[i..]
                .iter()
                .take_while(|m| m.range.start < token.range.end)
                .any(|m| matches!(m.mark, Mark::Added | Mark::Removed))
            {
                changed += 1;
            }
        }
        if (changed >= 4 && changed * 2 >= words) || (words >= 2 && changed == words) {
            result.push(Lines {
                first: layout.token_lines[start].first,
                last: layout.token_lines[end - 1].last,
            });
        }
    }
    result
}

/// Borrow breaks only between consecutive, ordered matched token ranges.
pub(super) fn borrow_breaks<I>(old: &str, new: &str, links: I) -> Result<String, Refusal>
where
    I: IntoIterator<Item = (Range<usize>, Range<usize>)>,
{
    let a = read(old);
    let b = read(new);
    let paragraph_at = |paragraphs: &[Range<usize>], range: &Range<usize>| {
        let n = paragraphs.partition_point(|p| p.start <= range.start);
        n.checked_sub(1).filter(|&i| range.end <= paragraphs[i].end)
    };
    let mut groups = vec![Vec::new(); a.paragraphs.len()];
    let mut owners = vec![None; b.paragraphs.len()];
    let mut ambiguous = vec![false; a.paragraphs.len()];
    for (left, right) in links {
        let (Some(x), Some(y)) = (
            paragraph_at(&a.paragraphs, &left),
            paragraph_at(&b.paragraphs, &right),
        ) else {
            continue;
        };
        if let Some(other) = owners[y]
            && x != other
        {
            ambiguous[x] = true;
            ambiguous[other] = true;
        }
        owners[y] = Some(x);
        groups[x].push((y, left, right));
    }
    let mut breaks = vec![None; a.gaps.len()];
    for (x, group) in groups.iter().enumerate() {
        if ambiguous[x]
            || group
                .windows(2)
                .any(|p| p[0].0 != p[1].0 || p[0].1.end > p[1].1.start || p[0].2.end > p[1].2.start)
        {
            continue;
        }
        let mut previous = None;
        for (_, left, right) in group {
            if old
                .get(left.clone())
                .is_none_or(|s| Some(s) != new.get(right.clone()))
            {
                previous = None;
                continue;
            }
            if let Some((l, r)) = previous {
                let gap_at = |doc: &Document, range: Range<usize>| {
                    let i = doc.gaps.partition_point(|g| g.range.start < range.start);
                    doc.gaps.get(i).filter(|g| g.range == range).map(|_| i)
                };
                if let (Some(i), Some(j)) = (gap_at(&a, l..left.start), gap_at(&b, r..right.start))
                {
                    let wrap = new[b.gaps[j].range.clone()].contains('\n');
                    if old[a.gaps[i].range.clone()].contains('\n') != wrap {
                        breaks[i] = Some(wrap);
                    }
                }
            }
            previous = Some((left.end, right.end));
        }
    }
    let candidate = a.apply(old, |index| breaks[index]);
    check(old, &candidate)?;
    Ok(candidate)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn token_ranges_and_code_spaces() {
        let text = "# Hi **bold** [link](a/b?x=1)\n\n    code  here\n\n```\nx  y\n```\n";
        let source = tokens(text);
        let parts: Vec<_> = source
            .tokens
            .iter()
            .map(|t| &text[t.range.clone()])
            .collect();
        for part in ["#", "**", "[", "](", "/", "?", "=", "    ", "  ", "`"] {
            assert!(parts.contains(&part), "{part:?}: {parts:?}");
        }
    }

    #[test]
    fn punctuation_runs_and_destination_separators() {
        let text = "Really?? // [label](a//b??x=1&y#z) **bold**!\n";
        let source = tokens(text);
        let parts: Vec<_> = source
            .tokens
            .iter()
            .map(|t| &text[t.range.clone()])
            .collect();
        assert_eq!(
            parts,
            [
                "Really", "??", "//", "[", "label", "](", "a", "/", "/", "b", "?", "?", "x", "=",
                "1", "&", "y", "#", "z", ")", "**", "bold", "**", "!", "\n"
            ]
        );
    }

    #[test]
    fn reference_definitions_split_destination_separators() {
        let text = "> [id\\]:escaped]:\n>   /one//two?q=word#end";
        let parts: Vec<_> = tokens(text)
            .tokens
            .iter()
            .map(|t| &text[t.range.clone()])
            .collect();
        assert!(parts.ends_with(&[
            "/", "one", "/", "/", "two", "?", "q", "=", "word", "#", "end"
        ]));
        assert_eq!(layout(text, 8).unwrap(), text);
    }

    #[test]
    fn nested_markup_separates_literal_punctuation() {
        let text = "1. ?!***word***?? `?!`!! [?!](a/b)?! literal(?!)";
        let parts: Vec<_> = tokens(text)
            .tokens
            .iter()
            .map(|t| &text[t.range.clone()])
            .collect();
        assert_eq!(
            parts,
            [
                "1.", " ", "?!", "*", "**", "word", "**", "*", "??", "`", "?!", "`", "!!", "[",
                "?!", "](", "a", "/", "b", ")", "?!", "literal", "(?!)"
            ]
        );
    }

    #[test]
    fn borrowing_rejects_a_new_block() {
        let old = "alpha # heading";
        let new = "alpha\n#tag";
        assert!(borrow_breaks(old, new, [(0..5, 0..5), (6..7, 6..7)]).is_err());
    }

    #[test]
    fn borrowing_skips_an_ambiguous_paragraph() {
        let old = "a b c\n\nu v";
        let new = "a\nb\n\nc\n\nu\nv";
        let links = [
            (0..1, 0..1),
            (2..3, 2..3),
            (4..5, 5..6),
            (7..8, 8..9),
            (9..10, 10..11),
        ];
        assert_eq!(borrow_breaks(old, new, links).unwrap(), "a b c\n\nu\nv");
    }

    #[test]
    fn borrowing_keeps_unmatched_continuation_prefixes() {
        let old = "> one two\nlazy continuation\n\na b";
        let new = "> one two\nlazy continuation\n\na\nb";
        let at = old.rfind("a b").unwrap();
        let links = [(at..at + 1, at..at + 1), (at + 2..at + 3, at + 2..at + 3)];
        assert_eq!(borrow_breaks(old, new, links).unwrap(), new);
    }

    #[test]
    fn tokens_survive_reflow_and_quote_prefixes() {
        let one = "> one two three\n";
        let two = "> one\n> two three\n";
        let texts = |s: &str| {
            tokens(s)
                .tokens
                .iter()
                .map(|t| s[t.range.clone()].to_owned())
                .collect::<Vec<_>>()
        };
        assert_eq!(texts(one), texts(two));
    }

    #[test]
    fn borrow_adds_and_removes_breaks() {
        fn links(a: &str, b: &str) -> Vec<(Range<usize>, Range<usize>)> {
            let x = tokens(a);
            let y = tokens(b);
            x.tokens
                .iter()
                .zip(&y.tokens)
                .filter(|(l, r)| a[l.range.clone()] == b[r.range.clone()])
                .map(|(l, r)| (l.range.clone(), r.range.clone()))
                .collect()
        }
        let a = "one two three\n";
        let b = "one\ntwo three\n";
        assert_eq!(borrow_breaks(a, b, links(a, b)).unwrap(), b);
        assert_eq!(borrow_breaks(b, a, links(b, a)).unwrap(), a);
        assert_eq!(
            borrow_breaks(a, b, vec![(4..7, 4..7), (0..3, 0..3)]).unwrap(),
            a
        );
        let hard = "one  \ntwo three\n";
        assert_eq!(borrow_breaks(hard, b, links(hard, b)).unwrap(), hard);
    }

    #[test]
    fn wraps_plain_paragraph() {
        let s = "one two three four\n";
        let out = layout(s, 9).unwrap();
        assert_eq!(out, "one two\nthree\nfour\n");
    }
    #[test]
    fn preserves_code_and_hard_breaks() {
        let s = "alpha `two words` beta  \nnext line\n";
        assert!(layout(s, 8).unwrap().contains("`two words`"));
        assert!(layout(s, 8).unwrap().contains("  \n"));
    }
    #[test]
    fn rejects_meaning_change() {
        assert!(check("hello world\n", "hello *world*\n").is_err());
        assert!(check("hello  world\n", "hello world\n").is_err());
    }

    #[test]
    fn containers_and_inline_boundaries() {
        for (src, wide, prefix) in [
            (
                "> - one **two**\n>   three four\n",
                "> - one **two** three four\n",
                ">   ",
            ),
            (
                "1. > - one `two`\n   >   three four\n",
                "1. > - one `two` three four\n",
                "   >   ",
            ),
            (
                "- one [two\n  three](url) four\n",
                "- one [two three](url) four\n",
                "  ",
            ),
            ("> one two\nlazy line\n", "> one two lazy line\n", "> "),
            ("- one\n  \\*two three\n", "- one \\*two three\n", "  "),
        ] {
            assert_eq!(layout(src, 320).unwrap(), wide);
            assert!(
                layout(src, 7)
                    .unwrap()
                    .lines()
                    .skip(1)
                    .all(|l| l.starts_with(prefix))
            );
        }
    }

    #[test]
    fn inline_html_stays_with_prose_and_autolinks_can_start_a_line() {
        let text = "Go back to <base> first\n";
        assert_eq!(layout(text, 10).unwrap(), "Go back\nto <base>\nfirst\n");
        assert_eq!(
            layout("Go back to <https://example.org> first", 10).unwrap(),
            "Go back to\n<https://example.org>\nfirst"
        );
    }

    #[test]
    fn block_markers_move_with_preceding_word() {
        for marker in ["-", "+", "*", "1.", "#", ">", "---", "===", "|", "~~~"] {
            let src = format!("First word {marker} after\n");
            let result = layout(&src, 10).unwrap();
            assert!(
                result.starts_with(&format!("First\nword {marker}")),
                "{result:?}"
            );
        }
    }

    #[test]
    fn protected_bytes_and_destination_offsets() {
        let src = "---\na: b\n---\n# Heading here\n\n> two words  \n> third \\\n> end with [label here](<a b> \"link title\") and <i x='x y'> https://a.b/c <https://a.b/c>\n\n    indented code\n\n```\nfenced code\n```\n\n[ref]: other\n";
        let out = layout(src, 8).unwrap();
        for fixed in [
            "---\na: b\n---\n# Heading here",
            "  \n> ",
            "\\\n> ",
            "](<a b> \"link title\")",
            "<i x='x y'>",
            "https://a.b/c",
            "<https://a.b/c>",
            "    indented code",
            "```\nfenced code\n```",
            "[ref]: other",
        ] {
            assert!(out.contains(fixed), "{fixed:?} in {out:?}");
        }
        let doc = read(src);
        assert_eq!(
            doc.link_destinations
                .iter()
                .map(|r| &src[r.clone()])
                .collect::<Vec<_>>(),
            ["a b", "https://a.b/c", "other"]
        );
        assert_eq!(doc.code_blocks.len(), 2);
        assert!(check("a &amp; b", "a & b").is_err());
        assert!(check("- alpha beta", "* alpha beta").is_err());
        assert!(check("one  \ntwo", "one\\\ntwo").is_err());
    }

    #[test]
    fn existing_soft_breaks_with_spaces_and_crlf() {
        for src in [
            "one two \n three four\n",
            "one two\r\nthree four\r\n",
            "> one two \n> three four\n",
        ] {
            let out = layout(src, 320).unwrap_or_else(|e| panic!("{src:?} {e:?} {:?}", read(src)));
            assert!(out.contains("one two three four"), "{out:?}");
        }
        assert_eq!(
            layout("界面 three four\n", 9).unwrap(),
            "界面\nthree\nfour\n"
        );
    }

    #[test]
    fn tight_item_interruptions_keep_block_bytes() {
        let src = "- one two three four\n  - five six seven eight\n\n  more words after blank\n\n  | A | B |\n  |---|---|\n  | 1 | 2 |\n\n<div>\nhtml stays\n</div>\n";
        let out = layout(src, 10).unwrap();
        assert!(out.contains("\n    seven") || out.contains("\n    six"));
        assert!(out.contains("  | A | B |\n  |---|---|\n  | 1 | 2 |"));
        assert!(out.ends_with("<div>\nhtml stays\n</div>\n"));
    }
}
