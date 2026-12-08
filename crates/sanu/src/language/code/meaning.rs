//! Whether two layouts are the same code: both parse with no error, hold the same
//! tokens in order with the same spelling, put each comment in the same place,
//! and agree on the line breaks and spaces that the language says mean something.

use super::Rules;
use super::read::{check, parse, read};
use crate::language::{Problem, Refusal};
use crate::matcher::{Match, Matches};
use crate::source::{Kind, Source};
use difftastic_matching::tree_sitter::Tree;

pub(super) fn same(rules: &Rules, from: &Source, to: &Source) -> Result<(), Refusal> {
    let from_tree = parse(rules, &from.text);
    check(rules, &from.text, &from_tree)?;
    let to_tree = parse(rules, &to.text);
    check(rules, &to.text, &to_tree).map_err(|refusal| Refusal {
        from_line: None,
        to_line: refusal.from_line,
        ..refusal
    })?;
    let (a, b) = (code(from), code(to));
    let refuse = |problem, i: Option<usize>, j: Option<usize>, detail: &str| Refusal {
        problem,
        detail: format!("{} {detail}", rules.name),
        from_line: i.map(|i| from.line_at(from.tokens[i].range.start)),
        to_line: j.map(|j| to.line_at(to.tokens[j].range.start)),
    };
    for index in 0..a.len().max(b.len()) {
        let (i, j) = (a.get(index).copied(), b.get(index).copied());
        let same = match (i, j) {
            (Some(i), Some(j)) => {
                from.tokens[i].kind == to.tokens[j].kind && from.token_text(i) == to.token_text(j)
            }
            _ => false,
        };
        if !same {
            return Err(refuse(Problem::Code, i, j, "code changed"));
        }
    }
    let (x, y) = (comments(from), comments(to));
    for index in 0..x.len().max(y.len()) {
        let (i, j) = (x.get(index), y.get(index));
        if i.zip(j).is_none_or(|(i, j)| {
            i.after != j.after
                || i.same_line != j.same_line
                || from.token_text(i.token) != to.token_text(j.token)
        }) {
            let (i, j) = (i.map(|it| it.token), j.map(|it| it.token));
            return Err(refuse(
                Problem::Comment,
                i,
                j,
                "comment text or place changed",
            ));
        }
    }
    let (breaks, free) = match rules.newline_ends_statements {
        true => (
            read(rules, &from.text, &from_tree).breaks,
            free(rules, from),
        ),
        false => (vec![], vec![]),
    };
    for index in 1..a.len() {
        let (i, j) = (a[index], b[index]);
        let (before_i, before_j) = (a[index - 1], b[index - 1]);
        let (gap_i, gap_j) = (gap(from, before_i, i), gap(to, before_j, j));
        if rules.newline_ends_statements
            && gap_i.contains('\n') != gap_j.contains('\n')
            && breaks[before_i].is_none()
            && !free[before_i]
        {
            return Err(refuse(
                Problem::Meaning,
                Some(i),
                Some(j),
                "line break moved",
            ));
        }
        if space_differs(rules, from, i, to, j) {
            return Err(refuse(Problem::Meaning, Some(i), Some(j), "space changed"));
        }
    }
    let (x, y) = (pins(rules, from), pins(rules, to));
    for index in 0..x.len().max(y.len()) {
        let (i, j) = (x.get(index), y.get(index));
        if i.zip(j).is_none_or(|(&i, &j)| {
            from.line_at(from.tokens[i].range.start) != to.line_at(to.tokens[j].range.start)
        }) {
            return Err(refuse(
                Problem::Meaning,
                i.copied(),
                j.copied(),
                "token moved from its line",
            ));
        }
    }
    if rules.same_tree {
        let (x, y) = (shape(rules, &from_tree), shape(rules, &to_tree));
        let differs = (0..x.len().max(y.len())).find(|&index| {
            let (i, j) = (x.get(index), y.get(index));
            i.zip(j).is_none_or(|(i, j)| (i.0, i.1) != (j.0, j.1))
        });
        if let Some(index) = differs {
            return Err(Refusal {
                problem: Problem::Meaning,
                detail: format!("{} reads a line break differently", rules.name),
                from_line: x.get(index).map(|it| it.2 + 1),
                to_line: y.get(index).map(|it| it.2 + 1),
            });
        }
    }
    Ok(())
}

/// Marks a token on both sides where a line break before it came or went at a
/// place that may end a statement, so that the change shows even when the two
/// sides have the same tokens.
pub(super) fn mark_moved_breaks(rules: &Rules, matched: &mut Matches, old: &Source, new: &Source) {
    let breaks = |source: &Source| read(rules, &source.text, &parse(rules, &source.text)).breaks;
    let (old_breaks, new_breaks) = (breaks(old), breaks(new));
    let old_free = free(rules, old);
    let mut before_new = vec![None; new.tokens.len()];
    for pair in code(new).windows(2) {
        before_new[pair[1]] = Some(pair[0]);
    }
    for pair in code(old).windows(2) {
        let (p, i) = (pair[0], pair[1]);
        let (Some(Match::Same(q)), Some(Match::Same(j))) = (matched.old.get(p), matched.old.get(i))
        else {
            continue;
        };
        let (q, j) = (*q, *j);
        let skip = old_breaks[p].is_some() || new_breaks[q].is_some() || old_free[p];
        if before_new.get(j) != Some(&Some(q)) || skip {
            continue;
        }
        if gap(old, p, i).contains('\n') != gap(new, q, j).contains('\n') {
            matched.old[i] = Match::Changed;
            matched.new[j] = Match::Changed;
        }
    }
}

/// Marks a token on both sides where the meaningful space before it changed, a
/// string that changed only by a line break, and a pinned token that moved to
/// another line.
pub(super) fn mark_spaces_and_pins(
    rules: &Rules,
    matched: &mut Matches,
    old: &Source,
    new: &Source,
) {
    let (from, to) = (code(old), code(new));
    let mut before_new = vec![None; new.tokens.len()];
    for pair in to.windows(2) {
        before_new[pair[1]] = Some(pair[0]);
    }
    for pair in from.windows(2) {
        let (p, i) = (pair[0], pair[1]);
        let (Some(Match::Same(q)), Some(Match::Same(j))) = (matched.old.get(p), matched.old.get(i))
        else {
            continue;
        };
        let (q, j) = (*q, *j);
        if before_new.get(j) == Some(&Some(q)) && space_differs(rules, old, i, new, j) {
            matched.old[i] = Match::Changed;
            matched.new[j] = Match::Changed;
        }
    }
    // A string, or a span such as PHP's template text, that changed only by a
    // line break that came or went has nothing to show on its rows, so the whole
    // of it shows.
    for i in 0..old.tokens.len() {
        let Some(Match::Partly { other: j, changed }) = matched.old.get(i) else {
            continue;
        };
        let j = *j;
        let Some(Match::Partly { changed: other, .. }) = matched.new.get(j) else {
            continue;
        };
        let hidden = |source: &Source, parts: &[std::ops::Range<usize>]| {
            parts.iter().all(|part| {
                let text = &source.text[part.clone()];
                text.contains('\n') && text.trim().is_empty()
            })
        };
        if !(changed.is_empty() && other.is_empty()) && hidden(old, changed) && hidden(new, other) {
            matched.old[i] = Match::Changed;
            matched.new[j] = Match::Changed;
        }
    }
    for i in pins(rules, old) {
        if let Some(Match::Same(j)) = matched.old.get(i).cloned()
            && (rules.pinned)(new, j)
            && old.line_at(old.tokens[i].range.start) != new.line_at(new.tokens[j].range.start)
        {
            matched.old[i] = Match::Changed;
            matched.new[j] = Match::Changed;
        }
    }
}

/// Whether two layouts disagree on the space before a token: on whether it means
/// something, or, where it does, on whether there is any.
fn space_differs(rules: &Rules, from: &Source, i: usize, to: &Source, j: usize) -> bool {
    let (a, b) = (
        (rules.meaningful_space)(from, i),
        (rules.meaningful_space)(to, j),
    );
    let empty = |source: &Source, token: usize| {
        token == 0 || source.tokens[token - 1].range.end == source.tokens[token].range.start
    };
    a != b || (a && empty(from, i) != empty(to, j))
}

/// The tokens that must keep their line.
fn pins(rules: &Rules, source: &Source) -> Vec<usize> {
    (0..source.tokens.len())
        .filter(|&token| (rules.pinned)(source, token))
        .collect()
}

/// For each token, whether a line break after it means nothing because the
/// nearest bracket round it is one of `newline_free_inside`.
fn free(rules: &Rules, source: &Source) -> Vec<bool> {
    let mut open = vec![];
    let mut found = Vec::with_capacity(source.tokens.len());
    for (index, token) in source.tokens.iter().enumerate() {
        match token.kind {
            Kind::Open if token.mate.is_some() => open.push(index),
            Kind::Close if token.mate.is_some() => {
                open.pop();
            }
            _ => {}
        }
        let inside = open.last().map(|&bracket| source.token_text(bracket));
        found.push(inside.is_some_and(|it| rules.newline_free_inside.contains(&it)));
    }
    found
}

/// The named nodes of a tree but comments, in order, each with its kind, depth and
/// first row.
fn shape(rules: &Rules, tree: &Tree) -> Vec<(u16, usize, usize)> {
    let mut found = vec![];
    let mut cursor = tree.walk();
    let mut depth = 0;
    'tree: loop {
        let node = cursor.node();
        let comment = rules.comments.contains(&node.kind());
        if node.is_named() && !comment {
            found.push((node.kind_id(), depth, node.start_position().row));
        }
        if !comment && cursor.goto_first_child() {
            depth += 1;
            continue;
        }
        while !cursor.goto_next_sibling() {
            if !cursor.goto_parent() {
                break 'tree;
            }
            depth -= 1;
        }
    }
    found
}

/// The tokens that are not comments.
fn code(source: &Source) -> Vec<usize> {
    let tokens = source.tokens.iter().enumerate();
    let code = tokens.filter(|(_, token)| token.kind != Kind::Comment);
    code.map(|(index, _)| index).collect()
}

/// A comment and where it is: after how many code tokens, and whether on the
/// line of the code before it.
struct Placed {
    token: usize,
    after: usize,
    same_line: bool,
}

fn comments(source: &Source) -> Vec<Placed> {
    let mut found = vec![];
    let mut code = 0;
    for (index, token) in source.tokens.iter().enumerate() {
        if token.kind != Kind::Comment {
            code += 1;
            continue;
        }
        let same_line = index > 0 && !gap(source, index - 1, index).contains('\n');
        found.push(Placed {
            token: index,
            after: code,
            same_line,
        });
    }
    found
}

/// The text between two tokens, with any comments between them.
fn gap(source: &Source, before: usize, token: usize) -> &str {
    &source.text[source.tokens[before].range.end..source.tokens[token].range.start]
}
