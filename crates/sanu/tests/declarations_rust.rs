//! A helper put in just above a Rust function that stays. The function must stay paired
//! with itself, so that its opening reads as context and not as moved code.

use sanu::declarations::keep_paired;
use sanu::diff::{Diff, Options, Pair};
use sanu::language::Language::Rust;
use sanu::layout::lay_out;
use sanu::marks::Mark;
use sanu::matcher::{GaveUp, Limits, MatchedBy, match_sources};
use sanu::moves;
use sanu::rows::Cell;
use std::ops::RangeInclusive;

/// The difftastic search, and one so short that the plain token diff takes over.
const SEARCHES: [(Limits, MatchedBy); 2] = [
    (
        Limits {
            bytes: 500_000,
            steps: 1_000_000,
            depth: 500,
        },
        MatchedBy::Difftastic,
    ),
    (
        Limits {
            bytes: 500_000,
            steps: 1,
            depth: 500,
        },
        MatchedBy::PlainTokens(GaveUp::TooManySteps),
    ),
];

const WIDTHS: [u16; 2] = [40, 160];

/// The diff at each width by each matcher. Also checks that the matches are sound
/// once the new step and the move finder have run.
#[track_caller]
fn diffs(old: &str, new: &str, ignore_declarations: bool) -> Vec<Diff> {
    let mut found = vec![];
    for (limits, by) in SEARCHES {
        let layouts = [old, new].map(|text| lay_out(text, Rust, 320));
        let [a, b] = layouts.each_ref().map(|layout| &layout.source);
        let plugin = Rust.plugin().unwrap();
        let mut matches = match_sources(Rust, limits, a, b).matches;
        let pinned = match ignore_declarations {
            true => Default::default(),
            false => keep_paired(plugin, a, b, &mut matches),
        };
        let moved = moves::find_around(plugin, a, b, &mut matches, &pinned);
        assert_eq!(matches.check_with_moves(a, b, &moved), Ok(()));

        let options = Options {
            limits,
            ignore_declarations,
            ..Options::default()
        };
        let pair = Pair::new(old, new, Some(Rust), options);
        for width in WIDTHS {
            let diff = pair.at(width);
            if diff.as_written.is_none() {
                assert_eq!(diff.matched_by, Some(by), "at {width}");
            }
            assert!(!diff.formatting_only && !diff.used_safety_net);
            found.push(diff);
        }
    }
    found
}

/// Each row as the first lines of its two cells, with `*` for a change and `>` for a
/// move, and the text with `[ ]` round what changed.
fn show(diff: &Diff) -> Vec<String> {
    let cell = |cell: &Option<Cell>| {
        let Some(cell) = cell else {
            return "     ".to_string();
        };
        let line = cell.lines.map_or(0, |lines| lines.first);
        let sign = match (cell.moved, cell.changed) {
            (Some(_), _) => '>',
            (None, true) => '*',
            (None, false) => ' ',
        };
        format!("{line:>4}{sign}")
    };
    let text = |cell: &Option<Cell>| cell.as_ref().map_or(String::new(), with_changes);
    let rows = diff.rows.iter();
    rows.map(|row| {
        let shown = if row.new.is_some() {
            text(&row.new)
        } else {
            text(&row.old)
        };
        format!("{}{} {}", cell(&row.old), cell(&row.new), shown.trim())
    })
    .collect()
}

fn with_changes(cell: &Cell) -> String {
    let mut text = cell.text.clone();
    for token in cell.tokens.iter().rev() {
        if matches!(token.mark, Mark::Added | Mark::Removed) {
            text.insert(token.range.end, ']');
            text.insert(token.range.start, '[');
        }
    }
    text.replace("][", "").replace("] [", " ")
}

/// The rows that hold this old line and this new one, with neither marked.
#[track_caller]
fn assert_context(diff: &Diff, old: usize, new: usize) {
    let rows = diff.rows.iter().filter(|row| {
        let line =
            |cell: &Option<Cell>| cell.as_ref().and_then(|cell| cell.lines).map(|it| it.first);
        line(&row.old) == Some(old) || line(&row.new) == Some(new)
    });
    for row in rows {
        let (Some(a), Some(b)) = (&row.old, &row.new) else {
            panic!("old {old} and new {new} are apart:\n{:#?}", show(diff));
        };
        let lines = (a.lines.map(|it| it.first), b.lines.map(|it| it.first));
        assert_eq!(lines, (Some(old), Some(new)), "{:#?}", show(diff));
        assert!(!a.changed && !b.changed, "{:#?}", show(diff));
    }
}

/// The new cells of a line: all on rows of their own, and all marked.
#[track_caller]
fn assert_added(diff: &Diff, new: usize) {
    let rows = diff.rows.iter().filter(|row| {
        let cell = row.new.as_ref().and_then(|cell| cell.lines);
        cell.is_some_and(|lines| lines.first == new)
    });
    let rows: Vec<_> = rows.collect();
    assert!(!rows.is_empty());
    for row in rows {
        assert!(row.old.is_none(), "{:#?}", show(diff));
        let cell = row.new.as_ref().unwrap();
        assert!(cell.changed && cell.moved.is_none(), "{:#?}", show(diff));
    }
}

/// Whether some cell of a new line is marked as a change, and none as moved.
#[track_caller]
fn assert_changed(diff: &Diff, new: usize) {
    let cells = diff.rows.iter().filter_map(|row| row.new.as_ref());
    let cells: Vec<&Cell> = cells
        .filter(|cell| cell.lines.is_some_and(|lines| lines.first == new))
        .collect();
    assert!(cells.iter().any(|cell| cell.changed), "{:#?}", show(diff));
    assert!(
        cells.iter().all(|cell| cell.moved.is_none()),
        "{:#?}",
        show(diff)
    );
}

/// Each of these old lines and each of these new lines: marked as moved, and on a row
/// of its own.
#[track_caller]
fn assert_moved(diff: &Diff, old: RangeInclusive<usize>, new: RangeInclusive<usize>) {
    let mut seen = [0, 0];
    for row in &diff.rows {
        for (side, cell, lines) in [(0, &row.old, &old), (1, &row.new, &new)] {
            let Some(cell) = cell else { continue };
            let Some(first) = cell.lines.map(|it| it.first) else {
                continue;
            };
            if !lines.contains(&first) {
                continue;
            }
            seen[side] += 1;
            let alone = [&row.old, &row.new][1 - side].is_none();
            assert!(cell.moved.is_some() && alone, "{:#?}", show(diff));
        }
    }
    assert!(
        seen[0] >= old.count() && seen[1] >= new.count(),
        "{:#?}",
        show(diff)
    );
}

/// The text, further in.
fn indent(columns: usize, text: &str) -> String {
    let lines = text.lines();
    let lines = lines.map(|line| match line {
        "" => "\n".to_string(),
        line => format!("{:columns$}{line}\n", ""),
    });
    lines.collect()
}

#[track_caller]
fn assert_same_as_without_step(old: &str, new: &str) {
    let with = diffs(old, new, false);
    let without = diffs(old, new, true);
    for (with, without) in with.iter().zip(&without) {
        assert_eq!(show(with), show(without));
    }
}

/// The first line, counting from 1, that holds this text.
#[track_caller]
fn line_of(text: &str, needle: &str) -> usize {
    let at = text.lines().position(|line| line.contains(needle));
    at.expect(needle) + 1
}

/// The old `checkout`, as a function with no `self` so it fits in an impl too.
const CHECKOUT: &str = "\
fn checkout(order: &Order, request: &Request) -> Response {
    let account = &order.shop.account;
    let location = account.location_id;
    if location.is_none() {
        return Response::failed(\"No location\");
    }
    let token = get_token(request);

    let mut contact = Contact::default();
    let details = Details {
        amount: order.total.to_string(),
        currency: order.currency.to_uppercase(),
        contact: contact.clone(),
    };
    if let Some(name) = &order.first_name {
        contact.given = name.clone();
    }
    if let Some(email) = &order.email {
        contact.email = email.clone();
    }
    if let Some(phone) = &order.phone {
        contact.phone = phone.clone();
    }
    if let Some(city) = &order.city {
        contact.city = city.clone();
    }
    contact.details = details;

    Response::new(location, token, contact)
}
";

/// `checkout` with the statements about the contact in a helper that goes above it.
fn split(call: &str) -> String {
    let lines: Vec<&str> = CHECKOUT.lines().collect();
    let (head, block, tail) = (&lines[..7], &lines[8..27], &lines[28..]);
    let mut text = String::from("fn details(order: &Order) -> Contact {\n");
    for line in block {
        text.push_str(&format!("{line}\n"));
    }
    text.push_str("    contact\n}\n\n");
    for line in head {
        text.push_str(&format!("{line}\n"));
    }
    text.push_str(&format!("\n    let contact = {call}(order);\n\n"));
    for line in tail {
        text.push_str(&format!("{line}\n"));
    }
    text
}

fn free_old() -> String {
    CHECKOUT.to_string()
}

fn free_new() -> String {
    split("details")
}

fn impl_old(header: &str) -> String {
    format!("{header} {{\n{}}}\n", indent(4, CHECKOUT))
}

fn impl_new(header: &str) -> String {
    format!("{header} {{\n{}}}\n", indent(4, &split("Self::details")))
}

/// The old `checkout` stays paired with the new one, the helper is added and the call
/// is a change. What becomes of the statements that went into the helper depends on
/// what else the new text holds; see `assert_moved_out`.
#[track_caller]
fn assert_extracted(diff: &Diff, old: &str, new: &str) {
    let (a, b) = (line_of(old, "fn checkout"), line_of(new, "fn checkout"));
    assert_context(diff, a, b);
    for needle in ["let account", "let location", "let token"] {
        assert_context(diff, line_of(old, needle), line_of(new, needle));
    }
    assert_context(
        diff,
        line_of(old, "Response::new"),
        line_of(new, "Response::new"),
    );
    assert_added(diff, line_of(new, "fn details"));
    assert_changed(diff, line_of(new, "let contact = "));
}

/// The statements that went into the helper show as moved, at both ends.
#[track_caller]
fn assert_moved_out(diff: &Diff, old: &str, new: &str) {
    let lines = |text| line_of(text, "let mut contact")..=line_of(text, "contact.details =");
    assert_moved(diff, lines(old), lines(new));
}

#[test]
fn a_function_stays_paired_when_a_helper_goes_in_above_it() {
    let (old, new) = (free_old(), free_new());
    for diff in diffs(&old, &new, false) {
        assert_extracted(&diff, &old, &new);
        assert_moved_out(&diff, &old, &new);
    }
}

#[test]
fn a_method_stays_paired_when_a_helper_goes_in_above_it() {
    let (old, new) = (impl_old("impl Shop"), impl_new("impl Shop"));
    for diff in diffs(&old, &new, false) {
        assert_extracted(&diff, &old, &new);
        assert_moved_out(&diff, &old, &new);
    }
}

#[test]
fn without_the_step_the_helper_takes_the_signature() {
    let (old, new) = (impl_old("impl Shop"), impl_new("impl Shop"));
    let helper = line_of(&new, "fn details");
    for (at, diff) in diffs(&old, &new, true).into_iter().enumerate() {
        // The helper's signature keeps tokens of the old one unmarked. Where both
        // fit on one line they share a row; at 40 the old one breaks and the
        // helper's does not.
        let cells = diff.rows.iter().filter_map(|row| row.new.as_ref());
        let mut cells = cells.filter(|cell| cell.lines.is_some_and(|it| it.first == helper));
        assert!(
            cells.any(|cell| cell.tokens.iter().any(|token| token.mark == Mark::Unchanged)),
            "{:#?}",
            show(&diff)
        );
        let signature = diff.rows.iter().find_map(|row| {
            let line = |cell: &Option<Cell>| Some(cell.as_ref()?.lines?.first);
            (line(&row.old) == Some(line_of(&old, "fn checkout"))).then(|| line(&row.new))
        });
        if WIDTHS[at % WIDTHS.len()] > 40 {
            assert_eq!(signature, Some(Some(helper)), "{:#?}", show(&diff));
        }
    }
}

/// `other` gains a whole copy of the old `checkout`, which a matcher could pair with
/// the old one. The `checkout` of `Shop` stays, and so is its partner. The statements
/// that left it have two other ends, the helper and the copy, so they do not move.
#[track_caller]
fn assert_other_takes_no_pair(other: &str, wrap: fn(&str, &str) -> (String, String)) {
    let (old, new) = wrap("impl Shop", other);
    for diff in diffs(&old, &new, false) {
        assert_extracted(&diff, &old, &new);
    }
}

fn impls(shop: &str, other: &str) -> (String, String) {
    let copy = impl_old(other);
    let empty = format!("{other} {{}}\n");
    (
        format!("{}\n{empty}", impl_old(shop)),
        format!("{}\n{copy}", impl_new(shop)),
    )
}

#[test]
fn a_method_of_the_same_name_in_an_impl_of_another_type_does_not_take_the_pair() {
    assert_other_takes_no_pair("impl Till", impls);
}

#[test]
fn a_method_of_the_same_name_in_another_trait_impl_does_not_take_the_pair() {
    assert_other_takes_no_pair("impl Audit for Shop", impls);
    assert_other_takes_no_pair("impl Display for Shop", impls);
}

fn modules(shop: &str, other: &str) -> (String, String) {
    let (shop, other) = (
        shop.replace("impl ", "mod "),
        other.replace("impl ", "mod "),
    );
    let flat = |text: &str| text.replace("Self::", "");
    let (old, new) = (impl_old(&shop), flat(&impl_new(&shop)));
    let open = format!("{other} {{\n    fn open() {{}}\n}}\n");
    let copy = flat(&impl_old(&other));
    (format!("{old}\n{open}"), format!("{new}\n{copy}"))
}

#[test]
fn a_function_of_the_same_name_in_an_unrelated_module_does_not_take_the_pair() {
    assert_other_takes_no_pair("impl till", modules);
}

#[test]
fn two_functions_of_one_name_are_left_to_the_matcher() {
    let old = "\
#[cfg(unix)]
fn separator() -> String {
    let sign = String::from(\"/\");
    sign
}

#[cfg(windows)]
fn separator() -> String {
    let sign = String::from(\"\\\\\");
    sign
}
";
    let new = "\
fn quote(sign: &str) -> String {
    format!(\"{sign}\")
}

#[cfg(unix)]
fn separator() -> String {
    let sign = String::from(\"/\");
    quote(&sign)
}

#[cfg(windows)]
fn separator() -> String {
    let sign = String::from(\"\\\\\");
    quote(&sign)
}
";
    assert_same_as_without_step(old, new);
}

const PARSE: &str = "\
fn parse(line: &str) -> Result<(String, String), ParseError> {
    let trimmed = line.trim();
    let Some((name, value)) = trimmed.split_once('=') else {
        return Err(ParseError::MissingSign(trimmed.to_string()));
    };
    if name.trim().is_empty() {
        return Err(ParseError::EmptyName(trimmed.to_string()));
    }
    let name = name.trim().to_lowercase();
    let value = value.trim().trim_matches('\"').to_string();
    log::debug!(\"parsed {name} as {value}\");
    Ok((name, value))
}
";

const LOAD: &str = "\
fn load(path: &Path) -> Result<Settings, LoadError> {
    let mut settings = Settings::new();
    let text = std::fs::read_to_string(path).map_err(LoadError::Read)?;
    for (number, line) in text.lines().enumerate() {
        if line.starts_with('#') || line.is_empty() {
            continue;
        }
        match parse(line) {
            Ok((name, value)) => settings.insert(name, value),
            Err(error) => return Err(LoadError::Parse(number + 1, error)),
        }
    }
    settings.validate()?;
    Ok(settings)
}
";

#[test]
fn two_functions_that_change_places_are_left_to_the_matcher() {
    let module =
        |one: &str, two: &str| format!("mod reader {{\n{}\n{}}}\n", indent(4, one), indent(4, two));
    let (old, new) = (module(PARSE, LOAD), module(LOAD, PARSE));
    assert_same_as_without_step(&old, &new);
}

#[test]
fn a_method_that_went_to_another_impl_is_left_to_the_matcher() {
    let save = "\
fn save(path: &Path, text: &str) {
    let mut file = File::create(path).unwrap();
    file.write_all(text.as_bytes()).unwrap();
}
";
    let old = format!(
        "impl Reader {{\n{}\n{}}}\n\nimpl Writer {{\n{}}}\n",
        indent(4, PARSE),
        indent(4, LOAD),
        indent(4, save)
    );
    let new = format!(
        "impl Reader {{\n{}}}\n\nimpl Writer {{\n{}\n{}}}\n",
        indent(4, LOAD),
        indent(4, save),
        indent(4, PARSE)
    );
    assert_same_as_without_step(&old, &new);
}
