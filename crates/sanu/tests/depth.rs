//! Code that went deeper or shallower in the blocks round it, as when a new `if` holds it.
//! Python shows its blocks by indentation alone, so a reader needs a mark to see how far a
//! new block reaches.

use sanu::diff::{Diff, Given, Options, Pair};
use sanu::language::Language::{self, Python, TypeScript};
use sanu::marks::Mark;
use sanu::matcher::{Match, Matches};
use sanu::moves::Move;
use sanu::rows::Cell;
use sanu::source::Source;

/// Each row with a change of depth, as the change and the new line. Checks that both cells
/// agree and that no row with one side has a change.
fn depth_marks(diff: &Diff) -> Vec<String> {
    let mut found = vec![];
    for row in &diff.rows {
        match (&row.old, &row.new) {
            (Some(old), Some(new)) => {
                assert_eq!(old.indent_change, new.indent_change, "{row:?}");
                assert_ne!(old.indent_change, Some(0));
                if let Some(change) = new.indent_change {
                    assert!(old.moved.is_none() && new.moved.is_none(), "{row:?}");
                    found.push(format!("{change:+} {}", new.text.trim()));
                }
            }
            (Some(cell), None) | (None, Some(cell)) => {
                assert_eq!(cell.indent_change, None, "{cell:?}");
            }
            (None, None) => unreachable!(),
        }
    }
    found
}

/// The parts of a cell with a mark, but for moves.
fn marked(cell: &Cell) -> Vec<&str> {
    let tokens = cell.tokens.iter();
    let tokens = tokens.filter(|it| matches!(it.mark, Mark::Added | Mark::Removed));
    tokens.map(|it| &cell.text[it.range.clone()]).collect()
}

/// The marked parts of the paired rows that have a change of depth, as old and new.
fn marked_on_deeper_rows(diff: &Diff) -> Vec<(Vec<&str>, Vec<&str>)> {
    let rows = diff.rows.iter();
    let pairs = rows.filter_map(|row| row.old.as_ref().zip(row.new.as_ref()));
    let pairs = pairs.filter(|(_, new)| new.indent_change.is_some());
    pairs.map(|(old, new)| (marked(old), marked(new))).collect()
}

/// At several widths, and matched again at each, which must all agree.
#[track_caller]
fn diffs(language: Language, old: &str, new: &str) -> Vec<Diff> {
    let pair = Pair::new(old, new, Some(language), Options::default());
    let each = Options {
        match_each_width: true,
        ..Options::default()
    };
    let again = Pair::new(old, new, Some(language), each);
    [320, 80, 40]
        .into_iter()
        .flat_map(|width| [pair.at(width), again.at(width)])
        .collect()
}

/// The marks at the widest, after checking that narrower layouts that keep the same lines
/// have the same.
#[track_caller]
fn marks(language: Language, old: &str, new: &str) -> Vec<String> {
    let all = diffs(language, old, new);
    let wide = depth_marks(&all[0]);
    for diff in &all[1..] {
        if diff.rows.len() == all[0].rows.len() {
            assert_eq!(depth_marks(diff), wide);
        }
    }
    wide
}

/// The marks both ways round, where they are the same lines with the other sign.
#[track_caller]
fn marks_both_ways(old: &str, new: &str) -> Vec<String> {
    let forward = marks(Python, old, new);
    let back = marks(Python, new, old);
    let flipped = forward.iter().map(|mark| match mark.split_at(1) {
        ("+", rest) => format!("-{rest}"),
        (_, rest) => format!("+{rest}"),
    });
    let mut flipped: Vec<String> = flipped.collect();
    let mut back_sorted = back.clone();
    flipped.sort();
    back_sorted.sort();
    // Back the other way, the old text gives the lines.
    assert_eq!(
        flipped
            .iter()
            .map(|it| it.split_at(1).0)
            .collect::<Vec<_>>(),
        back_sorted
            .iter()
            .map(|it| it.split_at(1).0)
            .collect::<Vec<_>>(),
        "{back:?}"
    );
    forward
}

const SEND: &str = "\
def deliver(queue):
    prepare(queue)
    send(queue)
    log(queue)
";

const SEND_GUARDED: &str = "\
def deliver(queue):
    prepare(queue)
    if queue.ready:
        send(queue)
        log(queue)
";

#[test]
fn a_block_wrapped_in_an_if_goes_one_deeper() {
    assert_eq!(
        marks_both_ways(SEND, SEND_GUARDED),
        ["+1 send(queue)", "+1 log(queue)"]
    );
    assert_eq!(
        marks(Python, SEND_GUARDED, SEND),
        ["-1 send(queue)", "-1 log(queue)"]
    );
}

#[test]
fn pure_nesting_leaves_the_tokens_unmarked() {
    for (old, new) in [(SEND, SEND_GUARDED), (SEND_GUARDED, SEND)] {
        for diff in diffs(Python, old, new) {
            let marked = marked_on_deeper_rows(&diff);
            assert_eq!(marked.len(), 2);
            assert!(
                marked.iter().all(|(a, b)| a.is_empty() && b.is_empty()),
                "{marked:?}"
            );
            assert!(!diff.formatting_only);
        }
    }
}

#[test]
fn two_new_blocks_go_two_deeper() {
    let new = "\
def deliver(queue):
    prepare(queue)
    with queue.lock:
        if queue.ready:
            send(queue)
            log(queue)
";
    assert_eq!(
        marks_both_ways(SEND, new),
        ["+2 send(queue)", "+2 log(queue)"]
    );
    assert_eq!(
        marks(Python, new, SEND),
        ["-2 send(queue)", "-2 log(queue)"]
    );
}

#[test]
fn an_edit_on_a_deeper_line_keeps_its_mark() {
    let new = SEND_GUARDED.replace("log(queue)", "log(queue, level)");
    assert_eq!(
        marks_both_ways(SEND, &new),
        ["+1 send(queue)", "+1 log(queue, level)"]
    );
    let diff = &diffs(Python, SEND, &new)[0];
    let marked = marked_on_deeper_rows(diff);
    assert_eq!(marked[0], (vec![], vec![]));
    assert_eq!(marked[1], (vec![], vec![",", "level"]));
}

#[test]
fn clauses_are_as_deep_as_their_statement() {
    let old = "\
def load(path):
    if path.exists():
        data = path.read_text()
    elif path.with_suffix('.bak').exists():
        data = restore(path)
    else:
        data = ''
    try:
        return parse(data)
    except ValueError:
        return None
    finally:
        close(path)
";
    let new = "\
def load(path):
    with lock:
        if path.exists():
            data = path.read_text()
        elif path.with_suffix('.bak').exists():
            data = restore(path)
        else:
            data = ''
        try:
            return parse(data)
        except ValueError:
            return None
        finally:
            close(path)
";
    let all = marks_both_ways(old, new);
    assert_eq!(all.len(), 12, "{all:#?}");
    assert!(all.iter().all(|it| it.starts_with("+1 ")), "{all:#?}");
    assert!(all.contains(&"+1 else:".to_string()));
    assert!(all.contains(&"+1 finally:".to_string()));
}

#[test]
fn a_case_is_one_deeper_than_its_match() {
    let old = "\
match command:
    case 'go':
        start()
    case _:
        stop()
        report()
";
    let new = "\
match command:
    case 'go':
        start()
    case _:
        stop()
report()
";
    // The matcher leaves a line that left the case, so it has no depth mark.
    assert_eq!(marks(Python, old, new), Vec::<String>::new());
    let function = "def run():\n    start()\n";
    let in_case = "match command:\n    case _:\n\n        def run():\n            start()\n";
    assert_eq!(
        marks_both_ways(function, in_case),
        ["+2 def run():", "+2 start()"]
    );
    let wrapped = format!(
        "if enabled:\n{}",
        old.lines()
            .map(|line| format!("    {line}\n"))
            .collect::<String>()
    );
    let found = marks_both_ways(old, &wrapped);
    assert_eq!(found.len(), 6, "{found:#?}");
    assert!(found.iter().all(|it| it.starts_with("+1 ")));
}

#[test]
fn a_decorator_goes_with_its_function() {
    let old = "\
@overload
def parse(text: str) -> str: ...
";
    let new = "\
if TYPE_CHECKING:

    @overload
    def parse(text: str) -> str: ...
";
    assert_eq!(
        marks_both_ways(old, new),
        ["+1 @overload", "+1 def parse(text: str) -> str: ..."]
    );
}

#[test]
fn the_lines_of_a_long_expression_go_with_their_statement() {
    let old = "\
def report(rows):
    summary = describe(rows, columns=['name', 'size', 'owner'], sort_by='size', reverse=True)
    return summary
";
    let new = "\
def report(rows):
    if rows:
        summary = describe(rows, columns=['name', 'size', 'owner'], sort_by='size', reverse=True)
    return summary
";
    assert_eq!(
        marks(Python, old, new),
        [
            "+1 summary = describe(rows, columns=[\"name\", \"size\", \"owner\"], sort_by=\"size\", reverse=True)"
        ]
    );
    // Narrow enough that the call goes on over several lines.
    for diff in &diffs(Python, old, new)[4..] {
        let found = depth_marks(diff);
        assert!(found.len() > 2, "{found:#?}");
        assert!(found.iter().all(|it| it.starts_with("+1 ")), "{found:#?}");
        assert!(found.iter().any(|it| it.contains("sort_by")), "{found:#?}");
    }
}

#[test]
fn the_rest_of_a_long_string_has_no_mark() {
    let old = "\
def usage():
    text = '''
Usage: tool [options]
  --help  Show this
'''
    return text
";
    let new = "\
def usage():
    if verbose:
        text = '''
Usage: tool [options]
  --help  Show this
'''
        return text
";
    assert_eq!(
        marks_both_ways(old, new),
        ["+1 text = \"\"\"", "+1 return text"]
    );
}

#[test]
fn a_comment_on_its_own_line_has_no_mark() {
    let old = "\
def deliver(queue):
    # Only once it is full.
    send(queue)
";
    let new = "\
def deliver(queue):
    if queue.full:
        # Only once it is full.
        send(queue)
";
    assert_eq!(marks_both_ways(old, new), ["+1 send(queue)"]);
}

#[test]
fn layout_alone_has_no_marks() {
    for (old, new) in [
        // Another indent width.
        ("if ready:\n  send(queue)\n", "if ready:\n    send(queue)\n"),
        ("if ready:\n\tsend(queue)\n", "if ready:\n    send(queue)\n"),
        // A hanging indent.
        (
            "result = compute(first,\n                 second)\n",
            "result = compute(\n    first, second\n)\n",
        ),
        // Spaces in a string are part of it.
        ("x = '  a'\n", "x = '    a'\n"),
    ] {
        for diff in diffs(Python, old, new) {
            assert_eq!(depth_marks(&diff), Vec::<String>::new(), "{old:?}");
        }
    }
}

#[test]
fn a_syntax_error_has_no_marks() {
    let broken = SEND_GUARDED.replace("if queue.ready:", "if queue.ready");
    assert_eq!(marks(Python, SEND, &broken), Vec::<String>::new());
    assert_eq!(marks(Python, &broken, SEND), Vec::<String>::new());
}

#[test]
fn a_new_or_deleted_file_has_no_marks() {
    assert_eq!(marks(Python, "", SEND_GUARDED), Vec::<String>::new());
    assert_eq!(marks(Python, SEND_GUARDED, ""), Vec::<String>::new());
}

#[test]
fn only_python_shows_depth() {
    let old = "function deliver(queue) {\n  prepare(queue);\n  send(queue);\n}\n";
    let new = "function deliver(queue) {\n  prepare(queue);\n  if (queue.ready) {\n    send(queue);\n  }\n}\n";
    assert_eq!(marks(TypeScript, old, new), Vec::<String>::new());
}

#[test]
fn a_python_stub_shows_depth() {
    let language = Language::from_path(std::path::Path::new("types.pyi"));
    assert_eq!(language, Some(Python));
}

#[test]
fn a_move_keeps_its_own_mark() {
    let outside = "\
def checksum(data):
    total = 0
    for value in data:
        total = (total * 31 + value) % 65521
    return total
";
    let method: String = outside
        .lines()
        .map(|line| format!("    {line}\n"))
        .collect();
    let class = "class Reader:\n    def open(self, path):\n        self.path = path\n";
    let save = "\
def save(path, settings):
    with open(path, 'w') as file:
        for name in sorted(settings):
            file.write(f'{name}={settings[name]}\\n')
";
    let old = format!("{class}\n{method}\n\n{save}");
    let new = format!("{class}\n\n{outside}\n\n{save}");
    for diff in diffs(Python, &old, &new) {
        let moved = diff.rows.iter().filter_map(|row| row.new.as_ref());
        assert!(moved.filter(|cell| cell.moved.is_some()).count() >= 5);
        assert_eq!(depth_marks(&diff), Vec::<String>::new());
    }
}

#[test]
fn a_function_that_keeps_its_name_stays_paired_and_goes_deeper() {
    let old = "\
def load(path):
    return read(path)
";
    let new = "\
if sys.version_info >= (3, 11):

    def load(path):
        return read(path, strict=True)
";
    assert_eq!(
        marks_both_ways(old, new),
        ["+1 def load(path):", "+1 return read(path, strict=True)"]
    );
}

#[test]
fn a_statement_that_left_a_loop_is_a_change() {
    let old = "\
for item in items:
    handle(item)
    flush()
";
    let new = "\
for item in items:
    handle(item)
flush()
";
    for diff in diffs(Python, old, new) {
        assert!(!diff.formatting_only);
        // The matcher leaves `flush()`, and a row paired by its text alone gets no depth
        // mark, so its own marks show the change.
        assert_eq!(depth_marks(&diff), Vec::<String>::new());
        let row = diff
            .rows
            .iter()
            .find(|row| row.old.as_ref().is_some_and(|it| it.text.contains("flush")));
        let row = row.unwrap();
        assert!(row.old.as_ref().unwrap().changed && row.new.as_ref().is_some_and(|it| it.changed));
    }
}

/// Another program's match is as good as ours, but code it shows as moved in place keeps
/// that mark alone.
#[test]
fn a_given_match_shows_depth() {
    let (old, new) = ("send(queue)\n", "if ready:\n    send(queue)\n");
    for in_place in [false, true] {
        let give = |old: &Source, new: &Source| {
            assert_eq!((old.tokens.len(), new.tokens.len()), (4, 7));
            let mut matches = Matches {
                old: vec![Match::Changed; 4],
                new: vec![Match::Changed; 7],
            };
            for token in 0..4 {
                matches.old[token] = Match::Same(token + 3);
                matches.new[token + 3] = Match::Same(token);
            }
            let moved_in_place = match in_place {
                true => vec![Move {
                    old: 0..4,
                    new: 3..7,
                }],
                false => vec![],
            };
            Given {
                matches,
                moves: vec![],
                moved_in_place,
            }
        };
        let pair = Pair::with_match(old, new, Some(Python), Options::default(), &give);
        for width in [40, 320] {
            let expected: &[&str] = if in_place { &[] } else { &["+1 send(queue)"] };
            assert_eq!(depth_marks(&pair.at(width)), expected);
        }
    }
}

/// The marks that only said that code went into or out of a block give way to the depth
/// mark, which says it better. The row still has no change of its own.
#[test]
fn code_that_left_a_block_has_only_its_depth_mark() {
    for (old, new, line) in [
        (
            "def load(path):\n    with open(path) as file:\n        data = file.read()\n        size = len(data)\n    return data\n",
            "def load(path):\n    with open(path) as file:\n        data = file.read()\n    size = len(data)\n    return data\n",
            "-1 size = len(data)",
        ),
        (
            "class Reader:\n    def open(self):\n        return 1\n\n    def close(self):\n        return 2\n",
            "class Reader:\n    def open(self):\n        return 1\n\n\ndef close(self):\n    return 2\n",
            "-1 def close(self):",
        ),
    ] {
        for (old, new) in [(old, new), (new, old)] {
            let all = diffs(Python, old, new);
            let found = depth_marks(&all[0]);
            assert!(found.iter().any(|it| it[1..] == line[1..]), "{found:#?}");
            for diff in &all {
                assert!(!diff.used_safety_net && !diff.formatting_only);
                let deeper = marked_on_deeper_rows(diff);
                assert!(!deeper.is_empty());
                assert!(
                    deeper.iter().all(|(a, b)| a.is_empty() && b.is_empty()),
                    "{deeper:?}"
                );
                // Nothing else changed, and a depth mark is no change of the line's own.
                let rows = diff.rows.iter();
                let cells = rows.flat_map(|row| [row.old.as_ref(), row.new.as_ref()]);
                assert!(
                    cells
                        .flatten()
                        .all(|cell| !cell.changed && marked(cell).is_empty())
                );
            }
        }
    }
}

#[test]
fn a_line_that_left_a_block_keeps_its_edit() {
    let old = "def load(path):\n    if path:\n        data = read(path)\n        check(data)\n    return data\n";
    let new = "def load(path):\n    if path:\n        data = read(path)\n    check(data, strict=True)\n    return data\n";
    for diff in diffs(Python, old, new) {
        assert_eq!(depth_marks(&diff), ["-1 check(data, strict=True)"]);
        let marked = marked_on_deeper_rows(&diff);
        assert_eq!(marked, [(vec![], vec![",", "strict", "=", "True"])]);
        assert!(
            diff.rows
                .iter()
                .any(|row| row.new.as_ref().is_some_and(|it| it.changed))
        );
    }
}

#[test]
fn a_line_in_another_block_as_deep_keeps_its_marks() {
    let old = "def f():\n    with first_lock:\n        one(alpha)\n        two(beta)\n    with second_lock:\n        three(gamma)\n";
    let new = "def f():\n    with first_lock:\n        one(alpha)\n    with second_lock:\n        two(beta)\n        three(gamma)\n";
    for diff in diffs(Python, old, new) {
        assert_eq!(depth_marks(&diff), Vec::<String>::new());
        let cells = diff
            .rows
            .iter()
            .flat_map(|row| [row.old.as_ref(), row.new.as_ref()]);
        let two = cells.flatten().filter(|cell| cell.text.contains("two"));
        let two: Vec<_> = two.map(marked).collect();
        assert_eq!(two, [["two", "(", "beta", ")"], ["two", "(", "beta", ")"]]);
    }
}

#[test]
fn a_wrapped_block_needs_no_safety_net() {
    for (old, new) in [(SEND, SEND_GUARDED), (SEND_GUARDED, SEND)] {
        for diff in diffs(Python, old, new) {
            assert!(!diff.used_safety_net);
        }
    }
}
