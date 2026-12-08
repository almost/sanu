pub(crate) mod comment;
pub(crate) mod docstring;
mod optional;
mod pairs;
mod side;
mod text;

use crate::language::{Plugin, Problem, Refusal};
use crate::source::{Kind, Source};
use pairs::Pairs;
use side::{Element, Part, Side};
use std::ops::Range;

/// The same thing in two layouts of the same code: a token or a part of one.
///
/// The two ends hold the same bytes, so a place inside one is as far into the
/// other. The exceptions are never split: the quotes of a string, an escaped
/// quote, a doubled brace, a hex escape, the sign of a comment, a `{" "}`,
/// and a number whose spelling changed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Piece {
    pub from: Range<usize>,
    pub to: Range<usize>,
    /// The tokens that hold the two ends.
    pub from_token: usize,
    pub to_token: usize,
}

/// Pairs up two layouts of the same code, or says why they are not the same.
/// Either may be the wider.
///
/// The pieces are in the order of `to`. A comment or a run of siblings sorted
/// by the formatter can have a different order in `from`. A token without a
/// piece is an optional sign that only one layout has, or an empty string joined
/// to its neighbour.
pub fn walk(plugin: &dyn Plugin, from: &Source, to: &Source) -> Result<Vec<Piece>, Refusal> {
    if let Some(result) = plugin.map_layout(from, to) {
        return result;
    }
    let pieces = shared_walk(plugin, from, to)?;
    plugin.same_meaning(from, to)?;
    Ok(pieces)
}

/// The same for two layouts that each passed `walk` against one original, so that
/// their syntax trees need no second look.
pub fn walk_same_code(
    plugin: &dyn Plugin,
    from: &Source,
    to: &Source,
) -> Result<Vec<Piece>, Refusal> {
    plugin
        .map_layout(from, to)
        .unwrap_or_else(|| shared_walk(plugin, from, to))
}

fn shared_walk(plugin: &dyn Plugin, from: &Source, to: &Source) -> Result<Vec<Piece>, Refusal> {
    let mut from = Side::new(plugin, from);
    let mut to = Side::new(plugin, to);
    let mut pairs = Pairs::new(from.source, to.source);
    let rules = Rules {
        python_literals: plugin.python_literals(),
        blank_tokens_match: plugin.blank_tokens_match(),
    };
    pair_code(&mut from, &mut to, &mut pairs, rules)?;
    optional::pair(&from, &to, &mut pairs);
    pair_comments(plugin, &from, &to, &mut pairs)?;
    Ok(pairs.finish())
}

/// What the plug-in says of the spelling of code tokens.
#[derive(Clone, Copy)]
struct Rules {
    python_literals: bool,
    blank_tokens_match: bool,
}

/// Everything but the comments and the optional tokens.
fn pair_code(
    from: &mut Side,
    to: &mut Side,
    pairs: &mut Pairs,
    rules: Rules,
) -> Result<(), Refusal> {
    let python_literals = rules.python_literals;
    let is_blank = |text: &str| !text.is_empty() && text.trim().is_empty();
    let (mut i, mut j) = (0, 0);
    // How much of the string text at `i` and at `j` has its pair already.
    let (mut used_i, mut used_j) = (0, 0);
    let mut place = 0;
    loop {
        from.places[i] = place;
        to.places[j] = place;
        let (a, b) = match (from.elements.get(i), to.elements.get(j)) {
            (None, None) => return Ok(()),
            (Some(a), Some(b)) => (a, b),
            _ => return Err(refuse(from, i, to, j)),
        };
        let a_text = &from.source.text[a.range.clone()];
        let b_text = &to.source.text[b.range.clone()];
        let whole = vec![(0..a_text.len(), 0..b_text.len())];
        let shared = match (a.part, b.part) {
            (Part::Closing { joined: x }, Part::Closing { joined: y }) if x == y => Some(whole),
            // Only one side starts another string here. Step over the quotes
            // that end its first and open its second.
            (Part::Closing { joined: true }, _) => {
                i += 2;
                continue;
            }
            (_, Part::Closing { joined: true }) => {
                j += 2;
                continue;
            }
            (Part::Text(a_rules), Part::Text(b_rules)) => {
                let shared = text::shared(&a_text[used_i..], a_rules, &b_text[used_j..], b_rules);
                let Some(shared) = shared else {
                    return Err(refuse(from, i, to, j));
                };
                pairs.add(a, used_i, b, used_j, &shared);
                let (x, y) = &shared[shared.len() - 1];
                used_i += x.end;
                used_j += y.end;
                if used_i == a_text.len() {
                    (i, used_i) = (i + 1, 0);
                }
                if used_j == b_text.len() {
                    (j, used_j) = (j + 1, 0);
                }
                continue;
            }
            (Part::Opening, Part::Opening)
                if text::same_prefix(a_text, b_text, python_literals) =>
            {
                Some(whole)
            }
            (Part::Docstring, Part::Docstring) => {
                docstring::shared(a_text, b_text, python_literals)
            }
            (Part::Property, Part::Property) => text::shared_property(a_text, b_text),
            (Part::Code(a_kind), Part::Code(b_kind)) => {
                let same = a_text == b_text
                    || a_kind == Kind::Number && text::same_number(a_text, b_text, python_literals)
                    || rules.blank_tokens_match && is_blank(a_text) && is_blank(b_text);
                (same && a_kind == b_kind).then_some(whole)
            }
            _ => None,
        };
        let Some(shared) = shared else {
            return Err(refuse(from, i, to, j));
        };
        pairs.add(a, 0, b, 0, &shared);
        (i, j, place) = (i + 1, j + 1, place + 1);
    }
}

fn refuse(from: &Side, i: usize, to: &Side, j: usize) -> Refusal {
    let show = |side: &Side, index: usize| match side.elements.get(index) {
        None => (true, "the end".to_string(), None),
        Some(element) => {
            let text = &side.source.text[element.range.clone()];
            let start: String = text.chars().take(40).collect();
            let line = side.source.line_at(element.range.start);
            let is_code = matches!(element.part, Part::Code(_) | Part::Property);
            (is_code, format!("{start:?}"), Some(line))
        }
    };
    let (from_code, from_text, from_line) = show(from, i);
    let (to_code, to_text, to_line) = show(to, j);
    Refusal {
        problem: if from_code && to_code {
            Problem::Code
        } else {
            Problem::String
        },
        detail: format!("{from_text} against {to_text}"),
        from_line,
        to_line,
    }
}

/// The formatter may move a comment past a comma or a bracket, so comments have
/// an order of their own.
fn pair_comments(
    plugin: &dyn Plugin,
    from: &Side,
    to: &Side,
    pairs: &mut Pairs,
) -> Result<(), Refusal> {
    for index in 0..from.comments.len().max(to.comments.len()) {
        let (a, b) = (from.comments.get(index), to.comments.get(index));
        if let (Some(a), Some(b)) = (a, b) {
            let a_text = &from.source.text[a.range.clone()];
            let b_text = &to.source.text[b.range.clone()];
            if a_text == b_text {
                pairs.add(a, 0, b, 0, &[(0..a_text.len(), 0..b_text.len())]);
                continue;
            }
            let indent =
                |side: &Side, comment: &Element| side.source.indent_at(comment.range.start);
            let (x, y) = (indent(from, a), indent(to, b));
            if let Some(shared) = comment::shared(a_text, x, b_text, y, plugin.stars_move()) {
                pairs.add(a, 0, b, 0, &shared);
                continue;
            }
            let (x, y) = (plugin.comment_sign(a_text), plugin.comment_sign(b_text));
            if a_text[x..] == b_text[y..] {
                let shared = [(0..x, 0..y), (x..a_text.len(), y..b_text.len())];
                pairs.add(a, 0, b, 0, &shared);
                continue;
            }
        }
        return Err(Refusal {
            problem: Problem::Comment,
            detail: String::new(),
            from_line: a.map(|a| from.source.line_at(a.range.start)),
            to_line: b.map(|b| to.source.line_at(b.range.start)),
        });
    }
    Ok(())
}
