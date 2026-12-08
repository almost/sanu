//! Moved code. A reader who does not see that a block moved has to compare the two ends by
//! eye, and one who sees a move that is none looks for something that is not there.

use sanu::diff::{Diff, Options, Pair};
use sanu::language::Language::{self, Css, Python, Rust, Tsx, TypeScript};
use sanu::layout::lay_out;
use sanu::marks::Mark;
use sanu::matcher::{Limits, match_sources};
use sanu::moves;
use sanu::rows::{Cell, Row};

/// Each line that moved: the side, its line, the lines of the other end, and the text with
/// `[ ]` round what changed in it.
fn moved(diff: &Diff) -> Vec<String> {
    let side = |sign: char, cell: fn(&Row) -> Option<&Cell>| {
        let cells = diff.rows.iter().filter_map(cell);
        let cells = cells.filter(|cell| !cell.text.is_empty());
        let lines = cells.filter_map(move |cell| {
            let other = cell.moved?;
            assert!(cell.changed, "a move is a change");
            let line = cell.lines.map_or(0, |lines| lines.first);
            let (first, last) = (other.first, other.last);
            Some(format!(
                "{sign}{line} ({first}-{last}) {}",
                with_changes(cell)
            ))
        });
        lines.collect::<Vec<_>>()
    };
    let old = side('-', |row| row.old.as_ref());
    let new = side('+', |row| row.new.as_ref());
    [old, new].concat()
}

fn with_changes(cell: &Cell) -> String {
    let mut text = cell.text.clone();
    for token in cell.tokens.iter().rev() {
        match token.mark {
            Mark::Moved => {}
            Mark::Added | Mark::Removed => {
                text.insert(token.range.end, ']');
                text.insert(token.range.start, '[');
            }
            Mark::Unchanged => panic!("{:?} has a word without a mark", cell.text),
        }
    }
    text.replace("][", "").replace("] [", " ")
}

/// Every marked part that did not move, as old and new, without what depends on the width.
fn changed(diff: &Diff) -> [Vec<&str>; 2] {
    let side = |cell: fn(&Row) -> Option<&Cell>, mark| {
        let cells = diff.rows.iter().filter_map(cell);
        let parts = cells.flat_map(move |cell| {
            let tokens = cell.tokens.iter().filter(move |token| token.mark == mark);
            let parts = tokens.map(|token| &cell.text[token.range.clone()]);
            parts.filter(|part| !matches!(*part, "(" | ")" | ","))
        });
        parts.collect()
    };
    [
        side(|row| row.old.as_ref(), Mark::Removed),
        side(|row| row.new.as_ref(), Mark::Added),
    ]
}

/// Also checks that the matches are sound, and that no row holds a moved line and another.
#[track_caller]
fn diff(language: Language, old: &str, new: &str) -> Diff {
    let layouts = [old, new].map(|text| lay_out(text, language, 320));
    let [a, b] = layouts.each_ref().map(|layout| &layout.source);
    let mut matches = match_sources(language, Limits::default(), a, b).matches;
    let found = moves::find(language.plugin().unwrap(), a, b, &mut matches);
    assert_eq!(matches.check_with_moves(a, b, &found), Ok(()));

    let pair = Pair::new(old, new, Some(language), Options::default());
    let diffs = [40, 80, 320].map(|width| pair.at(width));
    for diff in &diffs {
        assert!(!diff.formatting_only && !diff.used_safety_net);
        assert_eq!(changed(diff), changed(&diffs[2]));
        for row in &diff.rows {
            let both = row.old.as_ref().zip(row.new.as_ref());
            assert!(both.is_none_or(|(a, b)| a.moved.is_none() && b.moved.is_none()));
        }
    }
    let [_, at_80, _] = diffs;
    at_80
}

#[track_caller]
fn assert_no_move(language: Language, old: &str, new: &str) {
    assert_eq!(moved(&diff(language, old, new)), Vec::<String>::new());
}

/// The text, further in. A Rust string that goes on after its first line loses the spaces
/// that it starts with.
fn indent(columns: usize, text: &str) -> String {
    let lines = text.lines();
    let lines = lines.map(|line| format!("{:columns$}{line}\n", ""));
    lines.collect()
}

const PARSE: &str = "\
def parse(line):
    name, _, value = line.partition('=')
    if not name:
        raise ValueError(line)
    return name.strip(), value.strip()
";

const LOAD: &str = "\
def load(path):
    settings = {}
    with open(path) as file:
        for line in file:
            name, value = parse(line)
            settings[name] = value
    return settings
";

const SAVE: &str = "\
def save(path, settings):
    with open(path, 'w') as file:
        for name in sorted(settings):
            file.write(f'{name}={settings[name]}\\n')
";

#[test]
fn a_function_that_moved_and_changed_shows_only_the_edit() {
    let old = format!("{PARSE}\n\n{LOAD}\n\n{SAVE}");
    let edited = PARSE.replace("ValueError(line)", "SyntaxError(line)");
    let new = format!("{LOAD}\n\n{SAVE}\n\n{edited}");
    let diff = diff(Python, &old, &new);
    assert_eq!(
        moved(&diff),
        [
            "-1 (16-20) def parse(line):",
            "-2 (16-20)     name, _, value = line.partition(\"=\")",
            "-3 (16-20)     if not name:",
            "-4 (16-20)         raise [ValueError](line)",
            "-5 (16-20)     return name.strip(), value.strip()",
            "+16 (1-5) def parse(line):",
            "+17 (1-5)     name, _, value = line.partition(\"=\")",
            "+18 (1-5)     if not name:",
            "+19 (1-5)         raise [SyntaxError](line)",
            "+20 (1-5)     return name.strip(), value.strip()",
        ]
    );
    assert_eq!(changed(&diff), [["ValueError"], ["SyntaxError"]]);
}

#[test]
fn an_element_that_moved_shows_at_both_ends() {
    let notice = "\
<aside className=\"notice\">
  <h2>Opening hours</h2>
  <p>We are open from nine to five.</p>
</aside>
";
    let list = "\
<ul>
  {visits.map((visit) => (
    <li key={visit.id}>
      <a href={visit.url}>{visit.title}</a> by {visit.host}
    </li>
  ))}
</ul>
";
    let page = |parts: String| {
        let parts = indent(6, &parts);
        format!(
            "const Page = ({{ visits }}) => {{\n  return (\n    <main>\n{parts}    </main>\n  );\n}};\n"
        )
    };
    let old = page(format!("{notice}{list}"));
    let new = page(format!("{list}{}", notice.replace("nine", "ten")));
    let diff = diff(Tsx, &old, &new);
    assert_eq!(
        moved(&diff),
        [
            "-4 (11-14)       <aside className=\"notice\">",
            "-5 (11-14)         <h2>Opening hours</h2>",
            "-6 (11-14)         <p>We are open from [nine] to five.</p>",
            "-7 (11-14)       </aside>",
            "+11 (4-7)       <aside className=\"notice\">",
            "+12 (4-7)         <h2>Opening hours</h2>",
            "+13 (4-7)         <p>We are open from [ten] to five.</p>",
            "+14 (4-7)       </aside>",
        ]
    );
}

#[test]
fn small_and_common_pieces_do_not_move() {
    for piece in [
        "total = 0\n",
        "from collections.abc import Iterable, Mapping, Sequence\nfrom pathlib import Path, PurePath\n",
        "if found:\n    return_code = None\n",
    ] {
        assert_no_move(
            Python,
            &format!("{piece}\n\n{LOAD}\n\n{SAVE}"),
            &format!("{LOAD}\n\n{SAVE}\n\n{piece}"),
        );
    }
    let guard = "  if (!ready) {\n    return null;\n  }\n";
    let rest = "  const part = start(engine, first, second);\n  watch(engine, part);\n";
    assert_no_move(
        TypeScript,
        &format!("function f() {{\n{guard}{rest}}}\n"),
        &format!("function f() {{\n{rest}{guard}}}\n"),
    );
}

#[test]
fn a_block_with_two_possible_other_ends_does_not_move() {
    assert_no_move(
        Python,
        &format!("{PARSE}\n\n{LOAD}\n\n{SAVE}"),
        &format!("{LOAD}\n\n{PARSE}\n\n{SAVE}\n\n{PARSE}"),
    );
    // Also when neither is the same as it was.
    let [one, two] = ["KeyError", "OSError"].map(|name| PARSE.replace("ValueError", name));
    assert_no_move(
        Python,
        &format!("{PARSE}\n\n{LOAD}\n\n{SAVE}"),
        &format!("{LOAD}\n\n{one}\n\n{SAVE}\n\n{two}"),
    );
}

#[test]
fn of_two_functions_that_change_places_one_moved() {
    let diff = diff(
        Python,
        &format!("{PARSE}\n\n{LOAD}"),
        &format!("{LOAD}\n\n{PARSE}"),
    );
    let moved = moved(&diff);
    assert_eq!(moved.len(), 10, "the five lines of `parse`, twice");
    assert!(moved[0].ends_with("def parse(line):"), "{moved:#?}");
    assert_eq!(changed(&diff), [[""; 0], [""; 0]]);
}

#[test]
fn a_method_that_left_its_class_is_not_marked_again_for_its_indentation() {
    let outside = "\
def checksum(data):
    total = 0
    for value in data:
        total = (total * 31 + value) % 65521
    return total
";
    let method = indent(4, outside);
    let class = "class Reader:\n    def open(self, path):\n        self.path = path\n";
    // Past another function, and then just out of the class above it.
    for (old, new, lines) in [
        (
            format!("{class}\n{method}\n\n{SAVE}"),
            format!("{class}\n\n{SAVE}\n\n{outside}"),
            ["-5 (12-16)", "+12 (5-9)"],
        ),
        (
            format!("{class}\n{method}\n\n{SAVE}"),
            format!("{class}\n\n{outside}\n\n{SAVE}"),
            ["-5 (6-10)", "+6 (5-9)"],
        ),
    ] {
        let diff = diff(Python, &old, &new);
        let moved = moved(&diff);
        assert_eq!(moved.len(), 10, "{moved:#?}");
        assert_eq!(moved[0], format!("{}     def checksum(data):", lines[0]));
        assert_eq!(moved[5], format!("{} def checksum(data):", lines[1]));
        assert_eq!(changed(&diff), [[""; 0], [""; 0]]);
    }
}

#[test]
fn a_line_that_left_an_if_inside_moved_code_still_shows() {
    let edited = PARSE.replace("    return name.strip()", "        return name.strip()");
    let diff = diff(
        Python,
        &format!("{PARSE}\n\n{LOAD}\n\n{SAVE}"),
        &format!("{LOAD}\n\n{SAVE}\n\n{edited}"),
    );
    let moved = moved(&diff);
    assert_eq!(
        moved[4],
        "-5 (16-20)     [return name.strip(), value.strip()]"
    );
    assert_eq!(
        moved[9],
        "+20 (1-5)         [return name.strip(), value.strip()]"
    );
}

#[test]
fn statements_that_moved_together_into_a_new_function_are_one_move() {
    let body = "\
name, _, value = line.partition('=')
# Names are in lower case.
name = name.strip().lower()
value = value.strip()
";
    let body = indent(4, body);
    let edited = body.replace("value.strip()", "value.strip(QUOTES)");
    let rest = "    if name in settings:
        log.warning('%s is there twice, at %s', name, path)
    settings[name] = value
    for watcher in watchers:
        watcher.update(name, settings)
";
    let start = "def load(path, line, settings):\n";
    let old = format!("{start}{body}{rest}\n\n{SAVE}");
    let call = "    name, value = parse(line)\n";
    let new = format!(
        "{start}{call}{rest}\n\n{SAVE}\n\ndef parse(line):\n{edited}    return name, value\n"
    );
    let diff = diff(Python, &old, &new);
    let moved = moved(&diff);
    assert_eq!(moved.len(), 8, "{moved:#?}");
    assert!(
        moved[7].ends_with("value = value.strip([QUOTES])"),
        "{moved:#?}"
    );
    assert!(moved[0].starts_with("-2 (17-20)") && moved[4].starts_with("+17 (2-5)"));
}

#[test]
fn moves_can_be_turned_off() {
    let (old, new) = (format!("{PARSE}\n\n{LOAD}"), format!("{LOAD}\n\n{PARSE}"));
    let options = Options {
        ignore_moves: true,
        ..Options::default()
    };
    let diff = Pair::new(&old, &new, Some(Python), options).at(80);
    assert_eq!(moved(&diff), Vec::<String>::new());
    assert!(changed(&diff).iter().all(|side| side.contains(&"parse")));
}

#[test]
fn thousands_of_blocks_that_look_alike_take_little_work() {
    let function = |index: usize, added: usize| {
        format!(
            "def step_{index}(value):\n    total = value + {added}\n    total *= rate_{index}\n    return total\n\n\n"
        )
    };
    let old: String = (0..3000).map(|index| function(index, 1)).collect();
    let new: String = (0..3000).rev().map(|index| function(index, 2)).collect();
    let pair = Pair::new(&old, &new, Some(Python), Options::default());
    let diff = pair.at(80);
    // All but the one that the rest went past. With work in the square of their number,
    // this test would take minutes.
    let moved = diff.rows.iter().filter_map(|row| row.new.as_ref()?.moved);
    let mut ends: Vec<usize> = moved.map(|lines| lines.first).collect();
    ends.dedup();
    assert_eq!(ends.len(), 2999);
}

const CARD: &str = "\
.card {
  display: grid;
  grid-template-columns: 1fr auto;
  gap: 0.75rem;
  padding: 1rem 1.25rem;
  border: 1px solid var(--border);
  border-radius: 0.5rem;
}
";

const BUTTON: &str = "\
.button {
  display: inline-flex;
  align-items: center;
  padding: 0.25rem 0.75rem;
  font-weight: 600;
  color: var(--accent);
  background: transparent;
}
";

#[test]
fn of_two_css_rules_that_change_places_one_moved() {
    let swapped = diff(
        Css,
        &format!("{CARD}\n{BUTTON}"),
        &format!("{BUTTON}\n{CARD}"),
    );
    let lines = moved(&swapped);
    assert_eq!(lines.len(), 16, "the eight lines of `.card`, twice");
    assert_eq!(lines[0], "-1 (10-17) .card {");
    assert_eq!(lines[8], "+10 (1-8) .card {");
    assert_eq!(changed(&swapped), [[""; 0], [""; 0]]);
    // An edit on the way shows inside the move.
    let edited = CARD.replace("gap: 0.75rem", "gap: 1rem");
    let diff = diff(
        Css,
        &format!("{CARD}\n{BUTTON}"),
        &format!("{BUTTON}\n{edited}"),
    );
    let moved = moved(&diff);
    assert!(
        moved.contains(&"-4 (10-17)   gap: [0.75]rem;".to_string()),
        "{moved:#?}"
    );
    assert!(
        moved.contains(&"+13 (1-8)   gap: [1]rem;".to_string()),
        "{moved:#?}"
    );
}

/// CSS takes the last of two declarations, and a later rule wins over an earlier one,
/// so a reorder changes what a page looks like even when it is too small to move.
#[test]
fn small_css_reorders_stay_marked() {
    let rules = (
        ".a {\n  color: red;\n}\n.b {\n  color: blue;\n}\n",
        ".b {\n  color: blue;\n}\n.a {\n  color: red;\n}\n",
    );
    let declarations = (
        ".a {\n  color: red;\n  margin: 0;\n}\n",
        ".a {\n  margin: 0;\n  color: red;\n}\n",
    );
    let repeated = (
        ".a {\n  color: red;\n  color: var(--c);\n}\n",
        ".a {\n  color: var(--c);\n  color: red;\n}\n",
    );
    let shorthand = (
        ".a {\n  margin: 0;\n  margin-top: 1px;\n}\n",
        ".a {\n  margin-top: 1px;\n  margin: 0;\n}\n",
    );
    let rule = [".", "a", "{", "color", ":", "red", ";", "}"];
    let red = ["color", ":", "red", ";"];
    for ((old, new), expected) in [
        (rules, [rule.to_vec(), rule.to_vec()]),
        (
            declarations,
            [
                vec!["color", "red", "margin", "0"],
                vec!["margin", "0", "color", "red"],
            ],
        ),
        (repeated, [red.to_vec(), red.to_vec()]),
        (
            shorthand,
            [
                vec!["margin", "0", "margin-top", "1", "px"],
                vec!["margin-top", "1", "px", "margin", "0"],
            ],
        ),
    ] {
        // `diff` checks that none is formatting only and that the marks are the
        // same at every width.
        let diff = diff(Css, old, new);
        assert_eq!(moved(&diff), Vec::<String>::new(), "{old}");
        assert_eq!(changed(&diff), expected, "{old}");
    }
}

/// Rust gives the move finder its items, members and statements as blocks, as Python does.
/// Its second line is long enough that at 80 columns it would wrap with an indent of 4.
const RUST_PARSE: &str = "\
fn parse(line: &str) -> Result<(String, String), ParseError> {
    let (name, value) = line.split_once('=').ok_or(ParseError::MissingSign)?;
    if name.trim().is_empty() {
        return Err(ParseError::EmptyName(line.to_string()));
    }
    Ok((name.trim().to_string(), value.trim().to_string()))
}
";

const RUST_LOAD: &str = "\
fn load(path: &Path) -> Result<Settings, LoadError> {
    let mut settings = Settings::new();
    let text = fs::read_to_string(path).map_err(LoadError::Read)?;
    for line in text.lines() {
        let (name, value) = parse(line)?;
        settings.insert(name, value);
    }
    Ok(settings)
}
";

const RUST_SAVE: &str = "\
fn save(path: &Path, settings: &Settings) -> io::Result<()> {
    let mut file = File::create(path)?;
    for (name, value) in settings.iter() {
        writeln!(file, \"{name}={value}\")?;
    }
    Ok(())
}
";

#[test]
fn a_rust_function_that_moved_and_changed_shows_only_the_edit() {
    let old = format!("{RUST_PARSE}\n{RUST_LOAD}\n{RUST_SAVE}");
    let edited = RUST_PARSE.replace("EmptyName", "NoName");
    let new = format!("{RUST_LOAD}\n{RUST_SAVE}\n{edited}");
    let diff = diff(Rust, &old, &new);
    assert_eq!(
        moved(&diff),
        [
            "-1 (19-25) fn parse(line: &str) -> Result<(String, String), ParseError> {",
            "-2 (19-25)   let (name, value) = line.split_once('=').ok_or(ParseError::MissingSign)?;",
            "-3 (19-25)   if name.trim().is_empty() {",
            "-4 (19-25)     return Err(ParseError::[EmptyName](line.to_string()));",
            "-5 (19-25)   }",
            "-6 (19-25)   Ok((name.trim().to_string(), value.trim().to_string()))",
            "-7 (19-25) }",
            "+19 (1-7) fn parse(line: &str) -> Result<(String, String), ParseError> {",
            "+20 (1-7)   let (name, value) = line.split_once('=').ok_or(ParseError::MissingSign)?;",
            "+21 (1-7)   if name.trim().is_empty() {",
            "+22 (1-7)     return Err(ParseError::[NoName](line.to_string()));",
            "+23 (1-7)   }",
            "+24 (1-7)   Ok((name.trim().to_string(), value.trim().to_string()))",
            "+25 (1-7) }",
        ]
    );
    assert_eq!(changed(&diff), [["EmptyName"], ["NoName"]]);
}

#[test]
fn of_two_rust_functions_that_change_places_in_a_module_one_moved() {
    let module = |one: &str, two: &str| {
        format!(
            "mod settings {{\n{}\n{}}}\n",
            indent(4, one),
            indent(4, two)
        )
    };
    let diff = diff(
        Rust,
        &module(RUST_PARSE, RUST_LOAD),
        &module(RUST_LOAD, RUST_PARSE),
    );
    assert_eq!(
        moved(&diff),
        [
            "-2 (12-18)   fn parse(line: &str) -> Result<(String, String), ParseError> {",
            "-3 (12-18)     let (name, value) = line.split_once('=').ok_or(ParseError::MissingSign)?;",
            "-4 (12-18)     if name.trim().is_empty() {",
            "-5 (12-18)       return Err(ParseError::EmptyName(line.to_string()));",
            "-6 (12-18)     }",
            "-7 (12-18)     Ok((name.trim().to_string(), value.trim().to_string()))",
            "-8 (12-18)   }",
            "+12 (2-8)   fn parse(line: &str) -> Result<(String, String), ParseError> {",
            "+13 (2-8)     let (name, value) = line.split_once('=').ok_or(ParseError::MissingSign)?;",
            "+14 (2-8)     if name.trim().is_empty() {",
            "+15 (2-8)       return Err(ParseError::EmptyName(line.to_string()));",
            "+16 (2-8)     }",
            "+17 (2-8)     Ok((name.trim().to_string(), value.trim().to_string()))",
            "+18 (2-8)   }",
        ]
    );
    assert_eq!(changed(&diff), [[""; 0], [""; 0]]);
}

/// Out of one `impl` and into the end of another.
#[test]
fn a_rust_method_that_went_to_another_impl_moved() {
    let block = |name: &str, items: &[&str]| {
        let items: Vec<String> = items.iter().map(|item| indent(4, item)).collect();
        format!("impl {name} {{\n{}}}\n", items.join("\n"))
    };
    let old = format!(
        "{}\n{}",
        block("Reader", &[RUST_PARSE, RUST_LOAD]),
        block("Writer", &[RUST_SAVE])
    );
    let new = format!(
        "{}\n{}",
        block("Reader", &[RUST_LOAD]),
        block("Writer", &[RUST_SAVE, RUST_PARSE])
    );
    let diff = diff(Rust, &old, &new);
    assert_eq!(
        moved(&diff),
        [
            "-2 (22-28)   fn parse(line: &str) -> Result<(String, String), ParseError> {",
            "-3 (22-28)     let (name, value) = line.split_once('=').ok_or(ParseError::MissingSign)?;",
            "-4 (22-28)     if name.trim().is_empty() {",
            "-5 (22-28)       return Err(ParseError::EmptyName(line.to_string()));",
            "-6 (22-28)     }",
            "-7 (22-28)     Ok((name.trim().to_string(), value.trim().to_string()))",
            "-8 (22-28)   }",
            "+22 (2-8)   fn parse(line: &str) -> Result<(String, String), ParseError> {",
            "+23 (2-8)     let (name, value) = line.split_once('=').ok_or(ParseError::MissingSign)?;",
            "+24 (2-8)     if name.trim().is_empty() {",
            "+25 (2-8)       return Err(ParseError::EmptyName(line.to_string()));",
            "+26 (2-8)     }",
            "+27 (2-8)     Ok((name.trim().to_string(), value.trim().to_string()))",
            "+28 (2-8)   }",
        ]
    );
    assert_eq!(changed(&diff), [[""; 0], [""; 0]]);
}

#[test]
fn rust_statements_that_moved_together_into_a_new_function_are_one_move() {
    let body = "\
let (name, value) = line.split_once('=').unwrap_or((line, \"\"));
// Names are in lower case.
let name = name.trim().to_lowercase();
let value = value.trim().to_string();
";
    let body = indent(4, body);
    let edited = body.replace("value.trim()", "value.trim_matches('\"')");
    let rest = "    if settings.contains_key(&name) {
        log::warn!(\"{name} is there twice, at {}\", path.display());
    }
    settings.insert(name.clone(), value);
    for watcher in &watchers {
        watcher.update(&name);
    }
";
    let start =
        "fn load(path: &Path, line: &str, settings: &mut Settings, watchers: &[Watcher]) {\n";
    let old = format!("{start}{body}{rest}}}\n\n{RUST_SAVE}");
    let call = "    let (name, value) = parse(line);\n";
    let new = format!(
        "{start}{call}{rest}}}\n\n{RUST_SAVE}\nfn parse(line: &str) -> (String, String) {{\n{edited}    (name, value)\n}}\n"
    );
    let diff = diff(Rust, &old, &new);
    assert_eq!(
        moved(&diff),
        [
            "-2 (21-24)   let (name, value) = line.split_once('=').unwrap_or((line, \"\"));",
            "-3 (21-24)   // Names are in lower case.",
            "-4 (21-24)   let name = name.trim().to_lowercase();",
            "-5 (21-24)   let value = value.[trim]().to_string();",
            "+21 (2-5)   let (name, value) = line.split_once('=').unwrap_or((line, \"\"));",
            "+22 (2-5)   // Names are in lower case.",
            "+23 (2-5)   let name = name.trim().to_lowercase();",
            "+24 (2-5)   let value = value.[trim_matches](['\"']).to_string();",
        ]
    );
}
