use imara_diff::{Algorithm, Diff, InternedInput, Interner};
use std::collections::HashMap;
use std::hash::Hash;
use std::ops::Range;

/// The time of imara-diff can grow with the square of the length, so we cut
/// longer lists into parts of this many entries from both sides.
const MOST_AT_ONCE: usize = 4000;

/// How many times to cut a part at entries that are unique in it.
const MOST_CUTS: usize = 4;

/// A part of the old list and one of the new.
pub type Part = (Range<usize>, Range<usize>);

/// The parts of two lists that differ, in order. Between them the lists are the same.
pub fn differences<T: Eq + Hash>(old: &[T], new: &[T]) -> Vec<Part> {
    let start = old.iter().zip(new).take_while(|(a, b)| a == b).count();
    let ends = old[start..].iter().rev().zip(new[start..].iter().rev());
    let end = ends.take_while(|(a, b)| a == b).count();
    let mut parts = vec![];
    let middle = (start..old.len() - end, start..new.len() - end);
    cut(old, new, middle, MOST_CUTS, &mut parts);

    let mut found: Vec<Part> = vec![];
    for (a, b) in parts {
        for (x, y) in by_histogram(&old[a.clone()], &new[b.clone()]) {
            let x = a.start + x.start..a.start + x.end;
            let y = b.start + y.start..b.start + y.end;
            match found.last_mut() {
                Some((last_x, last_y)) if last_x.end == x.start && last_y.end == y.start => {
                    (last_x.end, last_y.end) = (x.end, y.end);
                }
                _ => found.push((x, y)),
            }
        }
    }
    let found = found
        .into_iter()
        .map(|part| without_same_ends(old, new, part));
    found
        .filter(|(x, y)| !(x.is_empty() && y.is_empty()))
        .collect()
}

/// A part can start or end with entries that are the same on both sides, where we cut a
/// long list or the algorithm gave up.
fn without_same_ends<T: Eq>(old: &[T], new: &[T], (x, y): Part) -> Part {
    let pairs = old[x.clone()].iter().zip(&new[y.clone()]);
    let start = pairs.take_while(|(a, b)| a == b).count();
    let (x, y) = (x.start + start..x.end, y.start + start..y.end);
    let pairs = old[x.clone()].iter().rev().zip(new[y.clone()].iter().rev());
    let end = pairs.take_while(|(a, b)| a == b).count();
    (x.start..x.end - end, y.start..y.end - end)
}

/// The parts between the differences.
pub fn same_parts(
    differences: &[Part],
    old_length: usize,
    new_length: usize,
) -> impl Iterator<Item = Part> + '_ {
    let starts = std::iter::once((0, 0)).chain(differences.iter().map(|(a, b)| (a.end, b.end)));
    let ends = differences.iter().map(|(a, b)| (a.start, b.start));
    let ends = ends.chain(std::iter::once((old_length, new_length)));
    let parts = starts.zip(ends);
    parts.map(|(start, end)| (start.0..end.0, start.1..end.1))
}

fn by_histogram<T: Eq + Hash>(old: &[T], new: &[T]) -> Vec<Part> {
    let mut input: InternedInput<&T> = InternedInput {
        before: Vec::with_capacity(old.len()),
        after: Vec::with_capacity(new.len()),
        interner: Interner::new(old.len() + new.len()),
    };
    input.update_before(old.iter());
    input.update_after(new.iter());
    let mut diff = Diff::compute(Algorithm::Histogram, &input);
    diff.postprocess_no_heuristic(&input);
    let range = |range: Range<u32>| range.start as usize..range.end as usize;
    let hunks = diff.hunks();
    hunks
        .map(|hunk| (range(hunk.before), range(hunk.after)))
        .collect()
}

/// Cuts a long part where an entry is in each list once, as those surely belong
/// together. Failing that, cuts it into equal shares, which can miss some matches.
fn cut<T: Eq + Hash>(old: &[T], new: &[T], part: Part, cuts: usize, parts: &mut Vec<Part>) {
    let (a, b) = part;
    let length = a.len() + b.len();
    if length <= MOST_AT_ONCE {
        parts.push((a, b));
        return;
    }
    let shared = match cuts {
        0 => vec![],
        _ => unique_in_both(&old[a.clone()], &new[b.clone()]),
    };
    if shared.is_empty() {
        let shares = length.div_ceil(MOST_AT_ONCE);
        let share = |range: &Range<usize>, index: usize| {
            let at = |index: usize| range.start + range.len() * index / shares;
            at(index)..at(index + 1)
        };
        parts.extend((0..shares).map(|index| (share(&a, index), share(&b, index))));
        return;
    }
    let mut from = (a.start, b.start);
    for (x, y) in shared {
        let to = (a.start + x, b.start + y);
        cut(old, new, (from.0..to.0, from.1..to.1), cuts - 1, parts);
        from = to;
    }
    cut(old, new, (from.0..a.end, from.1..b.end), cuts - 1, parts);
}

/// The places of the entries that each list has once, as many as are in order.
fn unique_in_both<T: Eq + Hash>(old: &[T], new: &[T]) -> Vec<(usize, usize)> {
    let mut places: HashMap<&T, (Vec<usize>, Vec<usize>)> = HashMap::new();
    for (index, entry) in old.iter().enumerate() {
        places.entry(entry).or_default().0.push(index);
    }
    for (index, entry) in new.iter().enumerate() {
        places.entry(entry).or_default().1.push(index);
    }
    let mut shared: Vec<(usize, usize)> = places
        .into_values()
        .filter_map(|places| match (places.0.as_slice(), places.1.as_slice()) {
            ([x], [y]) => Some((*x, *y)),
            _ => None,
        })
        .collect();
    shared.sort_unstable();
    let new_places: Vec<usize> = shared.iter().map(|(_, y)| *y).collect();
    let mut keep = most_in_order(&new_places).into_iter();
    shared.retain(|_| keep.next().unwrap_or(false));
    shared
}

/// Which numbers to keep so that each is larger than the one before, and as many
/// as possible stay. No two may be the same.
pub fn most_in_order(numbers: &[usize]) -> Vec<bool> {
    // The end of the best chain of each length, and what comes before each number.
    let mut ends: Vec<usize> = vec![];
    let mut before = vec![None; numbers.len()];
    for (index, number) in numbers.iter().enumerate() {
        let length = ends.partition_point(|end| numbers[*end] < *number);
        before[index] = length.checked_sub(1).map(|last| ends[last]);
        match ends.get_mut(length) {
            Some(end) => *end = index,
            None => ends.push(index),
        }
    }
    let mut keep = vec![false; numbers.len()];
    let mut next = ends.last().copied();
    while let Some(index) = next {
        keep[index] = true;
        next = before[index];
    }
    keep
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Such an entry would have a mark on both sides, though it is the same.
    #[test]
    fn no_difference_starts_or_ends_with_what_is_the_same() {
        // No entry is in a list once, so the lists are cut into equal shares. The numbers
        // only have to look like chance.
        let list = |length: usize, seed: usize| -> Vec<usize> {
            let mut state = seed;
            let numbers = (0..length).map(|_| {
                state = state * 1_103_515_245 % 2_147_483_647;
                state / 1000 % 4
            });
            numbers.collect()
        };
        let (old, new) = (list(9000, 7), list(7000, 11));
        let found = differences(&old, &new);
        assert!(!found.is_empty());
        for (a, b) in &found {
            let (a, b) = (&old[a.clone()], &new[b.clone()]);
            assert!(a.is_empty() || a.first() != b.first());
            assert!(a.is_empty() || a.last() != b.last());
        }
        for (a, b) in same_parts(&found, old.len(), new.len()) {
            assert_eq!(old[a], new[b]);
        }
    }
}
