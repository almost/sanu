use crate::source::{Kind, Source};

/// Reads a file that has no plug-in. Its spaces are tokens too, as they can mean
/// something in YAML or Markdown.
pub fn read(text: &str) -> Source {
    let mut tokens: Vec<(std::ops::Range<usize>, Kind)> = vec![];
    let mut last_is_run = false;
    for (start, c) in text.char_indices() {
        let end = start + c.len_utf8();
        let (kind, is_run) = match c {
            '\n' => (Kind::Space, false),
            c if c.is_whitespace() => (Kind::Space, true),
            c if c.is_alphanumeric() || c == '_' => (Kind::Text, true),
            _ => (Kind::Punctuation, false),
        };
        match tokens.last_mut() {
            Some((range, last)) if is_run && last_is_run && *last == kind => range.end = end,
            _ => tokens.push((start..end, kind)),
        }
        last_is_run = is_run;
    }
    Source::new(text.to_string(), tokens)
}
