//! A helper put in just above a function that stays. The function must stay paired
//! with itself, so that its opening reads as context and not as moved code.

use sanu::declarations::keep_paired;
use sanu::diff::{Diff, Options, Pair};
use sanu::language::Language::Python;
use sanu::layout::lay_out;
use sanu::marks::Mark;
use sanu::matcher::{GaveUp, Limits, MatchedBy, match_sources};
use sanu::moves;
use sanu::rows::Cell;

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
        let layouts = [old, new].map(|text| lay_out(text, Python, 320));
        let [a, b] = layouts.each_ref().map(|layout| &layout.source);
        let plugin = Python.plugin().unwrap();
        let mut matches = match_sources(Python, limits, a, b).matches;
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
        let pair = Pair::new(old, new, Some(Python), options);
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

/// The first lines of the cells that moved, old and new.
fn moved(diff: &Diff) -> [Vec<usize>; 2] {
    let lines = |cells: Vec<Option<&Cell>>| {
        let cells = cells.into_iter().flatten();
        let cells = cells.filter(|cell| cell.moved.is_some());
        let mut lines: Vec<usize> = cells.filter_map(|cell| Some(cell.lines?.first)).collect();
        lines.dedup();
        lines
    };
    [
        lines(diff.rows.iter().map(|row| row.old.as_ref()).collect()),
        lines(diff.rows.iter().map(|row| row.new.as_ref()).collect()),
    ]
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

/// Leaves one level of indentation out.
fn dedent(text: &str) -> String {
    let lines = text
        .lines()
        .map(|line| format!("{}\n", line.strip_prefix("    ").unwrap_or(line)));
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

const SHOP: &str = "\
class Shop:
    def setup(self, config: Config) -> None:
        self.config = config

    def checkout(self, order: Order, request: Request) -> Response:
        \"\"\"Start the checkout and return the form.\"\"\"
        account = order.shop.account
        location = account.location_id
        if not location:
            raise ValueError(\"No location\")
        token = get_token(request)

        contact: dict[str, object] = {}
        details: dict[str, object] = {
            \"amount\": str(order.total),
            \"currency\": order.currency.upper(),
            \"contact\": contact,
        }
        if order.first_name or order.last_name:
            contact[\"given\"] = order.first_name
            contact[\"family\"] = order.last_name
        if order.email:
            contact[\"email\"] = order.email
        if order.phone:
            contact[\"phone\"] = order.phone
        if order.city:
            contact[\"city\"] = order.city
        if order.postcode:
            contact[\"postcode\"] = order.postcode

        return Response(location, token, details)
";

const SHOP_SPLIT: &str = "\
class Shop:
    def setup(self, config: Config) -> None:
        self.config = config

    def _details(self, order: Order) -> dict[str, object]:
        \"\"\"What the bank checks.\"\"\"
        contact: dict[str, object] = {}
        details: dict[str, object] = {
            \"amount\": str(order.total),
            \"currency\": order.currency.upper(),
            \"contact\": contact,
        }
        if order.first_name or order.last_name:
            contact[\"given\"] = order.first_name
            contact[\"family\"] = order.last_name
        if order.email:
            contact[\"email\"] = order.email
        if order.phone:
            contact[\"phone\"] = order.phone
        if order.city:
            contact[\"city\"] = order.city
        if order.postcode:
            contact[\"postcode\"] = order.postcode
        return details

    def checkout(self, order: Order, request: Request) -> Response:
        \"\"\"Start the checkout and return the form.\"\"\"
        account = order.shop.account
        location = account.location_id
        if not location:
            raise ValueError(\"No location\")
        token = get_token(request)

        details = self._details(order)

        return Response(location, token, details)
";

/// The old `checkout` at line 5 is the new one at 26, `_details` is new, and the
/// statements it took from `checkout` moved there.
#[track_caller]
fn assert_extracted(diff: &Diff, shift: usize) {
    assert_context(diff, 5 - shift, 26 - shift);
    for line in 6..=11 {
        assert_context(diff, line - shift, line + 21 - shift);
    }
    assert_context(diff, 31 - shift, 36 - shift);
    assert_added(diff, 5 - shift);
    assert_changed(diff, 34 - shift);
    let [old, new] = moved(diff);
    assert!(old.contains(&(13 - shift)), "{:#?}", show(diff));
    assert!(new.contains(&(7 - shift)), "{:#?}", show(diff));
}

#[test]
fn a_method_stays_paired_when_a_helper_goes_in_above_it() {
    for diff in diffs(SHOP, SHOP_SPLIT, false) {
        assert_extracted(&diff, 0);
    }
}

#[test]
fn without_the_step_the_helper_takes_the_signature() {
    for diff in diffs(SHOP, SHOP_SPLIT, true) {
        let signature = diff.rows.iter().find_map(|row| {
            let line = |cell: &Option<Cell>| Some(cell.as_ref()?.lines?.first);
            (line(&row.old) == Some(5)).then(|| line(&row.new))
        });
        assert_eq!(signature, Some(Some(5)), "{:#?}", show(&diff));
    }
}

#[test]
fn a_function_stays_paired_when_a_helper_goes_in_above_it() {
    // Without the class and its first method, the lines are 4 fewer.
    let free = |text: &str| {
        dedent(
            &text
                .lines()
                .skip(4)
                .map(|line| format!("{line}\n"))
                .collect::<String>(),
        )
    };
    let (old, new) = (free(SHOP), free(SHOP_SPLIT));
    for diff in diffs(&old, &new, false) {
        assert_extracted(&diff, 4);
    }
}

#[test]
fn a_method_stays_paired_in_its_own_class() {
    // The other class has a `checkout` too, which is the same in both.
    let other = "class Till:\n    def checkout(self, order: Order) -> Response:\n        account = order.shop.account\n        return Response(account)\n\n\n";
    let old = format!("{other}{SHOP}");
    let new = format!("{other}{SHOP_SPLIT}");
    for diff in diffs(&old, &new, false) {
        for line in 1..=4 {
            assert_context(&diff, line, line);
        }
        assert_extracted_after(&diff, 6);
    }
}

/// `assert_extracted` for the text after this many lines.
#[track_caller]
fn assert_extracted_after(diff: &Diff, lines: usize) {
    assert_context(diff, 5 + lines, 26 + lines);
    for line in 6..=11 {
        assert_context(diff, line + lines, line + 21 + lines);
    }
    assert_added(diff, 5 + lines);
    assert_changed(diff, 34 + lines);
}

#[test]
fn a_method_of_the_same_name_in_another_class_does_not_take_the_pair() {
    // `Till` gains a whole copy of the old `checkout`, which a matcher could pair with
    // the old one. The `checkout` of `Shop` stays, and so is its partner.
    let copy = SHOP
        .lines()
        .skip(4)
        .map(|line| format!("{line}\n"))
        .collect::<String>();
    let old = format!("{SHOP}\n\nclass Till:\n    pass\n");
    let new = format!("{SHOP_SPLIT}\n\nclass Till:\n{copy}");
    for diff in diffs(&old, &new, false) {
        assert_extracted_after(&diff, 0);
    }
}

#[test]
fn two_methods_of_one_name_are_left_to_the_matcher() {
    let old = "\
class Cart:
    @property
    def total(self):
        return sum(item.price for item in self.items)

    @total.setter
    def total(self, value):
        self.fixed_total = value
";
    let new = "\
class Cart:
    def _prices(self):
        return [item.price for item in self.items]

    @property
    def total(self):
        return sum(self._prices())

    @total.setter
    def total(self, value):
        self.fixed_total = round(value, 2)
";
    assert_same_as_without_step(old, new);
}

#[test]
fn a_syntax_error_leaves_the_matcher_alone() {
    let broken = SHOP_SPLIT.replace("def _details(self", "def _details(self,,");
    assert_same_as_without_step(SHOP, &broken);
}

const PARSE: &str = "\
def parse(self, line):
    name, _, value = line.partition('=')
    if not name:
        raise ValueError(line)
    return name.strip(), value.strip()
";

const LOAD: &str = "\
def load(self, path):
    settings = {}
    with open(path) as file:
        for line in file:
            name, value = self.parse(line)
            settings[name] = value
    return settings
";

#[test]
fn two_methods_that_change_places_still_show_one_as_moved() {
    let class =
        |one: &str, two: &str| format!("class Reader:\n{}\n{}", indent(4, one), indent(4, two));
    let (old, new) = (class(PARSE, LOAD), class(LOAD, PARSE));
    for diff in diffs(&old, &new, false) {
        let [old, new] = moved(&diff);
        assert_eq!(old.len(), 5, "{:#?}", show(&diff));
        assert_eq!(new.len(), 5, "{:#?}", show(&diff));
    }
    assert_same_as_without_step(&old, &new);
}

#[test]
fn a_method_that_went_to_another_class_still_shows_as_moved() {
    let save =
        "def save(self, path):\n    with open(path, 'w') as file:\n        file.write(self.text)\n";
    let old = format!(
        "class Reader:\n{}\n{}\n\nclass Writer:\n{}",
        indent(4, PARSE),
        indent(4, LOAD),
        indent(4, save)
    );
    let new = format!(
        "class Reader:\n{}\n\nclass Writer:\n{}\n{}",
        indent(4, LOAD),
        indent(4, save),
        indent(4, PARSE)
    );
    for diff in diffs(&old, &new, false) {
        let [old, new] = moved(&diff);
        assert_eq!(old, [2, 3, 4, 5, 6], "{:#?}", show(&diff));
        assert_eq!(new.len(), 5, "{:#?}", show(&diff));
    }
}
