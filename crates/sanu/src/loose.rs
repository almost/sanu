//! Decides the marks of tokens that come and go with the layout: commas and
//! semicolons, the brackets round a value that does not fit on its line, and `{" "}`. Their own marks
//! say little, so they follow the code beside them.

use crate::jsx;
use crate::marks::{Link, Mark, Marked, Marks, add};
use crate::source::{Kind, Source};

/// One of the two texts, with its marks by token.
pub struct Side<'a> {
    pub source: &'a Source,
    mark: Mark,
    /// The first and the last token on the other side that share something with
    /// each token, as one string can be several there.
    first: Vec<Option<usize>>,
    last: Vec<Option<usize>>,
    /// Whether a mark covers all of the token.
    marked: Vec<bool>,
    /// Whether we decide here, and not the matcher.
    loose: Vec<bool>,
    /// Other tokens to mark, for a change that has no token of its own.
    stand_ins: Vec<usize>,
}

/// Takes the marks off brackets that only the layout put there, when the matcher
/// saw them on one side. They are then like those that a narrower layout adds.
pub fn forget_layout_brackets(old: &Source, new: &Source, marks: &mut Marks) {
    let (mut old_side, mut new_side) = sides(old, new, marks);
    for side in [&mut old_side, &mut new_side] {
        for open in 0..side.source.tokens.len() {
            if let Some(close) = closing(side.source, open)
                && [open, close].iter().all(|end| side.is_only_here(*end))
                && holds_lines(side.source, open, close)
            {
                side.loosen(open);
                side.loosen(close);
            }
        }
    }
    old_side.write(&mut marks.old);
    new_side.write(&mut marks.new);
}

/// Needs the marks as the layout has them, and changes only those of loose tokens.
pub fn settle(old: &Source, new: &Source, marks: &mut Marks) {
    let (mut old_side, mut new_side) = sides(old, new, marks);
    old_side.find_loose_brackets();
    new_side.find_loose_brackets();
    settle_brackets(&mut old_side, &mut new_side);
    settle_commas(&mut old_side, &mut new_side);
    jsx::settle_spaces(&mut old_side, &mut new_side);

    marks
        .links
        .retain(|link| !old_side.loose[token_over(old, link.old.start)]);
    let loose = (0..old.tokens.len()).filter(|token| old_side.loose[*token]);
    marks.links.extend(loose.filter_map(|token| {
        Some(Link {
            old: old.tokens[token].range.clone(),
            new: new.tokens[old_side.first[token]?].range.clone(),
        })
    }));
    marks
        .links
        .sort_by_key(|link| (link.old.start, link.new.start));
    old_side.write(&mut marks.old);
    new_side.write(&mut marks.new);
}

fn sides<'a>(old: &'a Source, new: &'a Source, marks: &Marks) -> (Side<'a>, Side<'a>) {
    let mut old_side = Side::new(old, Mark::Removed, &marks.old);
    let mut new_side = Side::new(new, Mark::Added, &marks.new);
    for link in &marks.links {
        let a = token_over(old, link.old.start);
        let b = token_over(new, link.new.start);
        link_tokens(&mut old_side, a, &mut new_side, b);
    }
    (old_side, new_side)
}

fn token_over(source: &Source, offset: usize) -> usize {
    let tokens = &source.tokens;
    tokens.partition_point(|token| token.range.end <= offset)
}

pub fn link_tokens(old: &mut Side, a: usize, new: &mut Side, b: usize) {
    old.first[a].get_or_insert(b);
    old.last[a] = Some(b);
    new.first[b].get_or_insert(a);
    new.last[b] = Some(a);
}

impl<'a> Side<'a> {
    fn new(source: &'a Source, mark: Mark, marks: &[Marked]) -> Side<'a> {
        let count = source.tokens.len();
        let mut side = Side {
            source,
            mark,
            first: vec![None; count],
            last: vec![None; count],
            marked: vec![false; count],
            loose: vec![false; count],
            stand_ins: vec![],
        };
        let mut marks = marks.iter().peekable();
        for (index, token) in source.tokens.iter().enumerate() {
            let mut covered = 0;
            while let Some(marked) = marks.peek()
                && marked.range.start < token.range.end
            {
                let start = marked.range.start.max(token.range.start);
                let end = marked.range.end.min(token.range.end);
                covered += end.saturating_sub(start);
                if marked.range.end > token.range.end {
                    break;
                }
                marks.next();
            }
            side.marked[index] = covered == token.range.len();
        }
        side
    }

    fn write(&self, marks: &mut Vec<Marked>) {
        let tokens = &self.source.tokens;
        marks.retain(|marked| !self.loose[token_over(self.source, marked.range.start)]);
        let loose = (0..tokens.len()).filter(|token| self.loose[*token] && self.marked[*token]);
        let all = loose.chain(self.stand_ins.iter().copied());
        let all = all.map(|token| Marked {
            range: tokens[token].range.clone(),
            mark: self.mark,
        });
        add(marks, all.collect());
    }

    pub fn mark_for_space(&mut self, token: usize) {
        self.stand_ins.push(token);
    }

    pub fn mark(&mut self, token: usize, marked: bool) {
        self.marked[token] = marked;
        self.loose[token] = true;
    }

    /// Forgets what the matcher said of a token.
    pub fn loosen(&mut self, token: usize) {
        self.loose[token] = true;
        self.marked[token] = false;
        self.first[token] = None;
        self.last[token] = None;
    }

    /// The partner of the end of a token.
    pub fn partner_before(&self, other: &Side, token: usize) -> Option<usize> {
        let partner = self.last[token]?;
        (other.last[partner] == Some(token)).then_some(partner)
    }

    /// The partner of the start of a token.
    pub fn partner_after(&self, other: &Side, token: usize) -> Option<usize> {
        let partner = self.first[token]?;
        (other.first[partner] == Some(token)).then_some(partner)
    }

    fn is_free(&self, token: usize) -> bool {
        self.loose[token] && self.first[token].is_none()
    }

    fn is_only_here(&self, token: usize) -> bool {
        self.marked[token] && self.first[token].is_none()
    }

    /// Brackets that only this layout has, so the matcher never saw them.
    fn find_loose_brackets(&mut self) {
        let is_unknown = |side: &Side, end: usize| side.first[end].is_none() && !side.marked[end];
        for open in 0..self.source.tokens.len() {
            if let Some(close) = closing(self.source, open)
                && is_unknown(self, open)
                && is_unknown(self, close)
            {
                self.loosen(open);
                self.loosen(close);
            }
        }
    }

    fn token_before(&self, token: usize) -> Option<usize> {
        let before = (0..token).rev();
        let mut code = before.filter(|token| self.source.tokens[*token].kind != Kind::Comment);
        code.next()
    }

    fn token_after(&self, token: usize) -> Option<usize> {
        let after = token + 1..self.source.tokens.len();
        let mut code = after.filter(|token| self.source.tokens[*token].kind != Kind::Comment);
        code.next()
    }

    fn all_new_round(&self, open: usize) -> bool {
        let Some(close) = closing(self.source, open) else {
            return false;
        };
        // The last comma has no mark of its own yet.
        let mut last = close - 1;
        while last > open && self.source.tokens[last].kind == Kind::Comma {
            last -= 1;
        }
        (open == 0 || self.marked[open - 1]) && self.marked[open + 1] && self.marked[last]
    }
}

/// The other end of a `(`.
fn closing(source: &Source, open: usize) -> Option<usize> {
    let is_open = source.tokens[open].kind == Kind::Open && source.token_text(open) == "(";
    source.tokens[open].mate.filter(|_| is_open)
}

/// Whether the formatter would leave out these brackets if the code in them fitted
/// on one line.
fn holds_lines(source: &Source, open: usize, close: usize) -> bool {
    let is_broken = |after: usize| {
        let gap = source.tokens[after].range.end..source.tokens[after + 1].range.start;
        source.text[gap].contains('\n')
    };
    if open == 0 || open + 1 == close || !is_broken(open) || !is_broken(close - 1) {
        return false;
    }
    let before = source.token_text(open - 1);
    let after = source
        .tokens
        .get(close + 1)
        .map(|_| source.token_text(close + 1));
    // TypeScript needs the brackets after these words. But there no `:` follows
    // `if (a)`, and `import(a)` has no space.
    let has_space = source.tokens[open - 1].range.end < source.tokens[open].range.start;
    let next = source.tokens.get(close + 1).map(|next| next.range.start);
    let rest = &source.text[source.tokens[close].range.end..next.unwrap_or(source.text.len())];
    let ends_line = next.is_none() || rest.contains('\n');
    let is_tuple = || {
        let mut tokens = source.direct(open + 1..close);
        tokens.any(|token| source.tokens[token].kind == Kind::Comma)
    };
    let is_python = match before {
        "if" | "elif" | "while" => after == Some(":"),
        "import" => has_space,
        // `assert (a, b)` is always true.
        "assert" => (after == Some(",") || ends_line) && !is_tuple(),
        _ => false,
    };
    if is_python && source.tokens[open - 1].kind == Kind::Keyword {
        return true;
    }
    let follows_value_sign = match source.tokens[open - 1].kind {
        Kind::Open | Kind::Comma | Kind::Punctuation => true,
        // Not `for` and the like, which need their brackets.
        Kind::Keyword => matches!(
            before,
            "return" | "yield" | "throw" | "default" | "case" | "in" | "not" | "and" | "or"
        ),
        _ => false,
    };
    if !follows_value_sign {
        return false;
    }
    let ends_value = source.tokens.get(close + 1).is_none_or(|next| {
        let text = after.unwrap_or_default();
        let gap = source.tokens[close].range.end..next.range.start;
        match text {
            // The parameters of a function.
            "=>" => false,
            ":" => before == "?" || source.text[next.range.end..].starts_with('\n'),
            "," | ";" | "if" | "else" => true,
            _ => next.kind == Kind::Close || source.text[gap].contains('\n'),
        }
    });
    // `(a for a in b)` needs its brackets.
    ends_value
        && source
            .direct(open + 1..close)
            .all(|token| source.token_text(token) != "for")
}

/// Pairs the brackets that came with the layout on both sides, so that their lines
/// can share a row, and marks those with only new code round them.
fn settle_brackets(old: &mut Side, new: &mut Side) {
    for a in 0..old.source.tokens.len() {
        let Some(a_close) = closing(old.source, a).filter(|_| old.is_free(a)) else {
            continue;
        };
        let before = |token: usize| old.partner_before(new, token);
        let after = |token: usize| old.partner_after(new, token);
        let mate = |close: usize| new.source.tokens.get(close)?.mate;
        let tries = [
            a.checked_sub(1).and_then(before).map(|token| token + 1),
            after(a + 1).and_then(|token| token.checked_sub(1)),
            before(a_close - 1).and_then(|token| mate(token + 1)),
        ];
        let is_pair = |b: &usize| {
            *b < new.source.tokens.len() && closing(new.source, *b).is_some() && new.is_free(*b)
        };
        let Some(b) = tries.into_iter().flatten().find(is_pair) else {
            let is_new = old.all_new_round(a);
            old.mark(a, is_new);
            old.mark(a_close, is_new);
            continue;
        };
        let Some(b_close) = closing(new.source, b) else {
            continue;
        };
        let is_new = old.all_new_round(a) && new.all_new_round(b);
        for (a, b) in [(a, b), (a_close, b_close)] {
            link_tokens(old, a, new, b);
            old.mark(a, is_new);
            new.mark(b, is_new);
        }
    }
    for b in 0..new.source.tokens.len() {
        if let Some(close) = closing(new.source, b).filter(|_| new.is_free(b)) {
            let is_new = new.all_new_round(b);
            new.mark(b, is_new);
            new.mark(close, is_new);
        }
    }
}

fn can_pair(old: &Side, a: usize, new: &Side, b: usize) -> bool {
    old.is_free(a) && new.is_free(b) && old.source.token_text(a) == new.source.token_text(b)
}

fn is_separator(source: &Source, token: usize) -> bool {
    source.tokens[token].kind == Kind::Comma || source.token_text(token) == ";"
}

/// A comma goes with what is before it. So in a list with one entry to a line, the
/// comma that used to be the last is not new when another entry follows. The same
/// is true of the semicolons in a type.
fn settle_commas<'a>(old: &mut Side<'a>, new: &mut Side<'a>) {
    let commas = |side: &Side| -> Vec<(usize, Option<usize>, bool)> {
        let tokens = 0..side.source.tokens.len();
        let commas = tokens.filter(|token| is_separator(side.source, *token));
        commas
            .map(|token| (token, side.first[token], side.marked[token]))
            .collect()
    };
    let (old_commas, new_commas) = (commas(old), commas(new));
    for (a, _, _) in &old_commas {
        old.loosen(*a);
    }
    for (b, _, _) in &new_commas {
        new.loosen(*b);
    }
    for (a, _, _) in &old_commas {
        let Some(before) = old.token_before(*a) else {
            continue;
        };
        let after_partner = old
            .partner_before(new, before)
            .and_then(|partner| Some((partner, new.token_after(partner)?)));
        if let Some((partner, b)) = after_partner
            && can_pair(old, *a, new, b)
        {
            link_tokens(old, *a, new, b);
            let is_new = old.marked[before] && new.marked[partner];
            old.mark(*a, is_new);
            new.mark(b, is_new);
        }
    }
    for (a, partner, is_marked) in &old_commas {
        if let Some(b) = partner.filter(|b| can_pair(old, *a, new, *b)) {
            link_tokens(old, *a, new, b);
            old.mark(*a, *is_marked);
            new.mark(b, *is_marked);
        }
    }
    for (a, _, _) in &old_commas {
        let closes = old
            .token_after(*a)
            .filter(|next| old.source.tokens[*next].kind == Kind::Close);
        let other = closes
            .and_then(|close| old.partner_before(new, close))
            .and_then(|close| new.token_before(close));
        if let Some(b) = other.filter(|b| can_pair(old, *a, new, *b)) {
            link_tokens(old, *a, new, b);
        }
    }
    for (side, commas) in [(old, old_commas), (new, new_commas)] {
        for (comma, _, _) in commas {
            if side.is_free(comma) {
                let is_new = !side.ends_list_on_lines(comma)
                    || side
                        .token_before(comma)
                        .is_some_and(|before| side.marked[before]);
                side.mark(comma, is_new);
            }
        }
    }
}

impl Side<'_> {
    /// Whether the formatter wrote this comma only because each entry has its line.
    fn ends_list_on_lines(&self, comma: usize) -> bool {
        let source = self.source;
        let Some(close) = self.token_after(comma) else {
            return false;
        };
        let Some(open) = source.tokens[close].mate.filter(|open| *open < comma) else {
            return false;
        };
        let gap = source.tokens[close - 1].range.end..source.tokens[close].range.start;
        if !source.text[gap].contains('\n') {
            return false;
        }
        let is_call_or_index = open.checked_sub(1).is_some_and(|before| {
            matches!(
                source.tokens[before].kind,
                Kind::Name | Kind::Close | Kind::StringEnd
            )
        });
        // In `(a,)` and `x[a,]` the comma makes a tuple.
        let makes_tuple = match source.token_text(open) {
            "(" => !is_call_or_index,
            "[" => is_call_or_index,
            _ => false,
        };
        let mut items = source.direct(open + 1..comma);
        !makes_tuple || items.any(|token| source.tokens[token].kind == Kind::Comma)
    }
}
