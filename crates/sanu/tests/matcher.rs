//! Which tokens the two matchers say changed. Every answer here must also pass
//! `Matches::check`: without the marked parts, both sides hold the same.

use sanu::language::Language;
use sanu::matcher::{
    Difftastic, GaveUp, Limits, Match, MatchedBy, Matcher, Matches, PlainTokens, match_sources,
};
use sanu::source::Source;

const DIFFTASTIC: Difftastic = Difftastic {
    language: Language::Python,
    limits: Limits {
        bytes: 500_000,
        steps: 1_000_000,
        depth: 500,
    },
};

fn read(text: &str) -> Source {
    let plugin = Language::Python.plugin().expect("we can read Python");
    plugin.read(text)
}

/// Both texts with `[` and `]` round each marked part, as both matchers see it.
fn by_both(old: &str, new: &str) -> (String, String) {
    let plain = by(&PlainTokens, old, new);
    assert_eq!(by(&DIFFTASTIC, old, new), plain);
    plain
}

fn by(matcher: &dyn Matcher, old: &str, new: &str) -> (String, String) {
    let (old, new) = (read(old), read(new));
    let matches = matcher.compare(&old, &new).expect("it has an answer");
    matches.check(&old, &new).expect("the answer is sound");
    (show(&old, &matches.old), show(&new, &matches.new))
}

fn show(source: &Source, matches: &[Match]) -> String {
    let mut text = source.text.clone();
    for (token, found) in source.tokens.iter().zip(matches).rev() {
        let whole = vec![token.range.clone()];
        let marks = match found {
            Match::Same(_) => continue,
            Match::Changed => &whole,
            Match::Partly { changed, .. } => changed,
        };
        for mark in marks.iter().rev() {
            text.insert(mark.end, '⟧');
            text.insert(mark.start, '⟦');
        }
    }
    text.replace("⟧⟦", "").replace("⟧ ⟦", " ")
}

#[test]
fn a_renamed_function_marks_only_its_name() {
    let (old, new) = by_both("total = add(a, b[0])\n", "total = sum(a, b[0])\n");
    assert_eq!(old, "total = ⟦add⟧(a, b[0])\n");
    assert_eq!(new, "total = ⟦sum⟧(a, b[0])\n");
}

#[test]
fn a_call_in_a_new_call_keeps_its_own_brackets() {
    let (old, new) = by_both("x = clean(text)\n", "x = strip(clean(text), 1)\n");
    assert_eq!(old, "x = clean(text)\n");
    assert_eq!(new, "x = ⟦strip(⟧clean(text)⟦, 1)⟧\n");
}

#[test]
fn a_change_in_an_f_string_marks_only_that_part() {
    let (old, new) = by_both(
        "greet(f\"Dear {user.name}, good day\")\n",
        "greet(f\"Dear {user.title}, good evening\")\n",
    );
    assert_eq!(old, "greet(f\"Dear {user.⟦name⟧}, good ⟦day⟧\")\n");
    assert_eq!(new, "greet(f\"Dear {user.⟦title⟧}, good ⟦evening⟧\")\n");
}

#[test]
fn strings_and_comments_mark_the_words_that_changed() {
    let (old, new) = by_both(
        "x = \"one two three four\"  # for the old café\n",
        "x = \"one two four\"  # for the new café\n",
    );
    assert_eq!(old, "x = \"one two ⟦three ⟧four\"  # for the ⟦old⟧ café\n");
    assert_eq!(new, "x = \"one two four\"  # for the ⟦new⟧ café\n");
}

#[test]
fn strings_with_little_in_common_are_marked_whole() {
    let (old, new) = by_both("x = \"red paint\"\n", "x = \"a blue car\"\n");
    assert_eq!(old, "x = ⟦\"red paint\"⟧\n");
    assert_eq!(new, "x = ⟦\"a blue car\"⟧\n");
}

#[test]
fn a_docstring_that_only_moves_in_is_not_marked() {
    let (old, new) = by_both(
        "def f():\n    \"\"\"Adds.\n\n    Twice:\n        a b\n    \"\"\"\n",
        "class A:\n    def f():\n        \"\"\"Adds.\n\n        Thrice:\n            a b\n        \"\"\"\n",
    );
    assert_eq!(
        old,
        "def f():\n    \"\"\"Adds.\n\n    ⟦Twice⟧:\n        a b\n    \"\"\"\n"
    );
    assert!(new.starts_with("⟦class A:⟧\n    def f():\n"));
    assert!(new.contains("        ⟦Thrice⟧:\n            a b\n"));
}

#[test]
fn a_comma_that_makes_a_tuple_is_marked() {
    let (old, new) = by_both("x = (1)\n", "x = (1,)\n");
    assert_eq!(old, "x = (1)\n");
    assert_eq!(new, "x = (1⟦,⟧)\n");
}

/// Difftastic leaves the last comma out, so we pair it ourselves.
#[test]
fn the_last_comma_of_a_list_matches_when_the_entry_before_it_changed() {
    let (old, new) = by_both(
        "x = [\n    first,\n    second,\n]\n",
        "x = [\n    first,\n    other,\n]\n",
    );
    assert_eq!(old, "x = [\n    first,\n    ⟦second⟧,\n]\n");
    assert_eq!(new, "x = [\n    first,\n    ⟦other⟧,\n]\n");
}

#[test]
fn a_new_comment_in_a_statement_leaves_its_start_alone() {
    let old = "total = call(first, second, third, fourth)\n";
    let new = "total = call(\n    # why\n    first, second, third, fourth)\n";
    let (old, new) = by(&PlainTokens, old, new);
    assert_eq!(old, "total = call(first, second, third, fourth)\n");
    assert_eq!(
        new,
        "total = call(\n    ⟦# why⟧\n    first, second, third, fourth)\n"
    );
}

#[test]
fn a_statement_among_strangers_finds_its_own_kind() {
    let old = "a = load(path)\nreturn_value = a.run(1, 2)\n";
    let new = "check(path)\na = load(path, mode)\nlog(a)\nreturn_value = a.run(1, 3)\n";
    let (old, new) = by(&PlainTokens, old, new);
    assert_eq!(old, "a = load(path)\nreturn_value = a.run(1, ⟦2⟧)\n");
    assert_eq!(
        new,
        "⟦check(path)⟧\na = load(path⟦, mode⟧)\n⟦log(a)⟧\nreturn_value = a.run(1, ⟦3⟧)\n"
    );
}

const SAMPLES: [&str; 14] = [
    "",
    "# only a comment\n",
    "x = 1\n",
    "x = (1,)\ny = ()\nz = [[], [()], {}]\n",
    "def f(a, b=1, *args, **kwargs):\n    return a + b\n",
    "def f(a, *, b=1):\n    \"\"\"Adds.\n\n    Not much else.\n    \"\"\"\n    return (a + b) * 2\n",
    "class A(B):\n    \"\"\"Adds.\n\n        Not much else.\n    \"\"\"\n\n    def f(self, a):\n        \"\"\"Adds.\n\n        Not much else.\n        \"\"\"\n        return a\n",
    "if a:\n    run(a)\n    stop(b)\nelse:\n    stop(a)\n",
    "if a:\n    run(a)\nstop(b)\n",
    "x = f\"{a!r:>{width}} and {b['c']} {{}}\"\ny = f'{f\"{a}\"}'\n",
    "x = \"one\" \"two\" f\"three {a}\"\ny = \"\"\"a\n  b\n\nc\"\"\"\n",
    "run(\n    a,  # the first\n    # the second\n    b,\n    [c for c in d if c not in e and c is not None],\n)\n",
    "run(stop(a), [stop(b), stop(c)], {\"one\": run, \"two\": stop(a)})\nstop(run(a))\n",
    "@one.two(3)\nasync def f():\n    async with a as b, c as d:\n        await b(lambda x: x[1:2, ::3])\n    match x:\n        case {\"a\": [y, *_]}:\n            pass\n",
];

#[test]
fn what_is_not_marked_is_the_same_on_both_sides() {
    for old in SAMPLES {
        for new in SAMPLES {
            by(&DIFFTASTIC, old, new);
            by(&PlainTokens, old, new);
        }
    }
}

#[test]
fn every_difference_has_a_mark() {
    for old in SAMPLES {
        for new in SAMPLES {
            for matcher in [&DIFFTASTIC as &dyn Matcher, &PlainTokens] {
                let marks = by(matcher, old, new);
                let is_marked = [marks.0, marks.1].iter().any(|text| text.contains('⟦'));
                assert_eq!(is_marked, old != new, "{old}\n{new}");
            }
        }
    }
}

/// A reader of a file with a syntax error still gets marks.
#[test]
fn the_plain_diff_copes_with_brackets_that_have_no_mate() {
    let (old, new) = by(&PlainTokens, "x = run(a)\ny = 1\n", "x = run(a\ny = 1\n");
    assert_eq!(old, "x = run⟦(⟧a⟦)⟧\ny = 1\n");
    assert_eq!(new, "x = run⟦(⟧a\ny = 1\n");
}

fn gave_up(limits: Limits, old: &str, new: &str) -> GaveUp {
    let matcher = Difftastic {
        language: Language::Python,
        limits,
    };
    let (old, new) = (read(old), read(new));
    let reason = matcher.compare(&old, &new).expect_err("it gives up");
    let matched = match_sources(Language::Python, limits, &old, &new);
    assert_eq!(matched.by, MatchedBy::PlainTokens(reason));
    let plain = PlainTokens.compare(&old, &new);
    assert_eq!(matched.matches, plain.expect("it always has an answer"));
    matched
        .matches
        .check(&old, &new)
        .expect("the answer is sound");
    reason
}

#[test]
fn a_file_within_the_limits_goes_to_difftastic() {
    let (old, new) = (read("x = add(1)\n"), read("x = add(2)\n"));
    let matched = match_sources(Language::Python, Limits::default(), &old, &new);
    assert_eq!(matched.by, MatchedBy::Difftastic);
}

#[test]
fn a_long_file_goes_to_the_plain_diff() {
    let limits = Limits {
        bytes: 10,
        ..Limits::default()
    };
    let reason = gave_up(limits, "x = 1\n", "x = 1 + 2 + 3\n");
    assert_eq!(reason, GaveUp::TooLong { bytes: 14 });
}

#[test]
fn a_file_that_difftastic_cannot_parse_goes_to_the_plain_diff() {
    let reason = gave_up(Limits::default(), "x = 1\n", "x = = 1\n");
    assert!(matches!(reason, GaveUp::SyntaxErrors { .. }));
}

/// Without this limit the whole process would end. The formatter and its parser
/// need more stack than difftastic, so they get it here.
#[test]
fn deep_nesting_goes_to_the_plain_diff_before_the_stack_ends() {
    let depth = Limits::default().depth;
    let with_stack = |megabytes: usize, run: fn(&Source, &Source), old: &Source, new: &Source| {
        std::thread::scope(|scope| {
            let thread = std::thread::Builder::new().stack_size(megabytes << 20);
            let thread = thread.spawn_scoped(scope, || run(old, new));
            thread
                .expect("it starts")
                .join()
                .expect("it does not crash");
        });
    };
    let nested = |depth: usize, name: &str| {
        let text = format!("x = {}{name}{}\n", "[".repeat(depth), "]".repeat(depth));
        let thread = std::thread::Builder::new().stack_size(256 << 20);
        let thread = thread.spawn(move || read(&text));
        thread.expect("it starts").join().expect("it reads")
    };
    let just_within = |old: &Source, new: &Source| {
        let matches = DIFFTASTIC.compare(old, new).expect("it has an answer");
        matches.check(old, new).expect("the answer is sound");
    };
    with_stack(
        2,
        just_within,
        &nested(depth - 10, "a"),
        &nested(depth - 10, "b"),
    );
    let too_deep = |old: &Source, new: &Source| {
        let matched = match_sources(Language::Python, Limits::default(), old, new);
        assert_eq!(matched.by, MatchedBy::PlainTokens(GaveUp::TooDeep));
    };
    with_stack(
        2,
        too_deep,
        &nested(5 * depth, "a"),
        &nested(5 * depth, "b"),
    );
}

/// Each function has far fewer steps than the limit. Difftastic's own limit is
/// for one at a time, so a file with many could take as long as it liked.
#[test]
fn the_limit_counts_the_steps_of_the_whole_file() {
    let file = |count: usize, name: &str| -> String {
        let functions = (0..count).map(|index| {
            format!(
                "def f{index}():\n    a{index} = b{index}.{name}(c, d)\n    \
                 return [a{index}, b{index}, \"w{index}\", \"x{index}\", \"y{index}\"]\n"
            )
        });
        functions.collect()
    };
    let limits = Limits {
        steps: 1000,
        ..Limits::default()
    };
    let (old, new) = (read(&file(2, "old")), read(&file(2, "new")));
    let matched = match_sources(Language::Python, limits, &old, &new);
    assert_eq!(matched.by, MatchedBy::Difftastic);
    let reason = gave_up(limits, &file(200, "old"), &file(200, "new"));
    assert_eq!(reason, GaveUp::TooManySteps);
}

/// These are a few steps in the graph, but comparing them takes minutes.
#[test]
fn the_limit_counts_the_comparison_of_long_strings() {
    let string = |word: &str| format!("x = \"{}\"\n", format!("{word} ").repeat(50_000));
    let reason = gave_up(Limits::default(), &string("old"), &string("new"));
    assert_eq!(reason, GaveUp::TooManySteps);
}

/// This took 20 GB when difftastic gave every line of a string all its lines.
#[test]
fn a_string_of_many_lines_needs_little_memory() {
    let text = |name: &str| format!("{name} = \"\"\"{}\"\"\"\n", "a line\n".repeat(20_000));
    let (old, new) = by(&DIFFTASTIC, &text("old"), &text("new"));
    assert!(old.starts_with("⟦old⟧ = \"\"\"a line\n"));
    assert!(new.starts_with("⟦new⟧ = \"\"\"a line\n"));
    assert_eq!(old.matches('⟦').count(), 1);
}

#[test]
fn the_same_texts_always_give_the_same_answer() {
    let (old, new) = (read(SAMPLES[6]), read(SAMPLES[11]));
    let run = |matcher: &dyn Matcher| -> Matches { matcher.compare(&old, &new).expect("it does") };
    for matcher in [&DIFFTASTIC as &dyn Matcher, &PlainTokens] {
        let first = run(matcher);
        assert!((0..20).all(|_| run(matcher) == first));
    }
}
