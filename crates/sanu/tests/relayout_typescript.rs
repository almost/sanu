//! The same as `relayout.rs`, for TypeScript and TSX. There lines also break outside
//! brackets, and between the parts of a JSX element.

mod shown;

use sanu::diff::{OldBreaks, diff};
use sanu::language::Language;
use shown::show;

#[track_caller]
fn assert_rows(old: &str, new: &str, width: u16, breaks: OldBreaks, expected: &[&str]) {
    let diff = diff(old, new, Some(Language::Tsx), width);
    assert_eq!(show(&diff), expected);
    assert_eq!(diff.old_breaks, breaks);
}

#[track_caller]
fn assert_copied(old: &str, new: &str, width: u16, expected: &[&str]) {
    assert_rows(old, new, width, OldBreaks::Copied, expected);
}

/// The old side has the lines that its own formatter gives it.
#[track_caller]
fn assert_own(old: &str, new: &str, width: u16, expected: &[&str]) {
    assert_rows(old, new, width, OldBreaks::Own, expected);
}

#[track_caller]
fn assert_old_side(old: &str, new: &str, width: u16, expected: &str) {
    let diff = diff(old, new, Some(Language::Tsx), width);
    assert_eq!(diff.old_breaks, OldBreaks::Copied);
    let cells = diff.rows.iter().filter_map(|row| row.old.as_ref());
    let lines: Vec<&str> = cells.map(|cell| cell.text.as_str()).collect();
    assert_eq!(lines.join("\n"), expected.trim_matches('\n'));
}

#[test]
fn a_word_that_pushes_a_call_over_the_width_is_all_that_shows() {
    let old = "const result = compute(first, second);\n";
    let new = "const result = compute(first, anotherName);\n";
    assert_copied(
        old,
        new,
        40,
        &[
            "  const result = compute(",
            "    first,",
            "~   [second], =>   [anotherName],",
            "  );",
        ],
    );
    let row = "~ const result = compute(first, [anotherName]); => \
               const result = compute(first, [second]);";
    assert_copied(new, old, 40, &[row]);
}

#[test]
fn a_word_that_breaks_up_a_tag_is_all_that_shows() {
    let old = "const a = <Field name=\"a\" label=\"b\" />;\n";
    let new = "const a = <Field name=\"a\" label=\"something longer\" />;\n";
    assert_copied(
        old,
        new,
        40,
        &[
            "  const a = (",
            "    <Field",
            "      name=\"a\"",
            "~     label=[\"b\"] =>     label=[\"something longer\"]",
            "    />",
            "  );",
        ],
    );
    // The round brackets go with the lines.
    let row = "~ const a = <Field name=\"a\" label=[\"something longer\"] />; => \
               const a = <Field name=\"a\" label=[\"b\"] />;";
    assert_copied(new, old, 44, &[row]);
}

#[test]
fn attributes_that_came_or_went_have_lines_of_their_own() {
    let short = "const a = <Field name=\"a\" label=\"b\">text</Field>;\n";
    let long = "const a = <Field name=\"a\" extra={value} label=\"b\">text</Field>;\n";
    assert_copied(
        short,
        long,
        40,
        &[
            "  const a = (",
            "    <Field",
            "      name=\"a\"",
            "+     [extra={value}]",
            "      label=\"b\"",
            "    >",
            "      text",
            "    </Field>",
            "  );",
        ],
    );
    assert_copied(
        long,
        short,
        40,
        &[
            "  const a = (",
            "~   <Field name=\"a\" [extra={value}] label=\"b\"> =>   <Field name=\"a\" label=\"b\">",
            "      text",
            "    </Field>",
            "  );",
        ],
    );
}

#[test]
fn text_ends_its_lines_at_the_same_words() {
    let old = "const a = <p>Please send the form to <b>us</b> before the end of the month.</p>;\n";
    let new =
        "const a = <p>Please send the full form to <b>us</b> before the end of the month.</p>;\n";
    // The space before `<b>` needs a `{" "}` where a line now ends, and none where it does not.
    assert_copied(
        old,
        new,
        40,
        &[
            "  const a = (",
            "    <p>",
            "~     Please send the form to{\" \"} =>     Please send the [full] form to{\" \"}",
            "      <b>us</b> before the end of the",
            "      month.",
            "    </p>",
            "  );",
        ],
    );
    assert_copied(
        new,
        old,
        40,
        &[
            "  const a = (",
            "    <p>",
            "~     Please send the [full] form to <b>us</b>{\" \"} =>     Please send the form to <b>us</b>{\" \"}",
            "      before the end of the month.",
            "    </p>",
            "  );",
        ],
    );
}

#[test]
fn elements_with_no_space_between_them_get_none() {
    let old = "const a = <p>{one}<b>two</b>{\" \"}<i>four</i></p>;\n";
    let new = "const a = <p>{one}<b>two</b>{\" \"}<i>a good deal more</i></p>;\n";
    assert_old_side(
        old,
        new,
        24,
        "
const a = (
  <p>
    {one}
    <b>two</b>{\" \"}
    <i>
      four
    </i>
  </p>
);",
    );
}

#[test]
fn a_chain_and_a_function_follow_the_new_side() {
    let old = "load(url).then((data) => current && setData(data)).catch(fail);\n";
    let new = "load(url).then((data) => current && setResult({ target, data })).catch(fail);\n";
    assert_copied(
        old,
        new,
        48,
        &[
            "  load(url)",
            "    .then(",
            "      (data) =>",
            "~       current && [setData](data), =>       current && [setResult]([{ target,] data [}]),",
            "    )",
            "    .catch(fail);",
        ],
    );
    assert_copied(
        "const a = items.map(name);\n",
        "const a = items.filter((item) => item.open).map(name);\n",
        40,
        &[
            "  const a = items",
            "+   [.filter((item) => item.open)]",
            "    .map(name);",
        ],
    );
}

#[test]
fn a_choice_follows_the_new_side() {
    let short = "const a = ready ? first : second;\nb();\n";
    let long = "const a = ready ? first : somethingMuchLonger;\nb();\n";
    assert_copied(
        short,
        long,
        40,
        &[
            "  const a = ready",
            "    ? first",
            "~   : [second]; =>   : [somethingMuchLonger];",
            "  b();",
        ],
    );
    let row = "~ const a = ready ? first : [somethingMuchLonger]; => \
               const a = ready ? first : [second];";
    assert_copied(long, short, 40, &[row, "  b();"]);
    // Here the round brackets are there only on one line.
    let row =
        "~ const a = (x) => (x ? one : [somethingLonger]); => const a = (x) => (x ? one : [two]);";
    let long = "const a = (x) => (x ? one : somethingLonger);\n";
    assert_copied(long, "const a = (x) => (x ? one : two);\n", 40, &[row]);
}

#[test]
fn statements_move_with_the_code_round_them() {
    let old = "on(\"click\", () => {\n  /**\n   * Why.\n   */\n  first();\n\n  if (a) {\n    second();\n  }\n});\n";
    let new = old.replace("});", "}, options, others);");
    assert_copied(
        old,
        &new,
        40,
        &[
            "  on(",
            "    \"click\",",
            "    () => {",
            "      /**",
            "       * Why.",
            "       */",
            "      first();",
            "  ",
            "      if (a) {",
            "        second();",
            "      }",
            "    },",
            "+   [options,]",
            "+   [others,]",
            "  );",
        ],
    );
    // Statements never share a line, however short they are.
    assert_own(
        "f(() => { a(); b(); });\n",
        "f(b);\n",
        40,
        &[
            "~ f([() => {] => f(b);",
            "-   [a();]",
            "-   b[();]",
            "- [}]);",
        ],
    );
}

#[test]
fn commas_and_semicolons_at_an_end_follow_the_lines() {
    assert_old_side(
        "type A = { a: string; b: number };\n",
        "type A = { a: string; b: number; c: boolean };\n",
        40,
        "
type A = {
  a: string;
  b: number;
};",
    );
    // Nothing may follow `...rest`.
    assert_old_side(
        "function f(a: A, ...rest: B[]) {}\n",
        "function f(a: A, more: LongName, rest: B[]) {}\n",
        40,
        "
function f(
  a: A,
  ...rest: B[]
) {}",
    );
}

#[test]
fn a_line_that_would_be_far_too_long_stays_as_it_was() {
    let old = "const a = <Field name=\"a\" label=\"b\" other={value} more={2} />;\n";
    let new = "const a = <Field name=\"a\" />;\n";
    assert_old_side(
        &format!("{old}f(first, second);\n"),
        &format!("{new}f(first, aMuchLongerNameThanThatOne);\n"),
        36,
        "
const a = (
  <Field
    name=\"a\"
    label=\"b\"
    other={value}
    more={2}
  />
);
f(
  first,
  second,
);",
    );
}

#[test]
fn templates_and_code_with_an_error_stay_as_they_are() {
    let template = "css`a ${b}\n  ${(p) => p.c} d`";
    let broken = "let = ( ;\n";
    let old = format!("f({template}, first, second);\n{broken}");
    let new = format!("f({template}, first, aMuchLongerNameThanThat);\n{broken}");
    let diff = diff(&old, &new, Some(Language::Tsx), 30);
    assert!(diff.as_written.is_none());
    assert!(!matches!(diff.old_breaks, OldBreaks::Refused(_)));
    let cells = diff.rows.iter().filter_map(|row| row.old.as_ref());
    let lines: Vec<&str> = cells.map(|cell| cell.text.as_str()).collect();
    assert!(lines.join("\n").contains(template), "{lines:?}");
    assert!(lines.join("\n").contains(broken.trim()), "{lines:?}");
}
