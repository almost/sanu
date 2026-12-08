//! The old side takes the line breaks of the new one. Without that, a reader sees a
//! new layout where only a word changed.

mod shown;

use sanu::diff::{OldBreaks, Options, Pair, diff};
use sanu::language::Language;
use shown::show;

#[track_caller]
fn assert_copied(old: &str, new: &str, width: u16, expected: &[&str]) {
    let diff = diff(old, new, Some(Language::Python), width);
    assert_eq!(show(&diff), expected);
    assert_eq!(diff.old_breaks, OldBreaks::Copied);
}

/// The old side has the lines that its own formatter gives it.
#[track_caller]
fn assert_own(old: &str, new: &str, width: u16, expected: &[&str]) {
    let diff = diff(old, new, Some(Language::Python), width);
    assert_eq!(show(&diff), expected);
    assert_eq!(diff.old_breaks, OldBreaks::Own);
}

#[test]
fn a_word_that_pushes_a_call_over_the_width_is_all_that_shows() {
    let old = "result = compute(first, second, third)\n";
    let new = "result = compute(first, another_name, third)\n";
    // One entry to a line, and all of them on one line.
    assert_copied(
        old,
        new,
        28,
        &[
            "  result = compute(",
            "      first,",
            "~     [second], =>     [another_name],",
            "      third,",
            "  )",
        ],
    );
    assert_copied(
        old,
        new,
        40,
        &[
            "  result = compute(",
            "~     first, [second], third =>     first, [another_name], third",
            "  )",
        ],
    );
}

#[test]
fn a_word_that_lets_a_call_fit_is_all_that_shows() {
    let old = "result = compute(first, another_name, third)\n";
    let new = "result = compute(first, second, third)\n";
    let row = "~ result = compute(first, [another_name], third) => \
               result = compute(first, [second], third)";
    assert_copied(old, new, 40, &[row]);
}

#[test]
fn a_call_far_too_long_for_one_line_stays_on_several() {
    let old = "f(first, second_argument, third_argument, fourth_argument)\n";
    assert_own(
        old,
        "f(first)\n",
        30,
        &[
            "~ f( => f(first)",
            "-     first[,]",
            "-     [second_argument,]",
            "-     [third_argument,]",
            "-     [fourth_argument,]",
            "- )",
        ],
    );
}

#[test]
fn arguments_that_came_or_went_have_lines_of_their_own() {
    let short = "result = compute(first, third)\n";
    let long = "result = compute(first, second_name, third, more)\n";
    assert_copied(
        short,
        long,
        30,
        &[
            "  result = compute(",
            "      first,",
            "+     [second_name,]",
            "      third,",
            "+     [more,]",
            "  )",
        ],
    );
    // Those that only the old side has do as the others do.
    assert_copied(
        "result = compute(first, old, third)\n",
        "result = compute(first, third, fourth_name)\n",
        36,
        &[
            "  result = compute(",
            "~     first, [old,] third =>     first, third[, fourth_name]",
            "  )",
        ],
    );
}

#[test]
fn brackets_in_brackets_each_follow_their_own_partner() {
    assert_copied(
        "x = outer(inner(aaa, bbb), {\"key\": [1, 2]}, gone(1, 2))\n",
        "x = outer(inner(aaa, a_much_longer_name_here), {\"key\": [1, 2]})\n",
        38,
        &[
            "  x = outer(",
            "      inner(",
            "~         aaa, [bbb] =>         aaa, [a_much_longer_name_here]",
            "      ),",
            "      {\"key\": [1, 2]},",
            "-     [gone(1, 2),]",
            "  )",
        ],
    );
}

#[test]
fn a_long_condition_takes_the_brackets_and_lines_of_the_new_one() {
    let old = "if first_name and second:\n    pass\n";
    let new = "if first_name and second and third:\n    pass\n";
    assert_copied(
        old,
        new,
        30,
        &[
            "  if (",
            "      first_name",
            "      and second",
            "+     [and third]",
            "  ):",
            "      pass",
        ],
    );
    let row = "~ if first_name and second [and third]: => if first_name and second:";
    assert_copied(new, old, 30, &[row, "      pass"]);
}

#[test]
fn an_import_gains_and_loses_its_brackets() {
    let short = "from package import first\n";
    let long = "from package import first, second, third\n";
    assert_copied(
        short,
        long,
        30,
        &[
            "  from package import (",
            "      first,",
            "+     [second,]",
            "+     [third,]",
            "  )",
        ],
    );
    // Without the brackets the comma after the last name would be an error.
    let row = "~ from package import first[, second, third_] => from package import first";
    let long = "from package import first, second, third_\n";
    assert_copied(long, short, 34, &[row]);
}

#[test]
fn commas_that_make_a_tuple_stay_as_they_are() {
    let old = "x = table[a], (one,)\n";
    let new = "x = table[a, some_long_name], (one, another_name)\n";
    let diff = diff(old, new, Some(Language::Python), 20);
    let old_side = diff.rows.iter().filter_map(|row| row.old.as_ref());
    let text: Vec<&str> = old_side.map(|cell| cell.text.trim()).collect();
    assert_eq!(diff.old_breaks, OldBreaks::Copied);
    assert_eq!(text.concat(), "x = (table[a],(one,),)");
}

#[test]
fn a_comment_keeps_its_place_in_brackets() {
    assert_copied(
        "f(\n    a,  # why\n    # next\n    g(b, c),\n)\n",
        "f(\n    a,  # why\n    # next\n    g(b, a_longer_name),\n)\n",
        20,
        &[
            "  f(",
            "      a,  # why",
            "      # next",
            "      g(",
            "          b,",
            "~         [c], =>         [a_longer_name],",
            "      ),",
            "  )",
        ],
    );
    // No code can go behind it, so the brackets stay open.
    assert_own(
        "f(\n    a,  # why\n    b,\n)\n",
        "f(a, b)\n",
        40,
        &["~ f( => f(a, b)", "-     a,  [# why]", "-     b,", "- )"],
    );
}

#[test]
fn a_string_over_several_lines_stays_as_it_is() {
    let string = "\"\"\"one\n  two\n\"\"\"";
    let old = format!("f({string}, g(a, b))\n");
    let new = format!("f({string}, g(a, a_much_longer_name))\n");
    let diff = diff(&old, &new, Some(Language::Python), 26);
    let old_side = diff.rows.iter().filter_map(|row| row.old.as_ref());
    let text: Vec<&str> = old_side.map(|cell| cell.text.as_str()).collect();
    assert!(text.join("\n").contains(string), "{text:?}");
    assert_eq!(diff.old_breaks, OldBreaks::Copied);
}

#[test]
fn a_statement_that_only_the_old_side_has_keeps_its_lines() {
    let old = "a = 1\nresult = compute(first_name, second)\nb = f(first, second)\n";
    let new = "a = 1\nb = f(first, another_long_name)\n";
    assert_copied(
        old,
        new,
        30,
        &[
            "  a = 1",
            "- [result = compute(]",
            "-     [first_name, second]",
            "- [)]",
            "  b = f(",
            "~     first, [second] =>     first, [another_long_name]",
            "  )",
        ],
    );
}

#[test]
fn pairs_that_take_no_part() {
    let python = Some(Language::Python);
    let only_layout = diff("f(a, b)\n", "f(\n  a, b)\n", python, 5);
    assert!(only_layout.formatting_only);
    assert_eq!(only_layout.old_breaks, OldBreaks::Own);

    let as_written = diff("f(a, b)\n", "f(\n  a,\n  c d)\n", python, 40);
    assert!(as_written.as_written.is_some());
    assert_eq!(as_written.old_breaks, OldBreaks::Own);

    let options = Options {
        keep_line_breaks: true,
        ..Options::default()
    };
    let (old, new) = ("f(first, second)\n", "f(first, another_name)\n");
    let kept = Pair::new(old, new, python, options).at(20);
    assert_eq!(kept.old_breaks, OldBreaks::Own);
}
