use super::Piece;
use super::pairs::Pairs;
use super::side::Side;
use crate::source::Kind;
use std::collections::{HashMap, VecDeque};

/// Pairs the optional tokens that both sides have. The rest came or went, and
/// only the syntax trees can say whether that matters.
///
/// Two pairs of brackets are the same when they go round the same code. So
/// `((a) + b)` and `(a) + b` share the brackets round `a`.
pub fn pair(from: &Side, to: &Side, pairs: &mut Pairs) {
    let from_places = places(from);
    let to_places = places(to);
    let mut from_shared = vec![false; from_places.len()];
    let mut to_shared = vec![false; to_places.len()];
    let mut add = |from_token: usize, to_token: usize| {
        pairs.piece(Piece {
            from: from.source.tokens[from_token].range.clone(),
            to: to.source.tokens[to_token].range.clone(),
            from_token,
            to_token,
        });
    };

    let mut waiting: HashMap<(usize, usize), VecDeque<(usize, usize)>> = HashMap::new();
    for (open, close) in brackets(from) {
        let round = (from_places[open], from_places[close]);
        waiting.entry(round).or_default().push_back((open, close));
    }
    for (open, close) in brackets(to) {
        let round = (to_places[open], to_places[close]);
        let pair = waiting.get_mut(&round).and_then(VecDeque::pop_front);
        let Some((from_open, from_close)) = pair else {
            continue;
        };
        for (from_token, to_token) in [(from_open, open), (from_close, close)] {
            add(from_token, to_token);
            from_shared[from_token] = true;
            to_shared[to_token] = true;
        }
    }

    let mut waiting: HashMap<(usize, usize, &str), VecDeque<usize>> = HashMap::new();
    for (token, place) in others(from, &from_places, &from_shared) {
        let key = (place.0, place.1, sign(from, token));
        waiting.entry(key).or_default().push_back(token);
    }
    for (token, place) in others(to, &to_places, &to_shared) {
        let key = (place.0, place.1, sign(to, token));
        if let Some(from_token) = waiting.get_mut(&key).and_then(VecDeque::pop_front) {
            add(from_token, token);
        }
    }
}

fn sign<'a>(side: &Side<'a>, token: usize) -> &'a str {
    match side.source.tokens[token].kind {
        // It can have either kind of quotes.
        Kind::JsxSpace => " ",
        _ => side.source.token_text(token),
    }
}

/// The place of each optional token, by its number among all tokens.
fn places(side: &Side) -> Vec<usize> {
    let mut places = vec![0; side.source.tokens.len()];
    for (token, next) in &side.optional {
        places[*token] = side.places[*next];
    }
    places
}

/// Outer brackets come before inner ones.
fn brackets(side: &Side) -> impl Iterator<Item = (usize, usize)> {
    let tokens = &side.source.tokens;
    side.optional.iter().filter_map(|(token, _)| {
        let mate = tokens[*token].mate?;
        (tokens[*token].kind == Kind::Open).then_some((*token, mate))
    })
}

/// The optional tokens that are not brackets. A run such as `,),` can have
/// several commas in one place, so each has the number of shared brackets
/// before it in that place too.
fn others(side: &Side, places: &[usize], shared: &[bool]) -> Vec<(usize, (usize, usize))> {
    let mut found = vec![];
    let (mut last_place, mut brackets) = (0, 0);
    for (token, _) in &side.optional {
        if places[*token] != last_place {
            (last_place, brackets) = (places[*token], 0);
        }
        if shared[*token] {
            brackets += 1;
        }
        if !matches!(side.source.tokens[*token].kind, Kind::Open | Kind::Close) {
            found.push((*token, (last_place, brackets)));
        }
    }
    found
}
