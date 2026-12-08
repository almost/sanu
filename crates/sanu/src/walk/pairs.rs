use super::Piece;
use super::side::Element;
use crate::source::Source;
use std::ops::Range;

/// The pieces found so far.
pub struct Pairs<'a> {
    from: &'a str,
    to: &'a str,
    pieces: Vec<Piece>,
    /// Whether the two ends of the last piece hold the same bytes, so that it can grow.
    last_is_same: bool,
}

impl<'a> Pairs<'a> {
    pub fn new(from: &'a Source, to: &'a Source) -> Pairs<'a> {
        Pairs {
            from: &from.text,
            to: &to.text,
            pieces: Vec::with_capacity(from.tokens.len()),
            last_is_same: false,
        }
    }

    /// Adds parts of two elements. The ranges in `shared` count from `from_skip`
    /// and `to_skip` bytes into them.
    pub fn add(
        &mut self,
        from: &Element,
        from_skip: usize,
        to: &Element,
        to_skip: usize,
        shared: &[(Range<usize>, Range<usize>)],
    ) {
        let (a, b) = (from.range.start + from_skip, to.range.start + to_skip);
        for (x, y) in shared {
            self.piece(Piece {
                from: a + x.start..a + x.end,
                to: b + y.start..b + y.end,
                from_token: from.token,
                to_token: to.token,
            });
        }
    }

    pub fn piece(&mut self, piece: Piece) {
        let is_same = self.from[piece.from.clone()] == self.to[piece.to.clone()];
        if is_same
            && self.last_is_same
            && let Some(last) = self.pieces.last_mut()
            && (last.from_token, last.to_token) == (piece.from_token, piece.to_token)
            && (last.from.end, last.to.end) == (piece.from.start, piece.to.start)
        {
            last.from.end = piece.from.end;
            last.to.end = piece.to.end;
            return;
        }
        self.last_is_same = is_same;
        self.pieces.push(piece);
    }

    pub fn finish(mut self) -> Vec<Piece> {
        self.pieces.sort_by_key(|piece| piece.to.start);
        self.pieces
    }
}
