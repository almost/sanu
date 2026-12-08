//! A helper put in just above a function or method that stays, in JavaScript,
//! TypeScript, JSX and TSX. The function must stay paired with itself, so that its
//! opening reads as context and not as moved code.

use sanu::declarations::keep_paired;
use sanu::diff::{Diff, Options, Pair};
use sanu::language::Language::{self, Html, JavaScript, Jsx, Tsx, TypeScript};
use sanu::layout::lay_out;
use sanu::marks::Mark;
use sanu::matcher::{GaveUp, Limits, MatchedBy, match_sources};
use sanu::moves;
use sanu::rows::Cell;

/// The languages, and whether the text may hold markup.
const LANGUAGES: [(Language, bool); 4] = [
    (JavaScript, false),
    (TypeScript, false),
    (Jsx, true),
    (Tsx, true),
];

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
fn diffs(language: Language, old: &str, new: &str, ignore_declarations: bool) -> Vec<Diff> {
    let mut found = vec![];
    for (limits, by) in SEARCHES {
        let layouts = [old, new].map(|text| lay_out(text, language, 320));
        let [a, b] = layouts.each_ref().map(|layout| &layout.source);
        let plugin = language.plugin().unwrap();
        let mut matches = match_sources(language, limits, a, b).matches;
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
        let pair = Pair::new(old, new, Some(language), options);
        for width in WIDTHS {
            let diff = pair.at(width);
            if diff.as_written.is_none() {
                assert_eq!(diff.matched_by, Some(by), "at {width} in {language:?}");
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

#[track_caller]
fn assert_same_as_without_step(language: Language, old: &str, new: &str) {
    let with = diffs(language, old, new, false);
    let without = diffs(language, old, new, true);
    for (with, without) in with.iter().zip(&without) {
        assert_eq!(show(with), show(without));
    }
}

/// The line (from 1) of the first line of the text that holds this.
#[track_caller]
fn line_of(text: &str, needle: &str) -> usize {
    let at = text.lines().position(|line| line.contains(needle));
    at.unwrap_or_else(|| panic!("no {needle:?} in\n{text}")) + 1
}

const HEAD: &str = "\
function checkout(order, request) {
  const account = order.shop.account;
  const location = account.locationId;
  if (!location) {
    throw new Error(\"No location\");
  }
  const token = getToken(request);

";

const BLOCK: &str = "\
  const contact = {};
  const details = {
    amount: String(order.total),
    currency: order.currency.toUpperCase(),
    contact,
  };
  if (order.firstName || order.lastName) {
    contact.given = order.firstName;
    contact.family = order.lastName;
  }
  if (order.email) {
    contact.email = order.email;
  }
  if (order.phone) {
    contact.phone = order.phone;
  }
  if (order.city) {
    contact.city = order.city;
  }
  if (order.postcode) {
    contact.postcode = order.postcode;
  }
";

const SETUP: &str = "\
setup(config) {
  this.config = config;
}
";

fn ending(markup: bool) -> &'static str {
    match markup {
        false => "  return respond(location, token, details);\n}\n",
        true => "  return <Form location={location} token={token} details={details} />;\n}\n",
    }
}

/// The function before and after a helper is taken out of it. The edit is in
/// the call that replaces the block.
fn free_function(markup: bool) -> [String; 2] {
    let old = format!("{HEAD}{BLOCK}\n{}", ending(markup));
    let helper = format!("function buildDetails(order) {{\n{BLOCK}  return details;\n}}\n\n");
    let new = format!(
        "{helper}{HEAD}  const details = buildDetails(order);\n\n{}",
        ending(markup)
    );
    [old, new]
}

/// A method, written as a member of a class or of an object literal.
fn member(function: &str, separator: &str) -> String {
    let text = function.trim_end();
    let text = text.strip_prefix("function ").unwrap_or(text);
    let text = text.replace("buildDetails(order);", "this.buildDetails(order);");
    indent(2, &format!("{text}{separator}\n"))
}

/// `Shop` before and after, with the same edit. `open` and `close` are the first
/// and last lines, and `separator` follows a member.
fn shop(markup: bool, open: &str, close: &str, separator: &str) -> [String; 2] {
    let [old, new] = free_function(markup);
    let setup = member(SETUP, separator);
    let (helper, check) = new.split_once("\n\n").unwrap();
    let (helper, check) = (member(helper, separator), member(check, separator));
    [
        format!("{open}\n{setup}\n{}{close}\n", member(&old, separator)),
        format!("{open}\n{setup}\n{helper}\n{check}{close}\n"),
    ]
}

fn class_shop(markup: bool) -> [String; 2] {
    shop(markup, "class Shop {", "}", "")
}

/// The old `checkout` is the new one, `buildDetails` is new, and the statements it
/// took from `checkout` moved there.
#[track_caller]
fn assert_extracted(diff: &Diff, old: &str, new: &str) {
    let signature = "checkout(order, request) {";
    let (a, b) = (line_of(old, signature), line_of(new, signature));
    for step in 0..=6 {
        assert_context(diff, a + step, b + step);
    }
    assert_added(diff, line_of(new, "buildDetails(order) {"));
    assert_changed(diff, line_of(new, "buildDetails(order);"));
    let [from, to] = moved(diff);
    let (moved_from, moved_to) = (
        line_of(old, "const contact = {}"),
        line_of(new, "const contact = {}"),
    );
    assert!(from.contains(&moved_from), "{:#?}", show(diff));
    assert!(to.contains(&moved_to), "{:#?}", show(diff));
}

#[test]
fn a_function_stays_paired_when_a_helper_goes_in_above_it() {
    for (language, markup) in LANGUAGES {
        let [old, new] = free_function(markup);
        for diff in diffs(language, &old, &new, false) {
            assert_extracted(&diff, &old, &new);
        }
    }
}

#[test]
fn a_method_stays_paired_when_a_helper_goes_in_above_it() {
    for (language, markup) in LANGUAGES {
        let [old, new] = class_shop(markup);
        for diff in diffs(language, &old, &new, false) {
            assert_extracted(&diff, &old, &new);
        }
    }
}

#[test]
fn without_the_step_the_helper_takes_the_signature() {
    for (language, markup) in LANGUAGES {
        for [old, new] in [free_function(markup), class_shop(markup)] {
            let signature = line_of(&old, "checkout(order, request) {");
            let helper = line_of(&new, "buildDetails(order) {");
            for diff in diffs(language, &old, &new, true) {
                let paired = diff.rows.iter().find_map(|row| {
                    let line = |cell: &Option<Cell>| Some(cell.as_ref()?.lines?.first);
                    (line(&row.old) == Some(signature)).then(|| line(&row.new))
                });
                assert_eq!(paired, Some(Some(helper)), "{:#?}", show(&diff));
            }
        }
    }
}

/// `checkout` with another one of the name in front, which is the same in both.
#[test]
fn a_method_stays_paired_in_its_own_class() {
    let till = "class Till {\n  checkout(order) {\n    const account = order.shop.account;\n    return respond(account);\n  }\n}\n\n";
    for (language, markup) in LANGUAGES {
        let [old, new] = class_shop(markup);
        let (old, new) = (format!("{till}{old}"), format!("{till}{new}"));
        for diff in diffs(language, &old, &new, false) {
            for line in 1..=6 {
                assert_context(&diff, line, line);
            }
            assert_extracted(&diff, &old, &new);
        }
    }
}

#[test]
fn a_method_of_the_same_name_in_another_class_does_not_take_the_pair() {
    // `Till` gains a whole copy of the old `checkout`, which a matcher could pair
    // with the old one. The `checkout` of `Shop` stays, and so is its partner.
    for (language, markup) in LANGUAGES {
        let [old, new] = class_shop(markup);
        let copy = member(&free_function(markup)[0], "");
        let old = format!("{old}\nclass Till {{\n  run() {{\n    return 1;\n  }}\n}}\n");
        let new = format!("{new}\nclass Till {{\n{copy}}}\n");
        for diff in diffs(language, &old, &new, false) {
            let signature = "checkout(order, request) {";
            let a = line_of(&old, signature);
            let b = line_of(&new, signature);
            assert_context(&diff, a, b);
            assert_added(&diff, line_of(&new, "buildDetails(order) {"));
        }
    }
}

#[test]
fn a_function_of_the_same_name_in_another_enclosing_function_does_not_take_the_pair() {
    // `wrapB` gains a copy of the old `checkout`, which a matcher could pair with
    // the one in `wrapA`. That one stays, with an edit in it, and so is its partner.
    for (language, markup) in LANGUAGES {
        let [old, _] = free_function(markup);
        let edited = old.replace("getToken(request)", "getToken(request, order)");
        let wrap =
            |name: &str, text: &str| format!("function {name}() {{\n{}}}\n", indent(2, text));
        let old = format!("{}\n{}", wrap("wrapA", &old), wrap("wrapB", "return 1;\n"));
        let new = format!(
            "{}\n{}",
            wrap("wrapA", &edited),
            wrap("wrapB", &free_function(markup)[0])
        );
        for diff in diffs(language, &old, &new, false) {
            let signature = "checkout(order, request) {";
            let a = line_of(&old, signature);
            let b = line_of(&new, signature);
            for step in 0..=5 {
                assert_context(&diff, a + step, b + step);
            }
            assert_changed(&diff, b + 6);
        }
    }
}

#[test]
fn a_getter_and_a_setter_of_one_name_are_left_to_the_matcher() {
    let old = "\
class Cart {
  get total() {
    return this.items.reduce((sum, item) => sum + item.price, 0);
  }

  set total(value) {
    this.fixedTotal = value;
  }
}
";
    let new = "\
class Cart {
  prices() {
    return this.items.map((item) => item.price);
  }

  get total() {
    return this.prices().reduce((sum, price) => sum + price, 0);
  }

  set total(value) {
    this.fixedTotal = Math.round(value);
  }
}
";
    for (language, _) in LANGUAGES {
        assert_same_as_without_step(language, old, new);
    }
}

#[test]
fn an_object_literal_method_stays_paired_when_its_object_pairs() {
    for (language, markup) in LANGUAGES {
        let [old, new] = shop(markup, "const shop = {", "};", ",");
        for diff in diffs(language, &old, &new, false) {
            assert_extracted(&diff, &old, &new);
        }
    }
}

#[test]
fn an_object_literal_with_no_clear_counterpart_is_left_to_the_matcher() {
    for (language, markup) in LANGUAGES {
        // The object is an argument, so it has no name to pair it by.
        let [old, new] = shop(markup, "register({", "});", ",");
        assert_same_as_without_step(language, &old, &new);
    }
}

const PARSE: &str = "\
parse(line) {
  const [name, value] = line.split('=');
  if (!name) {
    throw new Error(line);
  }
  return [name.trim(), value.trim()];
}
";

const LOAD: &str = "\
load(path) {
  const settings = {};
  for (const line of readLines(path)) {
    const [name, value] = this.parse(line);
    settings[name] = value;
  }
  return settings;
}
";

const SAVE: &str = "\
save(path) {
  const file = openFile(path, 'w');
  file.write(this.text);
}
";

fn class(name: &str, members: &[&str]) -> String {
    let members: Vec<String> = members.iter().map(|text| indent(2, text)).collect();
    format!("class {name} {{\n{}}}\n", members.join("\n"))
}

#[test]
fn two_methods_that_change_places_still_show_one_as_moved() {
    for (language, _) in LANGUAGES {
        let (old, new) = (
            class("Reader", &[PARSE, LOAD]),
            class("Reader", &[LOAD, PARSE]),
        );
        for diff in diffs(language, &old, &new, false) {
            let [from, to] = moved(&diff);
            assert!(!from.is_empty() && !to.is_empty(), "{:#?}", show(&diff));
        }
        assert_same_as_without_step(language, &old, &new);
    }
}

#[test]
fn a_method_that_went_to_another_class_still_shows_as_moved() {
    for (language, _) in LANGUAGES {
        let old = format!(
            "{}\n{}",
            class("Reader", &[PARSE, LOAD]),
            class("Writer", &[SAVE])
        );
        let new = format!(
            "{}\n{}",
            class("Reader", &[LOAD]),
            class("Writer", &[SAVE, PARSE])
        );
        for diff in diffs(language, &old, &new, false) {
            let [from, to] = moved(&diff);
            let parse = line_of(&old, "parse(line) {");
            assert!(from.contains(&parse), "{:#?}", show(&diff));
            assert!(
                to.contains(&line_of(&new, "parse(line) {")),
                "{:#?}",
                show(&diff)
            );
        }
    }
}

#[test]
fn an_html_script_tag_is_left_alone() {
    let [old, new] = free_function(false);
    let page =
        |script: &str| format!("<html>\n<body>\n<script>\n{script}</script>\n</body>\n</html>\n");
    let (old, new) = (page(&old), page(&new));
    assert!(Html.plugin().is_none_or(|plugin| {
        let source = lay_out(&old, Html, 320).source;
        plugin.declarations(&source).is_empty()
    }));
    for (limits, _) in SEARCHES {
        for ignore_declarations in [false, true] {
            let options = Options {
                limits,
                ignore_declarations,
                ..Options::default()
            };
            let pair = Pair::new(&old, &new, Some(Html), options);
            let shown: Vec<Vec<String>> = WIDTHS.map(|width| show(&pair.at(width))).to_vec();
            let other = Options {
                limits,
                ignore_declarations: !ignore_declarations,
                ..Options::default()
            };
            let pair = Pair::new(&old, &new, Some(Html), other);
            let other: Vec<Vec<String>> = WIDTHS.map(|width| show(&pair.at(width))).to_vec();
            assert_eq!(shown, other);
        }
    }
}
